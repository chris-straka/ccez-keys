package uk.ccez.keys

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ConnectTest {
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
