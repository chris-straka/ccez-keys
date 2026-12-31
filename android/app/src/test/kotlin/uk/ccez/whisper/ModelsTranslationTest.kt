package uk.ccez.whisper

import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class ModelsTranslationTest {
    private class Service(var state: Int) : ITranslation.Default() {
        val requested = mutableListOf<Pair<String, Boolean>>()
        override fun state(language: String) = state
        override fun request(language: String, wifiOnly: Boolean): Int {
            requested += language to wifiOnly
            return state
        }
    }

    @Test fun cachedOnlyAndWifiRequestsRespectTheirPolicies() = runBlocking {
        val api = Service(1)
        assertFalse(ModelsTranslation.prepare(api, "fr", "de", false, true) { false })
        assertTrue(api.requested.isEmpty())
        api.state = 0
        assertTrue(ModelsTranslation.prepare(api, "fr", "de", true, true) { false })
        assertEquals(listOf("fr" to true, "de" to true), api.requested)
    }

    @Test fun warmPairDoesNotWaitForAMigrationAndEnglishNeedsNoPack() = runBlocking {
        val api = Service(2)
        assertFalse(ModelsTranslation.prepare(api, "fr", "en", true, false) { true })
        assertEquals(listOf("fr" to false), api.requested)
        api.state = -1
        assertFalse(ModelsTranslation.prepare(api, "fr", "en", true, true) { false })
        api.state = 0
        assertTrue(ModelsTranslation.prepare(api, "fr", "en", false, false) { false })
    }
}
