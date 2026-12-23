package uk.ccez.keys

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdateTest {
    private val apk = "ccez-keys-v0.1.394.apk"
    private val files = setOf(apk, "$apk.sha256")

    @Test fun offersOnlyANewerCompleteRelease() {
        val update = keysRelease("v0.1.394", 391, files)!!
        assertEquals("0.1.394", update.version)
        assertEquals("https://github.com/chris-straka/ccez-keys/releases/download/v0.1.394/$apk", update.apk)
        assertNull(keysRelease("v0.1.394", 394, files))
        assertNull(keysRelease("v0.1.394", 395, files))
        for (missing in files) assertTrue(runCatching { keysRelease("v0.1.394", 391, files - missing) }.isFailure)
        for (tag in listOf("0.1.394", "v0.1.394-dev", "v0.1.394/other")) {
            assertTrue(runCatching { keysRelease(tag, 391, files) }.isFailure)
        }
    }
}
