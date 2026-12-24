package app.keascore.core

import kotlinx.serialization.Serializable

/** All that the phone keeps: the copy of the followed events, and what was already notified. */
@Serializable
data class LocalState(
    val server: String = "",
    val seq: Long = 0,
    val rev: Long = 0,
    val events: Map<String, Event> = emptyMap(),
    val follows: List<Follow> = emptyList(),
    val settings: Settings = Settings(),
    val catalog: Catalog = Catalog(),
    val lastSync: Long = 0,
    /** The planned items up to this time are done. */
    val handledUntil: Long = 0,
    /** Keys of the starts that were notified, with the time. */
    val started: Map<String, Long> = emptyMap(),
) {
    val followIds: Set<String> by lazy { follows.mapTo(HashSet()) { it.id } }

    /** Puts an answer of the server into the copy. */
    fun with(a: SyncAnswer, now: Long): LocalState {
        val merged = if (a.full) HashMap() else HashMap(events)
        a.events.forEach { if (it.status == Status.REMOVED) merged.remove(it.id) else merged[it.id] = it }
        // Without a full answer for a long time, old events would stay forever.
        merged.values.removeAll { it.status != Status.LIVE && maxOf(it.start, dayStart(it.lastDay) ?: 0) < now - 7 * DAY }
        return copy(
            seq = a.seq, rev = a.rev, events = merged, follows = a.follows, settings = a.settings,
            lastSync = now, started = started.filterValues { it > now - 2 * DAY },
        )
    }

    /** True if notifications are on for a team or league of this event, and for its type of session. */
    fun notifies(e: Event): Boolean =
        settings.allowsSession(e.kind) && follows.any { it.notify && e.isFollowed(setOf(it.id)) }

    companion object {
        const val MINUTE = 60_000L
        const val HOUR = 60 * MINUTE
        const val DAY = 24 * HOUR
    }
}
