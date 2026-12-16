//! Pure VIT-AP faculty directory view models, detail formatting, and deterministic
//! timetable-to-faculty name matching. Zero I/O.

use std::collections::{BTreeSet, HashMap};

use vtop_proto::types::{FacultyDetailData, FacultyDirectoryData, FacultyDirectoryEntry};

use crate::profile::{Field, has_value, nice_case, nice_label};

/// Honorific tokens ignored when deriving initials or matching faculty names.
const HONORIFICS: [&str; 8] = ["dr", "prof", "professor", "mr", "mrs", "ms", "shri", "smt"];

/// One faculty member in the searchable directory.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FacultyMember {
    pub emp_id: String,
    pub name: String,
    /// Up to two uppercase letters, skipping honorifics like "Dr.".
    pub initials: String,
    pub designation: String,
    pub school: String,
    /// Populated when this faculty member's detail page is cached locally.
    pub cabin: Option<String>,
    /// Populated when this faculty member's detail page is cached locally.
    pub email: Option<String>,
}

/// The searchable faculty directory, ready to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FacultyDirectory {
    pub entries: Vec<FacultyMember>,
    /// Distinct non-empty school/centre names in alphabetical order.
    pub schools: Vec<String>,
    /// Unix seconds.
    pub updated_at: i64,
}

/// One open-hours row on a faculty member's detail sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FacultyOpenHour {
    pub day: String,
    pub timings: String,
}

/// Detailed view of a single faculty member.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FacultyDetail {
    pub emp_id: String,
    pub name: String,
    pub initials: String,
    pub designation: String,
    pub department: String,
    pub school: String,
    pub cabin: Option<String>,
    pub email: Option<String>,
    pub intercom: Option<String>,
    pub mobile: Option<String>,
    pub research: Option<String>,
    /// Inline VTOP photo as base64 without the `data:` prefix; empty when absent.
    pub photo: String,
    pub open_hours: Vec<FacultyOpenHour>,
    pub more: Vec<Field>,
    /// Unix seconds.
    pub updated_at: i64,
}

/// Result of resolving a timetable/course faculty string against cached directory & detail data.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FacultyLookup {
    pub emp_id: String,
    pub name: String,
    pub initials: String,
    pub designation: String,
    pub school: String,
    pub cabin: Option<String>,
    pub email: Option<String>,
    /// Full detail when already cached on disk.
    pub detail: Option<FacultyDetail>,
}

impl FacultyDirectory {
    /// Builds the view directory, enriching entries with any already-cached detail
    /// records keyed by `emp_id` so cabin and email appear and become searchable.
    pub fn build(
        data: FacultyDirectoryData,
        cached_details: &HashMap<String, FacultyDetailData>,
    ) -> Self {
        let mut schools = BTreeSet::new();
        let mut entries: Vec<FacultyMember> = data
            .entries
            .into_iter()
            .map(|entry| {
                let detail = cached_details.get(&entry.emp_id);
                let name = nice_case(&entry.name);
                let school = clean_opt(&entry.school)
                    .or_else(|| detail.and_then(|d| clean_opt(&d.school)))
                    .unwrap_or_default();
                if !school.is_empty() {
                    schools.insert(school.clone());
                }
                let designation = clean_opt(&entry.designation)
                    .or_else(|| detail.and_then(|d| clean_opt(&d.designation)))
                    .map(|s| nice_case(&s))
                    .unwrap_or_default();
                let cabin = detail.and_then(|d| clean_opt(&d.cabin));
                let email = detail.and_then(|d| clean_opt(&d.email));
                FacultyMember {
                    emp_id: entry.emp_id,
                    initials: faculty_initials(&name),
                    name,
                    designation,
                    school,
                    cabin,
                    email,
                }
            })
            .collect();
        entries.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.emp_id.cmp(&b.emp_id))
        });
        Self {
            entries,
            schools: schools.into_iter().collect(),
            updated_at: data.update_time as i64,
        }
    }
}

