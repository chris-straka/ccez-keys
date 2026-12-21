package uk.ccez.keys

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uk.ccez.keys.learn.SpeechPause
import uk.ccez.keys.learn.installedSpeechTag

class VoiceTest {
    @Test fun preferOnlyInstalledPacksForTheRequestedLanguage() {
        assertEquals(null, installedSpeechTag("fr", emptyList()))
        assertEquals(null, installedSpeechTag("fr", listOf("de-DE", "fi-FI")))
        assertEquals("fr-FR", installedSpeechTag("fr", listOf("fr-CA", "fr_FR")))
        assertEquals("nb-NO", installedSpeechTag("no", listOf("nb-NO")))
        assertEquals("hy-AM", installedSpeechTag("hy", listOf("hy")))
    }

    @Test fun useAnInstalledRegionalVariantWithoutChangingScript() {
        assertEquals("fr-CA", installedSpeechTag("fr", listOf("fr-CA")))
        assertEquals("pt-BR", installedSpeechTag("pt", listOf("pt-BR")))
        assertEquals("zh-CN", installedSpeechTag("zh", listOf("zh-CN")))
        assertEquals("cmn-Hans-CN", installedSpeechTag("zh", listOf("cmn-Hant-TW", "cmn-Hans-CN")))
        assertEquals(null, installedSpeechTag("zh", listOf("cmn-Hant-TW", "zh-TW")))
    }

    private fun SpeechPause.feed(frames: Int, level: Int = 0): Boolean {
        val chunk = ByteArray(640 * frames) { (if (it % 2 == 0) level else level shr 8).toByte() }
        return ended(chunk, chunk.size)
    }

    @Test fun noTranscriptionForSilenceOrAnIsolatedTap() {
        val p = SpeechPause()
        assertFalse(p.feed(1, 12000))
        assertFalse(p.feed(348, 60))
        assertTrue(p.feed(1))
        assertFalse(p.heard)
    }

    @Test fun shortPausesDontEndAnUtterance() {
        val p = SpeechPause()
        assertFalse(p.feed(6, -1800))
        assertFalse(p.feed(40))
        assertFalse(p.feed(8, 600))
        assertTrue(p.heard)
        assertFalse(p.feed(54))
        assertTrue(p.feed(1))
    }

    @Test fun readBoundariesDontChangeThePause() {
        val p = SpeechPause()
        val speech = ByteArray(3210) { if (it % 2 == 0) 0 else 10 }
        assertFalse(p.ended(speech, 1560))
        assertFalse(p.ended(speech, 1640))
        assertTrue(p.heard)
        assertTrue(p.feed(55))
    }
}
