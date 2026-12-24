package app.keascore.android

import android.app.Application
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

class KeaScoreApp : Application() {
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    lateinit var repo: Repo
        private set

    override fun onCreate() {
        super.onCreate()
        Notifier.createChannels(this)
        repo = Repo(this)
        SyncWorker.start(this)
        scope.launch { repo.wake() }
    }
}

val android.content.Context.repo: Repo get() = (applicationContext as KeaScoreApp).repo
