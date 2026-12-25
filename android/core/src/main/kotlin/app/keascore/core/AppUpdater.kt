package app.keascore.core

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import java.io.File
import java.io.IOException
import java.security.MessageDigest

/** The build information of the APK on the server (`GET /api/v1/android`). */
@Serializable
data class AppRelease(
    @SerialName("version_code") val versionCode: Int,
    @SerialName("version_name") val versionName: String,
    val commit: String,
    @SerialName("built_at") val builtAt: String,
    val size: Long,
    val sha256: String,
)

/** Where new versions of the app come from: the server. */
interface AppReleases {
    /** The app on the server, or null if it has none. */
    suspend fun latestApp(): AppRelease?

    /** Writes the APK to [to]; [onBytes] gets the number of bytes so far. */
    suspend fun downloadApp(to: File, onBytes: (Long) -> Unit)
}

data class UpdateState(
    /** A version newer than this app, or null. */
    val release: AppRelease? = null,
    /** The dialog about [release] is open. */
    val open: Boolean = false,
    val checking: Boolean = false,
    /** The last check found no newer version. */
    val upToDate: Boolean = false,
    /** 0 to 1 during a download, else null. */
    val progress: Float? = null,
    /** A complete APK that Android's installer must get now (then call [AppUpdater.installStarted]). */
    val ready: File? = null,
    val error: String? = null,
)

/**
 * Finds a newer version of the app on the server, asks the user, and downloads it.
 * Android's own installer does the rest: it asks the user, and accepts only an APK
 * signed with the key of the installed app.
 */
class AppUpdater(
    private val scope: CoroutineScope,
    /** The version code of this app. */
    private val installed: Int,
    /** A folder only for downloaded APKs. */
    private val dir: File,
    /** The server to ask, or null before the first connection. */
    private val source: () -> AppReleases?,
    /** The version that the user answered "Later" to. It is not offered again by itself. */
    private val skipped: () -> Int,
    private val setSkipped: (Int) -> Unit,
    private val now: () -> Long = System::currentTimeMillis,
) {
    private val _state = MutableStateFlow(UpdateState())
    val state: StateFlow<UpdateState> = _state.asStateFlow()

    private var checkJob: Job? = null
    private var downloadJob: Job? = null

    @Volatile private var lastCheck: Long? = null

    /** The check that runs now is one that the user asked for. */
    @Volatile private var byUser = false

    /** The app came to the front: checks, but not more than once an hour. Says nothing if that fails. */
    @Synchronized
    fun checkIfDue() {
        val last = lastCheck
        if (last == null || now() - last !in 0 until CHECK_INTERVAL) check(byUser = false)
    }

    /** The user asked for a check: opens the dialog also for a version answered with "Later". */
    fun checkNow() = check(byUser = true)

    @Synchronized
    private fun check(byUser: Boolean) {
        if (downloadJob?.isActive == true) {
            if (byUser) _state.update { it.copy(open = true) }
            return
        }
        val running = checkJob?.isActive == true
        this.byUser = byUser || (running && this.byUser)
        val server = source() ?: return
        if (byUser) _state.update { it.copy(checking = true, upToDate = false, error = null) }
        if (running) return
        checkJob = scope.launch {
            try {
                val release = newer(server)
                publish {
                    lastCheck = now()
                    it.copy(
                        release = release,
                        open = release != null && (this@AppUpdater.byUser || it.open || skipped() < release.versionCode),
                        checking = false,
                        upToDate = release == null,
                        error = null,
                    )
                }
            } catch (e: Exception) {
                val text = message(e)
                publish { it.copy(checking = false, error = if (this@AppUpdater.byUser) text else it.error) }
            }
        }
    }

    /** Downloads the newest version. The state then has [UpdateState.ready] or [UpdateState.error]. */
    @Synchronized
    fun download() {
        val before = downloadJob
        if (before?.isActive == true) return
        val server = source() ?: return
        // A check deletes files that it does not know: it must not run at the same time.
        val check = checkJob
        check?.cancel()
        _state.update { it.copy(open = true, checking = false, progress = 0f, error = null) }
        downloadJob = scope.launch {
            check?.join()
            before?.join() // cancelled, but it can still have the file open
            try {
                // The server can have a newer one since the check.
                val release = newer(server)
                if (release == null) {
                    publish { UpdateState(upToDate = true) }
                    return@launch
                }
                publish { it.copy(release = release) }
                val file = fetch(server, release)
                publish { it.copy(open = false, progress = null, ready = file) }
            } catch (e: Exception) {
                val text = message(e)
                publish { it.copy(progress = null, error = text) }
            }
        }
    }

    @Synchronized
    fun cancelDownload() {
        downloadJob?.cancel()
        _state.update { it.copy(open = false, progress = null, ready = null) }
    }

    /** The user does not want this version now. The Alerts screen still offers it. */
    fun later() {
        _state.value.release?.let { setSkipped(it.versionCode) }
        _state.update { it.copy(open = false, error = null) }
    }

    fun installStarted() = _state.update { it.copy(ready = null) }

    /** Android could not open the installer. */
    fun installFailed() = _state.update { it.copy(ready = null, open = true, error = "Android could not open the installer.") }

    /** Changes the state from a check or a download, but not after it was cancelled. */
    private fun CoroutineScope.publish(change: (UpdateState) -> UpdateState) = synchronized(this@AppUpdater) {
        ensureActive()
        _state.update(change)
    }

    private suspend fun newer(server: AppReleases): AppRelease? {
        val release = server.latestApp()?.takeIf { it.versionCode > installed }
        withContext(Dispatchers.IO) {
            // The APK of this version, after the update, or of one that is replaced on the server.
            dir.listFiles()?.filter { it.name != release?.fileName }?.forEach { it.delete() }
        }
        return release
    }

    private val AppRelease.fileName get() = "keascore-$versionCode.apk"

    private suspend fun fetch(server: AppReleases, release: AppRelease): File = withContext(Dispatchers.IO) {
        val file = File(dir, release.fileName)
        // Downloaded before, but not installed.
        if (file.isFile && sha256(file) == release.sha256.lowercase()) return@withContext file
        dir.mkdirs()
        val part = File(dir, release.fileName + ".part")
        try {
            server.downloadApp(part) { bytes ->
                if (bytes > release.size) throw IOException(DAMAGED)
                publish { it.copy(progress = bytes.toFloat() / release.size) }
            }
            if (sha256(part) != release.sha256.lowercase()) throw IOException(DAMAGED)
            if (!part.renameTo(file)) throw IOException("The file could not be saved.")
        } finally {
            part.delete()
        }
        file
    }

    private fun sha256(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buffer = ByteArray(64 * 1024)
            while (true) {
                val n = input.read(buffer)
                if (n < 0) break
                digest.update(buffer, 0, n)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }

    /** The text for the user. Other errors are bugs, or the end of the coroutine. */
    private fun message(e: Exception): String = when (e) {
        is IOException, is ApiException -> e.message ?: "The update failed."
        else -> throw e
    }

    private companion object {
        const val CHECK_INTERVAL = 60 * 60 * 1000L
        const val DAMAGED = "The download was not complete. Try again."
    }
}
