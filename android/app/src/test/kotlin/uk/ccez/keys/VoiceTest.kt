package uk.ccez.keys

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uk.ccez.keys.learn.SpokenChoice
import uk.ccez.keys.learn.speechChoices
import uk.ccez.keys.learn.spokenReplacement
import uk.ccez.keys.learn.SpeechLevel
import uk.ccez.keys.learn.SpeechDraft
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

    private fun SpeechLevel.feed(frames: Int, level: Int = 0): Float {
        val chunk = ByteArray(640 * frames) { (if (it % 2 == 0) level else level shr 8).toByte() }
        return read(chunk, chunk.size)
    }

    @Test fun noTranscriptionForSilenceOrAnIsolatedTap() {
        val p = SpeechLevel()
        assertEquals(1f, p.feed(1, 12000))
        assertEquals(0f, p.feed(450))
        assertFalse(p.heard)
    }

    @Test fun meterFollowsRealAudioAcrossLongPauses() {
        val p = SpeechLevel()
        assertEquals(0f, p.feed(500))
        assertTrue(p.feed(6, -1800) > 0.5f)
        assertEquals(0f, p.feed(500))
        assertTrue(p.heard)
        assertTrue(p.feed(8, 600) in 0.1f..0.2f)
    }

    @Test fun readBoundariesDontChangeSpeechDetection() {
        val p = SpeechLevel()
        val speech = ByteArray(3210) { if (it % 2 == 0) 0 else 10 }
        p.read(speech, 1560)
        assertFalse(p.heard)
        p.read(speech, 1640)
        assertTrue(p.heard)
    }

    @Test fun partialsAreRevisedAndNoMatchPreservesTheDraft() {
        val draft = SpeechDraft("fr")
        draft.preview("On")
        draft.preview("On peut")
        draft.endPhrase("On peut se voir")
        draft.endPhrase()
        draft.preview("demain")
        draft.preview("")
        assertEquals("On peut se voir demain", draft.text)
        draft.endPhrase("")
        draft.endPhrase("à midi")
        assertEquals("On peut se voir demain à midi", draft.text)
    }

    @Test fun repeatedWordsAndLongMessagesSurvive() {
        val draft = SpeechDraft("hi")
        repeat(400) { draft.endPhrase("बार बार") }
        assertEquals(List(800) { "बार" }.joinToString(" "), draft.text)
    }

    @Test fun keepPunctuationAndJoinWithoutSpacesWhereAppropriate() {
        val draft = SpeechDraft("ja")
        draft.endPhrase("明日は")
        draft.preview("花火です。")
        assertEquals("明日は花火です。", draft.text)
        val fr = SpeechDraft("fr")
        fr.endPhrase("Demain")
        fr.endPhrase(", à midi.")
        assertEquals("Demain, à midi.", fr.text)
    }

    @Test fun alternativeMatchesTheExactWordEvenAfterSeveralPhrases() {
        val draft = SpeechDraft("fr")
        draft.endPhrase("Cette fois,")
        val phrase = " à cette heure."
        val choices = speechChoices(phrase, listOf("à sept heures.", "à sept heure.", "à ses heure."),
            listOf(SpokenChoice(3, "cette", listOf("sept", "cette", "ces", "ces mots"))))
        draft.endPhrase(phrase, choices)
        val choice = draft.choices.single()
        assertEquals(draft.text.indexOf("cette"), choice.start)
        assertEquals(listOf("sept", "ces", "ses"), choice.alternatives)
    }

    @Test fun noSuggestionCanRewriteTheRestOfThePhrase() {
        assertTrue(speechChoices("Je viens", listOf("On part", "Je reviens demain"),
            listOf(SpokenChoice(0, "Je viens", listOf("Viens")))).isEmpty())
    }

    @Test fun redictatingASelectionDoesNotInsertExtraSpaces() {
        assertEquals("sept", spokenReplacement("cette", " sept "))
        assertEquals("Sept ", spokenReplacement("Cette ", "sept"))
        assertEquals("花火", spokenReplacement("花見", "花火"))
    }
}
