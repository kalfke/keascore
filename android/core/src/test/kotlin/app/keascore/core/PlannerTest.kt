package app.keascore.core

import app.keascore.core.LocalState.Companion.DAY
import app.keascore.core.LocalState.Companion.HOUR
import app.keascore.core.LocalState.Companion.MINUTE
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.ZoneId

class PlannerTest {
    private val planner = Planner(ZoneId.of("America/Los_Angeles"))
    private val t0 = 1_798_288_200_000L // 2026-12-26 12:30 UTC, 4:30 in Los Angeles
    private val chelsea = Follow("team", "soccer:363", "Chelsea")
    private val game = Event(
        "espn:1",
        league = "soccer/eng.1",
        sport = "soccer",
        kind = "match",
        start = t0,
        hasLive = true,
        home = Side("soccer:363", "Chelsea"),
        away = Side("soccer:1", "Arsenal"),
    )
    private val race = Event(
        "cal:1",
        league = "cal/fe",
        sport = "motorsport",
        kind = "race",
        name = "Race",
        group = "Miami ePrix",
        start = t0,
    )

    private fun state(vararg events: Event, settings: Settings = Settings(), follows: List<Follow> = listOf(chelsea, Follow("league", "cal/fe"), Follow("league", "golf/eur"))) =
        LocalState(events = events.associateBy { it.id }, follows = follows, settings = settings)

    @Test
    fun `reminder, then start`() {
        val s = state(game)
        assertEquals(t0 - 30 * MINUTE, planner.next(s, t0 - DAY))
        assertTrue(planner.due(s, t0 - 31 * MINUTE).isEmpty())
        val n = planner.due(s, t0 - 30 * MINUTE).single()
        assertEquals("Chelsea - Arsenal", n.title)
        assertTrue(n.text, n.text.startsWith("Starts in 30 min, at 4:30"))
        val after = s.copy(handledUntil = t0 - 30 * MINUTE)
        assertTrue(planner.due(after, t0 - 29 * MINUTE).isEmpty())
        assertEquals(t0, planner.next(after, t0 - 29 * MINUTE))
    }

    @Test
    fun `a start without its own notification is not an alarm two times`() {
        // The start of a live game comes from the server, so nothing is due here.
        val s = state(game).copy(handledUntil = t0 - 10_000)
        assertTrue(planner.due(s, t0).isEmpty())
        assertTrue(planner.hasPassed(s, t0))
        val after = s.copy(handledUntil = t0)
        assertTrue(!planner.hasPassed(after, t0 + 1000))
        assertNull(planner.next(after, t0 + 1000))
    }

    @Test
    fun `a longer time gives the reminder that would be lost`() {
        val now = t0 - 20 * MINUTE
        val with = { minutes: Int, on: Boolean -> state(game, settings = Settings(reminder = on, reminderMinutes = minutes)).copy(handledUntil = now) }
        val overdue = { from: Int, to: Int -> planner.overdue(with(from, true), with(to, true), now) }
        val n = overdue(10, 30).single()
        assertEquals("reminder", n.kind)
        assertTrue(n.text, n.text.startsWith("Starts in 20 min"))
        assertTrue("it came already", overdue(30, 60).isEmpty())
        assertTrue("it still comes", overdue(5, 10).isEmpty())
        assertTrue(overdue(30, 10).isEmpty())
        assertTrue(overdue(10, 10).isEmpty())
        assertTrue(planner.overdue(with(10, true), with(30, false), now).isEmpty())
        assertTrue(planner.overdue(with(10, false), with(30, true), now).isEmpty())
        assertTrue("it started", planner.overdue(with(10, true), with(30, true), t0).isEmpty())
        // The alarm did not come yet, so it will give this reminder itself.
        val late = with(30, true).copy(handledUntil = t0 - 31 * MINUTE)
        assertTrue(planner.overdue(with(10, true), late, now).isEmpty())
        assertEquals(1, planner.due(late, now).size)
    }

    @Test
    fun `a reminder says the league`() {
        val s = state(race.copy(name = "Stage 1", group = "")).copy(catalog = Catalog(leagues = listOf(League("cal/fe", name = "Dakar Rally"))))
        assertTrue(planner.due(s, t0 - 30 * MINUTE).single().text.endsWith(" · Dakar Rally"))
    }

    @Test
    fun `a late phone gives no reminder after the start`() {
        assertTrue(planner.due(state(game), t0 + MINUTE).isEmpty())
    }

