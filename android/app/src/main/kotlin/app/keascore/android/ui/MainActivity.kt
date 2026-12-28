package app.keascore.android.ui

import android.Manifest
import android.app.Application
import android.content.Intent
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.filled.DateRange
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import app.keascore.android.BuildConfig
import app.keascore.android.KeaScoreApp
import app.keascore.android.repo
import app.keascore.core.Api
import app.keascore.core.ApiException
import app.keascore.core.Follow
import app.keascore.core.Settings
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import java.io.IOException
import java.net.UnknownServiceException

sealed interface Screen {
    data object Matches : Screen
    data object Favorites : Screen
    data object Competitions : Screen
    data object Settings : Screen
    data class EventPage(val id: String) : Screen
    data class LeaguePage(val id: String) : Screen
    data class TeamPage(val id: String) : Screen
    data class Search(val text: String) : Screen
}

class AppModel(app: Application) : AndroidViewModel(app) {
    val repo = app.repo
    val updates = (app as KeaScoreApp).updates
    val stack = mutableStateListOf<Screen>(Screen.Favorites)
    val message = MutableStateFlow<String?>(null)

    fun open(s: Screen) {
        val root = s is Screen.Matches || s is Screen.Favorites || s is Screen.Competitions || s is Screen.Settings
        if (root) stack.clear()
        if (stack.lastOrNull() != s) stack.add(s)
    }

    fun back() {
        if (stack.size > 1) stack.removeAt(stack.lastIndex) else open(Screen.Favorites)
    }

    fun follow(f: Follow, on: Boolean) = run { repo.follow(f, on) }
    fun settings(s: Settings) = run { repo.settings(s) }
    fun sync() = run(quiet = true) { repo.sync() }

    fun run(quiet: Boolean = false, action: suspend () -> Unit) = viewModelScope.launch {
        problem(action)?.let { if (!quiet) message.value = it }
    }

    /** The text of the error for the user, or null. */
    suspend fun problem(action: suspend () -> Unit): String? = try {
        action()
        null
    } catch (e: CancellationException) {
        throw e
    } catch (_: UnknownServiceException) {
        "Android needs an https address for the server."
    } catch (_: IOException) {
        "The server does not answer. Is the phone in the home network or on the VPN?"
    } catch (e: ApiException) {
        e.message
    } catch (e: IllegalArgumentException) {
        e.message
    }
}

class MainActivity : ComponentActivity() {
    private val model: AppModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null) openFrom(intent)
        setContent { KeaScoreTheme { App(model) } }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        openFrom(intent)
    }

    override fun onStart() {
        super.onStart()
        model.sync()
    }

    private fun openFrom(intent: Intent) {
        intent.getStringExtra(EVENT)?.let { model.open(Screen.EventPage(it)) }
    }

    companion object {
        const val EVENT = "event"
    }
}

