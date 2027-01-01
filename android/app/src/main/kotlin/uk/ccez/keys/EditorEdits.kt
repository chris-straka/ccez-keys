package uk.ccez.keys

import android.view.inputmethod.InputConnection

internal fun Pair<Int, Int>?.caretPosition(): Int? =
    this?.takeIf { it.first >= 0 && it.first == it.second }?.first

internal fun spaceAfterPick(next: Char?, joined: Boolean): String =
    if (joined || next != null && (next.isWhitespace() || next in ".,!?…;:)]}»”’\"。！？、，；：؟")) "" else " "

internal fun periodShortcut(last: Long, now: Long, restricted: Boolean): Boolean =
    !restricted && last > 0 && now - last in 0L until 1000L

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
