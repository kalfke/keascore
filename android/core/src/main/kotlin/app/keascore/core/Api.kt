package app.keascore.core

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/** The server answered with an error. No answer at all is an [IOException]. */
class ApiException(val code: Int, message: String) : Exception(message)

/** No answer from the server, with a text for the user. */
class OfflineException(cause: IOException) : IOException("The server does not answer.", cause)

/** The HTTP API of the server (src/api.rs). */
class Api(serverUrl: String, private val http: OkHttpClient = client) : AppReleases {
    private val base: HttpUrl = requireNotNull(parseServer(serverUrl)) { "This is not a web address." }

    suspend fun catalog(): Catalog = get("leagues")

    suspend fun day(from: Long, to: Long, date: String): DayAnswer =
        get("day", "from" to "$from", "to" to "$to", "date" to date)

    suspend fun event(id: String): EventAnswer = get("event", "id" to id)

    suspend fun details(id: String): DetailsAnswer = get("details", "id" to id)

    suspend fun league(id: String): LeagueAnswer = get("league", "id" to id)

    suspend fun leaders(id: String): LeadersAnswer = get("leaders", "id" to id)

    suspend fun playoffs(id: String): PlayoffsAnswer = get("playoffs", "id" to id)

    suspend fun team(id: String): TeamAnswer = get("team", "id" to id)

    suspend fun eventTables(id: String): TeamTable = get("event/tables", "id" to id)

    suspend fun teamTables(id: String): TeamTablesAnswer = get("team/tables", "id" to id)

    suspend fun teamStats(id: String): TeamStatsAnswer = get("team/stats", "id" to id)

    suspend fun search(q: String): SearchAnswer = get("search", "q" to q)

    override suspend fun latestApp(): AppRelease? = try {
        get<AppRelease>("android")
    } catch (e: ApiException) {
        if (e.code == 404) null else throw e // no app on this server
    } catch (e: IOException) {
        throw OfflineException(e)
    }

    override suspend fun downloadApp(to: File, onBytes: (Long) -> Unit) = coroutineScope {
        val call = http.newCall(Request.Builder().url(base.newBuilder().addPathSegment("keascore.apk").build()).build())
        // A cancel must also stop a read that waits for the network.
        val watch = launch(start = CoroutineStart.UNDISPATCHED) {
            try {
                awaitCancellation()
            } finally {
                call.cancel()
            }
        }

        // Only for the network: a full disk is another error.
        fun <T> network(block: () -> T): T = try {
            block()
        } catch (e: IOException) {
            ensureActive() // the cancel closed the connection
            throw OfflineException(e)
        }
        try {
            withContext(Dispatchers.IO) {
                network { call.execute() }.use { r ->
                    if (!r.isSuccessful) throw ApiException(r.code, "The server answered with error ${r.code}.")
                    to.outputStream().use { out ->
                        val input = r.body.byteStream()
                        val buffer = ByteArray(64 * 1024)
                        var total = 0L
                        while (true) {
                            val n = network { input.read(buffer) }
                            if (n < 0) break
                            out.write(buffer, 0, n)
                            total += n
                            onBytes(total)
                        }
                    }
                }
            }
        } finally {
            watch.cancel()
        }
    }

    /** [waitSeconds]: how long the server holds the answer when there is no news. */
    suspend fun sync(since: Long, rev: Long, waitSeconds: Int = 0): SyncAnswer =
        get("sync", "since" to "$since", "rev" to "$rev", "wait" to "$waitSeconds")

    suspend fun follow(f: Follow, on: Boolean): Me {
        val fields = KeaJson.encodeToJsonElement(Follow.serializer(), f) as JsonObject
        return put(
            "follow",
            buildJsonObject {
                fields.forEach { (k, v) -> put(k, v) }
                put("on", JsonPrimitive(on))
            }.toString(),
        )
    }

    suspend fun settings(s: Settings): Me = put("settings", KeaJson.encodeToString(Settings.serializer(), s))

    fun logoUrl(url: String, dark: Boolean): HttpUrl = base.newBuilder().addPathSegment("logo")
        .addQueryParameter("u", url).apply { if (dark) addQueryParameter("dark", "1") }.build()

    private suspend inline fun <reified T> get(path: String, vararg query: Pair<String, String>): T {
        val url = base.newBuilder().addPathSegments("api/v1/$path")
        query.forEach { (k, v) -> url.addQueryParameter(k, v) }
        return read(Request.Builder().url(url.build()).build())
    }

    private suspend inline fun <reified T> put(path: String, json: String): T {
        val url = base.newBuilder().addPathSegments("api/v1/$path").build()
        return read(Request.Builder().url(url).put(json.toRequestBody("application/json".toMediaType())).build())
    }

    private suspend inline fun <reified T> read(request: Request): T {
        val (code, body) = send(request)
        if (code !in 200..299) throw ApiException(code, "The server answered with error $code.")
        // A login page of a proxy is also "200".
        return try {
            withContext(Dispatchers.Default) { KeaJson.decodeFromString<T>(body) }
        } catch (e: IllegalArgumentException) {
            throw ApiException(code, "This is not a KeaScore server.")
        }
    }

    private suspend fun send(request: Request): Pair<Int, String> = suspendCancellableCoroutine { cont ->
        val call = http.newCall(request)
        cont.invokeOnCancellation { call.cancel() }
        call.enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) = cont.resumeWithException(e)

            override fun onResponse(call: Call, response: Response) {
                val answer = runCatching { response.use { it.code to it.body.string() } }
                answer.fold({ cont.resume(it) }, { cont.resumeWithException(it) })
            }
        })
    }

    companion object {
        /** The read timeout is longer than the 50 s that the server can wait. */
        val client: OkHttpClient = OkHttpClient.Builder()
            .connectTimeout(10, TimeUnit.SECONDS)
            .readTimeout(70, TimeUnit.SECONDS)
            .build()

        /** `keascore.example.org` is also good: https is the default. */
        fun parseServer(text: String): HttpUrl? {
            val t = text.trim().trimEnd('/')
            if (t.isEmpty() || t.any(Char::isWhitespace)) return null
            return (if ("://" in t) t else "https://$t").toHttpUrlOrNull()
        }
    }
}
