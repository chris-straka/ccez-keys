package uk.ccez.keys

import org.junit.Assert.assertFalse
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uk.ccez.keys.learn.Emoji
import uk.ccez.keys.ui.Faces
import uk.ccez.keys.ui.faceSwipeCancels

class FacesTest {
    @Test
    fun completeWordsMatchWithoutAPrefix() {
        assertEquals("🍕", Emoji.forWord("Pizza"))
        assertEquals("🍕", Emoji.forWord("pizzas"))
        assertEquals("🍕", Emoji.forWord("بيتزا"))
        assertEquals("🎉", Emoji.forWord("FÊTE"))
        assertEquals("☕", Emoji.forWord("café"))
        assertEquals("👍", Emoji.forWord("pouce"))
        assertEquals("👍", Emoji.forWord("Pouces"))
        assertEquals("🏞️", Emoji.forWord("Park"))
        assertEquals("🏞️", Emoji.forWord("parc"))
        assertNull(Emoji.forWord("Parkplatz"))
        assertNull(Emoji.forWord("pizz"))
        assertNull(Emoji.forWord("pizzeria"))
    }

    @Test
    fun webPicksKeepOrderPunctuationAndSpaces() {
        val picks = listOf("٩(◕‿◕✿)۶", "(ﾉ˶˃ ᵕ ˂˶)ﾉ*:･ﾟ✧", "(ﾉ˶ᵔ ᵕ -˶)ﾉ*:･ﾟ✧",
            "(ﾉ˶꩜ ᵕ ꩜˶)ﾉ*:･ﾟ✧", "⊹ ₊  ⁺‧₊˚ ♡ ପ(๑•ᴗ•๑)ଓ ♡˚₊‧⁺ ₊ ⊹", "(T_T)")
        val groups = listOf(listOf("(╥﹏╥)", "(T_T)"))
        assertEquals(picks, FaceSelection.parse((picks + picks.first()).joinToString("\n"), groups))
        assertEquals(emptyList<String>(), FaceSelection.parse("clear", groups))
    }

    @Test
    fun invalidLinksCannotPartiallyReplacePicks() {
        for (text in listOf("", "(@_@)\n", "(@_@)\n(salut)", "(◕\u202e◕)", "(https://exemple.fr)",
            "(@_@)".repeat(10), "(@_@)\n".repeat(300) + "(@_@)")) {
            assertNull(FaceSelection.parse(text, emptyList()))
        }
    }

    @Test
    fun facePanelSwipesAwayWithoutBlockingScroll() {
        assertTrue(faceSwipeCancels(0f, 180f, 140f, gridAtTop = true, startedInGrid = true))
        assertTrue(faceSwipeCancels(-180f, 20f, 140f, gridAtTop = false, startedInGrid = true))
        assertTrue(faceSwipeCancels(10f, -180f, 140f, gridAtTop = false, startedInGrid = false))
        assertFalse(faceSwipeCancels(0f, 180f, 140f, gridAtTop = false, startedInGrid = true))
        assertFalse(faceSwipeCancels(0f, -180f, 140f, gridAtTop = true, startedInGrid = true))
        assertFalse(faceSwipeCancels(20f, 24f, 140f, gridAtTop = true, startedInGrid = false))
        assertFalse(faceSwipeCancels(150f, 140f, 140f, gridAtTop = true, startedInGrid = true))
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
