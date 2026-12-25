package app.keascore.core

import com.sun.net.httpserver.HttpServer
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.security.MessageDigest
import java.util.concurrent.CountDownLatch

class AppUpdaterTest {
    @get:Rule val tmp = TemporaryFolder()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    @After
    fun after() {
        scope.cancel()
    }

    private fun release(code: Int, apk: ByteArray) = AppRelease(
        code,
        "0.1.$code",
        "abc1234",
        "2026-12-24T10:00:00+00:00",
        apk.size.toLong(),
        MessageDigest.getInstance("SHA-256").digest(apk).joinToString("") { "%02x".format(it) },
    )

    private inner class Server : AppReleases {
        var apk = ByteArray(200_000) { it.toByte() }
        var release: AppRelease? = release(5, apk)
        var error: Exception? = null
        var checks = 0
        var downloads = 0

        /** A download waits for this after its first half. */
        var gate: CompletableDeferred<Unit>? = null
        var checkGate: CompletableDeferred<Unit>? = null

        override suspend fun latestApp(): AppRelease? {
            checks++
            checkGate?.await()
            error?.let { throw it }
            return release
        }

        override suspend fun downloadApp(to: File, onBytes: (Long) -> Unit) {
            downloads++
            val half = apk.size / 2
            to.writeBytes(apk.copyOf(half))
            onBytes(half.toLong())
            gate?.await()
            to.appendBytes(apk.copyOfRange(half, apk.size))
            onBytes(apk.size.toLong())
        }
    }

    private val server = Server()
    private var skipped = 0
    private var time = 1_000_000L
    private val dir by lazy { File(tmp.root, "updates") }
    private fun updater(installed: Int = 4) =
        AppUpdater(scope, installed, dir, { server }, { skipped }, { skipped = it }, { time })

    private fun AppUpdater.wait(what: (UpdateState) -> Boolean): UpdateState =
        runBlocking { withTimeout(5000) { state.first(what) } }

    @Test
    fun `a newer version is offered downloaded and given to the installer`() {
        val u = updater()
        u.checkIfDue()
        assertEquals("0.1.5", u.wait { it.open }.release?.versionName)
        server.gate = CompletableDeferred()
        u.download()
        u.wait { it.progress == 0.5f }
        u.download() // a second tap
        server.gate!!.complete(Unit)
        val done = u.wait { it.ready != null }
        assertArrayEquals(server.apk, done.ready!!.readBytes())
        assertFalse(done.open)
        assertNull(done.progress)
        assertEquals(listOf("keascore-5.apk"), dir.list()!!.toList())
        u.installStarted()
        assertNull(u.state.value.ready)

        u.download() // the user did not install it: the file is still good
        u.wait { it.ready != null }
        assertEquals(1, server.downloads)
    }

    @Test
    fun `the same or an older version is not offered`() {
        dir.mkdirs()
        File(dir, "keascore-5.apk").writeText("the APK of this version, after the update")
        for (installed in listOf(5, 6)) {
            val u = updater(installed)
            u.checkNow()
            val s = u.wait { it.upToDate }
            assertFalse(s.open)
            assertNull(s.release)
        }
        assertEquals("the old file is deleted", 0, dir.list()!!.size)
        server.release = null // a server with no app
        val u = updater()
        u.checkNow()
        u.wait { it.upToDate }
    }

    @Test
    fun `later is remembered for that version only`() {
        updater().run {
            checkIfDue()
            wait { it.open }
            later()
            assertFalse(state.value.open)
        }
        assertEquals(5, skipped)
        updater().run {
            checkIfDue()
            wait { it.release != null }
            assertFalse("not again by itself", state.value.open)
        }
        updater().run {
            checkNow()
            wait { it.open }
        } // the user asks
        server.release = release(6, server.apk)
        updater().run {
            checkIfDue()
            wait { it.open }
        }
    }

    @Test
    fun `it checks at most once an hour`() {
        val u = updater(installed = 5)
        fun check() {
            u.checkIfDue()
            Thread.sleep(60)
        }
        check()
        check()
        assertEquals(1, server.checks)
        time += 59 * 60_000
        check()
        assertEquals(1, server.checks)
        time += 2 * 60_000
        check()
        assertEquals(2, server.checks)
    }

    @Test
    fun `a failed check is shown only when the user asked`() {
        server.error = OfflineException(IOException("no network"))
        val u = updater()
        u.checkIfDue()
        Thread.sleep(60)
        assertEquals(UpdateState(), u.state.value)
        u.checkNow()
        assertEquals("The server does not answer.", u.wait { it.error != null }.error)
        server.error = null // it was not a check: no wait of an hour
        u.checkIfDue()
        u.wait { it.open }
    }

