package app.keascore.core

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test

/** Reads (and does not change) a running server: KEASCORE_TEST_URL=http://127.0.0.1:18090 */
class ServerIntegrationTest {
    @Test
    fun `the models fit the answers of the server`() = runBlocking {
        val url = System.getenv("KEASCORE_TEST_URL").orEmpty()
        assumeTrue(url.isNotEmpty())
        val api = Api(url)
        val catalog = api.catalog()
        assertTrue(catalog.leagues.any { it.id == "golf/pga" })
        val first = api.sync(0, 0)
        assertTrue(first.full && first.follows.isNotEmpty())
        assertEquals(first.rev, api.sync(first.seq, first.rev).rev)
        first.events.firstOrNull()?.let { assertEquals(it.id, api.event(it.id).event.id) }
        assertTrue(api.search("chelsea").teams.isNotEmpty())
        api.league("golf/pga")
        api.day(0, Long.MAX_VALUE / 2, "2027-01-21")
        Unit
    }
}
