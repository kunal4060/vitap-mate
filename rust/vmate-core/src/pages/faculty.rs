//! VIT-AP faculty directory and per-faculty detail caching, fetching, and timetable lookup.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use tracing::info;
use vtop_analytics::faculty::{
    FacultyDetail, FacultyDirectory, FacultyLookup, build_lookup, faculty_detail_stale,
    faculty_prefetch_ids, match_faculty_entry,
};
use vtop_client::course_pages::plain_id;
use vtop_client::spec;
use vtop_client::types::{FacultyDetailData, FacultyDirectoryData, TimetableData};

use crate::{Core, PAGES, TIMETABLE, traced, traced_sync};
use vmate_domain::policy::problem::CoreError;

/// Not per semester: straight under `pages/`.
const DIRECTORY: &str = spec::FACULTY_DIRECTORY.file;
/// Per-faculty detail folder: `pages/faculty/<emp_id>.json`.
const DETAILS_DIR: &str = spec::FACULTY_DETAIL.file;

/// Pause between one prefetched detail page and the next. Prefetch is a
/// handful of sequential requests after a fetch the student already caused;
/// the gap keeps it a background trickle, never a burst at VTOP.
const PREFETCH_GAP_MS: u64 = 750;

/// One prefetch run at a time, process-wide: the timetable and directory
/// fetches that trigger it often land together, and the second trigger has
/// nothing new to add while the first is still walking the same teachers.
static PREFETCH_RUNNING: AtomicBool = AtomicBool::new(false);

/// Clears [`PREFETCH_RUNNING`] however the run ends, panic included.
struct PrefetchGuard;

impl Drop for PrefetchGuard {
    fn drop(&mut self) {
        PREFETCH_RUNNING.store(false, Ordering::Release);
    }
}

impl Core {
    /// Cached faculty directory, enriched with cabin/email from any cached detail pages.
    pub fn cached_faculty(&self, flow: String) -> Option<FacultyDirectory> {
        traced_sync("cached_faculty", &flow, || {
            Ok(self.read_faculty_directory_raw().map(|data| {
                let details = self.cached_faculty_details_map();
                logged_directory(FacultyDirectory::build(data, &details))
            }))
        })
        .ok()
        .flatten()
    }

    /// Fetches the faculty directory from VTOP and caches it under `pages/faculty.json`.
    pub async fn fetch_faculty(&self, flow: String) -> Result<FacultyDirectory, CoreError> {
        traced("fetch_faculty", &flow, async {
            let data = self
                .saved(
                    &spec::FACULTY_DIRECTORY,
                    None,
                    &[],
                    Some(format!("{PAGES}/{DIRECTORY}")),
                )
                .await?;
            let details = self.cached_faculty_details_map();
            let directory = logged_directory(FacultyDirectory::build(data, &details));
            // The directory just landed: the student's own teachers can now
            // be matched against it, so their cabins need not wait for a tap
            // on each name. Background only; this fetch returns first.
            self.spawn_faculty_prefetch();
            Ok(directory)
        })
        .await
    }

    /// Cached detail record for `emp_id`, if already fetched.
    pub fn cached_faculty_detail(&self, flow: String, emp_id: String) -> Option<FacultyDetail> {
        traced_sync("cached_faculty_detail", &flow, || {
            let id = valid_emp_id(&emp_id)?;
            let Some(data) = self.read_kept::<FacultyDetailData>(&detail_path(id)) else {
                return Ok(None);
            };
            let dir = self.read_faculty_directory_raw();
            let summary = dir
                .as_ref()
                .and_then(|d| d.entries.iter().find(|e| e.emp_id == id));
            Ok(Some(logged_detail(FacultyDetail::from_data(data, summary))))
        })
        .ok()
        .flatten()
    }

    /// Fetches one faculty member's detail page (`hrms/EmployeeSearch1ForStudent`) and caches it.
    pub async fn fetch_faculty_detail(
        &self,
        flow: String,
        emp_id: String,
    ) -> Result<FacultyDetail, CoreError> {
        traced("fetch_faculty_detail", &flow, async {
            let id = valid_emp_id(&emp_id)?.to_owned();
            let data = self.fetch_and_keep_detail(&id).await?;
            let dir = self.read_faculty_directory_raw();
            let summary = dir
                .as_ref()
                .and_then(|d| d.entries.iter().find(|e| e.emp_id == id));
            Ok(logged_detail(FacultyDetail::from_data(data, summary)))
        })
        .await
    }

