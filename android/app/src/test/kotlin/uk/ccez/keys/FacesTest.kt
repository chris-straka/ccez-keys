package uk.ccez.keys

import org.junit.Assert.assertFalse
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uk.ccez.keys.learn.Emoji
import uk.ccez.keys.learn.Kaomoji
import uk.ccez.keys.ui.Faces

class FacesTest {
    @Test
    fun completeWordsMatchWithoutAPrefix() {
        assertEquals("🍕", Emoji.forWord("Pizza"))
        assertEquals("🍕", Emoji.forWord("pizzas"))
        assertEquals("🍕", Emoji.forWord("بيتزا"))
        assertEquals("🎉", Emoji.forWord("FÊTE"))
        assertEquals("☕", Emoji.forWord("café"))
        assertNull(Emoji.forWord("pizz"))
        assertNull(Emoji.forWord("pizzeria"))
    }

    @Test
    fun galleryKeepsPunctuationAndSpaces() {
        val options = Kaomoji.designs
        assertEquals("٩(◕‿◕✿)۶", options.first())
        assertEquals(181, options.toSet().size)
        assertFalse(options.any { '*' in it })
        assertEquals(options.distinct(), options)
        for (face in listOf("(◕‿◕✿)", "(@_@)", "(,,> ᴗ <,,)", "٩(๑❛ᴗ❛๑)۶",
            "⊹ ₊  ⁺‧₊˚ ♡ ପ(๑•ᴗ•๑)ଓ ♡˚₊‧⁺ ₊ ⊹", "(˶˃ ᵕ ˂˶)", "(˶ᵔ ᵕ ᵔ˶)",
            "٩(˶◎ ᵕ ◎˶)و", "(ﾉ◕‿◕✿)ﾉ✧", "(｡•̀ᴗ-)و ̑̑", "(っ˶˃ ᵕ ˂˶)っ☆", "(づ@_@)づ☆")) {
            assertTrue(face, face in options)
            assertTrue(face, Faces.looksLikeFace(face))
        }
    }

    @Test
    fun onlyVisibleChoicesTakeSpace() {
        val pair = Bar.Words("accompagnemen", "accompagnement", null)
        assertEquals(listOf("accompagnemen", "accompagnement"), pair.visible(null))
        assertEquals(listOf("accompagnement"), pair.copy(left = null).visible(null))
        val withEmoji = Bar.Words("pizzas", "pizza", "pizzeria", "pizza", "🍕")
        assertEquals(listOf("pizzas", "pizza", "🍕"), withEmoji.visible("(◕‿◕✿)"))
        assertEquals(listOf("pizza", "🍕"), withEmoji.copy(left = null).visible(null))
    }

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
