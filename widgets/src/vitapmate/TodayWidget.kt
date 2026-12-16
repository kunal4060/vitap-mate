package vitapmate

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import android.text.format.DateFormat
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.*
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.Image
import androidx.glance.ImageProvider
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.SizeMode
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.lazy.LazyColumn
import androidx.glance.appwidget.lazy.itemsIndexed
import androidx.glance.appwidget.provideContent
import androidx.glance.background
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.size
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import vitapmate.core.ClassKind
import vitapmate.core.ClassSlot
import vitapmate.core.ClassUp
import vitapmate.data.clockMs
import vitapmate.observability.Log
import vitapmate.ui.clock
import vitapmate.ui.compactMinutes
import vitapmate.ui.dayLabel
import vitapmate.ui.formatDay

/** Today's classes split around [minute]: done, the one on now, and the rest. Pure, for tests. */
internal class TodaySplit(val done: List<ClassSlot>, val current: ClassSlot?, val upcoming: List<ClassSlot>)

internal fun splitToday(classes: List<ClassSlot>, minute: Int): TodaySplit {
    val sorted = classes.sortedWith(compareBy({ it.start }, { it.end }))
    val current = sorted.firstOrNull { it.start <= minute && minute < it.end }
    return TodaySplit(
        done = sorted.filter { it.end <= minute },
        current = current,
        upcoming = sorted.filter { it.start > minute },
    )
}

/**
 * The next minute (from today's IST midnight; 1440 = midnight) the widget's answer changes:
 * a class start/end, a countdown bucket edge, or midnight. No polling between wakes.
 */
internal fun nextWakeMinute(classes: List<ClassSlot>, minute: Int): Int {
    val edges = classes.flatMap { s ->
        listOf(s.start, s.end) +
            listOf(30, 15, 5).map { s.start - it } +
            listOf(15, 5).map { s.end - it }
    }
    return (edges + 1440).filter { it > minute }.min()
}

/** Bucketed remaining time, honest between boundary wakes: never a frozen exact count. */
internal fun remainingBucket(minutes: Int): String = when {
    minutes <= 1 -> "under 2m"
    minutes <= 5 -> "under 5m"
    minutes <= 15 -> "under 15m"
    minutes <= 30 -> "under 30m"
    else -> compactMinutes(minutes)
}

internal fun placeOf(slot: ClassSlot): String =
    listOf(slot.block, slot.room).filter { it.isNotBlank() }.joinToString(" ")

/**
 * Today: the class on now, big, with today's done classes above it and the rest below.
 * Copied from [TimetableWidget]'s house skeleton; redraws at class boundaries via its own
 * inexact alarm (armed in [provideGlance], so placement/boot/refresh all re-arm it), with the
 * 30-minute system period only as a safety net. Cache-only, like every widget.
 */
object TodayWidget : GlanceAppWidget() {
    private class Day(
        val split: TodaySplit,
        val minute: Int,
        val today: Int,
        val nextDayHint: String?,
        val noClasses: Boolean,
    )

    override val sizeMode = SizeMode.Exact

