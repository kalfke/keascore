package app.keascore.android

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder
import android.os.PowerManager
import android.util.Log
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import app.keascore.core.Event
import app.keascore.core.LocalState
import app.keascore.core.Planner
import app.keascore.core.Status
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.io.IOException

/**
 * Stays connected to the server while a followed game runs. One request waits up to 50 s on
 * the server for news, so a goal comes at once, and the radio of the phone sleeps between.
 */
class LiveService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    @Volatile private var loop: Job? = null

    @Volatile private var lastStart = 0
    private var wakeLock: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Android wants the notification in the first seconds, also if there is nothing to do.
        val notification = Notifier.live(this, lines())
        ServiceCompat.startForeground(this, Notifier.LIVE_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        lastStart = startId
        if (loop?.isActive != true) loop = scope.launch { run() }
        return START_NOT_STICKY // the alarm or the next sync starts it again
    }

    private suspend fun run() {
        val lock = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "keascore:live")
            .apply { setReferenceCounted(false) }
        wakeLock = lock
        var pause = 30_000L
        while (active().isNotEmpty()) {
            lock.acquire(8 * LocalState.MINUTE) // again in each turn, so it cannot stay forever
            try {
                repo.sync(waitSeconds = 50)
                pause = 30_000L
                repo.wake()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.i(Repo.TAG, "No live scores: $e")
                try {
                    repo.announceWithoutServer()
                    repo.wake()
                } catch (full: IOException) {
                    Log.w(Repo.TAG, "The local copy was not saved", full)
                }
                delay(pause)
                pause = minOf(2 * pause, 5 * LocalState.MINUTE) // out of the home network, for example
            }
            if (Notifier.allowed(this)) update()
        }
        lock.release()
        // With the number, Android ignores this if a new start is on its way. Without it, a start
        // that comes at this moment would crash the app.
        loop = null // so that this new start makes a new loop
        stopSelf(lastStart)
    }

    @Suppress("MissingPermission") // the caller checks
    private fun update() = NotificationManagerCompat.from(this).notify(Notifier.LIVE_ID, Notifier.live(this, lines()))

    private fun active(): List<Event> = Planner().live(repo.state.value, System.currentTimeMillis())

    private fun lines(): List<String> = active().sortedBy { it.status != Status.LIVE }.map { e ->
        val (home, away) = e.home to e.away
        val text = when {
            home != null && away != null && home.score.isNotEmpty() ->
                "${home.name} ${home.score} - ${away.score} ${away.name}  ${e.clock}".trim()

            else -> "${e.title}  ${e.clock}".trim()
        }
        if (e.source.isEmpty()) text else "$text · ${e.source}"
    }

    override fun onDestroy() {
        scope.cancel()
        wakeLock?.takeIf { it.isHeld }?.release()
        super.onDestroy()
    }

    companion object {
        fun start(context: Context) = try {
            ContextCompat.startForegroundService(context, Intent(context, LiveService::class.java))
            Unit
        } catch (e: IllegalStateException) {
            // Android allows this only after an exact alarm or with the app open. The sync tries again.
            Log.w(Repo.TAG, "Android refused the live connection: $e")
        }
    }
}