@Composable
private fun App(model: AppModel) {
    val state by model.repo.state.collectAsStateWithLifecycle()
    if (state.server.isEmpty()) {
        Connect(model)
        return
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    LaunchedEffect(Unit) { if (Build.VERSION.SDK_INT >= 33) ask.launch(Manifest.permission.POST_NOTIFICATIONS) }

    // Not in a debug build: it has another key, so the release APK cannot replace it.
    if (!BuildConfig.DEBUG) {
        LifecycleStartEffect(state.server) {
            model.updates.checkIfDue()
            onStopOrDispose { }
        }
    }
    AppUpdate(model.updates)

    val snackbar = remember { SnackbarHostState() }
    val message by model.message.collectAsStateWithLifecycle()
    LaunchedEffect(message) {
        message?.let { snackbar.showSnackbar(it) }
        model.message.value = null
    }
    val screen = model.stack.last()
    BackHandler(screen != Screen.Favorites) { model.back() }

    Box(Modifier.fillMaxSize().background(Kea.colors.page)) {
        Column(Modifier.fillMaxSize()) {
            when (screen) {
                Screen.Matches -> MatchesScreen(state, model)
                Screen.Favorites -> FavoritesScreen(state, model)
                Screen.Competitions -> CompetitionsScreen(state, model)
                Screen.Settings -> SettingsScreen(state, model)
                is Screen.EventPage -> EventScreen(state, model, screen.id)
                is Screen.LeaguePage -> LeagueScreen(state, model, screen.id)
                is Screen.TeamPage -> TeamScreen(state, model, screen.id)
                is Screen.Search -> SearchScreen(state, model, screen.text)
            }
        }
        Column(Modifier.align(Alignment.BottomCenter).navigationBarsPadding().imePadding(), horizontalAlignment = Alignment.CenterHorizontally) {
            SnackbarHost(snackbar)
            BottomBar(model)
        }
    }
}

/** The floating bar at the bottom. */
@Composable
private fun BottomBar(model: AppModel) {
    val tabs = listOf(
        Triple(Screen.Favorites, "Favorites", Icons.Default.Star),
        Triple(Screen.Matches, "Matches", Icons.AutoMirrored.Filled.List),
        Triple(Screen.Competitions, "Competitions", Icons.Default.DateRange),
        Triple(Screen.Settings, "Settings", Icons.Default.Settings),
    )
    Row(Modifier.padding(horizontal = 10.dp, vertical = 8.dp).shadow(8.dp, CircleShape).clip(CircleShape).background(Kea.colors.nav).fillMaxWidth()) {
        tabs.forEach { (screen, name, icon) ->
            val on = model.stack.first() == screen
            val color = if (on) Kea.colors.accent else Kea.colors.dim
            Column(
                Modifier.weight(1f).clip(CircleShape).background(if (on) Kea.colors.navOn else Color.Transparent)
                    .clickable { model.open(screen) }.padding(vertical = 7.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(icon, null, Modifier.size(22.dp), tint = color)
                Text(name, color = color, fontSize = 11.sp, fontWeight = FontWeight.Medium, maxLines = 1)
            }
        }
    }
}

/** The colored top: search, and the tabs of the screen. */
@Composable
fun TopBar(model: AppModel, tabs: List<Pair<String, Int>>, selected: Int, onTab: (Int) -> Unit = {}) {
    Column(Modifier.fillMaxWidth().background(Kea.colors.head).statusBarsPadding()) {
        Row(Modifier.padding(horizontal = 6.dp, vertical = 5.dp), verticalAlignment = Alignment.CenterVertically) {
            if (model.stack.size > 1) {
                IconButton(model::back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back", tint = Color.White) }
            }
            SearchField(model, Modifier.weight(1f).padding(horizontal = 6.dp))
        }
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 6.dp)) {
            tabs.forEachIndexed { i, (name, live) ->
                Column(Modifier.clickable { onTab(i) }.padding(horizontal = 12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Row(Modifier.padding(vertical = 8.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
                        Text(name, color = if (i == selected) Color.White else Kea.colors.headDim, fontWeight = FontWeight.Medium)
                        if (live > 0) Text("$live", Modifier.background(Kea.colors.live, CircleShape).padding(horizontal = 6.dp), Color.White, fontSize = 11.sp)
                    }
                    Box(Modifier.background(if (i == selected) Color.White else Color.Transparent).padding(horizontal = 24.dp, vertical = 1.5.dp))
                }
            }
        }
    }
}

@Composable
private fun SearchField(model: AppModel, modifier: Modifier) {
    var text by rememberSaveable { mutableStateOf((model.stack.last() as? Screen.Search)?.text.orEmpty()) }
    Row(modifier.clip(CircleShape).background(Color.White).padding(horizontal = 12.dp, vertical = 9.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(Icons.Default.Search, null, Modifier.padding(end = 10.dp), tint = Color(0xFF222226))
        Box(Modifier.weight(1f)) {
            if (text.isEmpty()) Text("Search KeaScore", color = Color(0xFF6C6D7A))
            BasicTextField(
                text,
                { text = it },
                Modifier.fillMaxWidth(),
                singleLine = true,
                cursorBrush = SolidColor(Color(0xFF374DF5)),
                textStyle = TextStyle(color = Color(0xFF222226), fontSize = 16.sp),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = {
                    if (text.trim().length >= 2) {
                        if (model.stack.last() is Screen.Search) model.stack.removeAt(model.stack.lastIndex)
                        model.stack.add(Screen.Search(text.trim()))
                    }
                }),
            )
        }
    }
}

/** The first start: the address of the server. */
@Composable
private fun Connect(model: AppModel) {
    var address by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val connect = {
        busy = true
        model.run {
            error = model.problem { model.repo.connect(address) }
            busy = false
        }
        Unit
    }
    Column(
        Modifier.fillMaxSize().background(Kea.colors.page).imePadding().padding(28.dp),
        Arrangement.spacedBy(14.dp, Alignment.CenterVertically),
    ) {
        Text("KeaScore", color = Kea.colors.text, fontSize = 30.sp, fontWeight = FontWeight.Bold)
        Text("Write the address of your KeaScore server.", color = Kea.colors.dim)
        OutlinedTextField(
            address, { address = it }, Modifier.fillMaxWidth(), singleLine = true, isError = error != null,
            label = { Text("Server address") }, placeholder = { Text("keascore.example.org") }, supportingText = error?.let { { Text(it) } },
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Go), keyboardActions = KeyboardActions(onGo = { connect() }),
        )
        Button(connect, enabled = !busy && Api.parseServer(address) != null) { Text(if (busy) "Connecting…" else "Connect") }
    }
}
