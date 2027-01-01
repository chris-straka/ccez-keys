package uk.ccez.keys

import android.text.InputType
import android.view.inputmethod.InputConnection

internal fun Pair<Int, Int>?.caretPosition(): Int? =
    this?.takeIf { it.first >= 0 && it.first == it.second }?.first

internal fun spaceAfterPick(next: Char?, joined: Boolean): String =
    if (joined || next != null && (next.isWhitespace() || next in ".,!?…;:)]}»”’\"。！？、，；：؟")) "" else " "

internal fun periodShortcut(last: Long, now: Long, restricted: Boolean): Boolean =
    !restricted && last > 0 && now - last in 0L until 1000L

internal fun allowsSuggestions(inputType: Int): Boolean =
    inputType and InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS == 0

/** Unlike typing on the Japanese layout, changing languages on Space is
 * an automatic correction. Never take back the owner's undo. */
internal fun autoRomaji(autocorrect: Boolean, restricted: Boolean, word: String, resumed: String?): Boolean =
    autocorrect && !restricted && word.length >= 4 && word != resumed

/** A resumed word has already counted in this context. An explicit tap
 * may still teach its spelling without teaching the pair a second time. */
internal fun pickContext(prev: String, resumed: String?, text: String): String =
    if (text == resumed) "" else prev

internal fun swipeChoices(words: List<String>, capitalize: Boolean): List<String> =
    if (capitalize) words.map { it.replaceFirstChar(Char::uppercase) } else words

/** Derive the end before committing. If the editor can't locate the word
 * a tap is still possible, but an automatic replacement couldn't be undone. */
internal fun correctionEnd(selection: Pair<Int, Int>?, typed: String, replacement: String): Int? =
    selection.caretPosition()?.takeIf { it >= typed.length }?.let { it - typed.length + replacement.length }

/** A quote after an automatic space may start a quotation. Join it to the
 * picked word only once the following letters form a suffix. */
internal data class PickedWord(val text: String, val end: Int) {
    fun takes(suffix: String): Boolean {
        if (suffix.firstOrNull() != '\'' && suffix.firstOrNull() != '’') return false
        return when (suffix.drop(1).lowercase()) {
            "s", "d", "m", "ll", "re", "ve" -> true
            "t" -> text.endsWith("n", ignoreCase = true)
            else -> false
        }
    }
}

/** Ignore apostrophes inside words when looking for the opening quote. */
internal fun closesSingleQuote(before: String): Boolean {
    for (i in before.indices.reversed()) {
        val c = before[i]
        if (c == '\n' || c == '\r') break
        if (c != '\'' && c != '‘' && c != '’') continue
        val left = before.getOrNull(i - 1)?.isLetterOrDigit() == true
        val right = before.getOrNull(i + 1)?.isLetterOrDigit() == true
        if (!left || !right) return !left && right && c != '’'
    }
    return false
}

/** Replace only the text verified at a collapsed caret. Marking a composing
 * region keeps the original in the field if the editor declines the edit. */
internal fun InputConnection.replaceAtCaret(
    caret: Int?, before: String, after: String = "", replacement: String,
    composing: Boolean = false, expectedEnd: Int? = caret,
): Boolean {
    if (caret == null || caret != expectedEnd || caret < before.length || before.isEmpty() && after.isEmpty()) return false
    // A same-length edit can arrive before the editor's selection callback.
    (this as? CachedInput)?.forget()
    if (!getSelectedText(0).isNullOrEmpty() ||
        before.isNotEmpty() && getTextBeforeCursor(before.length, 0)?.toString() != before ||
        after.isNotEmpty() && getTextAfterCursor(after.length, 0)?.toString() != after) return false
    beginBatchEdit()
    try {
        if (!setComposingRegion(caret - before.length, caret + after.length)) return false
        val ok = if (composing) setComposingText(replacement, 1) else commitText(replacement, 1)
        if (!ok) finishComposingText()
        return ok
    } finally {
        endBatchEdit()
    }
}