    /// Resolves a timetable or course faculty string against the cached directory and any cached
    /// detail page. Zero network calls.
    pub fn lookup_faculty(&self, flow: String, query: String) -> Option<FacultyLookup> {
        traced_sync("lookup_faculty", &flow, || {
            let Some(dir) = self.read_faculty_directory_raw() else {
                return Ok(None);
            };
            let Some(entry) = match_faculty_entry(&query, &dir.entries) else {
                return Ok(None);
            };
            let detail = self.read_kept::<FacultyDetailData>(&detail_path(&entry.emp_id));
            Ok(Some(build_lookup(entry, detail)))
        })
        .ok()
        .flatten()
    }

    /// Resolves a timetable or course faculty string and fetches their detail page on demand
    /// (fetching the directory first if not cached yet). Returns `Ok(None)` when no matching
    /// faculty exists in VTOP's directory.
    pub async fn fetch_faculty_for_name(
        &self,
        flow: String,
        query: String,
    ) -> Result<Option<FacultyDetail>, CoreError> {
        traced("fetch_faculty_for_name", &flow, async {
            let dir = match self.read_faculty_directory_raw() {
                Some(cached) => cached,
                None => {
                    self.saved(
                        &spec::FACULTY_DIRECTORY,
                        None,
                        &[],
                        Some(format!("{PAGES}/{DIRECTORY}")),
                    )
                    .await?
                }
            };
            let Some(entry) = match_faculty_entry(&query, &dir.entries).cloned() else {
                return Ok(None);
            };
            let data = self.fetch_and_keep_detail(&entry.emp_id).await?;
            Ok(Some(logged_detail(FacultyDetail::from_data(
                data,
                Some(&entry),
            ))))
        })
        .await
    }

    /// Fetches one detail page and caches it, unless VTOP answered with a
    /// blank page (a layout change, a half-served response) and a saved copy
    /// with actual details exists: then the saved copy stays, on disk and in
    /// the return value, so a bad answer never blanks a known cabin. A
    /// failed fetch likewise writes nothing.
    async fn fetch_and_keep_detail(&self, emp_id: &str) -> Result<FacultyDetailData, CoreError> {
        let fetched = self
            .page(&spec::FACULTY_DETAIL, None, &[("emp_id", emp_id)])
            .await?;
        let cached = self.read_kept::<FacultyDetailData>(&detail_path(emp_id));
        let (kept, write) = detail_to_keep(fetched, cached);
        if write {
            let path = detail_path(emp_id);
            self.make_folder_of(&path);
            self.write(&path, &kept);
        }
        Ok(kept)
    }

    /// Starts a background prefetch of the student's own teachers' detail
    /// pages (see [`Core::prefetch_faculty_details`]), piggybacking a fetch
    /// that just succeeded — the timetable's or the directory's — so the
    /// session is known live and no screen waits on it. Auto Refresh off
    /// means no unasked VTOP traffic, and the demo preview's RAM cache is
    /// left alone. At most one run at a time; a trigger during a run is
    /// dropped, since the run already covers the same teachers and the
    /// next timetable/directory fetch re-triggers for anything it missed.
    pub(crate) fn spawn_faculty_prefetch(&self) {
        if self.is_demo_preview() || !self.settings().auto_refresh {
            return;
        }
        let Some(core) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        if PREFETCH_RUNNING.swap(true, Ordering::AcqRel) {
            return;
        }
        let flow = crate::obs::mint_flow_id("faculty");
        let runtime = core.schedule.runtime.clone();
        runtime
            .spawn(&flow, async move {
                let _guard = PrefetchGuard;
                core.prefetch_faculty_details().await;
            })
            .detach();
    }

