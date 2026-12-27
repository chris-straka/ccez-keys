package uk.ccez.keys

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.Assert.assertFalse
import org.junit.Assert.assertEquals
import uk.ccez.keys.learn.replaceHistory
import uk.ccez.keys.keyring.transferOperation

class ConnectTest {
    @Test fun transfersAreBoundToApprovedPackages() {
        for ((pkg, op) in mapOf("camera" to "camera", "gallery" to "gallery", "tube" to "song")) {
            assertEquals(op, transferOperation("uk.ccez.$pkg", true))
            assertEquals(null, transferOperation("uk.ccez.$pkg", false))
        }
        assertEquals(null, transferOperation("uk.ccez.camera.other", true))
    }

    @Test fun historyWriteMustSucceedBeforeReceipt() {
        val dir = java.nio.file.Files.createTempDirectory("clips").toFile()
        try {
            val file = dir.resolve("clips.json")
            val part = dir.resolve("clips.json.part")
            assertTrue(replaceHistory(file, "bonjour"))
            // A failed write keeps the last good copy.
            assertTrue(part.mkdir())
            assertFalse(replaceHistory(file, "merci"))
            assertEquals("bonjour", file.readText())
            part.delete()
            assertTrue(replaceHistory(file, "merci"))
            assertEquals("merci", file.readText())
            // A failed rename mustn't leave an item that looks delivered.
            assertTrue(file.delete() && file.mkdir())
            assertFalse(replaceHistory(file, "salut"))
            assertFalse(part.exists())
        } finally { dir.deleteRecursively() }
    }

    @Test fun streamedAndFixedLength() {
        val data = ByteArray(16385) { it.toByte() }
        for (size in listOf(-1, data.size)) {
            assertArrayEquals(data, readEnvelope(data.inputStream(), size, data.size))
            assertTrue(runCatching { readEnvelope(data.inputStream(), size, data.size - 1) }.isFailure)
        }
    }

    @Test fun truncated() {
        for (size in listOf(-1, 27, 29)) {
            assertTrue(runCatching { readEnvelope(ByteArray(27).inputStream(), size, 100) }.isFailure)
        }
    }
}
