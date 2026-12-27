package app.keascore.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Notifications
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.keascore.android.R
import app.keascore.core.CREDITS
import app.keascore.core.Event
import app.keascore.core.Follow
import app.keascore.core.League
import app.keascore.core.LocalState
import app.keascore.core.Side
import app.keascore.core.Status
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZonedDateTime
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

// ----- Times: the same rules as static/view.js -----

fun local(ms: Long): ZonedDateTime = Instant.ofEpochMilli(ms).atZone(ZoneId.systemDefault())
fun clock(ms: Long): String = local(ms).format(DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT))
fun shortDay(d: LocalDate): String = d.format(DateTimeFormatter.ofPattern("d MMM"))
fun longDay(d: LocalDate): String = d.format(DateTimeFormatter.ofPattern("EEEE, d MMMM"))

/** "Today • Dec 25": the heading of a day in the favorites. */
fun dayHeading(d: LocalDate, today: LocalDate): String {
    val name = when (d) {
        today -> "Today"
        today.plusDays(1) -> "Tomorrow"
        else -> d.format(DateTimeFormatter.ofPattern("EEEE"))
    }
    return "$name • ${d.format(DateTimeFormatter.ofPattern("MMM d"))}"
}

/** An event with only a date must not move to another day in another time zone. */
fun Event.date(): LocalDate = tbd?.let { runCatching { LocalDate.parse(it) }.getOrNull() } ?: local(start).toLocalDate()

/** The last day of a tournament, or the day of the event. */
fun Event.endDate(): LocalDate = lastDay?.let { runCatching { LocalDate.parse(it) }.getOrNull() } ?: date()

private fun whenLines(e: Event, withDay: Boolean): Pair<String, String> {
    val dayOnly = e.tbd != null || e.kind == "tournament"
    val top = if (dayOnly || withDay) shortDay(e.date()) else clock(e.start)
    val low = when (e.status) {
        Status.SCHEDULED -> when {
            e.kind == "tournament" -> e.lastDay?.let { "– ${shortDay(LocalDate.parse(it))}" }.orEmpty()
            e.tbd != null -> "TBD"
            withDay -> clock(e.start)
            else -> ""
        }

        Status.LIVE -> e.clock.ifEmpty { "Live" }

        Status.FINISHED -> e.clock.ifEmpty { "Finished" }

        else -> e.clock
    }
    return top to low
}

fun leaders(e: Event): String = when {
    e.status != Status.LIVE && e.status != Status.FINISHED -> ""
    e.kind == "card" -> e.field.firstOrNull()?.name.orEmpty()
    else -> e.field.take(3).joinToString(" · ") { "${it.pos} ${it.name} ${it.score}".trim() }
}

// ----- Building blocks -----

@Composable
fun Card(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) =
    Column(modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Kea.colors.card), content = content)

@Composable
fun Line() = HorizontalDivider(color = Kea.colors.line)

@Composable
fun Heading(text: String) =
    Text(text, Modifier.padding(start = 6.dp, top = 6.dp), fontWeight = FontWeight.Bold, fontSize = 14.sp, color = Kea.colors.text)

@Composable
fun Empty(text: String) = Card {
    Text(text, Modifier.fillMaxWidth().padding(20.dp), color = Kea.colors.dim, textAlign = TextAlign.Center)
}

@Composable
fun Chips(list: List<Pair<String, Boolean>>, icons: List<ImageVector?> = emptyList(), onClick: (Int) -> Unit) {
    Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
        list.forEachIndexed { i, (name, on) ->
            val color = if (on) Kea.colors.chipOnText else Kea.colors.text
            Row(
                Modifier.clip(CircleShape).background(if (on) Kea.colors.chipOn else Kea.colors.chip)
                    .clickable { onClick(i) }.padding(horizontal = 13.dp, vertical = 8.dp),
                Arrangement.spacedBy(6.dp),
                Alignment.CenterVertically,
            ) {
                icons.getOrNull(i)?.let { Icon(it, null, Modifier.size(16.dp), tint = color) }
                Text(name, color = color, fontWeight = FontWeight.Medium, fontSize = 13.sp)
            }
        }
    }
}

@Composable
fun StarButton(state: LocalState, f: Follow, model: AppModel, modifier: Modifier = Modifier) {
    val on = f.id in state.followIds
    IconButton({ model.follow(f, !on) }, modifier.semantics { stateDescription = if (on) "Followed" else "Not followed" }) {
        Icon(Icons.Default.Star, "Follow ${f.name}", tint = if (on) Kea.colors.accent else Kea.colors.dim)
    }
}