impl FacultyDetail {
    /// Formats raw VTOP detail data, falling back to directory summary fields when VTOP
    /// omits name/designation/school on the detail table.
    pub fn from_data(data: FacultyDetailData, summary: Option<&FacultyDirectoryEntry>) -> Self {
        let raw_name = clean_opt(&data.name)
            .or_else(|| summary.and_then(|s| clean_opt(&s.name)))
            .unwrap_or_default();
        let name = nice_case(&raw_name);
        let designation = clean_opt(&data.designation)
            .or_else(|| summary.and_then(|s| clean_opt(&s.designation)))
            .map(|s| nice_case(&s))
            .unwrap_or_default();
        let department = clean_opt(&data.department)
            .map(|s| nice_case(&s))
            .unwrap_or_default();
        let school = clean_opt(&data.school)
            .or_else(|| summary.and_then(|s| clean_opt(&s.school)))
            .unwrap_or_default();
        let open_hours = data
            .open_hours
            .into_iter()
            .filter(|h| has_value(&h.day) && has_value(&h.timings))
            .map(|h| FacultyOpenHour {
                day: format_day(&h.day),
                timings: h.timings.trim().to_owned(),
            })
            .collect();
        let more = data
            .extra
            .into_iter()
            .filter(|f| has_value(&f.value))
            .map(|f| Field {
                label: nice_label(&f.label),
                value: nice_case(&f.value),
                raw: f.value.trim().to_owned(),
                secret: false,
            })
            .collect();

        Self {
            emp_id: data.emp_id,
            initials: faculty_initials(&name),
            name,
            designation,
            department,
            school,
            cabin: clean_opt(&data.cabin),
            email: clean_opt(&data.email),
            intercom: clean_opt(&data.intercom),
            mobile: clean_opt(&data.mobile),
            research: clean_opt(&data.research),
            photo: data.photo,
            open_hours,
            more,
            updated_at: data.update_time as i64,
        }
    }
}

/// Resolves a timetable or attendance faculty label (e.g. `"KANKANALA SRINIVAS - SENSE"`,
/// `"70123 - Dr. Asha Rao - SCOPE"`, or `"Asha Rao"`) to the best matching directory entry.
pub fn match_faculty_entry<'a>(
    query: &str,
    entries: &'a [FacultyDirectoryEntry],
) -> Option<&'a FacultyDirectoryEntry> {
    let parsed = parse_query(query);
    if let Some(ref wanted_id) = parsed.emp_id
        && let Some(exact) = entries.iter().find(|e| e.emp_id == *wanted_id)
    {
        return Some(exact);
    }
    if parsed.words.is_empty() {
        return None;
    }

    let mut src_sorted = parsed.words.clone();
    src_sorted.sort_unstable();
    let src_joined = src_sorted.concat();

    // Lower score is better: (tier, distance, school_mismatch)
    let mut best: Option<((u8, usize, u8), &'a FacultyDirectoryEntry)> = None;

    for entry in entries {
        let tgt_words = clean_words(&entry.name);
        if tgt_words.is_empty() {
            continue;
        }
        let school_mismatch = match parsed.school.as_deref() {
            Some(hint) if !entry.school.is_empty() => {
                u8::from(!entry.school.eq_ignore_ascii_case(hint))
            }
            _ => 0,
        };

        let mut tgt_sorted = tgt_words.clone();
        tgt_sorted.sort_unstable();
        let tgt_joined = tgt_sorted.concat();

        let candidate_score = if src_joined == tgt_joined {
            Some((0, 0, school_mismatch))
        } else if words_subset_match(&parsed.words, &tgt_words) {
            Some((
                1,
                parsed.words.len().abs_diff(tgt_words.len()),
                school_mismatch,
            ))
        } else if initial_expanded_match(&parsed.words, &tgt_words) {
            Some((
                2,
                parsed.words.len().abs_diff(tgt_words.len()),
                school_mismatch,
            ))
        } else {
            let max_dist = if src_joined.len() > 10 { 2 } else { 1 };
            let dist = levenshtein(&src_joined, &tgt_joined);
            (dist <= max_dist && src_joined.len() >= 4).then_some((3, dist, school_mismatch))
        };

        if let Some(score) = candidate_score
            && best.is_none_or(|(best_score, _)| score < best_score)
        {
            best = Some((score, entry));
        }
    }

    best.map(|(_, entry)| entry)
}