    /// Fetches detail pages for the faculty on the student's own timetable
    /// whose saved copy is missing or older than a week, so cabin, email and
    /// photo are already there in the directory, its cabin search, and the
    /// timetable class sheet — without tapping each teacher first, and
    /// without ever fetching the other ~600 directory entries unasked.
    ///
    /// Situation rules: a name that could be two people is skipped, never
    /// guessed; requests are sequential with a pause between them and go
    /// through the same fetch queue as a tap, so a tap mid-prefetch shares
    /// the request instead of doubling it; a teacher fetched meanwhile (the
    /// tap won) is not fetched again; one person's failure keeps their saved
    /// copy and the run continues, but a session/link failure (offline,
    /// signed out, OTP wanted, VTOP down) stops the run instead of asking
    /// VTOP the same doomed question per teacher; signing out or switching
    /// account mid-run stops it before the next request. Nothing here is
    /// shown to the student: partial success simply stays cached.
    async fn prefetch_faculty_details(&self) {
        let Some(slot) = self.current().ok() else {
            return;
        };
        let Some(timetable) = self.read_page::<TimetableData>(TIMETABLE) else {
            return;
        };
        let names: Vec<String> = timetable.slots.iter().map(|s| s.faculty.clone()).collect();
        if names.iter().all(|name| name.trim().is_empty()) {
            return;
        }
        let directory = match self.read_faculty_directory_raw() {
            Some(cached) => cached,
            // First run ever: the directory is the one extra request that
            // makes matching possible; its failure ends the run quietly.
            None => match self
                .saved(
                    &spec::FACULTY_DIRECTORY,
                    None,
                    &[],
                    Some(format!("{PAGES}/{DIRECTORY}")),
                )
                .await
            {
                Ok(data) => data,
                Err(error) => {
                    info!(kind = error.kind(), "faculty prefetch: no directory");
                    return;
                }
            },
        };
        let cached_times: HashMap<String, u64> = self
            .cached_faculty_details_map()
            .into_values()
            .map(|detail| (detail.emp_id, detail.update_time))
            .collect();
        let ids = faculty_prefetch_ids(
            &names,
            &directory.entries,
            &cached_times,
            self.shared.unix_now(),
        );
        let due = ids.len();
        let (mut fetched, mut failed, mut skipped, mut stopped) = (0, 0, 0, false);
        for emp_id in ids {
            if !self.is_current(&slot) {
                stopped = true;
                break;
            }
            // The student may have tapped this teacher while the run was
            // queued behind their own fetch: fresh now means done.
            let fresh = self
                .read_kept::<FacultyDetailData>(&detail_path(&emp_id))
                .is_some_and(|detail| {
                    !faculty_detail_stale(detail.update_time, self.shared.unix_now())
                });
            if fresh {
                skipped += 1;
                continue;
            }
            if fetched + failed > 0 {
                self.schedule.runtime.sleep(PREFETCH_GAP_MS).await;
                if !self.is_current(&slot) {
                    stopped = true;
                    break;
                }
            }
            match self.fetch_and_keep_detail(&emp_id).await {
                Ok(_) => fetched += 1,
                Err(error) => {
                    failed += 1;
                    if prefetch_should_stop(&error) {
                        stopped = true;
                        break;
                    }
                }
            }
        }
        if due > 0 {
            info!(due, fetched, failed, skipped, stopped, "faculty prefetch");
        }
    }

    fn read_faculty_directory_raw(&self) -> Option<FacultyDirectoryData> {
        self.read_kept::<FacultyDirectoryData>(&format!("{PAGES}/{DIRECTORY}"))
    }

    /// Reads all locally cached `pages/faculty/<emp_id>.json` records so the directory view
    /// reflects known cabins and emails offline.
    fn cached_faculty_details_map(&self) -> HashMap<String, FacultyDetailData> {
        let prefix = format!("{PAGES}/{DETAILS_DIR}/");
        let mut details = HashMap::new();
        if let Some(ram_paths) = self.demo_preview_list_prefix(&prefix) {
            for rel in ram_paths {
                if rel.ends_with(".json")
                    && let Some(detail) = self.read_kept::<FacultyDetailData>(&rel)
                    && !detail.emp_id.is_empty()
                {
                    details.insert(detail.emp_id.clone(), detail);
                }
            }
            return details;
        }
        let dir_path = self.at(format!("{PAGES}/{DETAILS_DIR}"));
        let Ok(entries) = self.shared.fs.list_dir(&dir_path) else {
            return details;
        };
        for entry in entries {
            if entry.is_dir {
                continue;
            }
            let Some(file_name) = entry.name.to_str() else {
                continue;
            };
            if !file_name.ends_with(".json") {
                continue;
            }
            let rel = format!("{prefix}{file_name}");
            if let Some(detail) = self.read_kept::<FacultyDetailData>(&rel)
                && !detail.emp_id.is_empty()
            {
                details.insert(detail.emp_id.clone(), detail);
            }
        }
        details
    }
}