@Composable
fun Bell(name: String, on: Boolean, modifier: Modifier = Modifier, onClick: () -> Unit) {
    IconButton(onClick, modifier.semantics { stateDescription = if (on) "On" else "Off" }) { BellIcon(name, on) }
}

/**
 * A button that takes only its own size. An [IconButton] is always 48 dp wide, also in a smaller place, and then it
 * covers its neighbors. The touch area here is also larger than a small button, but a neighbor comes first.
 */
@Composable
fun SmallButton(onClick: () -> Unit, modifier: Modifier, content: @Composable () -> Unit) =
    Box(modifier.clip(CircleShape).clickable(role = Role.Button, onClick = onClick), Alignment.Center) { content() }

/** The bell of a match, in a circle. */
@Composable
private fun RoundBell(name: String, on: Boolean, onClick: () -> Unit) = SmallButton(
    onClick,
    Modifier.padding(start = 12.dp).size(36.dp).border(1.dp, Kea.colors.line, CircleShape)
        .semantics { stateDescription = if (on) "On" else "Off" },
) { BellIcon(name, on, Modifier.size(20.dp)) }

@Composable
private fun BellIcon(name: String, on: Boolean, modifier: Modifier = Modifier) {
    val text = "Notifications for $name"
    if (on) {
        Icon(Icons.Default.Notifications, text, modifier, tint = Kea.colors.accent)
    } else {
        Icon(painterResource(R.drawable.ic_bell_off), text, modifier, tint = Kea.colors.dim)
    }
}

/** The star, and for a favorite also the bell: a favorite without the bell gives no notifications. */
@Composable
fun FollowButtons(state: LocalState, f: Follow, model: AppModel) = Row {
    val follow = state.follows.find { it.id == f.id }
    if (follow != null) Bell(follow.name, follow.notify) { model.follow(follow.copy(notify = !follow.notify), true) }
    StarButton(state, f, model)
}

/** [link]: false on the page of the league itself. */
@Composable
fun LeagueHeader(state: LocalState, league: League, model: AppModel, link: Boolean = true) {
    Row(
        Modifier.fillMaxWidth().clickable(link) { model.open(Screen.LeaguePage(league.id)) }.padding(start = 12.dp, end = 2.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        LeagueLogo(league, 24.dp)
        Column(Modifier.weight(1f)) {
            Text(league.country.ifEmpty { state.sportName(league.sport) }, color = Kea.colors.dim, fontSize = 11.sp)
            Text(league.name, color = Kea.colors.text, fontWeight = FontWeight.SemiBold)
        }
        FollowButtons(state, Follow("league", league.id, league.name, sport = league.sport), model)
    }
}

fun LocalState.sportName(id: String) = catalog.sports.find { it.id == id }?.name ?: id
fun LocalState.league(id: String) = catalog.leagues.find { it.id == id } ?: League(id, name = id, rank = Int.MAX_VALUE)

/** Events in one card for each league; followed leagues come first. */
fun groups(state: LocalState, events: List<Event>): List<Pair<League, List<Event>>> = events.groupBy { it.league }
    .map { (id, list) -> state.league(id) to list }
    .sortedWith(compareBy({ it.first.id !in state.followIds }, { it.first.rank }))

@Composable
fun LeagueCard(state: LocalState, league: League, events: List<Event>, model: AppModel, withDay: Boolean = false) = Card {
    LeagueHeader(state, league, model)
    events.forEach { e ->
        Line()
        EventRow(e, withDay) { model.open(Screen.EventPage(e.id)) }
    }
}

/**
 * The matches of one day in the favorites, by their start: one card, with a small gap between the leagues. It has
 * no stars, because all here is a favorite. Each match has its bell, which also shows its setting after the end.
 */
@Composable
fun FavoriteCard(state: LocalState, events: List<Event>, model: AppModel, withDay: Boolean = false) =
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)), Arrangement.spacedBy(2.dp)) {
        state.byStart(events).forEach { (id, list) ->
            Column(Modifier.fillMaxWidth().background(Kea.colors.card).padding(bottom = 4.dp)) {
                FavoriteHeader(state, state.league(id)) { model.open(Screen.LeaguePage(id)) }
                list.forEach { e ->
                    val bell = @Composable {
                        RoundBell(e.title, state.notifies(e)) {
                            val (entry, on) = state.bellChange(e)
                            model.follow(entry, on)
                        }
                    }
                    EventRow(e, withDay, bell, divider = false) { model.open(Screen.EventPage(e.id)) }
                }
            }
        }
    }