    @Test
    fun `each switch stops its own type`() {
        assertTrue(planner.due(state(game, settings = Settings(reminder = false)), t0 - 30 * MINUTE).isEmpty())
        val goal = Moment(5, "espn:1", "score", "Goal! Chelsea", at = t0)
        assertEquals(1, planner.notices(state(game), listOf(goal), t0).size)
        assertTrue(planner.notices(state(game, settings = Settings(score = false)), listOf(goal), t0).isEmpty())
        assertEquals(1, planner.notices(state(game, settings = Settings(end = false)), listOf(goal), t0).size)
    }

    @Test
    fun `a muted team gives nothing, but its followed league does`() {
        val muted = chelsea.copy(notify = false)
        assertNull(planner.next(state(game, follows = listOf(muted)), t0 - DAY))
        assertEquals(t0 - 30 * MINUTE, planner.next(state(game, follows = listOf(muted, Follow("league", "soccer/eng.1"))), t0 - DAY))
    }

    @Test
    fun `the bell of one event is an exception`() {
        val off = state(game).bellChange(game)
        assertEquals(false to true, off.first.notify to off.second)
        val muted = state(game, follows = listOf(chelsea, off.first))
        assertNull(planner.next(muted, t0 - DAY))
        assertTrue(planner.live(muted, t0).isEmpty())
        assertEquals("back to the usual state: no entry", false, muted.bellChange(game).second)

        val quiet = state(game, follows = listOf(chelsea.copy(notify = false)))
        val on = quiet.bellChange(game)
        assertEquals(true to true, on.first.notify to on.second)
        assertEquals(t0 - 30 * MINUTE, planner.next(quiet.copy(follows = quiet.follows + on.first), t0 - DAY))
    }

    @Test
    fun `the end of an event does not change its bell`() {
        val over = game.copy(status = Status.FINISHED)
        val s = state(over)
        assertTrue(s.notifies(over))
        val (entry, on) = s.bellChange(over)
        assertEquals(false to true, entry.notify to on)
        val muted = s.copy(follows = s.follows + entry)
        assertEquals(false, muted.notifies(over))
        assertEquals("on again, with no entry", false, muted.bellChange(over).second)
    }

    @Test
    fun `the favorites follow the start only`() {
        val leagues = listOf(League("a", rank = 0), League("b", rank = 1))
        val s = LocalState(catalog = Catalog(leagues = leagues))
        val list = listOf(
            Event("3", "a", start = 30),
            Event("2b", "b", start = 20, status = Status.LIVE),
            Event("1", "a", start = 10, status = Status.FINISHED),
            Event("2a", "a", start = 20),
        )
        val ids = { l: List<Event> -> s.byStart(l).map { (league, events) -> league to events.map { it.id } } }
        assertEquals(listOf("a" to listOf("1", "2a"), "b" to listOf("2b"), "a" to listOf("3")), ids(list))
        assertEquals("the same place after the end", ids(list), ids(list.map { it.copy(status = Status.FINISHED) }))
    }

    @Test
    fun `a race session follows its switch, but its own bell decides`() {
        val quali = race.copy(kind = "qualifying")
        val s = state(quali, settings = Settings(qualifying = false))
        assertEquals(false, s.notifies(quali))
        val (entry, on) = s.bellChange(quali)
        assertEquals(true to true, entry.notify to on)
        assertTrue(s.copy(follows = s.follows + entry).notifies(quali))
    }

    @Test
    fun `each moment has its switch`() {
        val off = Settings(
            start = false,
            score = false,
            period = false,
            redCard = false,
            leader = false,
            end = false,
            change = false,
        )
        val kinds = listOf("start", "score", "period", "red_card", "leader", "end", "change")
        kinds.forEach { assertTrue(it, Settings().allows(it) && !off.allows(it)) }
        assertEquals(false, off.wantsLive)
    }

    @Test
    fun `a race without live data starts by the clock, and only one time`() {
        val s = state(race)
        val n = planner.due(s, t0).single { it.kind == "start" }
        assertEquals("Starts now: Miami ePrix - Race", n.title)
        val done = planner.remember(s, listOf(n), t0)
        val fromServer = Moment(1, "cal:1", "start", "Started", at = t0)
        assertTrue(planner.notices(done, listOf(fromServer), t0 + MINUTE).isEmpty())
        assertEquals(1, planner.notices(s, listOf(fromServer), t0 + MINUTE).size)
    }

    @Test
    fun `practice is off by default`() {
        assertNull(planner.next(state(race.copy(kind = "practice")), t0 - DAY))
        assertEquals(t0 - 30 * MINUTE, planner.next(state(race.copy(kind = "practice"), settings = Settings(practice = true)), t0 - DAY))
    }

