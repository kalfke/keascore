package app.keascore.android.ui

import android.content.Context
import android.content.Intent
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.keascore.android.BuildConfig
import app.keascore.core.AppUpdater
import java.io.File

/** The dialog about a new version of the app; opens Android's installer after the download. */
@Composable
fun AppUpdate(updates: AppUpdater) {
    val state by updates.state.collectAsStateWithLifecycle()
    val context = LocalContext.current
    LaunchedEffect(state.ready) {
        val apk = state.ready ?: return@LaunchedEffect
        try {
            openInstaller(context, apk)
            updates.installStarted()
        } catch (_: Exception) { // no installer, or not allowed on this device
            updates.installFailed()
        }
    }

    val release = state.release
    if (!state.open || release == null) return
    val c = Kea.colors
    val progress = state.progress
    val error = state.error
    AlertDialog(
        // A tap beside the dialog must not stop a download.
        onDismissRequest = { if (progress == null) updates.later() },
        containerColor = c.card,
        title = { Text("New version of KeaScore", color = c.text, fontWeight = FontWeight.Bold) },
        text = {
            Column {
                val size = "${(release.size + 500_000) / 1_000_000} MB"
                Text(
                    "Version ${release.versionName} (${release.builtAt.take(10)}, $size) is on your server. " +
                        "You have version ${BuildConfig.VERSION_NAME}.",
                    color = c.dim,
                )
                if (progress != null) {
                    LinearProgressIndicator(progress = { progress }, Modifier.fillMaxWidth().padding(top = 16.dp), color = c.accent)
                }
                if (error != null) Text(error, Modifier.padding(top = 16.dp), color = c.live)
            }
        },
        confirmButton = {
            if (progress == null) {
                TextButton(onClick = updates::download) {
                    Text(if (error == null) "Download and install" else "Try again", color = c.accent)
                }
            }
        },
        dismissButton = {
            TextButton(onClick = { if (progress == null) updates.later() else updates.cancelDownload() }) {
                Text(if (progress == null) "Later" else "Cancel", color = c.accent)
            }
        },
    )
}

/** Android asks the user to allow installs from this app (once), then to install the update. */
private fun openInstaller(context: Context, apk: File) {
    val uri = FileProvider.getUriForFile(context, "${BuildConfig.APPLICATION_ID}.files", apk)
    context.startActivity(
        Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, "application/vnd.android.package-archive")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
    )
}