/// How long a cached faculty detail page (cabin, email, photo, open hours) is
/// trusted before a background refresh is due. Cabins move rarely, so a week
/// keeps VTOP load at a handful of requests per student per week while a moved
/// cabin still corrects itself without the student tapping Refresh.
pub const FACULTY_DETAIL_TTL_SECS: i64 = 7 * 24 * 60 * 60;

/// Whether a detail page saved at `update_time` (unix seconds, `0` when the
/// saved copy carries none) is due a refresh at `now_unix`. A timestamp ahead
/// of the clock (clock set back, timezone jump) is fresh, never a reason to
/// refetch on every open.
pub fn faculty_detail_stale(update_time: u64, now_unix: i64) -> bool {
    update_time == 0 || now_unix.saturating_sub(update_time as i64) >= FACULTY_DETAIL_TTL_SECS
}

/// [`match_faculty_entry`] held to the standard a background prefetch needs:
/// the student never asked for this fetch, so a wrong person is worse than a
/// missing cabin. Only an exact employee id, an exact name, or a name that
/// abbreviates to exactly one directory entry matches; the fuzzy
/// edit-distance tier never does, a school suffix must agree, and two entries
/// tied at the best tier match nothing (the sheet's own tap still resolves
/// them the old way, with the student looking at the result).
pub fn match_faculty_entry_strict<'a>(
    query: &str,
    entries: &'a [FacultyDirectoryEntry],
) -> Option<&'a FacultyDirectoryEntry> {
    let parsed = parse_query(query);
    if let Some(ref wanted_id) = parsed.emp_id {
        let mut exact = entries.iter().filter(|e| e.emp_id == *wanted_id);
        return match (exact.next(), exact.next()) {
            (Some(entry), None) => Some(entry),
            _ => None,
        };
    }
    if parsed.words.is_empty() {
        return None;
    }
    let mut src_sorted = parsed.words.clone();
    src_sorted.sort_unstable();
    let src_joined = src_sorted.concat();

    // Lower tier is better; only the best tier's entries are candidates, and
    // only a single distinct employee id among them is unambiguous.
    let mut best_tier: Option<u8> = None;
    let mut best: Option<&FacultyDirectoryEntry> = None;
    let mut ambiguous = false;
    for entry in entries {
        if let Some(hint) = parsed.school.as_deref()
            && !school_hint_matches(hint, &entry.school)
        {
            continue;
        }
        let tgt_words = clean_words(&entry.name);
        if tgt_words.is_empty() {
            continue;
        }
        let mut tgt_sorted = tgt_words.clone();
        tgt_sorted.sort_unstable();
        let tier = if src_joined == tgt_sorted.concat() {
            0
        } else if words_subset_match(&parsed.words, &tgt_words) {
            1
        } else if initial_expanded_match(&parsed.words, &tgt_words) {
            2
        } else {
            continue;
        };
        match best_tier {
            None => {
                best_tier = Some(tier);
                best = Some(entry);
                ambiguous = false;
            }
            Some(current) if tier < current => {
                best_tier = Some(tier);
                best = Some(entry);
                ambiguous = false;
            }
            Some(current) if tier == current && best.is_some_and(|b| b.emp_id != entry.emp_id) => {
                ambiguous = true;
            }
            _ => {}
        }
    }
    if ambiguous { None } else { best }
}

/// Whether a timetable school suffix (`SCOPE`, `SAS`, ...) can belong to a
/// directory entry whose school is written out in full ("School of Computer
/// Science & Engineering"): the two VTOP pages name the same school
/// differently, so comparing them literally would match nobody. A suffix
/// this table does not know vetoes nobody — uniqueness of the name still
/// guards the match — while a known suffix excludes entries from other
/// schools, which is what settles a name two schools both have.
fn school_hint_matches(hint: &str, school: &str) -> bool {
    if school.is_empty() || school.eq_ignore_ascii_case(hint) {
        return true;
    }
    let full = match hint.to_ascii_uppercase().as_str() {
        "SCOPE" => "School of Computer Science & Engineering",
        "SAS" => "School of Advanced Sciences",
        "SENSE" => "School of Electronics Engineering",
        "VISH" => "School of Social Sciences and Humanities",
        _ => return true,
    };
    school.eq_ignore_ascii_case(full)
}

