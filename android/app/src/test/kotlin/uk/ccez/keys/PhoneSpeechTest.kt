package uk.ccez.keys

import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.file.Files
import org.junit.Assert.*
import org.junit.Test

class PhoneSpeechTest {
    @Test fun oldWorkerClipsAreIgnoredEvenBeforeCleanup() {
        val root = Files.createTempDirectory("prononciation").toFile()
        try {
            val cache = Pronunciations.current(root)
            val key = cache.key("fr", "déjà")
            val old = root.resolve("voices").apply { mkdir() }.resolve(key).apply { writeBytes(byteArrayOf(1)) }
            val unrelated = root.resolve("autre").apply { writeBytes(byteArrayOf(2)) }
            assertNull(cache.open(key))
            val fresh = root.resolve("voices-v2").apply { mkdir() }.resolve(key).apply { writeBytes(byteArrayOf(3)) }
            assertTrue(Pronunciations.discardLegacy(root))
            assertFalse(old.exists())
            assertTrue(unrelated.isFile)
            assertTrue(fresh.isFile)
        } finally { root.deleteRecursively() }
    }

    @Test fun unsignedOrUnrelatedClientsGetNothing() {
        assertFalse(PhoneSpeech.trusted("uk.ccez.tube", null))
        assertFalse(PhoneSpeech.trusted("uk.ccez.tube", "abc"))
        assertFalse(PhoneSpeech.trusted("autre", null))
    }

    @Test fun clipsAreIsolatedBoundedAndValidated() {
        val root = Files.createTempDirectory("prononciation").toFile()
        try {
            val cache = Pronunciations(root)
            fun key(pkg: String = "a", language: String = "fr", rate: Float = 1f) =
                cache.key("1", pkg, language, rate, "déjà")
            assertEquals(4, setOf(key(), key("b"), key(language = "de"), key(rate = 0.9f)).size)
            assertFalse(key().contains("déjà"))
            val old = root.resolve(key()).apply { writeBytes(ByteArray(64)); setLastModified(1000) }
            val new = root.resolve(key("b")).apply { writeBytes(ByteArray(64)) }
            cache.prune(100)
            assertFalse(old.exists())
            assertTrue(new.exists())
            val wav = ByteBuffer.allocate(64).order(ByteOrder.LITTLE_ENDIAN)
                .put("RIFF".toByteArray()).putInt(56).put("WAVEfmt ".toByteArray()).putInt(16)
                .putInt(0x10001).putInt(22050).putInt(44100).putInt(0x100002)
                .put("data".toByteArray()).putInt(20).array()
            assertTrue(cache.valid(wav))
            assertFalse(cache.valid(wav.copyOf(62)))
            wav[0] = 0
            assertFalse(cache.valid(wav))
        } finally { root.deleteRecursively() }
    }
}