    @Test
    fun `a check by the user during an automatic one opens the dialog`() {
        skipped = 5
        server.checkGate = CompletableDeferred()
        val u = updater()
        u.checkIfDue()
        u.checkNow()
        u.wait { it.checking }
        server.checkGate!!.complete(Unit)
        assertTrue(u.wait { it.release != null }.open)
        assertEquals(1, server.checks)
    }

    @Test
    fun `a damaged download is not installed`() {
        val good = server.apk
        for (bad in listOf(good.copyOf(1000), good + 1, good.copyOf().also { it[7] = 99 })) {
            server.apk = bad
            val u = updater()
            u.checkNow()
            u.wait { it.open }
            u.download()
            val s = u.wait { it.error != null }
            assertEquals("The download was not complete. Try again.", s.error)
            assertTrue(s.open)
            assertNull(s.ready)
            assertEquals("nothing is left", 0, dir.list()!!.size)
        }
    }

    @Test
    fun `a cancelled download can start again`() {
        val u = updater()
        u.checkNow()
        u.wait { it.open }
        server.gate = CompletableDeferred()
        u.download()
        u.wait { it.progress == 0.5f }
        u.cancelDownload()
        assertFalse(u.state.value.open)
        server.gate = null
        u.download()
        assertArrayEquals(server.apk, u.wait { it.ready != null }.ready!!.readBytes())
    }

    // Bug: the check deleted all files but the finished APK, also the one that the download was writing.
    @Test
    fun `a check that still runs does not break a download`() {
        val u = updater()
        u.checkIfDue()
        u.wait { it.open }
        time += 2 * 3_600_000
        val slowCheck = CompletableDeferred<Unit>()
        server.checkGate = slowCheck
        u.checkIfDue()
        while (server.checks < 2) Thread.sleep(5)
        server.checkGate = null
        server.gate = CompletableDeferred()
        u.download()
        u.wait { it.progress == 0.5f }
        slowCheck.complete(Unit)
        Thread.sleep(100)
        server.gate!!.complete(Unit)
        val s = u.wait { it.ready != null || it.error != null }
        assertNull(s.error)
        assertArrayEquals(server.apk, s.ready!!.readBytes())
    }

    @Test
    fun `a good check removes an old error`() {
        val u = updater()
        server.error = OfflineException(IOException("no network"))
        u.checkNow()
        u.wait { it.error != null }
        server.error = null
        u.checkIfDue()
        assertNull(u.wait { it.open }.error)
    }

    // The HTTP side, against a local server with a path before /api/v1.
    @Test
    fun `the http client reads and downloads`() {
        val apk = server.apk
        val stall = CountDownLatch(1)
        var status = 200
        var slow = false
        val http = HttpServer.create(InetSocketAddress(InetAddress.getLoopbackAddress(), 0), 0)
        http.executor = java.util.concurrent.Executors.newCachedThreadPool()
        http.createContext("/notes/api/v1/android") { x ->
            val body = """{"version_code":5,"version_name":"0.1.5","commit":"c","built_at":"t","size":9,"sha256":"00","new_field":1}""".toByteArray()
            x.sendResponseHeaders(status, if (status == 200) body.size.toLong() else -1)
            if (status == 200) x.responseBody.write(body)
            x.close()
        }
        http.createContext("/notes/keascore.apk") { x ->
            x.sendResponseHeaders(200, apk.size.toLong())
            if (slow) {
                x.responseBody.write(apk, 0, 1000)
                x.responseBody.flush()
                stall.await()
            } else {
                x.responseBody.write(apk)
            }
            x.close()
        }
        http.start()
        try {
            val api = Api("http://127.0.0.1:${http.address.port}/notes")
            val file = tmp.newFile()
            runBlocking {
                assertEquals(AppRelease(5, "0.1.5", "c", "t", 9, "00"), api.latestApp())
                var last = 0L
                api.downloadApp(file) { last = it }
                assertArrayEquals(apk, file.readBytes())
                assertEquals(apk.size.toLong(), last)
                status = 404
                assertNull(api.latestApp())
                status = 503
                assertEquals(503, (runCatching { api.latestApp() }.exceptionOrNull() as ApiException).code)

                slow = true // a cancel must not wait for the read timeout of 60 s
                val started = CompletableDeferred<Unit>()
                val job = launch(Dispatchers.Default) { api.downloadApp(file) { started.complete(Unit) } }
                started.await()
                job.cancel()
                withTimeout(3000) { job.join() }
            }
        } finally {
            stall.countDown()
            http.stop(0)
        }
    }
}