/// The employee ids whose detail pages a background prefetch should fetch:
/// only faculty named on the student's own timetable (`timetable_faculty`,
/// one string per slot, repeats expected), each matched strictly (see
/// [`match_faculty_entry_strict`]), de-duplicated in first-seen order, and
/// only when no detail page is cached or the cached one is stale
/// ([`faculty_detail_stale`]). `cached_update_times` maps employee id to the
/// saved detail page's `update_time`. Everyone else in the directory is
/// never fetched unasked.
pub fn faculty_prefetch_ids(
    timetable_faculty: &[String],
    entries: &[FacultyDirectoryEntry],
    cached_update_times: &HashMap<String, u64>,
    now_unix: i64,
) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for name in timetable_faculty {
        if name.trim().is_empty() {
            continue;
        }
        let Some(entry) = match_faculty_entry_strict(name, entries) else {
            continue;
        };
        if ids.iter().any(|id| id == &entry.emp_id) {
            continue;
        }
        let fresh = cached_update_times
            .get(&entry.emp_id)
            .is_some_and(|&at| !faculty_detail_stale(at, now_unix));
        if !fresh {
            ids.push(entry.emp_id.clone());
        }
    }
    ids
}

/// Builds a [`FacultyLookup`] for a faculty string given the cached directory and an
/// optional already-cached detail record for the matched `emp_id`.
pub fn build_lookup(
    entry: &FacultyDirectoryEntry,
    detail: Option<FacultyDetailData>,
) -> FacultyLookup {
    let view_detail = detail.map(|d| FacultyDetail::from_data(d, Some(entry)));
    let name = view_detail
        .as_ref()
        .map(|d| d.name.clone())
        .unwrap_or_else(|| nice_case(&entry.name));
    let designation = view_detail
        .as_ref()
        .map(|d| d.designation.clone())
        .unwrap_or_else(|| {
            clean_opt(&entry.designation)
                .map(|s| nice_case(&s))
                .unwrap_or_default()
        });
    let school = view_detail
        .as_ref()
        .map(|d| d.school.clone())
        .unwrap_or_else(|| entry.school.trim().to_owned());
    let cabin = view_detail.as_ref().and_then(|d| d.cabin.clone());
    let email = view_detail.as_ref().and_then(|d| d.email.clone());
    FacultyLookup {
        emp_id: entry.emp_id.clone(),
        initials: faculty_initials(&name),
        name,
        designation,
        school,
        cabin,
        email,
        detail: view_detail,
    }
}

struct ParsedQuery {
    emp_id: Option<String>,
    school: Option<String>,
    words: Vec<String>,
}

fn parse_query(raw: &str) -> ParsedQuery {
    let parts: Vec<&str> = raw
        .split(" - ")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let mut emp_id = None;
    let mut school = None;
    let mut name_parts: Vec<&str> = Vec::new();

    for (index, part) in parts.iter().enumerate() {
        if index == 0 && part.len() >= 4 && part.chars().all(|c| c.is_ascii_digit()) {
            emp_id = Some((*part).to_owned());
        } else if index + 1 == parts.len()
            && parts.len() >= 2
            && part.len() <= 12
            && part.chars().all(|c| c.is_ascii_uppercase() || c == '&')
        {
            school = Some((*part).to_owned());
        } else {
            name_parts.push(part);
        }
    }

    let name_text = if name_parts.is_empty() {
        raw.to_owned()
    } else {
        name_parts.join(" ")
    };

    ParsedQuery {
        emp_id,
        school,
        words: clean_words(&name_text),
    }
}

fn clean_words(input: &str) -> Vec<String> {
    let mut cleaned = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch.is_ascii_alphabetic() {
            cleaned.push(ch.to_ascii_lowercase());
        } else {
            cleaned.push(' ');
        }
    }
    cleaned
        .split_whitespace()
        .filter(|w| !HONORIFICS.contains(w))
        .map(str::to_owned)
        .collect()
}

fn words_subset_match(a: &[String], b: &[String]) -> bool {
    let common_count = a.iter().filter(|w| b.contains(w)).count();
    let has_significant = a.iter().filter(|w| b.contains(w)).any(|w| w.len() >= 4);
    has_significant && (common_count == a.len() || common_count == b.len())
}

