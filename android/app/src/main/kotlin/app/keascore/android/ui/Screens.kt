package app.keascore.android.ui

import android.annotation.SuppressLint
import android.app.AlarmManager
import android.content.Intent
import android.os.PowerManager
import android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS
import android.provider.Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS
import android.provider.Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS
import android.provider.Settings.EXTRA_APP_PACKAGE
import android.provider.Settings.EXTRA_CHANNEL_ID
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.graphics.toColorInt
import androidx.core.net.toUri
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import app.keascore.android.BuildConfig
import app.keascore.android.Notifier
import app.keascore.core.Api
import app.keascore.core.Details
import app.keascore.core.Event
import app.keascore.core.FactGroup
import app.keascore.core.Follow
import app.keascore.core.Leaders
import app.keascore.core.League
import app.keascore.core.LeagueTab
import app.keascore.core.LocalState
import app.keascore.core.Planner
import app.keascore.core.Series
import app.keascore.core.Settings
import app.keascore.core.Side
import app.keascore.core.Sport
import app.keascore.core.Status
import app.keascore.core.Table
import app.keascore.core.tableName
import app.keascore.core.teamTabs
import app.keascore.core.viewsOf
import kotlinx.coroutines.delay
import java.time.Instant
import java.time.LocalDate
import java.time.format.DateTimeFormatter

private val PAGE = PaddingValues(start = 8.dp, end = 8.dp, top = 8.dp, bottom = 110.dp)

/**
 * The answer of the server for a page: again every [every] ms while the page is visible, and after a change of [again].
 * Then the old answer stays until the new one comes. After a change of [keys], the page is another one.
 */
private class Loaded<T>(val value: T?, val error: String?)

@Composable
private fun <T> load(model: AppModel, vararg keys: Any?, every: Long = 0, again: Any? = null, read: suspend (Api) -> T): Loaded<T> {
    var result by remember(*keys) { mutableStateOf(Loaded<T>(null, null)) }
    val owner = LocalLifecycleOwner.current
    LaunchedEffect(*keys, again) {
        owner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            do {
                var value: T? = null
                val error = model.problem { value = model.repo.api?.let { read(it) } }
                result = if (error == null) Loaded(value, null) else Loaded(result.value, error)
                delay(every)
            } while (every > 0)
        }
    }
    return result
}

@Composable
private fun Page(sources: List<String> = emptyList(), content: LazyListScope.() -> Unit) =
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PAGE, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        content()
        val used = sources.filter { it.isNotEmpty() }.distinct()
        if (used.isNotEmpty()) item { Credit(used) }
    }

private fun LazyListScope.problem(error: String?) {
    if (error != null) item { Text(error, Modifier.fillMaxWidth().padding(6.dp), color = Kea.colors.live, fontSize = 13.sp) }
}

private fun LazyListScope.leagueCards(state: LocalState, model: AppModel, events: List<Event>, withDay: Boolean = false) =
    items(groups(state, events)) { (league, list) -> LeagueCard(state, league, list, model, withDay) }

/** The date now. It also changes when the app is open at midnight or comes back the next day, with no server. */
@Composable
private fun today(): LocalDate {
    val owner = LocalLifecycleOwner.current
    return produceState(LocalDate.now(), owner) {
        owner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                value = LocalDate.now()
                delay(30_000)
            }
        }
    }.value
}

// ----- Matches -----

@Composable
fun MatchesScreen(state: LocalState, model: AppModel) {
    // Null: today, also when the app stays open after midnight.
    var picked by rememberSaveable { mutableStateOf<Long?>(null) }
    var sport by rememberSaveable { mutableIntStateOf(0) }
    var filter by rememberSaveable { mutableIntStateOf(0) }
    val today = today()
    val day = picked?.let(LocalDate::ofEpochDay) ?: today
    val pick = { d: LocalDate -> picked = d.toEpochDay().takeIf { d != today } }
    val (from, to, date) = Planner().day(day)
    val loaded = load(model, day, every = 30_000) { it.day(from, to, date) }

    // With no server, the copy on the phone has the followed events.
    val offline = state.events.values.filter {
        it.date() == day || (it.kind == "tournament" && it.lastDay != null && date in it.date().toString()..it.lastDay!!)
    }.sortedBy { it.start }
    val answer = loaded.value
    val sports = state.catalog.sports
    TopBar(model, listOf("All" to 0) + sports.map { it.name to (answer?.live?.get(it.id) ?: 0) }, sport) { sport = it }

    val events = (answer?.events ?: offline)
        .filter { sport == 0 || it.sport == sports.getOrNull(sport - 1)?.id }
        .filter { filter != 1 || it.status == Status.LIVE }
        .filter { filter != 2 || it.isFollowed(state.followIds) }
    Page(events.map { it.source }) {
        item {
            Card {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    SmallButton({ pick(day.minusDays(7)) }, Modifier.size(36.dp)) { Icon(Icons.AutoMirrored.Filled.KeyboardArrowLeft, "One week back", tint = Kea.colors.dim) }
                    for (d in (-3L..3L).map(day::plusDays)) {
                        val color = if (d == day) Kea.colors.accent else Kea.colors.text
                        Column(
                            Modifier.weight(1f).clip(RoundedCornerShape(10.dp)).background(if (d == day) Kea.colors.accentSoft else Kea.colors.card)
                                .clickable { pick(d) }.padding(vertical = 7.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            val name = if (d == today) "Today" else d.format(DateTimeFormatter.ofPattern("EEE"))
                            Text(name, color = if (d == day) color else Kea.colors.dim, fontSize = 12.sp, maxLines = 1)
                            Text("${d.dayOfMonth}", color = color, fontWeight = FontWeight.Bold)
                        }
                    }
                    SmallButton({ pick(day.plusDays(7)) }, Modifier.size(36.dp)) { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, "One week on", tint = Kea.colors.dim) }
                }
            }
        }
        item {
            val names = listOf("All", "Live", "Favorites") + if (day != today) listOf("Today") else emptyList()
            Chips(names.mapIndexed { i, n -> n to (i == filter) }) { if (it == 3) picked = null else filter = it }
        }
        problem(loaded.error)
        if (events.isEmpty() && (answer != null || loaded.error != null)) {
            item { Empty(if (filter == 1) "No live events now." else "No events on this day.") }
        }
        leagueCards(state, model, events)
    }
}

