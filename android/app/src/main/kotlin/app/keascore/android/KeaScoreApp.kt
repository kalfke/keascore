package app.keascore.android

import android.app.Application
import androidx.core.content.edit
import app.keascore.core.AppUpdater
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import java.io.File

class KeaScoreApp : Application() {
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    lateinit var repo: Repo
        private set
    lateinit var updates: AppUpdater
        private set

    override fun onCreate() {
        super.onCreate()
        Notifier.createChannels(this)
        repo = Repo(this)
        val prefs = getSharedPreferences("updates", MODE_PRIVATE)
        updates = AppUpdater(
            scope, BuildConfig.VERSION_CODE, File(cacheDir, "updates"), source = { repo.api },
            skipped = { prefs.getInt("skipped", 0) }, setSkipped = { prefs.edit { putInt("skipped", it) } },
        )
        SyncWorker.start(this)
        scope.launch { repo.wake() }
    }
}

val android.content.Context.repo: Repo get() = (applicationContext as KeaScoreApp).repo
