package app.keascore.core

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** The JSON of the server (src/model.rs). New fields of a newer server do no harm. */
val KeaJson = Json {
    ignoreUnknownKeys = true
    coerceInputValues = true
    encodeDefaults = true
}

@Serializable
enum class Status {
    @SerialName("scheduled")
    SCHEDULED,

    @SerialName("live")
    LIVE,

    @SerialName("finished")
    FINISHED,

    @SerialName("postponed")
    POSTPONED,

    @SerialName("cancelled")
    CANCELLED,

    @SerialName("removed")
    REMOVED,
}

@Serializable
data class Side(
    val id: String = "",
    val name: String = "",
    val short: String = "",
    val logo: String = "",
    val score: String = "",
    val periods: List<String> = emptyList(),
    val winner: Boolean = false,
    val record: String = "",
)

@Serializable
data class Entry(
    val id: String = "",
    val pos: String = "",
    val name: String = "",
    val flag: String = "",
    val score: String = "",
    val detail: String = "",
)

@Serializable
data class Incident(val clock: String = "", val kind: String = "", val home: Boolean = false, val player: String = "")

@Serializable
data class Event(
    val id: String,
    val league: String = "",
    val sport: String = "",
    val name: String = "",
    val start: Long = 0,
    @SerialName("last_day") val lastDay: String? = null,
    /** The day (YYYY-MM-DD), if the time is not known. */
    val tbd: String? = null,
    /** Golf: the first tee time of the next round. */
    @SerialName("session_start") val sessionStart: Long? = null,
    val status: Status = Status.SCHEDULED,
    val clock: String = "",
    val period: Long = 0,
    val paused: Boolean = false,
    val home: Side? = null,
    val away: Side? = null,
    val kind: String = "",
    val group: String = "",
    val round: String = "",
    val venue: String = "",
    val tv: String = "",
    val field: List<Entry> = emptyList(),
    val incidents: List<Incident> = emptyList(),
    @SerialName("has_live") val hasLive: Boolean = false,
    /** The backup that gave the score, or empty; see [CREDITS]. */
    val source: String = "",
    val seq: Long = 0,
) {
    val isGolf get() = sport == "golf"
    val isLiveNow get() = status == Status.LIVE && !(isGolf && paused)

    val title: String
        get() = when {
            home != null && away != null -> "${home.name} - ${away.name}"
            group.isEmpty() || group == name -> name
            else -> "$group - $name"
        }

    /** True if [side] did not win: it lost, or the result is a draw. Its name and score are then gray. */
    fun isGray(side: Side, other: Side) = status == Status.FINISHED &&
        (other.winner || (!side.winner && side.score.isNotEmpty() && side.score == other.score))

    fun isFollowed(ids: Set<String>) =
        league in ids || home?.id in ids || away?.id in ids || field.any { it.id in ids }
}

@Serializable
data class Moment(
    val seq: Long = 0,
    val event: String,
    val kind: String,
    val title: String,
    val text: String = "",
    val at: Long = 0,
)

@Serializable
data class Follow(
    /** `team` (also a player), `league`, or `event`: only the bell of one event. */
    val kind: String,
    val id: String,
    val name: String = "",
    val logo: String = "",
    val sport: String = "",
    val notify: Boolean = true,
)

@Serializable
data class Settings(
    val reminder: Boolean = true,
    @SerialName("reminder_minutes") val reminderMinutes: Int = 30,
    val start: Boolean = true,
    val score: Boolean = true,
    val period: Boolean = true,
    @SerialName("red_card") val redCard: Boolean = true,
    val leader: Boolean = true,
    val end: Boolean = true,
    val change: Boolean = true,
    val practice: Boolean = false,
    val qualifying: Boolean = true,
) {
    /** The switch for a moment of the server. */
    fun allows(kind: String): Boolean = when (kind) {
        "start" -> start
        "score" -> score
        "period" -> period
        "red_card" -> redCard
        "leader" -> leader
        "end" -> end
        "change" -> change
        else -> true
    }

    /** The switches for race sessions. */
    fun allowsSession(kind: String): Boolean = when (kind) {
        "practice" -> practice
        "qualifying" -> qualifying
        else -> true
    }

    /** Something that only the server can tell, while the event runs. */
    val wantsLive get() = start || score || period || redCard || leader || end
}

@Serializable
data class SyncAnswer(
    val seq: Long,
    val rev: Long,
    val full: Boolean,
    val events: List<Event> = emptyList(),
    val moments: List<Moment> = emptyList(),
    val follows: List<Follow> = emptyList(),
    val settings: Settings = Settings(),
)

@Serializable
data class Me(val follows: List<Follow> = emptyList(), val settings: Settings = Settings())

@Serializable
data class Sport(val id: String, val name: String)

@Serializable
data class League(
    val id: String,
    val sport: String = "",
    val name: String = "",
    val country: String = "",
    val logo: String = "",
    val rank: Int = 0,
    val source: String = "",
    val standings: Boolean = false,
    val stats: Boolean = false,
    val playoffs: Boolean = false,
) {
    /** The tabs of the page of this competition. */
    val tabs get() = LeagueTab.entries.filter {
        when (it) {
            LeagueTab.STANDINGS -> standings
            LeagueTab.PLAYOFFS -> playoffs
            LeagueTab.STATS -> stats
            else -> true
        }
    }
}

enum class LeagueTab(val title: String) {
    MATCHES("Matches"),
    RESULTS("Results"),
    STANDINGS("Standings"),
    PLAYOFFS("Playoffs"),
    STATS("Statistics"),
}