// ----- Favorites -----

@Composable
fun FavoritesScreen(state: LocalState, model: AppModel) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    TopBar(model, listOf("Matches" to 0, "Teams" to 0, "Competitions" to 0), tab) { tab = it }
    if (tab == 0) FavoriteMatches(state, model) else FavoriteTiles(state, model, if (tab == 1) "team" else "league")
}

@Composable
private fun FavoriteMatches(state: LocalState, model: AppModel) {
    // The live connection is only for favorites with their bell on. Here, all scores must be new.
    val owner = LocalLifecycleOwner.current
    LaunchedEffect(owner) {
        owner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                model.sync().join()
                delay(30_000)
            }
        }
    }
    val today = today()
    // Older results, and matches that do not take place, are not in this list.
    val all = state.events.values.filter {
        when (it.status) {
            Status.LIVE -> true
            Status.SCHEDULED -> it.date() >= today.minusDays(1)
            Status.FINISHED -> it.endDate() == today || it.endDate() == today.minusDays(1)
            else -> false
        }
    }
    val sports = state.catalog.sports.filter { s -> all.any { it.sport == s.id } }
    var picked by rememberSaveable { mutableStateOf("") }
    // The last event of the sport can go away while its filter is on.
    val sport = picked.takeIf { p -> sports.any { it.id == p } }.orEmpty()
    val events = all.filter { sport.isEmpty() || it.sport == sport }
    // What runs or ended today is with the matches of today. The next day, the results go down, for one day.
    val past = events.filter { it.status == Status.FINISHED && it.endDate() != today }
    val next = events.filter { it.status == Status.SCHEDULED }.sortedBy { it.start }.take(80)
    val now = events.filter { it.status == Status.LIVE || (it.status == Status.FINISHED && it.endDate() == today) }
    val days = (now.map { today to it } + next.map { it.date() to it }).groupBy({ it.first }, { it.second }).toSortedMap()
    Page(events.map { it.source }) {
        if (sports.size > 1) item { SportChips(sports, sport) { picked = it } }
        if (all.isEmpty()) item { Empty("No matches now.") }
        days.forEach { (day, list) ->
            item { Heading(dayHeading(day, today)) }
            item { FavoriteCard(state, list, model) }
        }
        if (past.isNotEmpty()) {
            item { Heading("Results") }
            item { FavoriteCard(state, past, model, withDay = true) }
        }
    }
}

/** [picked]: the id of a sport, or empty for all. */
@Composable
private fun SportChips(sports: List<Sport>, picked: String, pick: (String) -> Unit) =
    Chips(listOf("All sports" to picked.isEmpty()) + sports.map { it.name to (picked == it.id) }, listOf(null) + sports.map { sportIcon(it.id) }) { pick(if (it == 0) "" else sports[it - 1].id) }