/// Whether a detail page carries nothing at all: no name, cabin, email,
/// photo or open hours. VTOP serving that for a real teacher is a bad
/// answer, not news that their cabin vanished.
fn detail_is_blank(detail: &FacultyDetailData) -> bool {
    [
        &detail.name,
        &detail.designation,
        &detail.department,
        &detail.school,
        &detail.email,
        &detail.cabin,
        &detail.photo,
    ]
    .iter()
    .all(|value| value.trim().is_empty())
        && detail.open_hours.is_empty()
}

/// Which copy of a detail page to keep after a fetch, and whether to write
/// it: a blank answer never overwrites a saved copy that has details (the
/// saved copy is returned and left on disk, still stale, so a later run
/// retries); anything else is the new truth, including a blank page for a
/// teacher VTOP genuinely lists nothing for, whose fresh timestamp stops
/// the prefetch asking again every week.
fn detail_to_keep(
    fetched: FacultyDetailData,
    cached: Option<FacultyDetailData>,
) -> (FacultyDetailData, bool) {
    if detail_is_blank(&fetched)
        && let Some(cached) = cached
        && !detail_is_blank(&cached)
    {
        return (cached, false);
    }
    (fetched, true)
}

/// Whether one prefetch failure ends the run: session/link failures will
/// fail identically for every remaining teacher (and each retry could
/// re-ask for an OTP), so stop; a per-person failure (that page's parse)
/// only skips that teacher.
fn prefetch_should_stop(error: &CoreError) -> bool {
    !matches!(error, CoreError::Other { .. })
}

fn valid_emp_id(raw: &str) -> Result<&str, CoreError> {
    plain_id(raw, "faculty id").map_err(|error| CoreError::Other {
        reason: error.to_string(),
    })
}

fn detail_path(emp_id: &str) -> String {
    format!("{PAGES}/{DETAILS_DIR}/{emp_id}.json")
}

/// Counts and flags only: never a name, email, cabin or phone number.
fn logged_directory(dir: FacultyDirectory) -> FacultyDirectory {
    let with_cabin = dir.entries.iter().filter(|e| e.cabin.is_some()).count();
    info!(
        entries = dir.entries.len(),
        schools = dir.schools.len(),
        with_cabin,
        "faculty directory"
    );
    dir
}

