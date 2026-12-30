package app.keascore.android

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import app.keascore.android.ui.MainActivity
import app.keascore.core.Notice

/** One channel for each type of event, so Android can also set the sound of each type. */
object Notifier {
    const val LIVE = "live"
    const val LIVE_ID = 1

    private val CHANNELS = listOf(
        "reminder" to "Before the start",
        "start" to "Start",
        "score" to "Goals and points",
        "period" to "Half-time and periods",
        "red_card" to "Red cards",
        "leader" to "New leader",
        "end" to "Final result",
        "change" to "Time changes",
    )

    fun createChannels(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java)
        val channels = CHANNELS.map { (id, name) -> NotificationChannel(id, name, NotificationManager.IMPORTANCE_HIGH) }
        val live = NotificationChannel(LIVE, "Live connection", NotificationManager.IMPORTANCE_LOW)
        live.description = "Silent, while a game that you follow runs. It shows the score if \"Goals and points\" is on in the app."
        manager.createNotificationChannels(channels + live)
    }

    fun allowed(context: Context) = NotificationManagerCompat.from(context).areNotificationsEnabled()

    /** Only the user can hide it: Android does not let the app do this while the service runs. */
    fun showsLive(context: Context) = context.getSystemService(NotificationManager::class.java)
        .getNotificationChannel(LIVE)?.importance != NotificationManager.IMPORTANCE_NONE

    fun show(context: Context, n: Notice) {
        if (Build.VERSION.SDK_INT >= 33 &&
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        val channel = n.kind.takeIf { k -> CHANNELS.any { it.first == k } } ?: "change"
        val notification = NotificationCompat.Builder(context, channel)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(ACCENT)
            .setContentTitle(n.title)
            .setContentText(n.text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(n.text))
            .setWhen(n.at)
            .setShowWhen(true)
            .setAutoCancel(true)
            .setContentIntent(open(context, n.event))
            .build()
        // A new score replaces the old score of the same game; the types stay apart.
        NotificationManagerCompat.from(context).notify("${n.event}/${n.kind}", 0, notification)
    }

    fun live(context: Context, lines: List<String>): Notification = NotificationCompat.Builder(context, LIVE)
        .setSmallIcon(R.drawable.ic_notification)
        .setColor(ACCENT)
        .setContentTitle(lines.firstOrNull() ?: "Waiting for news")
        .setContentText(lines.drop(1).joinToString(" · "))
        .setStyle(NotificationCompat.InboxStyle().also { style -> lines.drop(1).take(6).forEach(style::addLine) })
        .setOngoing(true)
        .setSilent(true)
        .setShowWhen(false)
        .setContentIntent(open(context, null))
        .build()

    private fun open(context: Context, event: String?): PendingIntent {
        val intent = Intent(context, MainActivity::class.java).putExtra(MainActivity.EVENT, event)
        val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        return PendingIntent.getActivity(context, event.hashCode(), intent, flags)
    }

    private const val ACCENT = 0xFF374DF5.toInt()
}
