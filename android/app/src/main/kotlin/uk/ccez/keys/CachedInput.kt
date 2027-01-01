package uk.ccez.keys

import android.text.TextUtils
import android.view.KeyEvent
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputConnectionWrapper

/** A short window with a positive offset omits text even when it contains
 * the whole composing word. Try a direct read before inferring a sentence start. */
internal fun clippedPrefix(offset: Int, length: Int): Boolean =
    offset > 0 && length < CachedInput.READ

/**
 * The app's text connection, remembering the text around the cursor until
 * something changes it: each read is a call into the app, and one key used
 * to make up to four (the sentence, the word before, capitals). Edits made
 * through it, and `forget()` (the cursor moved), drop what it remembers.
 */
class CachedInput(target: InputConnection) : InputConnectionWrapper(target, false) {
    /** The connection it wraps (to know when the field changes). */
    var base: InputConnection? = null
    private var before: String? = null
    private var after: String? = null
    private var supportsSurrounding = android.os.Build.VERSION.SDK_INT >= 31
    /** It holds everything before the cursor (the field's start is in it). */
    private var whole = false
    private var minimumBefore = 0

    /** The direct read can be clipped as well. Keep the visible text for
     * editing, but never pass a partial opening to prediction as the field start. */
    fun predictionContext(n: Int): String? {
        val text = getTextBeforeCursor(n, 0)?.toString() ?: return null
        return text.takeUnless { it.length < minOf(n, minimumBefore) }
    }

    fun forget() { before = null; after = null; minimumBefore = 0 }

    /** Suggestions read both sides after every letter. One trip to the editor
     * suffices when it supports surrounding text. Only prime a collapsed,
     * up-to-date selection; otherwise use the ordinary reads below. */
    fun readForSuggestions(composing: String) {
        if (android.os.Build.VERSION.SDK_INT < 31 || !supportsSurrounding || before != null) return
        val snapshot = runCatching { super.getSurroundingText(READ, AFTER, 0) }.getOrNull()
        if (snapshot == null) {
            supportsSurrounding = false
            return
        }
        val pos = snapshot.selectionStart
        if (pos != snapshot.selectionEnd || pos !in 0..snapshot.text.length) return
        val prefix = snapshot.text.subSequence(0, pos).toString()
        if (!prefix.endsWith(composing)) return
        if (clippedPrefix(snapshot.offset, pos)) {
            minimumBefore = snapshot.offset + pos
            return
        }
        before = prefix
        whole = prefix.length < READ
        after = snapshot.text.subSequence(pos, snapshot.text.length).toString()
    }

    override fun getTextAfterCursor(n: Int, flags: Int): CharSequence? {
        if (flags == 0 && n in 0..AFTER) after?.let { return it.take(n) }
        return super.getTextAfterCursor(n, flags)
    }

    override fun getTextBeforeCursor(n: Int, flags: Int): CharSequence? {
        if (flags != 0) return super.getTextBeforeCursor(n, flags)
        val b = before
        if (b != null && (b.length >= n || whole)) return b.takeLast(n)
        val want = maxOf(n, READ)
        val got = super.getTextBeforeCursor(want, 0)?.toString() ?: return null
        before = got
        whole = got.length < want
        return got.takeLast(n)
    }

    override fun getCursorCapsMode(reqModes: Int): Int {
        val t = getTextBeforeCursor(READ, 0) ?: return super.getCursorCapsMode(reqModes)
        return TextUtils.getCapsMode(t, t.length, reqModes)
    }

    override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean { forget(); return super.commitText(text, newCursorPosition) }
    override fun setComposingText(text: CharSequence?, newCursorPosition: Int): Boolean { forget(); return super.setComposingText(text, newCursorPosition) }
    override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean { forget(); return super.deleteSurroundingText(beforeLength, afterLength) }
    override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int): Boolean { forget(); return super.deleteSurroundingTextInCodePoints(beforeLength, afterLength) }
    override fun finishComposingText(): Boolean { forget(); return super.finishComposingText() }
    override fun setComposingRegion(start: Int, end: Int): Boolean { forget(); return super.setComposingRegion(start, end) }
    override fun setSelection(start: Int, end: Int): Boolean { forget(); return super.setSelection(start, end) }
    override fun sendKeyEvent(event: KeyEvent?): Boolean { forget(); return super.sendKeyEvent(event) }
    override fun performContextMenuAction(id: Int): Boolean { forget(); return super.performContextMenuAction(id) }
    override fun performEditorAction(editorAction: Int): Boolean { forget(); return super.performEditorAction(editorAction) }
    override fun commitContent(inputContentInfo: android.view.inputmethod.InputContentInfo, flags: Int, opts: android.os.Bundle?): Boolean { forget(); return super.commitContent(inputContentInfo, flags, opts) }

    companion object {
        /** Enough for the sentence (300) and the word before. */
        const val READ = 320
        private const val AFTER = 40
    }
}
