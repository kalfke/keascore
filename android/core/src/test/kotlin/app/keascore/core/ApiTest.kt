package app.keascore.core

import kotlinx.coroutines.runBlocking
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

class ApiTest {
    private val server = MockWebServer().apply { start() }
    private val api = Api(server.url("/scores").toString())

    @After fun after() = server.shutdown()

    private fun answer(body: String, code: Int = 200) = server.enqueue(MockResponse().setResponseCode(code).setBody(body))

    @Test
    fun `a sync keeps the path of the server and reads the news`() = runBlocking {
        answer(
            """{"seq":7,"rev":2,"full":false,"events":[{"id":"espn:1","status":"live","tbd":null,"new_field":1}],
            "moments":[{"seq":7,"event":"espn:1","kind":"score","title":"Goal!","text":"1 - 0","at":5}],"follows":[],"settings":{"score":false}}""",
        )
        val a = api.sync(5, 2, 50)
        assertEquals("/scores/api/v1/sync?since=5&rev=2&wait=50", server.takeRequest().path)
        assertEquals(Status.LIVE, a.events.single().status)
        assertEquals("Goal!", a.moments.single().title)
        assertFalse(a.settings.score)
        assertEquals("a missing setting has its default", 30, a.settings.reminderMinutes)
    }

    @Test
    fun `a follow sends all its fields`() = runBlocking {
        answer("""{"follows":[{"kind":"team","id":"soccer:363","notify":false}]}""")
        val me = api.follow(Follow("team", "soccer:363", "Chelsea", notify = false), on = true)
        val sent = server.takeRequest()
        assertEquals("PUT", sent.method)
        val body = sent.body.readUtf8()
        assertTrue(body, body.contains("\"on\":true") && body.contains("\"notify\":false"))
        assertFalse(me.follows.single().notify)
    }

    @Test
    fun `details and tables`() = runBlocking {
        answer(
            """{"details":{"stats":[{"name":"Fouls","home":"4","away":"2"}],"lineups":[{"home":true,"formation":"4-3-3",
            "starters":[{"name":"A","number":"1","position":"G","changed":false}],"bench":[]}],"plays":[{"clock":"7'","kind":"goal"}],"attendance":"9"}}""",
        )
        assertEquals("4-3-3", api.details("espn:1").details!!.lineups.single().formation)
        answer("""{"details":null}""")
        assertNull(api.details("espn:2").details)
        answer("""{"league":{},"events":[],"tables":[{"name":"T","columns":["P"],"rows":[{"id":"x","name":"N","logo":"","values":["3"],"color":""}]}]}""")
        assertEquals(listOf("3"), api.league("soccer/eng.1").tables.single().rows.single().values)
    }

    @Test
    fun `the page of a competition`() = runBlocking {
        answer("""{"leaders":[{"name":"Goals","rows":[{"id":"soccer:382","name":"Haaland","team":"Manchester City","logo":"","value":"15"}]}]}""")
        assertEquals("15", api.leaders("soccer/eng.1").leaders[0].rows[0].value)
        assertEquals("/scores/api/v1/leaders?id=soccer%2Feng.1", server.takeRequest().path)
        answer("""{"events":[{"id":"espn:1","source":"SportScore"}],"tables":[],"source":"NHL"}""")
        val page = api.league("hockey/nhl")
        assertEquals("SportScore" to "NHL", page.events[0].source to page.source)
        assertTrue(listOf("SportScore", "NHL").all { it in CREDITS })
        val names = { l: League -> l.tabs.map { it.title } }
        assertEquals(listOf("Matches", "Results"), names(League("golf/liv")))
        assertEquals(listOf("Matches", "Results", "Standings", "Statistics"), names(League("soccer/eng.1", standings = true, stats = true)))
    }

    @Test
    fun `days, events, teams and searches`() = runBlocking {
        answer("""{"events":[{"id":"espn:1"}],"live":{"soccer":2}}""")
        assertEquals(2, api.day(1, 2, "2026-12-25").live["soccer"])
        assertEquals("/scores/api/v1/day?from=1&to=2&date=2026-12-25", server.takeRequest().path)
        answer("""{"event":{"id":"cal:1"},"weekend":[{"id":"cal:1"},{"id":"cal:2"}]}""")
        assertEquals(2, api.event("cal:1").weekend.size)
        answer("""{"team":{"id":"soccer:363","name":"Chelsea","sport":"soccer"},"events":[]}""")
        assertEquals("Chelsea", api.team("soccer:363").team.name)
        answer("""{"leagues":[],"teams":[{"id":"soccer:363","name":"Chelsea","league":"soccer/eng.1"}]}""")
        assertEquals("soccer/eng.1", api.search("chel").teams.single().league)
    }

    @Test
    fun `errors have a text for the user`() = runBlocking {
        answer("", 502)
        assertEquals(502, (runCatching { api.catalog() }.exceptionOrNull() as ApiException).code)
        answer("<html>Sign in</html>") // the page of a proxy
        assertEquals("This is not a KeaScore server.", runCatching { api.catalog() }.exceptionOrNull()!!.message)
        server.shutdown()
        assertTrue(runCatching { api.catalog() }.exceptionOrNull() is IOException)
        assertTrue(runCatching { api.latestApp() }.exceptionOrNull() is OfflineException)
    }

    @Test
    fun `server addresses`() {
        assertEquals("https://keascore.example.org/", Api.parseServer(" keascore.example.org/ ").toString())
        assertEquals("http://localhost:8080/", Api.parseServer("http://localhost:8080").toString())
        listOf("", "  ", "two words", "ftp://x").forEach { assertNull(it, Api.parseServer(it)) }
        val logo = Api("https://k.example/a").logoUrl("https://a.espncdn.com/x.png", dark = true)
        assertEquals("https://k.example/a/logo?u=https%3A%2F%2Fa.espncdn.com%2Fx.png&dark=1", logo.toString())
    }
}
