package uk.ccez.keys

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uk.ccez.keys.ui.Faces

class FacesTest {
    @Test
    fun copiedFacesCanJoinATab() {
        for (f in listOf("👍", "❤️‍🔥", "¯\\_(ツ)_/¯", "(ノಠ益ಠ)ノ彡┻━┻", ":-)", "<3", "^_^", "(T_T)")) {
            assertTrue(f, Faces.looksLikeFace(f))
        }
    }

    @Test
    fun wordsLinksAndLinesDoNot() {
        for (t in listOf("", "salut !", "c.-à-d.", "こんにちは", "Je n'ai pas le temps, désolé.", "https://example.com/(ツ)", "(ツ)\n(ツ)", "(ツ)".repeat(14))) {
            assertFalse(t, Faces.looksLikeFace(t))
        }
    }
}
