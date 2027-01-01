package uk.ccez.keys

import java.security.MessageDigest
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import uk.ccez.keys.learn.CohereModel
import uk.ccez.keys.learn.matchesModel
import uk.ccez.keys.learn.RecordedSpeech
import uk.ccez.keys.learn.SpeechClip
import uk.ccez.keys.learn.SpeechDraft

class CohereTest {
    @get:Rule val folder = TemporaryFolder()

    @Test fun supportedSpaceBarLanguages() {
        for (lang in listOf("fr", "es", "de", "ja", "zh", "ar", "ko", "pt", "vi", "it", "nl", "pl", "el"))
            assertTrue(CohereModel.supports(lang))
        for (lang in listOf("th", "ru", "hi", "hu", "fa", "uk"))
            assertFalse(CohereModel.supports(lang))
    }

    @Test fun rejectsPartialAndCorruptWeights() {
        val file = folder.newFile()
        val bytes = ByteArray(270_000) { it.toByte() }
        val sha = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
        file.writeBytes(bytes)
        val size = file.length()
        assertTrue(matchesModel(file, size, sha))
        file.writeBytes(bytes.copyOf(bytes.size - 1))
        assertFalse(matchesModel(file, size, sha))
        file.appendBytes(byteArrayOf(0))
        assertFalse(matchesModel(file, size, sha))
    }

    @Test fun onlyFailuresRetryTheSameAudioAndStayOnWhisper() = runBlocking {
        var attempts = 0
        var switches = 0
        val pcm = byteArrayOf(1, 2)
        val audio = SpeechClip(pcm, 0)
        val decoder = RecordedSpeech(
            detectsSpeech = true,
            cohere = {
                when (++attempts) {
                    1 -> "Bonsoir."
                    2 -> ""
                    else -> null
                }
            },
            fallback = { switches++ },
            whisper = { assertSame(pcm, it); "Salut." },
        )
        assertEquals("Bonsoir.", decoder.hear(audio)?.words)
        decoder.hear(audio)!!.let { assertEquals("Bonsoir.", it.words); assertFalse(it.added) }
        assertEquals(0, switches)
        assertEquals("Salut.", decoder.hear(audio)?.words)
        assertEquals("Salut.", decoder.hear(audio)?.words)
        assertEquals(1, switches)
        assertEquals(3, attempts)
    }

    @Test fun previewFailureDoesNotSwitchOrTranscribeTwice() = runBlocking {
        var calls = 0
        val decoder = RecordedSpeech({ if (++calls == 1) null else "Bonsoir." }, true, { fail() }, { error("Whisper") })
        val audio = SpeechClip(byteArrayOf(1, 2), 0)
        assertNull(decoder.preview(audio))
        assertEquals("Bonsoir.", decoder.hear(audio)?.words)
    }

    @Test fun explicitWhisperDoesNotTryCohere() = runBlocking {
        val decoder = RecordedSpeech(null, false, { fail() }, { "Très bien." })
        assertEquals("Très bien.", decoder.hear(SpeechClip(byteArrayOf(1, 2), 0))?.words)
    }

    @Test fun onlyADecoderThatDetectsSpeechGetsAudioTheMeterMissed() = runBlocking {
        val pcm = byteArrayOf(1, 2, 3, 4)
        val missed = SpeechClip(pcm, null)
        fun models() = RecordedSpeech({ assertSame(pcm, it); "près de la fenêtre." }, true, { fail() }, { error("Whisper") })
        assertEquals("près de la fenêtre.", models().hear(missed)?.words)
        assertEquals("près de la fenêtre.", models().hear(SpeechClip(pcm, 2))?.words)
        val local = RecordedSpeech({ assertArrayEquals(byteArrayOf(3, 4), it); "Oui." }, false, { fail() }, { error("Whisper") })
        assertEquals("", local.hear(missed)?.words)
        assertEquals("Oui.", local.hear(SpeechClip(pcm, 2))?.words)
        // A failed decode never passes silence on to Whisper.
        val failing = RecordedSpeech({ null }, true, {}, { error("Whisper") })
        assertEquals("", failing.hear(missed)?.words)
    }

    private fun clip(vararg b: Byte, heard: Boolean = true) = SpeechClip(b, if (heard) 0 else null)

    private fun scripted(vararg replies: Pair<List<Byte>, String>) =
        RecordedSpeech({ replies.toMap().getValue(it.toList()) }, true, { fail() }, { error("Whisper") })

    @Test fun aPauseKeepsThePhraseOpen() = runBlocking {
        val decoder = scripted(
            listOf<Byte>(1, 2) to "Je ne sais pas si...",
            listOf<Byte>(3, 4) to "Ma voix passe.",
            listOf<Byte>(1, 2, 3, 4) to "Je ne sais pas si ma voix passe.",
            listOf<Byte>(0, 0) to "",
            listOf<Byte>(5, 6) to "Bonsoir.",
        )
        val first = decoder.hear(clip(1, 2))!!
        val second = decoder.hear(clip(3, 4))!!
        assertEquals("Je ne sais pas si ma voix passe.", second.words)
        assertEquals(first.group, second.group)
        // A long silence adds nothing and ends the phrase.
        val silence = decoder.hear(clip(0, 0, heard = false))!!
        assertFalse(silence.added)
        assertEquals(second.words, silence.words)
        val next = decoder.hear(clip(5, 6))!!
        assertEquals("Bonsoir.", next.words)
        assertTrue(next.group != second.group)
    }