@Composable
private fun FavoriteTiles(state: LocalState, model: AppModel, kind: String) {
    val all = state.follows.filter { it.kind == kind }.sortedBy { it.name }
    val sports = state.catalog.sports.filter { s -> all.any { it.sport == s.id } }
    var sport by rememberSaveable(kind) { mutableStateOf("") }
    val shown = all.filter { sport.isEmpty() || it.sport == sport }
    Column(Modifier.padding(horizontal = 10.dp)) {
        Box(Modifier.padding(vertical = 10.dp)) {
            SportChips(sports, sport) { sport = it }
        }
        LazyVerticalGrid(
            GridCells.Adaptive(160.dp),
            contentPadding = PaddingValues(bottom = 110.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            items(shown, key = { it.id }) { f ->
                Box(
                    Modifier.fillMaxWidth().height(128.dp).clip(RoundedCornerShape(14.dp)).background(Kea.colors.card)
                        .clickable { model.open(if (kind == "team") Screen.TeamPage(f.id) else Screen.LeaguePage(f.id)) },
                ) {
                    Row(Modifier.padding(12.dp), Arrangement.spacedBy(5.dp), Alignment.CenterVertically) {
                        Icon(sportIcon(f.sport), null, Modifier.size(14.dp), tint = Kea.colors.dim)
                        Text(state.sportName(f.sport), color = Kea.colors.dim, fontSize = 11.sp)
                    }
                    // No star: all here is a favorite. The page of the team or competition has the star.
                    Bell(f.name, f.notify, Modifier.align(Alignment.TopEnd)) { model.follow(f.copy(notify = !f.notify), true) }
                    Column(Modifier.align(Alignment.BottomCenter).padding(12.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
                        if (kind == "team") Logo(f.logo, f.name, 44.dp) else LeagueLogo(state.league(f.id), 44.dp)
                        Text(f.name, color = Kea.colors.text, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
            if (shown.isEmpty()) item { Empty("Use the star to follow.") }
        }
    }
}

// ----- Leagues -----

@Composable
fun CompetitionsScreen(state: LocalState, model: AppModel) {
    val sports = state.catalog.sports
    var tab by rememberSaveable { mutableIntStateOf(0) }
    TopBar(model, sports.map { it.name to 0 }, tab) { tab = it }
    Page {
        item {
            Card {
                state.catalog.leagues.filter { it.sport == sports.getOrNull(tab)?.id }.forEachIndexed { i, l ->
                    if (i > 0) Line()
                    LeagueHeader(state, l, model)
                }
            }
        }
    }
}

@Composable
fun LeagueScreen(state: LocalState, model: AppModel, id: String) {
    val league = state.league(id)
    val loaded = load(model, id, every = 30_000) { it.league(id) }
    var view by rememberSaveable { mutableStateOf("") }
    var tab by rememberSaveable(id) { mutableStateOf(LeagueTab.MATCHES) }
    val tabs = league.tabs
    TopBar(model, tabs.map { it.title to 0 }, tabs.indexOf(tab)) { tab = tabs[it] }
    // Only for its own tab: the source needs some seconds.
    val stats = if (tab == LeagueTab.STATS) load(model, id) { it.leaders(id) } else null
    val playoffs = if (tab == LeagueTab.PLAYOFFS) load(model, id, every = 30_000) { it.playoffs(id) } else null
    val events = loaded.value?.events ?: state.events.values.filter { it.league == id }.sortedBy { it.start }
    val open = events.filter { it.status == Status.LIVE || it.status == Status.SCHEDULED }
    val credit = when (tab) {
        LeagueTab.STANDINGS -> listOf(loaded.value?.source.orEmpty())
        LeagueTab.STATS -> listOf(stats?.value?.source.orEmpty())
        LeagueTab.PLAYOFFS -> playoffs?.value?.rounds.orEmpty().flatMap { it.series }.flatMap { it.games }.map { it.source }
        else -> events.map { it.source }
    }
    Page(credit) {
        problem(loaded.error ?: stats?.error ?: playoffs?.error)
        item { Card { LeagueHeader(state, league, model, link = false) } }
        when (tab) {
            LeagueTab.MATCHES -> days(model, open.take(100), "No matches in the calendar now.".takeIf { loaded.value != null })

            LeagueTab.RESULTS -> days(model, (events - open.toSet()).reversed().take(100), "No results now.".takeIf { loaded.value != null })

            LeagueTab.STANDINGS -> {
                val tables = loaded.value?.tables
                if (tables?.isEmpty() == true) item { Empty("No standings now.") }
                standings(state, model, tables.orEmpty(), view, { view = it })
            }

            LeagueTab.PLAYOFFS -> {
                val all = playoffs?.value
                if (all == null && playoffs?.error == null) item { Empty("Loading…") }
                if (all?.rounds?.isEmpty() == true) item { Empty("No playoffs now.") }
                if (all?.rounds?.isNotEmpty() == true) item { Heading("Playoffs ${all.year}") }
                all?.rounds.orEmpty().forEach { round ->
                    item { Text(round.name, Modifier.padding(start = 6.dp), color = Kea.colors.dim, fontSize = 13.sp, fontWeight = FontWeight.SemiBold) }
                    items(round.series) { SeriesCard(it, model) }
                }
            }

            LeagueTab.STATS -> {
                val leaders = stats?.value?.leaders
                if (leaders == null && stats?.error == null) item { Empty("Loading…") }
                if (leaders?.isEmpty() == true) item { Empty("No statistics now.") }
                leaders.orEmpty().forEach { leaders(model, it) }
            }
        }
    }
}

/** The matches of one competition below their day. [none]: the text for an empty list. */
private fun LazyListScope.days(model: AppModel, events: List<Event>, none: String?) {
    if (events.isEmpty() && none != null) item { Empty(none) }
    events.groupBy { it.date() }.forEach { (day, list) ->
        item { Heading(dayHeading(day, LocalDate.now())) }
        item {
            Card {
                list.forEachIndexed { i, e ->
                    if (i > 0) Line()
                    EventRow(e, withDay = false) { model.open(Screen.EventPage(e.id)) }
                }
            }
        }
    }
}

/** The 2 teams with their games won. A touch shows the games. */
@Composable
private fun SeriesCard(s: Series, model: AppModel) = Card {
    val single = s.games.singleOrNull()
    if (single != null) {
        EventRow(single, withDay = true) { model.open(Screen.EventPage(single.id)) }
        return@Card
    }
    var open by rememberSaveable(s.home.id, s.away.id) { mutableStateOf(false) }
    val over = Regex("\\bwins?\\b").containsMatchIn(s.note)
    Column(Modifier.fillMaxWidth().clickable(onClickLabel = if (open) "Hide the games" else "Show the games") { open = !open }.padding(horizontal = 12.dp, vertical = 8.dp)) {
        listOf(s.home to 0, s.away to 1).forEach { (team, i) ->
            val wins = s.wins.getOrElse(i) { 0 }
            val color = if (over && wins < s.wins.getOrElse(1 - i) { 0 }) Kea.colors.dim else Kea.colors.text
            Row(Modifier.padding(vertical = 2.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Logo(team.logo, team.name, 18.dp)
                Text(team.name, Modifier.weight(1f), color = color, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text("$wins", color = color, fontWeight = FontWeight.SemiBold)
            }
        }
        Text(s.note.ifEmpty { "${s.games.size} games" } + if (open) "  ▴" else "  ▾", color = Kea.colors.dim, fontSize = 12.sp)
    }
    if (open) {
        s.games.forEach { g ->
            Line()
            EventRow(g, withDay = true) { model.open(Screen.EventPage(g.id)) }
        }
    }
}

/** The tables of a league. An American one has a button for its conferences, its divisions and all teams. */
private fun LazyListScope.standings(
    state: LocalState,
    model: AppModel,
    tables: List<Table>,
    view: String,
    pick: (String) -> Unit,
    title: (String) -> String = { it },
    teams: Set<String> = emptySet(),
) {
    val (views, shown) = viewsOf(tables, view)
    if (views.size > 1) item { Chips(views.map { it to (it == shown) }) { pick(views[it]) } }
    tables.filter { it.view.isEmpty() || it.view == shown }.forEach { table(state, model, it, title(it.name), teams) }
}

/** The mark of a place in a table. */
@Composable
private fun Zone(color: String, modifier: Modifier) {
    val c = runCatching { Color(color.toColorInt()) }.getOrDefault(Color.Transparent)
    Box(modifier.background(c, RoundedCornerShape(2.dp)))
}

/** [teams]: those of this page. They have another colour than the favorites. */
private fun LazyListScope.table(state: LocalState, model: AppModel, t: Table, title: String, teams: Set<String>) {
    item { Heading(title) }
    item {
        Card {
            val width = if (t.columns.size > 5) 32 else 44
            Row(Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
                Box(Modifier.weight(1f))
                t.columns.forEach { Cell(it, width, color = Kea.colors.dim) }
            }
            t.rows.forEachIndexed { i, r ->
                Line()
                Row(
                    Modifier.background(
                        if (r.id in teams) {
                            Kea.colors.viewed
                        } else if (r.id in state.followIds) {
                            Kea.colors.accentSoft
                        } else {
                            Kea.colors.card
                        },
                    )
                        .clickable(r.id.isNotEmpty()) { model.open(Screen.TeamPage(r.id)) }.padding(end = 12.dp, top = 7.dp, bottom = 7.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Zone(r.color, Modifier.size(4.dp, 20.dp))
                    Text("${i + 1}", Modifier.width(34.dp).padding(start = 8.dp), color = Kea.colors.dim, fontSize = 13.sp)
                    Logo(r.logo, r.name, 20.dp)
                    Text(r.name, Modifier.weight(1f).padding(start = 8.dp), color = Kea.colors.text, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 14.sp)
                    r.values.forEachIndexed { n, v -> Cell(v, width, bold = n == r.values.lastIndex) }
                }
            }
            if (t.zones.isNotEmpty()) {
                Line()
                Column(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), Arrangement.spacedBy(4.dp)) {
                    t.zones.forEach { (name, color) ->
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            Zone(color, Modifier.size(10.dp))
                            Text(name, color = Kea.colors.dim, fontSize = 12.sp)
                        }
                    }
                }
            }
        }
    }
}

private fun LazyListScope.leaders(model: AppModel, l: Leaders) {
    item { Heading(l.name) }
    item {
        Card {
            l.rows.forEachIndexed { i, r ->
                if (i > 0) Line()
                Row(
                    Modifier.clickable(r.id.isNotEmpty()) { model.open(Screen.TeamPage(r.id)) }.padding(horizontal = 12.dp, vertical = 8.dp),
                    Arrangement.spacedBy(8.dp),
                    Alignment.CenterVertically,
                ) {
                    Text("${i + 1}", Modifier.width(22.dp), color = Kea.colors.dim, fontSize = 13.sp)
                    if (r.logo.isNotEmpty()) Logo(r.logo, r.team.ifEmpty { r.name }, 24.dp)
                    Column(Modifier.weight(1f)) {
                        Text(r.name, color = Kea.colors.text, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 14.sp)
                        if (r.team.isNotEmpty()) Text(r.team, color = Kea.colors.dim, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 12.sp)
                    }
                    Text(r.value, color = Kea.colors.text, fontWeight = FontWeight.Bold)
                }
            }
        }
    }
}

@Composable
fun TeamScreen(state: LocalState, model: AppModel, id: String) {
    val loaded = load(model, id, every = 30_000) { it.team(id) }
    val follow = state.follows.find { it.id == id }
    val team = loaded.value?.team
    val name = team?.name ?: follow?.name.orEmpty()
    var view by rememberSaveable { mutableStateOf("") }
    var tab by rememberSaveable(id) { mutableStateOf(LeagueTab.MATCHES) }
    // Before the answer, a saved tab must stay.
    val tabs = loaded.value?.tabs ?: (teamTabs(standings = false, stats = false) + tab).distinct()
    TopBar(model, tabs.map { it.title to 0 }, tabs.indexOf(tab)) { tab = tabs[it] }
    val tables = if (tab == LeagueTab.STANDINGS) load(model, id) { it.teamTables(id) } else null
    val stats = if (tab == LeagueTab.STATS) load(model, id) { it.teamStats(id) } else null
    val events = loaded.value?.events ?: state.events.values.filter { it.isFollowed(setOf(id)) }.sortedBy { it.start }
    val credit = when (tab) {
        LeagueTab.STANDINGS -> tables?.value?.leagues.orEmpty().map { it.source }
        LeagueTab.STATS -> emptyList()
        else -> events.map { it.source }
    }
    Page(credit) {
        item {
            Card {
                Row(Modifier.padding(14.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                    Logo(team?.logo ?: follow?.logo.orEmpty(), name, 44.dp)
                    Text(name, Modifier.weight(1f), color = Kea.colors.text, fontSize = 18.sp, fontWeight = FontWeight.Bold)
                    FollowButtons(state, follow ?: Follow("team", id, name, team?.logo.orEmpty(), team?.sport.orEmpty()), model)
                }
            }
        }
        val leagues = loaded.value?.leagues.orEmpty().map(state::league)
        if (leagues.isNotEmpty()) item { LeagueChips(leagues, model) }
        problem(loaded.error ?: tables?.error ?: stats?.error)
        val (open, past) = events.partition { it.status == Status.LIVE || it.status == Status.SCHEDULED }
        when (tab) {
            LeagueTab.MATCHES -> {
                if (loaded.value != null && open.isEmpty()) item { Empty("No matches in the calendar now.") }
                leagueCards(state, model, open.take(40), withDay = true)
            }

            LeagueTab.RESULTS -> {
                if (loaded.value != null && past.isEmpty()) item { Empty("No results now.") }
                leagueCards(state, model, past.reversed().take(40), withDay = true)
            }

            LeagueTab.STANDINGS -> {
                val all = tables?.value?.leagues
                if (all == null && tables?.error == null) item { Empty("Loading…") }
                if (all?.isEmpty() == true) item { Empty("No standings now.") }
                all.orEmpty().forEach { l ->
                    standings(state, model, l.tables, view, { view = it }, { tableName(state.league(l.league).name, it) }, teams = setOf(id))
                }
            }

            LeagueTab.STATS -> {
                val all = stats?.value
                if (all == null && stats?.error == null) item { Empty("Loading…") }
                if (all != null && all.groups.isEmpty() && all.leaders.isEmpty()) item { Empty("No statistics now.") }
                all?.groups.orEmpty().forEach { facts(it) }
                all?.leaders.orEmpty().forEach { leaders(model, it) }
            }

            LeagueTab.PLAYOFFS -> Unit // only for a competition
        }
    }
}

private fun LazyListScope.facts(g: FactGroup) {
    item { Heading(g.name) }
    item {
        Card {
            g.rows.forEachIndexed { i, r ->
                if (i > 0) Line()
                Row(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), Arrangement.spacedBy(8.dp)) {
                    Text(r.name, Modifier.weight(1f), color = Kea.colors.text)
                    Text(r.value, color = Kea.colors.text, fontWeight = FontWeight.Bold)
                }
            }
        }
    }
}

/** The competitions of a team. */
@Composable
private fun LeagueChips(leagues: List<League>, model: AppModel) =
    Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
        leagues.forEach { l ->
            Row(
                Modifier.clip(CircleShape).background(Kea.colors.chip).clickable { model.open(Screen.LeaguePage(l.id)) }.padding(horizontal = 12.dp, vertical = 7.dp),
                Arrangement.spacedBy(6.dp),
                Alignment.CenterVertically,
            ) {
                LeagueLogo(l, 18.dp)
                Text(l.name, color = Kea.colors.text, fontWeight = FontWeight.Medium, fontSize = 13.sp)
            }
        }
    }

@Composable
fun SearchScreen(state: LocalState, model: AppModel, text: String) {
    val loaded = load(model, text) { it.search(text) }
    TopBar(model, listOf("Search" to 0), 0)
    Page {
        problem(loaded.error)
        val r = loaded.value ?: return@Page
        if (r.leagues.isEmpty() && r.teams.isEmpty()) item { Empty("Nothing found for “$text”.") }
        if (r.leagues.isNotEmpty()) item { Card { r.leagues.forEach { LeagueHeader(state, it, model) } } }
        if (r.teams.isNotEmpty()) {
            item {
                Card {
                    r.teams.forEach { t ->
                        Row(Modifier.clickable { model.open(Screen.TeamPage(t.id)) }.padding(start = 14.dp, top = 4.dp, bottom = 4.dp, end = 4.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                            Logo(t.logo, t.name, 28.dp)
                            Column(Modifier.weight(1f)) {
                                Text(t.name, color = Kea.colors.text, fontWeight = FontWeight.SemiBold)
                                Text(state.league(t.league).name, color = Kea.colors.dim, fontSize = 12.sp)
                            }
                            FollowButtons(state, Follow("team", t.id, t.name, t.logo, t.sport), model)
                        }
                    }
                }
            }
        }
    }
}

// ----- One event -----

@Composable
fun EventScreen(state: LocalState, model: AppModel, id: String) {
    val loaded = load(model, id, every = 30_000) { it.event(id) }
    // The live connection can be faster than this page, but it has only the first 10 of a race or a golf tournament.
    val full = loaded.value?.event
    val e = if (full?.field?.isNotEmpty() == true) full else listOfNotNull(full, state.events[id]).maxByOrNull { it.seq }
    val teams = listOfNotNull(e?.home?.id, e?.away?.id).filter { it.isNotEmpty() }.toSet()
    val league = e?.let { state.league(it.league) }
    val hasTable = league?.standings == true && teams.isNotEmpty()
    var standings by rememberSaveable(id) { mutableStateOf(false) }
    var view by rememberSaveable { mutableStateOf("") }
    val tabs = (if (hasTable) listOf("Match", "Standings") else emptyList()) + (league?.name ?: "Event")
    TopBar(model, tabs.map { it to 0 }, if (hasTable && standings) 1 else 0) {
        if (it == tabs.lastIndex) league?.let { l -> model.open(Screen.LeaguePage(l.id)) } else standings = it == 1
    }
    if (e == null) {
        Page { if (loaded.error != null) problem(loaded.error) else item { Empty("Loading…") } }
        return
    }
    if (hasTable && standings) {
        val tables = load(model, id, every = 60_000) { it.eventTables(id) }
        Page(listOf(e.source, tables.value?.source.orEmpty())) {
            problem(loaded.error ?: tables.error)
            item { Score(e, model, "") }
            val all = tables.value?.tables
            if (all == null && tables.error == null) item { Empty("Loading…") }
            if (all?.isEmpty() == true) item { Empty("No standings now.") }
            standings(state, model, all.orEmpty(), view, { view = it }, { tableName(state.league(e.league).name, it) }, teams)
        }
        return
    }
    val details = if (e.kind == "match" && e.sport != "tennis") load(model, id, again = e.seq) { it.details(id) }.value?.details else null
    Page(listOf(e.source)) {
        problem(loaded.error)
        val old = loaded.value == null && loaded.error == null && e.status != Status.FINISHED
        item { Score(e, model, if (old) "Updating…" else "") }
        val weekend = loaded.value?.weekend.orEmpty()
        if (weekend.size > 1) {
            item { Heading("Weekend") }
            item { Card { weekend.forEach { x -> EventRow(x.copy(group = "", venue = ""), true) { model.open(Screen.EventPage(x.id)) } } } }
        }
        timeline(e, details)
        if (e.field.isNotEmpty()) {
            item {
                Heading(
                    if (e.kind == "card") {
                        "Fights"
                    } else if (e.status == Status.SCHEDULED) {
                        "Players"
                    } else if (e.isGolf) {
                        "Leaderboard"
                    } else {
                        "Result"
                    },
                )
            }
            items(e.field) { x ->
                Row(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(if (x.id in state.followIds) Kea.colors.accentSoft else Kea.colors.card)
                        .padding(start = 12.dp),
                    Arrangement.spacedBy(8.dp),
                    Alignment.CenterVertically,
                ) {
                    if (e.kind != "card") Text(x.pos, Modifier.width(34.dp), color = Kea.colors.dim, fontSize = 13.sp)
                    if (x.flag.isNotEmpty()) Logo(x.flag, x.name, 18.dp)
                    Text(x.name, Modifier.weight(1f).padding(vertical = 12.dp), color = Kea.colors.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    val tee = runCatching { clock(Instant.parse(x.detail.replace(Regex("(T\\d\\d:\\d\\d)Z"), "$1:00Z")).toEpochMilli()) }
                    Text(tee.getOrDefault(x.detail), color = Kea.colors.dim, fontSize = 13.sp)
                    Text(x.score, color = if (e.isGolf && x.score.startsWith("-")) Kea.colors.live else Kea.colors.text, fontWeight = FontWeight.SemiBold)
                    if (x.id.isNotEmpty()) StarButton(state, Follow("team", x.id, x.name, x.flag, e.sport), model) else Box(Modifier.width(12.dp))
                }
            }
        }
        if (details != null) stats(e, details)
        item { Heading("Information") }
        item {
            Card {
                val source = state.league(e.league).source
                val session = e.sessionStart?.takeIf { it > System.currentTimeMillis() }?.let { "${shortDay(local(it).toLocalDate())}, ${clock(it)}" }
                val date = longDay(e.date()) + if (e.tbd == null) ", ${clock(e.start)}" else ""
                listOf("Date" to date, "Next start" to session, "Round" to e.round, "Place" to e.venue, "TV" to e.tv, "Attendance" to details?.attendance.takeIf { it != "0" }, "Source" to source)
                    .filter { !it.second.isNullOrEmpty() }.forEachIndexed { i, (k, v) ->
                        if (i > 0) Line()
                        Row(Modifier.padding(14.dp), Arrangement.spacedBy(14.dp)) {
                            Text(k, Modifier.width(80.dp), color = Kea.colors.dim)
                            Text(v.orEmpty(), color = Kea.colors.text)
                        }
                    }
            }
        }
    }
}

@Composable
private fun Score(e: Event, model: AppModel, note: String) = Card {
    val (home, away) = e.home to e.away
    val below = if (e.status == Status.SCHEDULED) (if (e.tbd == null) clock(e.start) else "Time not known") else e.clock.ifEmpty { if (e.status == Status.LIVE) "Live" else "Finished" }
    val color = if (e.isLiveNow) Kea.colors.live else Kea.colors.dim
    if (home == null || away == null) {
        Column(Modifier.padding(14.dp)) {
            Text(e.name, color = Kea.colors.text, fontSize = 20.sp, fontWeight = FontWeight.Bold)
            if (e.group.isNotEmpty() && e.group != e.name) Text(e.group, color = Kea.colors.dim)
            Text(below, color = color)
        }
        return@Card
    }
    Row(Modifier.padding(vertical = 18.dp, horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        BigSide(home, Modifier.weight(1f), model)
        Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
            val score = if (home.score.isEmpty()) "–" else "${home.score} - ${away.score}"
            Text(score, color = if (e.isLiveNow) Kea.colors.live else Kea.colors.text, fontSize = 30.sp, fontWeight = FontWeight.Bold, maxLines = 1)
            Text(below, color = color, textAlign = TextAlign.Center)
            if (note.isNotEmpty()) Text(note, color = Kea.colors.dim, fontSize = 11.sp)
        }
        BigSide(away, Modifier.weight(1f), model)
    }
    if (e.sport != "soccer" && home.periods.isNotEmpty()) {
        listOf(home, away).forEach { s ->
            Line()
            Row(Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
                Text(s.short.ifEmpty { s.name }, Modifier.weight(1f), color = Kea.colors.text, maxLines = 1)
                s.periods.forEach { Cell(it, 24, color = Kea.colors.dim) }
                Cell(s.score, 36, bold = true)
            }
        }
    }
}

@Composable
private fun BigSide(s: Side, modifier: Modifier, model: AppModel) =
    Column(modifier.clickable(s.id.isNotEmpty()) { model.open(Screen.TeamPage(s.id)) }, Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
        Logo(s.logo, s.name, 60.dp)
        Text(s.name, color = Kea.colors.text, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center, fontSize = 14.sp)
        if (s.record.isNotEmpty()) Text(s.record, color = Kea.colors.dim, fontSize = 12.sp)
    }

private val SIGNS = mapOf("goal" to "⚽", "cancelled_goal" to "⚽ ✕", "own_goal" to "⚽ OG", "penalty" to "⚽ P", "missed_penalty" to "✕ P", "yellow" to "🟨", "red" to "🟥", "sub" to "⇄")

private class PlayLine(val clock: String, val kind: String, val home: Boolean, val text: String)

private fun LazyListScope.timeline(e: Event, d: Details?) {
    val plays = d?.plays?.map { PlayLine(it.clock, it.kind, it.home, listOf(it.text, it.score).filter(String::isNotEmpty).joinToString("  ")) }?.ifEmpty { null }
        ?: e.incidents.map { PlayLine(it.clock, it.kind, it.home, if (it.kind == "cancelled_goal") "Goal cancelled: ${it.player}" else it.player) }
    if (plays.isEmpty()) return
    item { Heading("Timeline") }
    item {
        Card(Modifier) {
            plays.forEach { p ->
                Row(Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 7.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
                    val clock = @Composable { Text(p.clock, Modifier.width(46.dp), color = Kea.colors.dim, fontSize = 12.sp, textAlign = if (p.home) null else TextAlign.End) }
                    val sign = @Composable { Text(SIGNS[p.kind] ?: "•", color = Kea.colors.text) }
                    if (p.home) {
                        clock()
                        sign()
                    }
                    Text(p.text, Modifier.weight(1f), color = Kea.colors.text, fontSize = 14.sp, textAlign = if (p.home) null else TextAlign.End)
                    if (!p.home) {
                        sign()
                        clock()
                    }
                }
            }
        }
    }
}

private fun LazyListScope.stats(e: Event, d: Details) {
    if (d.stats.isNotEmpty()) {
        item { Heading("Statistics") }
        item {
            Card {
                d.stats.forEach { s ->
                    Column(Modifier.padding(horizontal = 14.dp, vertical = 7.dp), Arrangement.spacedBy(4.dp)) {
                        Row {
                            Text(s.home, Modifier.weight(1f), color = Kea.colors.text, fontWeight = FontWeight.SemiBold)
                            Text(s.name, color = Kea.colors.dim, fontSize = 13.sp)
                            Text(s.away, Modifier.weight(1f), color = Kea.colors.text, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.End)
                        }
                        val number = { t: String -> Regex("[0-9.]+").find(t)?.value?.toFloatOrNull() ?: 0f }
                        val (h, a) = number(s.home) to number(s.away)
                        if (h + a > 0) {
                            Row(Modifier.fillMaxWidth().height(5.dp).clip(RoundedCornerShape(3.dp))) {
                                if (h > 0) Box(Modifier.weight(h).fillMaxSize().background(Kea.colors.accent))
                                if (a > 0) Box(Modifier.weight(a).fillMaxSize().background(Kea.colors.line))
                            }
                        }
                    }
                }
            }
        }
    }
    d.lineups.forEach { u ->
        item { Heading("${(if (u.home) e.home else e.away)?.name.orEmpty()}  ${u.formation}") }
        item {
            Card(Modifier) {
                (u.starters + u.bench).forEachIndexed { i, p ->
                    if (i == u.starters.size) Text("Substitutes", Modifier.padding(14.dp), color = Kea.colors.dim, fontSize = 13.sp)
                    Row(Modifier.padding(horizontal = 14.dp, vertical = 6.dp)) {
                        Text(p.number, Modifier.width(32.dp), color = Kea.colors.dim)
                        Text(p.name + if (p.changed) " ⇄" else "", Modifier.weight(1f), color = Kea.colors.text)
                        Text(p.position, color = Kea.colors.dim, fontSize = 13.sp)
                    }
                }
            }
        }
    }
}

// ----- Settings -----

private class Toggle(val name: String, val text: String, val get: (Settings) -> Boolean, val set: (Settings, Boolean) -> Settings)

private val REMINDER =
    Toggle("Before the start", "A reminder before each game, race or round", { it.reminder }, { s, on -> s.copy(reminder = on) })

private val TOGGLES = listOf(
    REMINDER,
    Toggle("Start", "Game, race or golf round started", { it.start }, { s, on -> s.copy(start = on) }),
    Toggle("Goals and points", "Not for basketball: there are too many", { it.score }, { s, on -> s.copy(score = on) }),
    Toggle("Half-time and periods", "End of a half, quarter, set or golf round", { it.period }, { s, on -> s.copy(period = on) }),
    Toggle("Red cards", "Soccer", { it.redCard }, { s, on -> s.copy(redCard = on) }),
    Toggle("New leader", "Golf tournaments and races", { it.leader }, { s, on -> s.copy(leader = on) }),
    Toggle("Final result", "Game, race or tournament finished", { it.end }, { s, on -> s.copy(end = on) }),
    Toggle("Time changes", "New start time, postponed or cancelled", { it.change }, { s, on -> s.copy(change = on) }),
    Toggle("Qualifying", "Also send the notifications above for qualifying", { it.qualifying }, { s, on -> s.copy(qualifying = on) }),
    Toggle("Practice", "Also send the notifications above for practice", { it.practice }, { s, on -> s.copy(practice = on) }),
)

/** "30 min ▾": how long before the start the reminder comes. Without the reminder, it has no use. */
@Composable
private fun ReminderTime(minutes: Int, enabled: Boolean, pick: (Int) -> Unit) = Box {
    var open by remember { mutableStateOf(false) }
    val name = { m: Int -> if (m % 60 != 0) "$m min" else "${m / 60} h" }
    Text(
        "${name(minutes)} ▾",
        Modifier.clip(CircleShape).background(Kea.colors.chip)
            .clickable(enabled, onClickLabel = "Change the time of the reminder", role = Role.DropdownList) { open = true }
            .padding(horizontal = 12.dp, vertical = 7.dp),
        color = if (enabled) Kea.colors.text else Kea.colors.dim,
        fontSize = 13.sp,
        fontWeight = FontWeight.Medium,
        maxLines = 1,
    )
    DropdownMenu(open, { open = false }) {
        listOf(5, 10, 15, 30, 60, 120).forEach { m ->
            DropdownMenuItem(
                { Text("${name(m)} before the start", color = if (m == minutes) Kea.colors.accent else Kea.colors.text) },
                {
                    open = false
                    pick(m)
                },
            )
        }
    }
}

@SuppressLint("BatteryLife") // a private app; goals must also come while the phone sleeps
@Composable
fun SettingsScreen(state: LocalState, model: AppModel) {
    val context = LocalContext.current
    TopBar(model, listOf("Settings" to 0), 0)
    val update by model.updates.state.collectAsStateWithLifecycle()
    val s = state.settings
    Page {
        item { Heading("Notifications") }
        item {
            Card {
                TOGGLES.forEachIndexed { i, t ->
                    if (i > 0) Line()
                    Row(Modifier.padding(horizontal = 14.dp, vertical = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(t.name, color = Kea.colors.text)
                            Text(t.text, color = Kea.colors.dim, fontSize = 13.sp)
                        }
                        // The time is only for this reminder, so it is in its row.
                        if (t === REMINDER) ReminderTime(s.reminderMinutes, s.reminder) { model.settings(s.copy(reminderMinutes = it)) }
                        Switch(t.get(s), { on -> model.settings(t.set(s, on)) })
                    }
                }
            }
        }
        item { Heading("This phone") }
        item {
            Card(Modifier.padding(bottom = 4.dp)) {
                val power = context.getSystemService(PowerManager::class.java)
                TextButton({ context.startActivity(Intent(ACTION_APP_NOTIFICATION_SETTINGS).putExtra(EXTRA_APP_PACKAGE, context.packageName)) }) {
                    Text("Sounds of the notification types")
                }
                if (Notifier.showsLive(context)) {
                    val channel = Intent(ACTION_CHANNEL_NOTIFICATION_SETTINGS).putExtra(EXTRA_APP_PACKAGE, context.packageName)
                    TextButton({ context.startActivity(channel.putExtra(EXTRA_CHANNEL_ID, Notifier.LIVE)) }) {
                        Text("Hide the notification \"Live connection\"")
                    }
                }
                if (!power.isIgnoringBatteryOptimizations(context.packageName)) {
                    TextButton({ context.startActivity(Intent(ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, "package:${context.packageName}".toUri())) }) {
                        Text("Allow live scores while the phone sleeps")
                    }
                }
                val release = update.release
                TextButton(model.updates::checkNow) {
                    Text(if (release != null) "Update to ${release.versionName}" else "Check for a new version of the app")
                }
                val updateText = when {
                    update.checking -> "Checking…"
                    update.progress != null -> "Downloading…"
                    update.error != null -> update.error
                    update.upToDate -> "This is the newest version."
                    else -> null
                }
                val alarms = context.getSystemService(AlarmManager::class.java)
                val exact = android.os.Build.VERSION.SDK_INT < 31 || alarms.canScheduleExactAlarms()
                val next = Planner().next(state, System.currentTimeMillis())
                val facts = listOfNotNull(
                    updateText,
                    "Server: ${state.server}",
                    if (state.lastSync > 0) "Last sync: ${shortDay(local(state.lastSync).toLocalDate())}, ${clock(state.lastSync)}" else "No sync yet",
                    next?.let { "Next alarm: ${shortDay(local(it).toLocalDate())}, ${clock(it)}" + if (exact) "" else " (not exact)" },
                    "Version ${BuildConfig.VERSION_NAME} (${BuildConfig.GIT_COMMIT}, ${BuildConfig.BUILT_AT.take(10)})",
                )
                facts.forEach { Text(it, Modifier.padding(horizontal = 12.dp, vertical = 4.dp), color = Kea.colors.dim, fontSize = 13.sp) }
            }
        }
    }
}
