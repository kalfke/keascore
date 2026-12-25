package app.keascore.android

import android.content.Context
import android.util.AtomicFile
import android.util.Log
import app.keascore.core.Api
import app.keascore.core.ApiException
import app.keascore.core.Follow
import app.keascore.core.KeaJson
import app.keascore.core.LocalState
import app.keascore.core.Me
import app.keascore.core.Notice
import app.keascore.core.Planner
import app.keascore.core.Settings
import app.keascore.core.Status
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException

/** The local copy (one small JSON file), and the sync with the server. */
class Repo(private val context: Context) {
    private val file = AtomicFile(File(context.filesDir, "state.json"))
    private val lock = Mutex()
    private var catalogRead = false
    private val _state = MutableStateFlow(load())
    val state: StateFlow<LocalState> = _state.asStateFlow()

    val api: Api? get() = _state.value.server.takeIf { it.isNotEmpty() }?.let { runCatching { Api(it) }.getOrNull() }

    private fun load(): LocalState = try {
        KeaJson.decodeFromString(LocalState.serializer(), file.readFully().decodeToString())
    } catch (_: IOException) {
        LocalState() // the first start
    } catch (e: IllegalArgumentException) {
        Log.w(TAG, "The local copy is damaged. It comes again from the server.", e)
        LocalState()
    }

    private suspend fun save(s: LocalState) = withContext(Dispatchers.IO) {
        val out = file.startWrite()
        try {
            out.write(KeaJson.encodeToString(LocalState.serializer(), s).encodeToByteArray())
            file.finishWrite(out)
        } catch (e: IOException) {
            file.failWrite(out)
            throw e
        }
        _state.value = s
    }

    /** Checks the address before it replaces the old one. */
    suspend fun connect(address: String) {
        val url = requireNotNull(Api.parseServer(address)) { "This is not a web address." }.toString()
        val catalog = Api(url).catalog()
        lock.withLock { save(LocalState(server = url, catalog = catalog, handledUntil = System.currentTimeMillis())) }
        sync()
    }

    /** Gets the news, and shows their notifications. [waitSeconds]: wait on the server for news. */
    suspend fun sync(waitSeconds: Int = 0) {
        val before = _state.value
        val api = api ?: return
        val answer = api.sync(before.seq, before.rev, waitSeconds)
        // The leagues change only with a new server or app: one time after each start is enough.
        val catalog = try {
            if (answer.full || !catalogRead) api.catalog() else null
        } catch (_: IOException) {
            null // the old one is good
        } catch (_: ApiException) {
            null
        }
        lock.withLock {
            val old = _state.value
            // Another sync was faster, or the user changed the server.
            if (old.server != before.server || old.seq != before.seq || old.rev != before.rev) return@withLock
            // Every 50 s during a game: the file has all of it already.
            if (catalog != null) catalogRead = true
            if (!answer.full && answer.seq == old.seq && (catalog == null || catalog == old.catalog)) {
                _state.value = old.copy(lastSync = System.currentTimeMillis())
                return@withLock
            }
            val now = System.currentTimeMillis()
            val new = old.with(answer, now).let { if (catalog != null) it.copy(catalog = catalog) else it }
            val planner = Planner()
            // The settings can also change on the web page.
            val notices = planner.notices(new, answer.moments, now) + planner.overdue(old, new, now)
            // First save, then show: a crash between the two must not repeat all notifications.
            save(planner.remember(new, notices, now))
            show(notices)
        }
        plan()
    }

    /** Shows what is due by the clock, then sets the next alarm. */
    suspend fun wake() {
        lock.withLock {
            val s = _state.value
            if (s.server.isEmpty()) return
            val now = System.currentTimeMillis()
            val planner = Planner()
            val due = planner.due(s, now)
            if (planner.hasPassed(s, now) || now - s.handledUntil > LocalState.MINUTE) {
                save(planner.remember(s, due, now).copy(handledUntil = now))
            }
            show(due)
        }
        plan()
    }

    /** The server does not answer, but games must have started: say so. */
    suspend fun announceWithoutServer() = lock.withLock {
        val s = _state.value
        val now = System.currentTimeMillis()
        val planner = Planner()
        val late = planner.live(s, now).filter { it.status == Status.SCHEDULED && it.start <= now }
        val notices = if (s.settings.start) late.mapNotNull { planner.plannedStart(s, it, it.start) } else emptyList()
        if (notices.isNotEmpty()) {
            save(planner.remember(s, notices, now))
            show(notices)
        }
    }

    private fun show(notices: List<Notice>) = notices.forEach { Notifier.show(context, it) }

    private fun plan() {
        val now = System.currentTimeMillis()
        val planner = Planner()
        Alarms.set(context, planner.next(_state.value, now))
        if (planner.live(_state.value, now).isNotEmpty()) LiveService.start(context)
    }

    suspend fun follow(f: Follow, on: Boolean) = change { it.follow(f, on) }

    suspend fun settings(s: Settings) = change { it.settings(s) }

    /** The server keeps the follows and settings, so that the web app has the same ones. */
    private suspend fun change(action: suspend (Api) -> Me) {
        val me = action(api ?: return)
        lock.withLock {
            val old = _state.value
            val new = old.copy(follows = me.follows, settings = me.settings)
            save(new)
            show(Planner().overdue(old, new, System.currentTimeMillis()))
        }
        sync()
    }

    companion object {
        const val TAG = "KeaScore"
    }
}
