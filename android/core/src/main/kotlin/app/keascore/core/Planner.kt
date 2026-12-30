package app.keascore.core

import app.keascore.core.LocalState.Companion.DAY
import app.keascore.core.LocalState.Companion.HOUR
import app.keascore.core.LocalState.Companion.MINUTE
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

/** A notification to show. */
data class Notice(val event: String, val kind: String, val title: String, val text: String, val at: Long)

/** The start of a date (YYYY-MM-DD) in the time zone of the phone. */
fun dayStart(date: String?, zone: ZoneId = ZoneId.systemDefault()): Long? = date?.let {
    runCatching { LocalDate.parse(it).atStartOfDay(zone).toInstant().toEpochMilli() }.getOrNull()
}

/**
 * Decides when the phone must wake up, and what it says. The reminders and the planned starts
 * come from the copy on the phone, so they also work when the phone cannot reach the server.
 */
class Planner(private val zone: ZoneId = ZoneId.systemDefault()) {
    enum class What { REMINDER, TODAY, START }

    data class Item(val at: Long, val what: What, val event: Event)

    /** All items of the plan, not sorted. */
    private fun items(s: LocalState): Sequence<Item> = s.events.values.asSequence()
        .filter { it.status == Status.SCHEDULED || (it.isGolf && it.status == Status.LIVE) }
        .filter { s.notifies(it) }
        .flatMap { e ->
            val begin = begin(e)
            when {
                begin != null -> listOfNotNull(
                    Item(begin - s.settings.reminderMinutes * MINUTE, What.REMINDER, e).takeIf { s.settings.reminder },
                    Item(begin, What.START, e),
                )

                // Only the day is known: say it in the morning.
                e.status == Status.SCHEDULED && s.settings.reminder ->
                    listOfNotNull(dayStart(e.tbd, zone)?.let { Item(it + 8 * HOUR, What.TODAY, e) })

                else -> emptyList()
            }
        }

    private fun begin(e: Event): Long? = when {
        e.isGolf -> e.sessionStart ?: e.start.takeIf { e.tbd == null && e.status == Status.SCHEDULED }
        else -> e.start.takeIf { e.tbd == null }
    }

    /** The next time to wake up. */
    fun next(s: LocalState, now: Long): Long? {
        val after = maxOf(s.handledUntil, now - 5 * MINUTE)
        return items(s).map { it.at }.filter { it > after }.minOrNull()
    }

    /** True if an item came since the last time, also one that needs no notification. */
    fun hasPassed(s: LocalState, now: Long): Boolean = items(s).any { it.at > s.handledUntil && it.at <= now }

    /** What is due now. The start of an event with live data comes from the server; see [live]. */
    fun due(s: LocalState, now: Long): List<Notice> = items(s)
        .filter { it.at > s.handledUntil && it.at <= now }
        .mapNotNull { (at, what, e) ->
            val begin = begin(e)
            when (what) {
                // The phone was off: a reminder after the start has no use.
                What.REMINDER -> if (begin != null && begin > now) {
                    reminder(s, e, begin, now, at)
                } else {
                    null
                }

                What.TODAY -> Notice(e.id, "reminder", "Today: ${e.title}", "The start time is not known yet${from(s, e)}", at)
                    .takeIf { now - at < 14 * HOUR }

                What.START -> if (s.settings.start && !hasLive(e) && now - at < 30 * MINUTE) plannedStart(s, e, at) else null
            }
        }
        .sortedBy { it.at }
        .toList()

    private fun reminder(s: LocalState, e: Event, begin: Long, now: Long, at: Long): Notice {
        val minutes = (begin - now + MINUTE - 1) / MINUTE
        return Notice(e.id, "reminder", e.title, "Starts in $minutes min, at ${time(begin)}${from(s, e)}", at)
    }

    /**
     * The reminders that a longer time puts in the past, before they came. Without this, a change from 10 to
     * 30 minutes gives no reminder for a game that starts in 20 minutes.
     */
    fun overdue(old: LocalState, new: LocalState, now: Long): List<Notice> {
        if (!old.settings.reminder) return emptyList()
        val more = (new.settings.reminderMinutes - old.settings.reminderMinutes) * MINUTE
        return items(new)
            .filter { it.what == What.REMINDER && it.at <= new.handledUntil && it.at + more > new.handledUntil }
            .mapNotNull { (at, _, e) -> begin(e)?.takeIf { it > now }?.let { reminder(new, e, it, now, at) } }
            .toList()
    }

