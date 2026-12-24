package app.keascore.android.ui

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.sp
import app.keascore.android.repo
import app.keascore.core.Api
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.Cache
import okhttp3.CacheControl
import okhttp3.HttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit

/** The logos come from the server, which keeps them. The phone keeps them too, also for offline use. */
private object Logos {
    private val memory = LruCache<String, Bitmap>(300)
    private var http: OkHttpClient? = null

    @Synchronized
    private fun client(context: Context) = http ?: Api.client.newBuilder()
        .cache(Cache(File(context.cacheDir, "logos"), 50L * 1024 * 1024)).build().also { http = it }

    fun ready(url: HttpUrl): Bitmap? = memory[url.toString()]

    suspend fun load(context: Context, url: HttpUrl): Bitmap? = withContext(Dispatchers.IO) {
        val request = Request.Builder().url(url).cacheControl(CacheControl.Builder().maxStale(365, TimeUnit.DAYS).build())
        try {
            client(context).newCall(request.build()).execute().use { r ->
                val bytes = if (r.isSuccessful) r.body.bytes() else return@withContext null
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.also { memory.put(url.toString(), it) }
            }
        } catch (_: IOException) {
            null
        }
    }
}

@Composable
fun Logo(url: String, name: String, size: Dp) {
    val context = LocalContext.current
    val address = if (url.isEmpty()) null else context.repo.api?.logoUrl(url, Kea.colors.dark)
    val bitmap = produceState(address?.let(Logos::ready), address) {
        if (address != null && value == null) value = Logos.load(context, address)
    }.value
    if (bitmap != null) {
        Image(bitmap.asImageBitmap(), contentDescription = null, Modifier.size(size))
    } else {
        Box(Modifier.size(size).background(Kea.colors.card2, CircleShape), Alignment.Center) {
            Text(name.take(1), color = Kea.colors.dim, fontSize = (size.value / 2.2f).sp, fontWeight = FontWeight.SemiBold, lineHeight = 1.sp)
        }
    }
}
