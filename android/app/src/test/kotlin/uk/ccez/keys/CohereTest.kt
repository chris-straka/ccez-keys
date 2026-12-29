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
        val audio = byteArrayOf(1, 2)
        val decoder = RecordedSpeech(
            cohere = {
                when (++attempts) {
                    1 -> "Bonsoir."
                    2 -> ""
                    else -> null
                }
            },
            fallback = { switches++ },
            whisper = { assertSame(audio, it); "Salut." },
        )
        assertEquals("Bonsoir.", decoder.hear(audio))
        assertEquals("", decoder.hear(audio))
        assertEquals(0, switches)
        assertEquals("Salut.", decoder.hear(audio))
        assertEquals("Salut.", decoder.hear(audio))
        assertEquals(1, switches)
        assertEquals(3, attempts)
    }

    @Test fun previewFailureDoesNotSwitchOrTranscribeTwice() = runBlocking {
        var calls = 0
        val decoder = RecordedSpeech({ if (++calls == 1) null else "Bonsoir." }, { fail() }, { error("Whisper") })
        val audio = byteArrayOf(1, 2)
        assertNull(decoder.preview(audio))
        assertEquals("Bonsoir.", decoder.hear(audio))
    }

    @Test fun explicitWhisperDoesNotTryCohere() = runBlocking {
        val decoder = RecordedSpeech(null, { fail() }, { "Très bien." })
        assertEquals("Très bien.", decoder.hear(byteArrayOf(1, 2)))
    }
}
