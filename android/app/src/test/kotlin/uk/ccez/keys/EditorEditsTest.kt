package uk.ccez.keys

import android.text.InputType
import android.view.inputmethod.InputConnection
import java.lang.reflect.Proxy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class EditorEditsTest {
    /** No Android runtime required. Only allow the calls used to replace a verified span. */
    private class Editor(var text: String, val position: Int, val reject: String = "") {
        private var region: IntRange? = null
        var selected: String? = null
        var batches = 0
        val input = Proxy.newProxyInstance(
            InputConnection::class.java.classLoader, arrayOf(InputConnection::class.java),
        ) { _, method, args ->
            if (method.name == reject) false else when (method.name) {
                "getSelectedText" -> selected
                "getTextBeforeCursor" -> text.take(position).takeLast(args!![0] as Int)
                "getTextAfterCursor" -> text.drop(position).take(args!![0] as Int)
                "beginBatchEdit" -> { batches++; true }
                "endBatchEdit" -> { batches--; true }
                "setComposingRegion" -> { region = (args!![0] as Int) until (args[1] as Int); true }
                "setComposingText", "commitText" -> {
                    text = text.replaceRange(checkNotNull(region), args!![0].toString())
                    true
                }
                "finishComposingText" -> { region = null; true }
                else -> error(method.name)
            }
        } as InputConnection
    }

    @Test fun resumingNeverDeletesOrDuplicatesTheOriginalOnFailure() {
        for (reject in listOf("setComposingRegion", "setComposingText", "")) {
            val e = Editor("les chat", 8, reject)
            val ok = e.input.replaceAtCaret(8, "chat", replacement = "chats", composing = true)
            assertEquals(reject.isEmpty(), ok)
            assertEquals(if (ok) "les chats" else "les chat", e.text)
            assertEquals(0, e.batches)
        }
    }

    @Test fun onlyTheOriginalCollapsedCaretCanUndo() {
        val e = Editor("déjà déjà ", 10)
        assertFalse(e.input.replaceAtCaret(10, "déjà ", replacement = "deja", expectedEnd = 5))
        assertFalse(e.input.replaceAtCaret((5 to 10).caretPosition(), "déjà ", replacement = "deja"))
        assertEquals("déjà déjà ", e.text)
        assertTrue(e.input.replaceAtCaret((10 to 10).caretPosition(), "déjà ", replacement = "deja", expectedEnd = 10))
        assertEquals("déjà deja", e.text)
    }

    @Test fun staleSelectedAndDeclinedEditsLeaveTheSentenceIntact() {
        val original = "Je suis ici demain"
        val e = Editor(original, 12)
        assertFalse(e.input.replaceAtCaret(12, "Je suis là ", replacement = "Nous sommes là "))
        e.selected = "demain"
        assertFalse(e.input.replaceAtCaret(12, "Je suis ici ", replacement = "Nous sommes là "))
        assertEquals(original, e.text)
        val declined = Editor(original, 12, "commitText")
        assertFalse(declined.input.replaceAtCaret(12, "Je suis ici ", replacement = "Nous sommes là "))
        assertEquals(original, declined.text)
        assertEquals(0, declined.batches)
    }

    @Test fun aCompletionKeepsClosingPunctuationAndExistingWhitespace() {
        for (end in listOf(", salut", ")", " ", "\n", "。", "")) {
            val e = Editor("bonjour$end", 3)
            val tail = spaceAfterPick(end.firstOrNull(), joined = false)
            assertTrue(e.input.replaceAtCaret(3, "bon", "jour", "bonjour$tail"))
            assertEquals("bonjour" + end.ifEmpty { " " }, e.text)
        }
        assertEquals("", spaceAfterPick(null, joined = true))
    }

    @Test fun periodRequiresTwoRecentSpacesInAnEligibleField() {
        assertFalse(periodShortcut(0, 500, false))
        assertFalse(periodShortcut(1000, 1100, true))
        assertFalse(periodShortcut(1000, 2000, false))
        assertTrue(periodShortcut(1000, 1100, false))
    }

    @Test fun onlyShortOffsetSnapshotsRequireAnotherRead() {
        assertTrue(clippedPrefix(3, 4))
        assertTrue(clippedPrefix(21, 0))
        assertFalse(clippedPrefix(0, 4))
        assertFalse(clippedPrefix(3, CachedInput.READ))
    }

    @Test fun aCorrectionNeedsAnUndoPositionBeforeItCanCommit() {
        assertEquals(null, correctionEnd(null, "deja", "déjà"))
        assertEquals(null, correctionEnd(4 to 7, "deja", "déjà"))
        assertEquals(null, correctionEnd(3 to 3, "deja", "déjà"))
        assertEquals(10, correctionEnd(9 to 9, "jai", "j'ai"))
        val wordEnd = checkNotNull(correctionEnd(9 to 9, "saluutt", "salut"))
        val e = Editor("À salut ", 8)
        assertTrue(e.input.replaceAtCaret(8, "salut ", replacement = "saluutt", expectedEnd = wordEnd + 1))
        assertEquals("À saluutt", e.text)
    }

    @Test fun anEditorCanDisableSuggestionsSeparatelyFromAutocorrection() {
        val text = InputType.TYPE_CLASS_TEXT
        assertTrue(allowsSuggestions(text))
        assertFalse(allowsSuggestions(text or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS))
    }

    @Test fun automaticJapaneseConversionRespectsSettingsAndUndo() {
        val raw = "Arigatou"
        assertTrue(autoRomaji(true, false, raw, null))
        assertFalse(autoRomaji(false, false, raw, null))
        assertFalse(autoRomaji(true, true, raw, null))
        assertFalse(autoRomaji(true, false, raw, raw))
        assertTrue(autoRomaji(true, false, "Arigato", raw))
    }

    @Test fun tappingAResumedWordDoesNotCountTheSamePairTwice() {
        for (prev in listOf("\n", "mon")) {
            assertEquals(prev, pickContext(prev, null, "ami"))
            assertEquals("", pickContext(prev, "ami", "ami"))
            assertEquals(prev, pickContext(prev, "ami", "avis"))
        }
    }

    @Test fun everySwipeAlternativeKeepsTheOriginalShift() {
        val words = listOf("pour", "pur", "par")
        assertEquals(listOf("Pour", "Pur", "Par"), swipeChoices(words, true))
        assertEquals(words, swipeChoices(words, false))
    }

    @Test fun aSuffixCanOnlyRejoinAtTheSpaceAddedByThePick() {
        for (mark in listOf("'", "’")) {
            val picked = PickedWord("geht", 9)
            val suffix = mark + "s"
            assertFalse(picked.takes(mark))
            assertFalse(picked.takes(mark + "t"))
            assertFalse(picked.takes(mark + "à"))
            assertFalse(picked.takes(mark + "salut"))
            assertFalse(picked.takes(mark + "salut" + mark))
            assertTrue(picked.takes(suffix))
            val e = Editor("Wie geht $suffix", 11)
            assertFalse(e.input.replaceAtCaret(11, "geht $suffix", replacement = "geht$suffix", expectedEnd = 10))
            assertTrue(e.input.replaceAtCaret(11, "geht $suffix", replacement = "geht$suffix",
                composing = true, expectedEnd = picked.end + suffix.length))
            assertEquals("Wie geht$suffix", e.text)
        }
        assertTrue(closesSingleQuote("‘Bonjour Paris "))
        assertTrue(closesSingleQuote("'J'aime Paris "))
        assertFalse(closesSingleQuote("J’aime Paris "))
        assertFalse(closesSingleQuote("‘Oui’ Paris "))
    }
}