/** Games of the same 2 teams. A game without an id has no page. */
@Serializable
data class Series(
    val home: Side = Side(),
    val away: Side = Side(),
    val wins: List<Int> = listOf(0, 0),
    val note: String = "",
    val games: List<Event> = emptyList(),
)

@Serializable
data class Round(val name: String = "", val series: List<Series> = emptyList())

@Serializable
data class PlayoffsAnswer(val year: Int = 0, val rounds: List<Round> = emptyList())

/** The best players of the season in one subject, for example goals. */
@Serializable
data class Leaders(val name: String = "", val rows: List<Leader> = emptyList())

/** [id]: the page to open, which is the team or the golf player. */
@Serializable
data class Leader(val id: String = "", val name: String = "", val team: String = "", val logo: String = "", val value: String = "")

@Serializable
data class LeadersAnswer(val leaders: List<Leaders> = emptyList(), val source: String = "")

/** The text and the link that each backup source of the server gets where its data shows. */
val CREDITS = mapOf(
    "SportScore" to ("Powered by SportScore" to "https://sportscore.com/"),
    "NHL" to ("Data: NHL" to "https://www.nhl.com/"),
    "MLB" to ("Data: MLB" to "https://www.mlb.com/"),
    "Jolpica" to ("Data: Jolpica F1 (CC BY-NC-SA 4.0)" to "https://github.com/jolpica/jolpica-f1"),
    "OpenLigaDB" to ("Data: OpenLigaDB" to "https://www.openligadb.de/"),
    "TheSportsDB" to ("Data: TheSportsDB" to "https://www.thesportsdb.com/"),
)

@Serializable
data class Catalog(val sports: List<Sport> = emptyList(), val leagues: List<League> = emptyList())

@Serializable
data class DayAnswer(val events: List<Event> = emptyList(), val live: Map<String, Int> = emptyMap())

@Serializable
data class EventAnswer(val event: Event, val weekend: List<Event> = emptyList())

@Serializable
data class Stat(val name: String, val home: String = "", val away: String = "")

@Serializable
data class Player(val name: String, val number: String = "", val position: String = "", val changed: Boolean = false)

@Serializable
data class Lineup(
    val home: Boolean = false,
    val formation: String = "",
    val starters: List<Player> = emptyList(),
    val bench: List<Player> = emptyList(),
)

@Serializable
data class Play(
    val clock: String = "",
    val kind: String = "",
    val home: Boolean = false,
    val text: String = "",
    val score: String = "",
)

@Serializable
data class Details(
    val stats: List<Stat> = emptyList(),
    val lineups: List<Lineup> = emptyList(),
    val plays: List<Play> = emptyList(),
    /** Empty or "0": not known */
    val attendance: String = "",
)

@Serializable
data class DetailsAnswer(val details: Details? = null)

@Serializable
data class TableRow(
    val id: String = "",
    val name: String = "",
    val logo: String = "",
    val values: List<String> = emptyList(),
    /** The colour of the place, "#RRGGBB" or empty, and what it says: "Relegation" */
    val color: String = "",
    val zone: String = "",
)

@Serializable
data class Table(
    val name: String = "",
    val columns: List<String> = emptyList(),
    val rows: List<TableRow> = emptyList(),
    /** The view that shows it: "Conference", "Division" or "Overall". Empty: always. */
    val view: String = "",
) {
    /** What the colours of the places say, in the order of the table. */
    val zones get() = rows.filter { it.zone.isNotEmpty() && it.color.isNotEmpty() }.associate { it.zone to it.color }
}

@Serializable
data class LeagueAnswer(val events: List<Event> = emptyList(), val tables: List<Table> = emptyList(), val source: String = "")

@Serializable
data class Team(
    val id: String,
    val name: String = "",
    val logo: String = "",
    val sport: String = "",
    val league: String = "",
)

@Serializable
data class TeamAnswer(
    val team: Team,
    val events: List<Event> = emptyList(),
    /** The competitions of the team */
    val leagues: List<String> = emptyList(),
    val standings: Boolean = false,
    val stats: Boolean = false,
) {
    val tabs get() = teamTabs(standings, stats)
}

/** The tabs of the page of a team. The ones of a player have no statistics. */
fun teamTabs(standings: Boolean, stats: Boolean) = League("", standings = standings, stats = stats).tabs

@Serializable
data class TeamTable(val league: String = "", val tables: List<Table> = emptyList(), val source: String = "")

@Serializable
data class TeamTablesAnswer(val leagues: List<TeamTable> = emptyList())

@Serializable
data class Fact(val name: String = "", val value: String = "")

@Serializable
data class FactGroup(val name: String = "", val rows: List<Fact> = emptyList())

@Serializable
data class TeamStatsAnswer(val league: String = "", val groups: List<FactGroup> = emptyList(), val leaders: List<Leaders> = emptyList())

@Serializable
data class SearchAnswer(val leagues: List<League> = emptyList(), val teams: List<Team> = emptyList())

/** "Premier League · 2026-27 English Premier League" says it two times. */
fun tableName(league: String, table: String) = if (table.isEmpty()) {
    league
} else if (league in table) {
    table
} else {
    "$league · $table"
}

/** The views of the tables, and the one to show: [wanted], or else the first one. */
fun viewsOf(tables: List<Table>, wanted: String): Pair<List<String>, String> {
    val views = tables.map { it.view }.filter { it.isNotEmpty() }.distinct()
    return views to if (wanted in views) wanted else views.firstOrNull().orEmpty()
}