    @Test fun neitherLanguageIsLostWhenTheyAreReadTogether() = runBlocking {
        val said = "How do you say that?"
        val next = "Il retire son manteau en entrant."
        for (joint in listOf(said, next)) {
            val decoder = scripted(listOf<Byte>(1, 2) to said, listOf<Byte>(3, 4) to next, listOf<Byte>(1, 2, 3, 4) to joint)
            val draft = SpeechDraft("fr")
            for (c in listOf(clip(1, 2), clip(3, 4))) decoder.hear(c)!!.let { draft.settle(it.words, it.group) }
            assertEquals("$said $next", draft.text)
        }
    }

    @Test fun aNumberMayShrinkToDigits() = runBlocking {
        val decoder = scripted(
            listOf<Byte>(1, 2) to "Ça coûte environ cent...",
            listOf<Byte>(3, 4) to "Cinquante euros.",
            listOf<Byte>(1, 2, 3, 4) to "Ça coûte environ 150 euros.",
        )
        decoder.hear(clip(1, 2))
        assertEquals("Ça coûte environ 150 euros.", decoder.hear(clip(3, 4))!!.words)
    }

    @Test fun aSpokenCorrectionIsReadAlone() = runBlocking {
        val sizes = mutableListOf<Int>()
        val decoder = RecordedSpeech({ sizes.add(it.size); "mot" }, true, { fail() }, { error("Whisper") })
        decoder.hear(clip(1, 2))
        assertEquals("mot", decoder.correct(clip(3, 4)))
        decoder.hear(clip(5, 6))
        assertEquals(listOf(2, 2, 2), sizes)
    }

    @Test fun longOrSlowPhrasesStartAfresh() = runBlocking {
        val sizes = mutableListOf<Int>()
        val long = RecordedSpeech({ sizes.add(it.size); "mot ${sizes.size}" }, true, { fail() }, { error("Whisper") })
        val twenty = SpeechClip(ByteArray(20 * 32_000), 0)
        assertTrue(long.hear(twenty)!!.group != long.hear(twenty)!!.group)
        assertEquals(listOf(twenty.pcm.size, twenty.pcm.size), sizes)
        sizes.clear()
        var now = 0L
        val slow = RecordedSpeech({ sizes.add(it.size); now += it.size * 40_000L; "mot ${sizes.size}" }, true, { fail() }, { error("Whisper") }, { now })
        val second = SpeechClip(ByteArray(5 * 32_000), 0)
        slow.hear(second)
        slow.hear(second)
        assertEquals(listOf(5 * 32_000, 5 * 32_000), sizes)
    }

    /** Ten phrases of random length through the real decoder and draft, with
     * previews. Each byte stands for one word, so nothing can hide. */
    private fun dictate(seed: Int, slow: Boolean = false, fails: Int = -1): Pair<String, String> = runBlocking {
        val random = java.util.Random(seed.toLong())
        val second = 32_000
        var now = 0L
        var calls = 0
        // Every second of audio holds one numbered word.
        fun read(pcm: ByteArray) = pcm.indices.step(second).filter { pcm[it] != 0.toByte() }
            .joinToString(" ") { "w${(pcm[it].toInt() and 255)}" }
        val decoder = RecordedSpeech({
            now += it.size * if (slow) 9_000L else 500L
            if (++calls == fails) null else read(it)
        }, true, {}, { read(it) }, { now })
        val draft = SpeechDraft("fr")
        var word = 0
        repeat(10) {
            val seconds = 2 + random.nextInt(11)
            val pcm = ByteArray(seconds * second)
            for (i in 0 until seconds) pcm[i * second] = (++word).toByte()
            for (shown in 1 until seconds step 2)
                decoder.preview(SpeechClip(pcm.copyOf(shown * second), 0))?.let { draft.preview(it.words, it.group) }
            decoder.hear(SpeechClip(pcm, 0))!!.let { draft.settle(it.words, it.group) }
        }
        (1..word).joinToString(" ") { "w$it" } to draft.text
    }

    @Test fun nothingIsRepeatedOrLostAcrossPhrases() {
        for (seed in 0 until 200) for (slow in listOf(false, true)) for (fails in listOf(-1, 9, 23)) {
            val (said, written) = dictate(seed, slow, fails)
            assertEquals("seed $seed slow $slow fails $fails", said, written)
        }
    }

    @Test fun aRereadThatAddsNothingNeverCostsWords() = runBlocking {
        // The joint pass comes back empty, unchanged or shorter.
        for (joint in listOf("", "On arrive.", "On")) {
            val decoder = RecordedSpeech({
                when (it.toList()) {
                    listOf<Byte>(1, 2) -> "On arrive."
                    listOf<Byte>(3, 4) -> "Peut-être demain."
                    else -> joint
                }
            }, true, { fail() }, { error("Whisper") })
            val draft = SpeechDraft("fr")
            decoder.hear(clip(1, 2))!!.let { draft.settle(it.words, it.group) }
            draft.preview("On arrive. Peut", 0)
            val next = decoder.hear(clip(3, 4, heard = false))!!
            assertTrue(next.added)
            draft.settle(next.words, next.group)
            assertEquals("On arrive. Peut-être demain.", draft.text)
        }
    }

    @Test fun noiseRemovesItsPreviewButKeepsWhatWasSaid() = runBlocking {
        val decoder = RecordedSpeech({ if (it[0] == 1.toByte() && it.size == 2) "On arrive." else "" }, true, { fail() }, { error("Whisper") })
        val draft = SpeechDraft("fr")
        decoder.hear(clip(1, 2))!!.let { draft.settle(it.words, it.group) }
        draft.preview("On arrive. Euh", 0)
        val noise = decoder.hear(clip(3, 4))!!
        assertFalse(noise.added)
        draft.settle(noise.words, noise.group)
        assertEquals("On arrive.", draft.text)
    }
}
