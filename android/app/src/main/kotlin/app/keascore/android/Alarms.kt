package app.keascore.android

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log
import kotlinx.coroutines.launch

/** One alarm for the next reminder or start. The next one is set when it fires. */
object Alarms {
    fun set(context: Context, at: Long?) {
        val manager = context.getSystemService(AlarmManager::class.java)
        val intent = Intent(context, AlarmReceiver::class.java)
        val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        val pending = PendingIntent.getBroadcast(context, 0, intent, flags)
        if (at == null) {
            manager.cancel(pending)
        } else if (Build.VERSION.SDK_INT < 31 || manager.canScheduleExactAlarms()) {
            manager.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pending)
        } else {
            manager.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pending)
        }
    }
}

class AlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = wake(context)
}

/** Alarms are gone after a restart of the phone, and wrong after a change of the clock. */
class SystemReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = wake(context)
}

private fun BroadcastReceiver.wake(context: Context) {
    val app = context.applicationContext as KeaScoreApp
    val result = goAsync()
    app.scope.launch {
        try {
            app.repo.wake()
        } catch (e: Exception) {
            Log.w(Repo.TAG, "The alarm failed", e)
        } finally {
            result.finish()
        }
    }
}