    /** Says that an event must have started by now, when nobody can confirm it. */
    fun plannedStart(s: LocalState, e: Event, at: Long): Notice? =
        if (startKey(e) in s.started) null else Notice(e.id, "start", "Starts now: ${e.title}", leagueName(s, e), at)

    /** Events that can have news at any minute, so the phone stays connected to the server. */
    fun live(s: LocalState, now: Long): List<Event> = if (!s.settings.wantsLive) {
        emptyList()
    } else {
        // A golf tournament runs for days. The sync every 15 minutes is enough.
        s.events.values.filter { e ->
            !e.isGolf && hasLive(e) && s.notifies(e) && when (e.status) {
                Status.LIVE -> now < e.start + 8 * HOUR
                Status.SCHEDULED -> e.tbd == null && now in e.start - MINUTE..e.start + 3 * HOUR
                else -> false
            }
        }
    }

    /** The lines of the silent notification of the live connection. Without the switch for goals, only the names. */
    fun liveLines(s: LocalState, now: Long): List<String> = live(s, now).sortedBy { it.status != Status.LIVE }.map { e ->
        if (!s.settings.score) return@map e.title
        val (home, away) = e.home to e.away
        val text = when {
            home != null && away != null && home.score.isNotEmpty() ->
                "${home.name} ${home.score} - ${away.score} ${away.name}  ${e.clock}".trim()

            else -> "${e.title}  ${e.clock}".trim()
        }
        if (e.source.isEmpty()) text else "$text · ${e.source}"
    }

    private fun hasLive(e: Event) = e.hasLive || e.league.startsWith("motogp/")

    /** The notifications for the news of an answer; [s] already has the new events. */
    fun notices(s: LocalState, moments: List<Moment>, now: Long): List<Notice> = moments.mapNotNull { m ->
        val e = s.events[m.event] ?: return@mapNotNull null
        val fresh = when (m.kind) {
            "end" -> 8 * HOUR
            "change" -> DAY
            "start" -> 20 * MINUTE
            else -> 45 * MINUTE
        }
        val repeated = m.kind == "start" && !e.isGolf && startKey(e) in s.started
        if (!s.settings.allows(m.kind) || !s.notifies(e) || now - m.at > fresh || repeated) return@mapNotNull null
        val text = if (m.kind == "change" && e.status == Status.SCHEDULED) "${dateTime(e.start)} · ${m.text}" else m.text
        Notice(e.id, m.kind, m.title, text, m.at)
    }

    /** Remembers the starts, so that the server and the phone do not both announce one. */
    fun remember(s: LocalState, shown: List<Notice>, now: Long): LocalState {
        val keys = shown.filter { it.kind == "start" }.mapNotNull { s.events[it.event] }.associate { startKey(it) to now }
        return if (keys.isEmpty()) s else s.copy(started = s.started + keys)
    }

    private fun startKey(e: Event) = e.id
    private fun leagueName(s: LocalState, e: Event) = s.catalog.leagues.find { it.id == e.league }?.name.orEmpty()

    /** The name of an event can be only "Stage 1", so a reminder also says the league. */
    private fun from(s: LocalState, e: Event) = leagueName(s, e).let { if (it.isEmpty()) "" else " · $it" }
    private fun at(ms: Long) = Instant.ofEpochMilli(ms).atZone(zone)
    private fun time(ms: Long): String = at(ms).format(DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT))
    private fun dateTime(ms: Long): String = at(ms).format(DateTimeFormatter.ofPattern("EEE d MMM")) + ", " + time(ms)

    /** The start and end of a day of the phone, as the server wants them. */
    fun day(date: LocalDate): Triple<Long, Long, String> {
        val ms = { d: LocalDate -> d.atTime(LocalTime.MIDNIGHT).atZone(zone).toInstant().toEpochMilli() }
        return Triple(ms(date), ms(date.plusDays(1)), date.toString())
    }
}
