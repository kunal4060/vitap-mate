package vitapmate

import vitapmate.core.ClassKind
import vitapmate.core.ClassSlot
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class TodayWidgetTest {
    private fun slot(start: Int, name: String, block: String = "CB", room: String = "430") =
        ClassSlot(2, start, start + 50, name.uppercase(), name, ClassKind.THEORY, room, block, "", "", null)

    private val day = listOf(slot(540, "Maths"), slot(600, "Physics"), slot(660, "Chem"))

    @Test
    fun splitAroundTheClassOnNow() {
        val split = splitToday(day, 620)
        assertEquals(listOf("Maths"), split.done.map { it.name })
        assertEquals("Physics", split.current?.name)
        assertEquals(listOf("Chem"), split.upcoming.map { it.name })
    }

    @Test
    fun exactBoundariesHandOverCleanly() {
        // At the end minute the class is done; at the start minute it is on.
        assertEquals("Maths", splitToday(day, 589).current?.name)
        val at590 = splitToday(day, 590)
        assertNull(at590.current)
        assertEquals(listOf("Maths"), at590.done.map { it.name })
        assertEquals("Physics", splitToday(day, 600).current?.name)
    }

    @Test
    fun beforeFirstBreakAndAfterLast() {
        val before = splitToday(day, 500)
        assertEquals(0, before.done.size)
        assertNull(before.current)
        assertEquals(3, before.upcoming.size)
        val after = splitToday(day, 800)
        assertEquals(3, after.done.size)
        assertNull(after.current)
        assertEquals(0, after.upcoming.size)
        assertEquals(0, splitToday(emptyList(), 600).done.size)
    }

    @Test
    fun wakeIsTheNextBoundaryBucketOrMidnight() {
        // During Physics (600-650): next bucket edge is end-15.
        assertEquals(630, nextWakeMinute(day, 620)) // Chem start-30 bucket
        // In the break, the next start's 5-minute bucket comes first.
        assertEquals(595, nextWakeMinute(day, 592))
        // After the last class, and on an empty day: IST midnight rolls the date.
        assertEquals(1440, nextWakeMinute(day, 800))
        assertEquals(1440, nextWakeMinute(emptyList(), 600))
    }

    @Test
    fun remainingIsBucketedAndPlaceJoinsBlockAndRoom() {
        assertEquals("under 15m", remainingBucket(12))
        assertEquals("under 30m", remainingBucket(30))
        assertEquals("1h 5m", remainingBucket(65))
        assertEquals("CB 430", placeOf(slot(540, "Maths")))
        assertEquals("G18", placeOf(slot(540, "Maths", block = "", room = "G18")))
        assertEquals("", placeOf(slot(540, "Maths", block = "", room = "")))
    }
}