/// Counts and flags only: never a name, email, cabin or phone number.
fn logged_detail(detail: FacultyDetail) -> FacultyDetail {
    info!(
        has_cabin = detail.cabin.is_some(),
        has_email = detail.email.is_some(),
        has_photo = !detail.photo.is_empty(),
        open_hours = detail.open_hours.len(),
        "faculty detail"
    );
    detail
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use vtop_client::types::{FacultyDirectoryEntry, FacultyOpenHour as RawOpenHour};

    fn test_core() -> Arc<Core> {
        let fs: Arc<dyn crate::store::fs::FileSystem> =
            Arc::new(crate::store::fs::InMemoryFs::new());
        let clock = Arc::new(crate::runtime::ManualClock::at(1_750_000_000_000));
        let runtime = Arc::new(crate::runtime::Runtime::simulated(clock));
        let shared = crate::Shared::for_sim(fs.clone(), runtime.clone());
        Core::open_with_fs_and_runtime(
            std::path::PathBuf::from("/sim/faculty/data"),
            std::path::PathBuf::from("/sim/faculty/cache"),
            fs,
            runtime,
            shared,
        )
        .unwrap()
    }

    #[test]
    fn cached_directory_merges_cached_details_and_resolves_timetable_names() {
        let core = test_core();
        let dir = FacultyDirectoryData {
            entries: vec![
                FacultyDirectoryEntry {
                    emp_id: "70123".into(),
                    name: "Dr. Asha Rao".into(),
                    designation: "Associate Professor".into(),
                    school: "SCOPE".into(),
                },
                FacultyDirectoryEntry {
                    emp_id: "70456".into(),
                    name: "Kankanala Srinivas".into(),
                    designation: "Professor".into(),
                    school: "SENSE".into(),
                },
            ],
            update_time: 1_750_000_000,
        };
        let dir_file = format!("{PAGES}/{DIRECTORY}");
        core.make_folder_of(&dir_file);
        core.try_write_plain(&dir_file, &dir).expect("write dir");

        let before = core.cached_faculty("f1".into()).expect("cached dir");
        assert_eq!(before.entries.len(), 2);
        assert_eq!(before.schools, vec!["SCOPE", "SENSE"]);
        assert!(before.entries.iter().all(|e| e.cabin.is_none()));

        let detail = FacultyDetailData {
            emp_id: "70123".into(),
            name: "Dr. Asha Rao".into(),
            designation: "Associate Professor".into(),
            department: "CSE".into(),
            school: "SCOPE".into(),
            email: "asha.rao@vitap.ac.in".into(),
            cabin: "CB-214".into(),
            intercom: "5124".into(),
            mobile: String::new(),
            research: "Distributed Systems".into(),
            photo: String::new(),
            open_hours: vec![RawOpenHour {
                day: "MON".into(),
                timings: "02:00 PM - 04:00 PM".into(),
            }],
            extra: Vec::new(),
            update_time: 1_750_000_050,
        };
        let detail_file = detail_path("70123");
        core.make_folder_of(&detail_file);
        core.try_write_plain(&detail_file, &detail)
            .expect("write detail");

        let after = core.cached_faculty("f2".into()).expect("enriched dir");
        let asha = after
            .entries
            .iter()
            .find(|e| e.emp_id == "70123")
            .expect("asha");
        assert_eq!(asha.cabin.as_deref(), Some("CB-214"));
        assert_eq!(asha.email.as_deref(), Some("asha.rao@vitap.ac.in"));

        let lookup = core
            .lookup_faculty("f3".into(), "Asha Rao - SCOPE".into())
            .expect("matched");
        assert_eq!(lookup.emp_id, "70123");
        assert_eq!(lookup.cabin.as_deref(), Some("CB-214"));
        assert!(lookup.detail.is_some());

        let uncached_lookup = core
            .lookup_faculty("f4".into(), "KANKANALA SRINIVAS - SENSE".into())
            .expect("matched uncached");
        assert_eq!(uncached_lookup.emp_id, "70456");
        assert!(uncached_lookup.detail.is_none());

        assert!(
            core.cached_faculty_detail("f5".into(), "../bad".into())
                .is_none()
        );
    }

    fn detail(emp_id: &str, cabin: &str, update_time: u64) -> FacultyDetailData {
        FacultyDetailData {
            emp_id: emp_id.into(),
            name: if cabin.is_empty() {
                String::new()
            } else {
                "Dr. Asha Rao".into()
            },
            designation: String::new(),
            department: String::new(),
            school: String::new(),
            email: String::new(),
            cabin: cabin.into(),
            intercom: String::new(),
            mobile: String::new(),
            research: String::new(),
            photo: String::new(),
            open_hours: Vec::new(),
            extra: Vec::new(),
            update_time,
        }
    }

    #[test]
    fn blank_answer_never_overwrites_a_saved_cabin() {
        // VTOP answered, but with nothing: the saved copy is kept and not
        // rewritten, so its cabin survives and its age still invites a
        // later retry.
        let (kept, write) = detail_to_keep(
            detail("70123", "", 1_750_100_000),
            Some(detail("70123", "CB-214", 1_750_000_000)),
        );
        assert_eq!(kept.cabin, "CB-214");
        assert_eq!(kept.update_time, 1_750_000_000);
        assert!(!write);

        // A real answer replaces the saved copy, moved cabin included.
        let (kept, write) = detail_to_keep(
            detail("70123", "CB-315", 1_750_100_000),
            Some(detail("70123", "CB-214", 1_750_000_000)),
        );
        assert_eq!(kept.cabin, "CB-315");
        assert!(write);

        // Nothing saved and nothing answered: cache the blank, so the
        // prefetch does not ask about this teacher again until the TTL.
        let (kept, write) = detail_to_keep(detail("70123", "", 1_750_100_000), None);
        assert!(detail_is_blank(&kept));
        assert!(write);
    }

    #[test]
    fn prefetch_stops_on_session_failure_but_skips_one_bad_page() {
        // One teacher's page failing to parse must not block the rest.
        assert!(!prefetch_should_stop(&CoreError::Other {
            reason: "parse".into()
        }));
        // Offline / signed out / OTP wanted / VTOP down would fail the same
        // for every remaining teacher: stop instead of hammering.
        for error in [
            CoreError::Offline,
            CoreError::NotSignedIn,
            CoreError::InvalidCredentials,
            CoreError::VtopUnavailable {
                reason: "down".into(),
            },
            CoreError::OtpRequired {
                reason: "code".into(),
                issued_at: None,
            },
        ] {
            assert!(prefetch_should_stop(&error), "{}", error.kind());
        }
    }
}