    override val previewSizeMode = SizeMode.Responsive(setOf(DpSize(250.dp, 220.dp)))

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        Widgets.loadSettings(context)
        val day = load(context)
        armWake(context, day)
        val h24 = DateFormat.is24HourFormat(context)
        provideContent { WidgetTheme { Widget(day, h24) } }
    }

    override suspend fun providePreview(context: Context, widgetCategory: Int) {
        Widgets.loadSettings(context)
        fun slot(start: Int, code: String, name: String, block: String, room: String) =
            ClassSlot(2, start, start + 50, code, name, ClassKind.THEORY, room, block, "", "", null)
        val classes = listOf(
            slot(540, "MAT1010", "Probability and Statistics", "CB", "326"),
            slot(600, "CSE1022", "Introduction to Programming", "", "G18"),
            slot(660, "CSE2008", "Operating Systems", "CB", "231"),
            slot(720, "CSE2007", "Database Management Systems", "CB", "430"),
        )
        provideContent { WidgetTheme { Widget(Day(splitToday(classes, 632), 632, ((clockMs() + IST_OFFSET_MS) / 86_400_000L).toInt(), null, false), h24 = false) } }
    }

    private suspend fun load(context: Context): Day? = Widgets.cached(context, "today") { c, f ->
        val now = c.now(f, clockMs())
        val split = splitToday(now.todayClasses, now.minute)
        Log.info(
            "widget", "today", f,
            mapOf("done" to split.done.size.toString(), "upcoming" to split.upcoming.size.toString()),
        )
        when (val up = now.classUp) {
            ClassUp.NoTimetable -> null
            ClassUp.NoneAhead -> Day(split, now.minute, now.today, null, now.todayClasses.isEmpty())
            is ClassUp.Up -> Day(
                split, now.minute, now.today,
                if (up.day > now.today) {
                    "${dayLabel(up.day, now.today)} ${clock(up.slot.start, false)} · ${up.slot.name}" +
                        placeOf(up.slot).takeIf { it.isNotEmpty() }?.let { " · $it" }.orEmpty()
                } else {
                    null
                },
                now.todayClasses.isEmpty(),
            )
        }
    }

    /** One inexact alarm at the next boundary; separate identity so Live/In-class wakes are untouched. */
    private fun wakeIntent(context: Context): PendingIntent = PendingIntent.getBroadcast(
        context, WAKE_REQUEST,
        Intent(Widgets.TODAY_WAKE_ACTION).setClassName(context, "vitapmate.LiveUpdateReceiver"),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    internal fun cancelWake(context: Context) {
        context.getSystemService(AlarmManager::class.java).cancel(wakeIntent(context))
    }

    private fun armWake(context: Context, day: Day?) {
        val alarms = context.getSystemService(AlarmManager::class.java)
        if (day == null) {
            alarms.cancel(wakeIntent(context))
            return
        }
        val classes = day.split.done + listOfNotNull(day.split.current) + day.split.upcoming
        val wakeMinute = nextWakeMinute(classes, day.minute)
        // IST epoch minute to wall clock, through the same debug-shift-safe conversion LiveUpdates uses.
        val istMs = (dayMinuteEpoch(day, wakeMinute)) * 60_000L - IST_OFFSET_MS
        val triggerAt = System.currentTimeMillis() + (istMs - clockMs())
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && alarms.canScheduleExactAlarms()) {
            alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerAt, wakeIntent(context))
        } else {
            alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerAt, wakeIntent(context))
        }
    }

    // Today's IST epoch day is recoverable from the drawn minute's clock read.
    private fun dayMinuteEpoch(day: Day, wakeMinute: Int): Long {
        val today = (clockMs() + IST_OFFSET_MS) / 86_400_000L
        return today * 1440L + wakeMinute
    }

    @Composable
    private fun Widget(day: Day?, h24: Boolean) {
        if (day == null) {
            WidgetMessage("timetable", "widget_calendar", "Open Vitap Mate to load your timetable")
            return
        }
        val split = day.split
        val hero = split.current ?: split.upcoming.firstOrNull()
        if (!widgetTall()) {
            Short(day, hero, h24)
            return
        }
        Tall(day, hero, h24)
    }

    @Composable
    private fun Short(day: Day, hero: ClassSlot?, h24: Boolean) {
        val split = day.split
        if (hero == null) {
            WidgetMessage(
                "timetable", "widget_calendar",
                if (day.noClasses) "No classes today" else "All done today",
            )
            return
        }
        val onNow = split.current != null
        val label = when {
            onNow -> "Now · ends ${clock(hero.end, h24)}"
            split.done.isEmpty() -> "Next · ${clock(hero.start, h24)}"
            else -> "Break · next ${clock(hero.start, h24)}"
        }
        val (time, half) = clock(hero.start, h24).split(" ").let { it[0] to it.getOrNull(1) }
        val rest = listOfNotNull(
            if (onNow) "${remainingBucket(hero.end - day.minute)} left" else "in ${remainingBucket(hero.start - day.minute)}",
            split.upcoming.size.takeIf { it > 1 }?.let { "+${it - 1} more today" },
        )
        WidgetShort("timetable", label, hero.name, { BadgeText(time, half) }) { Chips(placeOf(hero), rest, 11.5.sp) }
    }

    @Composable
    private fun Tall(day: Day, hero: ClassSlot?, h24: Boolean) {
        val c = GlanceTheme.colors
        val split = day.split
        val openAction = widgetOpenAction("timetable")
        // Done rows are capped so the hero never scrolls below the fold; after the last
        // class the cap lifts, the day itself is the content.
        val allDone = hero == null && split.done.isNotEmpty()
        val doneShown = if (allDone) split.done else split.done.takeLast(2)
        val doneHidden = split.done.size - doneShown.size
        Box(widgetRoot("timetable", openAction).background(c.widgetBackground).padding(8.dp)) {
            LazyColumn(GlanceModifier.fillMaxSize()) {
                item {
                    // Quiet date header, house style: the day anchors, the hero speaks.
                    Row(
                        GlanceModifier.fillMaxWidth().padding(start = 10.dp, end = 6.dp, top = 4.dp, bottom = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text("Today", style = TextStyle(c.onSurface, 15.sp, FontWeight.Bold), maxLines = 1)
                        Text(
                            formatDay(day.today, "EEE d MMM"),
                            GlanceModifier.defaultWeight().padding(start = 7.dp),
                            TextStyle(c.onSurfaceVariant, 12.sp, FontWeight.Medium), maxLines = 1,
                        )
                        Text(
                            clock(day.minute, h24),
                            GlanceModifier.cornerRadius(10.dp).background(c.surfaceVariant)
                                .padding(horizontal = 8.dp, vertical = 3.dp),
                            TextStyle(c.onSurfaceVariant, 11.5.sp, FontWeight.Medium), maxLines = 1,
                        )
                    }
                }
                if (doneHidden > 0) {
                    item {
                        WidgetRow(0, 1, false, onClick = openAction) {
                            DoneMark()
                            Text(
                                "$doneHidden earlier done",
                                GlanceModifier.defaultWeight(),
                                TextStyle(c.outline, 12.5.sp, FontWeight.Normal),
                                maxLines = 1,
                            )
                        }
                    }
                }
                itemsIndexed(doneShown) { i, s ->
                    WidgetRow(i, doneShown.size, false, onClick = openAction) {
                        DoneMark()
                        Text(clock(s.start, h24), GlanceModifier.width(52.dp), TextStyle(c.outline, 12.sp, FontWeight.Medium), maxLines = 1)
                        Text(s.name, GlanceModifier.defaultWeight(), TextStyle(c.outline, 13.sp, FontWeight.Normal), maxLines = 1)
                        if (placeOf(s).isNotEmpty()) {
                            Text(placeOf(s), GlanceModifier.padding(start = 10.dp), TextStyle(c.outline, 12.sp, FontWeight.Normal), maxLines = 1)
                        }
                    }
                }
                item { Hero(day, hero, h24) }
                val rest = if (split.current != null) split.upcoming else split.upcoming.drop(1)
                if (rest.isNotEmpty()) {
                    val gap = split.current?.let { rest.first().start - it.end } ?: 0
                    item {
                        Row(
                            GlanceModifier.fillMaxWidth().padding(start = 10.dp, end = 10.dp, top = 11.dp, bottom = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                "Rest of today", GlanceModifier.defaultWeight(),
                                TextStyle(c.onSurfaceVariant, 12.5.sp, FontWeight.Bold), maxLines = 1,
                            )
                            Text(
                                if (gap >= 60) "free ${compactMinutes(gap)} · ${rest.size} left" else "${rest.size} left",
                                style = TextStyle(c.outline, 11.5.sp, FontWeight.Medium), maxLines = 1,
                            )
                        }
                    }
                    itemsIndexed(rest) { i, s ->
                        val next = i == 0 && split.current != null
                        WidgetRow(i, rest.size, next, onClick = openAction) {
                            Text(
                                clock(s.start, h24), GlanceModifier.width(52.dp),
                                TextStyle(if (next) c.primary else c.onSurfaceVariant, 12.sp, if (next) FontWeight.Bold else FontWeight.Medium),
                                maxLines = 1,
                            )
                            Text(
                                s.name + if (s.kind == ClassKind.LAB) " · Lab" else "",
                                GlanceModifier.defaultWeight(),
                                TextStyle(c.onSurface, 13.5.sp, if (next) FontWeight.Bold else FontWeight.Medium), maxLines = 1,
                            )
                            if (placeOf(s).isNotEmpty()) {
                                Text(
                                    placeOf(s),
                                    GlanceModifier.padding(start = 8.dp).cornerRadius(8.dp).background(c.primaryContainer)
                                        .padding(horizontal = 6.dp, vertical = 2.dp),
                                    TextStyle(c.onPrimaryContainer, 11.sp, FontWeight.Medium), maxLines = 1,
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    @Composable
    private fun DoneMark() {
        val c = GlanceTheme.colors
        Image(
            ImageProvider(widgetDrawable("widget_check")), null,
            GlanceModifier.size(14.dp), colorFilter = androidx.glance.ColorFilter.tint(c.outline),
        )
        Spacer(GlanceModifier.width(6.dp))
    }

    @Composable
    private fun Hero(day: Day, hero: ClassSlot?, h24: Boolean) {
        val c = GlanceTheme.colors
        val split = day.split
        val onNow = split.current != null
        // Situation colour, house roles only: a running/next class is the full primary
        // block every house hero uses; break and all-done calm down to the container tone.
        val calm = hero == null || (!onNow && split.done.isNotEmpty())
        val fill = if (calm) c.primaryContainer else c.primary
        val ink = if (calm) c.onPrimaryContainer else c.onPrimary
        val pill = when {
            hero == null && day.noClasses -> "No classes today"
            hero == null -> "All done today"
            onNow -> "\u25cf Now"
            split.done.isEmpty() -> "Next"
            else -> "Break"
        }
        Column(
            GlanceModifier.fillMaxWidth().padding(top = 8.dp).cornerRadius(24.dp).background(fill)
                .padding(horizontal = 16.dp, vertical = 14.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    pill, GlanceModifier.cornerRadius(12.dp).background(ink).padding(horizontal = 9.dp, vertical = 3.dp),
                    TextStyle(fill, 11.5.sp, FontWeight.Bold), maxLines = 1,
                )
                if (hero != null) {
                    val code = listOf(hero.code, if (hero.kind == ClassKind.LAB) "Lab" else "")
                        .filter { it.isNotBlank() }.joinToString(" · ")
                    if (code.isNotEmpty()) {
                        Text(code, GlanceModifier.padding(start = 8.dp), TextStyle(ink, 12.sp, FontWeight.Medium), maxLines = 1)
                    }
                    Spacer(GlanceModifier.defaultWeight())
                    // Bucketed, so it stays honest between boundary wakes.
                    Column(horizontalAlignment = Alignment.End) {
                        Text(
                            remainingBucket(if (onNow) hero.end - day.minute else hero.start - day.minute),
                            style = TextStyle(ink, 17.sp, FontWeight.Bold), maxLines = 1,
                        )
                        Text(if (onNow) "left" else "to go", style = TextStyle(ink, 10.5.sp, FontWeight.Medium), maxLines = 1)
                    }
                }
            }
            Text(
                hero?.name ?: day.nextDayHint ?: if (day.noClasses) "Nothing on the timetable" else "That's the day",
                GlanceModifier.padding(top = 6.dp),
                TextStyle(ink, 22.sp, FontWeight.Bold), maxLines = 2,
            )
            if (hero != null) {
                val rest = listOf("${clock(hero.start, h24)} – ${clock(hero.end, h24)}")
                if (calm) {
                    // House chips are primaryContainer-toned; on the calm container hero
                    // they would vanish, so the meta reads as one quiet line instead.
                    Text(
                        (listOf(placeOf(hero)) + rest).filter { it.isNotEmpty() }.joinToString("  ·  "),
                        GlanceModifier.padding(top = 5.dp),
                        TextStyle(ink, 12.5.sp, FontWeight.Medium), maxLines = 1,
                    )
                } else {
                    Chips(placeOf(hero), rest, 12.sp)
                }
                if (onNow && hero.end > hero.start) {
                    val fraction = ((day.minute - hero.start).toFloat() / (hero.end - hero.start)).coerceIn(0f, 1f)
                    Spacer(GlanceModifier.height(10.dp))
                    // Four equal segments: a snapshot that stays honest between boundary wakes.
                    val filled = (fraction * 4).toInt().coerceIn(0, 4)
                    Row(GlanceModifier.fillMaxWidth().height(7.dp)) {
                        repeat(4) { i ->
                            if (i > 0) Spacer(GlanceModifier.width(4.dp))
                            Box(
                                GlanceModifier.defaultWeight().fillMaxSize().cornerRadius(4.dp)
                                    .background(if (i < filled) ink else c.primaryContainer),
                            ) {}
                        }
                    }
                }
            } else if (day.nextDayHint != null && split.done.isNotEmpty()) {
                Text(day.nextDayHint, GlanceModifier.padding(top = 4.dp), TextStyle(ink, 12.5.sp, FontWeight.Medium), maxLines = 1)
            }
        }
    }

    private const val WAKE_REQUEST = 7
    private const val IST_OFFSET_MS = 19_800_000L
}

/** Registered in the app's manifest with res/xml/today_widget.xml; keeps its name so placed widgets carry on. */
class TodayWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = TodayWidget
}