/** The logo, "Soccer ▸ Premier League", and the country below. The columns are those of [EventRow]. */
@Composable
private fun FavoriteHeader(state: LocalState, league: League, onClick: () -> Unit) =
    Row(Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 8.dp, vertical = 7.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.width(WHEN), Alignment.Center) { LeagueLogo(league, 24.dp) }
        Column(Modifier.padding(start = 17.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                val sport = state.sportName(league.sport)
                if (sport.isNotEmpty()) {
                    Text(sport, color = Kea.colors.text, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                    Text("▸", color = Kea.colors.dim, fontSize = 13.sp)
                }
                Text(league.name, color = Kea.colors.dim, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (league.country.isNotEmpty()) Text(league.country, color = Kea.colors.dim, fontSize = 11.sp)
        }
    }

/** The width of the time or the clock. A long clock, for example "12:34 - 3rd", can use 2 lines. */
private val WHEN = 64.dp

@Composable
fun EventRow(e: Event, withDay: Boolean, bell: (@Composable () -> Unit)? = null, divider: Boolean = true, onClick: () -> Unit) {
    val (top, low) = whenLines(e, withDay)
    Row(
        Modifier.fillMaxWidth().clickable(e.id.isNotEmpty(), onClick = onClick).heightIn(min = 48.dp).padding(horizontal = 8.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.width(WHEN), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(top, color = Kea.colors.dim, fontSize = 11.sp, maxLines = 1)
            if (low.isNotEmpty()) {
                Text(
                    low,
                    color = if (e.isLiveNow) Kea.colors.live else Kea.colors.dim,
                    fontSize = 11.sp,
                    textAlign = TextAlign.Center,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    fontWeight = if (e.isLiveNow) FontWeight.SemiBold else null,
                )
            }
        }
        Box(Modifier.padding(horizontal = 8.dp).width(1.dp).height(32.dp).background(if (divider) Kea.colors.line else Color.Transparent))
        Column(Modifier.weight(1f)) {
            val (home, away) = e.home to e.away
            if (home != null && away != null) {
                SideRow(e, home, away)
                SideRow(e, away, home)
            } else {
                Text(e.name, color = Kea.colors.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
                val sub = if (e.group.isNotEmpty() && e.group != e.name) e.group else e.venue
                listOf(sub, leaders(e)).filter { it.isNotEmpty() }.forEach {
                    Text(it, color = Kea.colors.dim, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        bell?.invoke()
    }
}

@Composable
private fun SideRow(e: Event, s: Side, other: Side) = Row(Modifier.padding(vertical = 2.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
    val lost = e.status == Status.FINISHED && other.winner
    Logo(s.logo, s.name, 18.dp)
    Text(s.name, Modifier.weight(1f), color = if (lost) Kea.colors.dim else Kea.colors.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
    if (e.sport == "tennis") s.periods.forEach { Text(it, color = Kea.colors.dim, fontSize = 12.sp) }
    Text(
        s.score,
        color = if (e.isLiveNow) {
            Kea.colors.live
        } else if (lost) {
            Kea.colors.dim
        } else {
            Kea.colors.text
        },
        fontWeight = FontWeight.SemiBold,
    )
}

@Composable
fun Cell(text: String, width: Int, bold: Boolean = false, color: Color = Kea.colors.text) = Text(
    text,
    Modifier.width(width.dp),
    color = color,
    fontSize = 13.sp,
    textAlign = TextAlign.End,
    maxLines = 1,
    fontWeight = if (bold) FontWeight.SemiBold else null,
)

/** The backup sources of what the page shows. SportScore allows its use only with a visible link. */
@Composable
fun Credit(sources: List<String>) = Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(14.dp, Alignment.CenterHorizontally)) {
    val links = LocalUriHandler.current
    sources.mapNotNull(CREDITS::get).forEach { (text, address) ->
        Text(
            text,
            Modifier.clickable { links.openUri(address) }.padding(6.dp),
            color = Kea.colors.dim,
            fontSize = 12.sp,
            textDecoration = TextDecoration.Underline,
        )
    }
}

@Composable
fun Dot(color: Color) = Box(Modifier.size(6.dp).background(color, CircleShape))