/// Matches names where one side abbreviates a word to its single-letter initial
/// (e.g. `"k srinivas"` vs `"kankanala srinivas"` or `"asha r"` vs `"asha rao"`).
fn initial_expanded_match(a: &[String], b: &[String]) -> bool {
    if a.len() < 2 || b.len() < 2 {
        return false;
    }
    let (shorter, longer) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let mut has_full_match = false;
    let mut used = vec![false; longer.len()];

    for w in shorter {
        let matched = longer.iter().enumerate().position(|(idx, candidate)| {
            if used.get(idx).copied().unwrap_or(true) {
                return false;
            }
            if candidate == w {
                if w.len() >= 4 {
                    has_full_match = true;
                }
                return true;
            }
            (w.len() == 1 && candidate.starts_with(w.as_str()))
                || (candidate.len() == 1 && w.starts_with(candidate.as_str()))
        });
        let Some(idx) = matched else {
            return false;
        };
        if let Some(slot) = used.get_mut(idx) {
            *slot = true;
        }
    }
    has_full_match
}

fn levenshtein(a: &str, b: &str) -> usize {
    let b_bytes = b.as_bytes();
    let a_bytes = a.as_bytes();
    let mut prev: Vec<usize> = (0..=a_bytes.len()).collect();
    let mut curr = vec![0; a_bytes.len() + 1];

    for (i, &bc) in b_bytes.iter().enumerate() {
        if let Some(first) = curr.first_mut() {
            *first = i + 1;
        }
        for (j, &ac) in a_bytes.iter().enumerate() {
            let cost = usize::from(ac != bc);
            let sub = prev.get(j).copied().unwrap_or(0) + cost;
            let ins = prev.get(j + 1).copied().unwrap_or(0) + 1;
            let del = curr.get(j).copied().unwrap_or(0) + 1;
            if let Some(slot) = curr.get_mut(j + 1) {
                *slot = sub.min(ins).min(del);
            }
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev.last().copied().unwrap_or(0)
}

fn faculty_initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split_whitespace()
        .filter(|part| {
            let stripped: String = part
                .chars()
                .filter(char::is_ascii_alphabetic)
                .map(|c| c.to_ascii_lowercase())
                .collect();
            !stripped.is_empty() && !HONORIFICS.contains(&stripped.as_str())
        })
        .collect();
    let picked = if words.is_empty() {
        name.split_whitespace().collect::<Vec<_>>()
    } else {
        words
    };
    picked
        .into_iter()
        .take(2)
        .filter_map(|p| p.chars().find(|c| c.is_alphabetic()))
        .flat_map(char::to_uppercase)
        .collect()
}

fn clean_opt(value: &str) -> Option<String> {
    let trimmed = value.trim();
    has_value(trimmed).then(|| trimmed.to_owned())
}

fn format_day(day: &str) -> String {
    match day.trim().to_ascii_uppercase().as_str() {
        "MON" | "MONDAY" => "Monday".into(),
        "TUE" | "TUES" | "TUESDAY" => "Tuesday".into(),
        "WED" | "WEDNESDAY" => "Wednesday".into(),
        "THU" | "THUR" | "THURS" | "THURSDAY" => "Thursday".into(),
        "FRI" | "FRIDAY" => "Friday".into(),
        "SAT" | "SATURDAY" => "Saturday".into(),
        "SUN" | "SUNDAY" => "Sunday".into(),
        _ => nice_case(day),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vtop_proto::types::FacultyOpenHour as RawOpenHour;

    fn sample_entries() -> Vec<FacultyDirectoryEntry> {
        vec![
            FacultyDirectoryEntry {
                emp_id: "70123".into(),
                name: "Dr. Asha Rao".into(),
                designation: "Associate Professor".into(),
                school: "SCOPE".into(),
            },
            FacultyDirectoryEntry {
                emp_id: "70456".into(),
                name: "KANKANALA SRINIVAS".into(),
                designation: "PROFESSOR".into(),
                school: "SENSE".into(),
            },
            FacultyDirectoryEntry {
                emp_id: "70789".into(),
                name: "Dr. Bileesh P Babu".into(),
                designation: "Assistant Professor".into(),
                school: "SCOPE".into(),
            },
        ]
    }

    #[test]
    fn initials_skip_honorifics() {
        assert_eq!(faculty_initials("Dr. Asha Rao"), "AR");
        assert_eq!(faculty_initials("Prof. Kankanala Srinivas"), "KS");
        assert_eq!(faculty_initials("Bileesh P Babu"), "BP");
    }

    #[test]
    fn directory_sorts_collects_schools_and_merges_cached_details() {
        let dir = FacultyDirectoryData {
            entries: sample_entries(),
            update_time: 100,
        };
        let mut cached = HashMap::new();
        cached.insert(
            "70123".into(),
            FacultyDetailData {
                emp_id: "70123".into(),
                name: "Dr. Asha Rao".into(),
                designation: "Associate Professor".into(),
                department: "CSE".into(),
                school: "SCOPE".into(),
                email: "asha.rao@vitap.ac.in".into(),
                cabin: "CB-214".into(),
                intercom: "-".into(),
                mobile: "NA".into(),
                research: "Distributed Systems".into(),
                photo: String::new(),
                open_hours: vec![RawOpenHour {
                    day: "MON".into(),
                    timings: "02:00 PM - 04:00 PM".into(),
                }],
                extra: Vec::new(),
                update_time: 120,
            },
        );
        let built = FacultyDirectory::build(dir, &cached);
        assert_eq!(built.schools, vec!["SCOPE", "SENSE"]);
        let asha = built
            .entries
            .iter()
            .find(|e| e.emp_id == "70123")
            .expect("asha");
        assert_eq!(asha.cabin.as_deref(), Some("CB-214"));
        assert_eq!(asha.email.as_deref(), Some("asha.rao@vitap.ac.in"));
        assert_eq!(asha.initials, "AR");

        let detail = FacultyDetail::from_data(cached.remove("70123").unwrap(), None);
        assert_eq!(detail.intercom, None);
        assert_eq!(detail.mobile, None);
        assert_eq!(detail.open_hours[0].day, "Monday");
    }

    #[test]
    fn matches_exact_id_reordered_names_school_suffix_and_initials() {
        let entries = sample_entries();
        assert_eq!(
            match_faculty_entry("70123 - SOME VARIATION - SCOPE", &entries)
                .map(|e| e.emp_id.as_str()),
            Some("70123")
        );
        assert_eq!(
            match_faculty_entry("KANKANALA SRINIVAS - SENSE", &entries).map(|e| e.emp_id.as_str()),
            Some("70456")
        );
        assert_eq!(
            match_faculty_entry("Rao Asha", &entries).map(|e| e.emp_id.as_str()),
            Some("70123")
        );
        assert_eq!(
            match_faculty_entry("K Srinivas - SENSE", &entries).map(|e| e.emp_id.as_str()),
            Some("70456")
        );
        assert_eq!(
            match_faculty_entry("Bileesh Babu - SCOPE", &entries).map(|e| e.emp_id.as_str()),
            Some("70789")
        );
        assert_eq!(match_faculty_entry("Unknown Person", &entries), None);
    }

    #[test]
    fn strict_match_skips_ambiguous_and_fuzzy_names() {
        let mut entries = sample_entries();
        // A second Asha Rao in another school: the bare name is ambiguous,
        // the school suffix settles it, and a wrong suffix matches nobody.
        entries.push(FacultyDirectoryEntry {
            emp_id: "70999".into(),
            name: "Dr. Asha Rao".into(),
            designation: "Assistant Professor".into(),
            school: "SENSE".into(),
        });
        assert_eq!(match_faculty_entry_strict("Asha Rao", &entries), None);
        assert_eq!(
            match_faculty_entry_strict("Asha Rao - SCOPE", &entries).map(|e| e.emp_id.as_str()),
            Some("70123")
        );
        assert_eq!(match_faculty_entry_strict("Asha Rao - SAS", &entries), None);
        // Exact id and unambiguous abbreviations still match.
        assert_eq!(
            match_faculty_entry_strict("70456 - K Srinivas - SENSE", &entries)
                .map(|e| e.emp_id.as_str()),
            Some("70456")
        );
        assert_eq!(
            match_faculty_entry_strict("K Srinivas - SENSE", &entries).map(|e| e.emp_id.as_str()),
            Some("70456")
        );
        assert_eq!(
            match_faculty_entry_strict("Bileesh Babu - SCOPE", &entries).map(|e| e.emp_id.as_str()),
            Some("70789")
        );
        // A near-miss spelling is the fuzzy tier: the tap lookup may use it,
        // a background prefetch must not guess a person from it.
        assert!(match_faculty_entry("Asha Rqo - SCOPE", &entries).is_some());
        assert_eq!(
            match_faculty_entry_strict("Asha Rqo - SCOPE", &entries),
            None
        );
        assert_eq!(match_faculty_entry_strict("", &entries), None);
        assert_eq!(match_faculty_entry_strict("Unknown Person", &entries), None);

        // Real VTOP shape: the timetable suffix is an acronym, the
        // directory school is written out in full. They must still match,
        // and the suffix must still settle a name two schools share.
        let full_school = vec![
            FacultyDirectoryEntry {
                emp_id: "70123".into(),
                name: "Dr. Asha Rao".into(),
                designation: "Associate Professor".into(),
                school: "School of Computer Science & Engineering".into(),
            },
            FacultyDirectoryEntry {
                emp_id: "70999".into(),
                name: "Dr. Asha Rao".into(),
                designation: "Assistant Professor".into(),
                school: "School of Electronics Engineering".into(),
            },
        ];
        assert_eq!(
            match_faculty_entry_strict("Asha Rao - SCOPE", &full_school).map(|e| e.emp_id.as_str()),
            Some("70123")
        );
        assert_eq!(
            match_faculty_entry_strict("Asha Rao - SENSE", &full_school).map(|e| e.emp_id.as_str()),
            Some("70999")
        );
        assert_eq!(
            match_faculty_entry_strict("Asha Rao - SAS", &full_school),
            None
        );
        assert_eq!(match_faculty_entry_strict("Asha Rao", &full_school), None);
    }

    #[test]
    fn detail_staleness_uses_a_week_and_tolerates_clock_skew() {
        let now = 1_750_000_000;
        assert!(faculty_detail_stale(0, now));
        assert!(!faculty_detail_stale((now - 60) as u64, now));
        assert!(!faculty_detail_stale(
            (now - FACULTY_DETAIL_TTL_SECS + 1) as u64,
            now
        ));
        assert!(faculty_detail_stale(
            (now - FACULTY_DETAIL_TTL_SECS) as u64,
            now
        ));
        assert!(faculty_detail_stale(
            (now - FACULTY_DETAIL_TTL_SECS - 86_400) as u64,
            now
        ));
        // Saved "in the future" after the clock moved back: fresh, not a
        // refetch on every open until real time catches up.
        assert!(!faculty_detail_stale((now + 86_400) as u64, now));
    }

    #[test]
    fn prefetch_selects_only_own_teachers_once_and_only_when_due() {
        let entries = sample_entries();
        let now = 1_750_000_000;
        // Own timetable: Asha three times (theory + lab slots), Srinivas
        // once, one name VTOP's directory cannot settle, one blank slot.
        // Bileesh is in the directory but not this student's teacher.
        let timetable: Vec<String> = [
            "Dr. Asha Rao - SCOPE",
            "KANKANALA SRINIVAS - SENSE",
            "Asha Rao - SCOPE",
            "70123 - Dr. Asha Rao - SCOPE",
            "Unknown Person",
            "",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        let mut cached = HashMap::new();
        // Asha's detail is fresh: only Srinivas is due, exactly once.
        cached.insert("70123".to_owned(), (now - 3_600) as u64);
        assert_eq!(
            faculty_prefetch_ids(&timetable, &entries, &cached, now),
            vec!["70456".to_owned()]
        );
        // Asha's detail crosses the TTL: she is due again, first-seen order.
        cached.insert("70123".to_owned(), (now - FACULTY_DETAIL_TTL_SECS) as u64);
        assert_eq!(
            faculty_prefetch_ids(&timetable, &entries, &cached, now),
            vec!["70123".to_owned(), "70456".to_owned()]
        );
        // Nothing cached: both own teachers, never Bileesh.
        assert_eq!(
            faculty_prefetch_ids(&timetable, &entries, &HashMap::new(), now),
            vec!["70123".to_owned(), "70456".to_owned()]
        );
        // An empty timetable prefetches nobody, however empty the cache.
        assert!(faculty_prefetch_ids(&[], &entries, &HashMap::new(), now).is_empty());
    }
}
