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
            seq = a.seq,
            rev = a.rev,
            events = merged,
            follows = a.follows,
            settings = a.settings,
            lastSync = now,
            started = started.filterValues { it > now - 2 * DAY },
        )
    }

    /** True if notifications are on for this event: its own bell, or else those of its teams and league. */
    fun notifies(e: Event): Boolean = follows.find { it.kind == "event" && it.id == e.id }?.notify ?: usualBell(e)

    private fun usualBell(e: Event) =
        settings.allowsSession(e.kind) && follows.any { it.kind != "event" && it.notify && e.isFollowed(setOf(it.id)) }

    /** The entry that changes the bell of one event, and false if it must go: the usual state needs no entry. */
    fun bellChange(e: Event): Pair<Follow, Boolean> {
        val notify = !notifies(e)
        return Follow("event", e.id, e.title, sport = e.sport, notify = notify) to (notify != usualBell(e))
    }

    /**
     * Events by their start only, in blocks of one league. A league can have more than one block, so that
     * an event keeps its place when it starts or ends.
     */
    fun byStart(list: Collection<Event>): List<Pair<String, List<Event>>> {
        val rank = catalog.leagues.associate { it.id to it.rank }
        val blocks = mutableListOf<Pair<String, MutableList<Event>>>()
        list.sortedWith(compareBy({ it.start }, { rank[it.league] ?: Int.MAX_VALUE }, { it.league }, { it.id })).forEach { e ->
            if (blocks.lastOrNull()?.first != e.league) blocks += e.league to mutableListOf()
            blocks.last().second += e
        }
        return blocks
    }

    companion object {
        const val MINUTE = 60_000L
        const val HOUR = 60 * MINUTE
        const val DAY = 24 * HOUR
    }
}