    @Test
    fun `stays connected only while a game runs`() {
        assertTrue(planner.live(state(game), t0 - HOUR).isEmpty())
        assertEquals(1, planner.live(state(game), t0).size)
        assertEquals(1, planner.live(state(game.copy(status = Status.LIVE)), t0 + 4 * HOUR).size)
        assertTrue(planner.live(state(game.copy(status = Status.FINISHED)), t0 + 2 * HOUR).isEmpty())
        assertTrue(planner.live(state(race), t0).isEmpty())
    }

    @Test
    fun `the live connection shows the score only with its switch`() {
        val running = game.copy(status = Status.LIVE, clock = "45'", home = game.home!!.copy(score = "1"), away = game.away!!.copy(score = "0"))
        val lines = { on: Boolean -> planner.liveLines(state(running, settings = Settings(score = on)), t0 + HOUR) }
        assertEquals(listOf("Chelsea 1 - 0 Arsenal  45'"), lines(true))
        assertEquals(listOf("Chelsea - Arsenal"), lines(false))
    }

    @Test
    fun `the loser is gray, and both sides after a draw`() {
        val gray = { status: Status, a: Side, b: Side -> game.copy(status = status).let { it.isGray(a, b) to it.isGray(b, a) } }
        val one = Side(score = "1")
        assertEquals(false to true, gray(Status.FINISHED, Side(score = "2", winner = true), one))
        assertEquals(true to true, gray(Status.FINISHED, one, one))
        assertEquals("after penalties", false to true, gray(Status.FINISHED, one.copy(winner = true), one))
        assertEquals("no result yet", false to false, gray(Status.FINISHED, Side(), Side()))
        assertEquals(false to false, gray(Status.LIVE, one, one))
    }

    @Test
    fun `golf with only a day, then with tee times`() {
        val golf = Event("espn:9", league = "golf/eur", sport = "golf", kind = "tournament", name = "Dubai", start = t0, tbd = "2027-01-21")
        val morning = 1_800_547_200_000L // 2027-01-21 8:00 in Los Angeles
        assertEquals(morning, planner.next(state(golf), t0))
        assertEquals("Today: Dubai", planner.due(state(golf), morning).single().title)
        // The second round, while the tournament is live
        val round2 = golf.copy(status = Status.LIVE, paused = true, sessionStart = morning + DAY)
        assertEquals(morning + DAY - 30 * MINUTE, planner.next(state(round2), morning + HOUR))
    }

    @Test
    fun `old news is not shown`() {
        val goal = Moment(5, "espn:1", "score", "Goal!", at = t0)
        val end = goal.copy(kind = "end")
        assertEquals(listOf("end"), planner.notices(state(game), listOf(goal, end), t0 + 2 * HOUR).map { it.kind })
    }

    @Test
    fun `a new time says the day, and stays news for a day`() {
        val change = Moment(6, "espn:1", "change", "New time", "Before: 5:00", at = t0 - DAY)
        val text = planner.notices(state(game), listOf(change), t0 - 2 * HOUR).single().text
        assertTrue(text, text.startsWith("Sat 26 Dec, 4:30") && text.endsWith("Before: 5:00"))
        assertTrue(planner.notices(state(game), listOf(change), t0 + MINUTE).isEmpty())
        val off = game.copy(status = Status.POSTPONED)
        assertEquals("Before: 5:00", planner.notices(state(off), listOf(change), t0 - 2 * HOUR).single().text)
    }

    @Test
    fun `no connection when all live switches are off`() {
        val off = Settings(start = false, score = false, period = false, redCard = false, leader = false, end = false)
        assertTrue(planner.live(state(game), t0).isNotEmpty())
        assertTrue(planner.live(state(game, settings = off), t0).isEmpty())
    }

    @Test
    fun `a day of the phone, also when the clock changes`() {
        val (from, to, date) = planner.day(java.time.LocalDate.of(2027, 3, 14))
        assertEquals(23 * HOUR, to - from)
        assertEquals("2027-03-14", date)
    }

    @Test
    fun `sync answers`() {
        val s = state(game).with(SyncAnswer(5, 1, false, listOf(race), follows = listOf(chelsea)), t0)
        assertEquals(setOf("espn:1", "cal:1"), s.events.keys)
        val removed = s.with(SyncAnswer(6, 1, false, listOf(race.copy(status = Status.REMOVED))), t0)
        assertEquals(setOf("espn:1"), removed.events.keys)
        assertEquals(setOf("cal:1"), s.with(SyncAnswer(7, 2, true, listOf(race)), t0).events.keys)
    }

    @Test
    fun `server addresses`() {
        assertEquals("https://scores.example.org/", Api.parseServer(" scores.example.org/ ").toString())
        assertEquals("http://localhost:18090/", Api.parseServer("http://localhost:18090").toString())
        assertNull(Api.parseServer("two words"))
    }
}
