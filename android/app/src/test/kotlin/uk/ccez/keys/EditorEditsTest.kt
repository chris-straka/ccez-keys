package uk.ccez.keys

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
}
