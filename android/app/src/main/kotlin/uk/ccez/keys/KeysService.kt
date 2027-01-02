package uk.ccez.keys

import android.content.ClipDescription
import android.content.ClipboardManager
import android.inputmethodservice.InputMethodService
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InlineSuggestionsRequest
import android.view.inputmethod.InlineSuggestionsResponse
import androidx.annotation.RequiresApi
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.ComposeView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.savedstate.SavedStateRegistry
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import uk.ccez.keys.learn.Review
import uk.ccez.keys.ui.KeyboardUi

enum class Panel { KEYS, FACE, SETTINGS, CLIPS, VOICE, DRAW }

/** What the Compose parts draw from. */
class UiState {
    var panel by mutableStateOf(Panel.KEYS)
    var inboxVersion by mutableStateOf(0)
    var bar by mutableStateOf<Bar>(Bar.Buttons)
    internal var autofill by mutableStateOf<List<View>>(emptyList())
    var popup by mutableStateOf<Popup?>(null)
    var pictureNotice by mutableStateOf<String?>(null)
    /** A new hold restarts the timeout even when the message stays the same. */
    class SuggestionNotice(val message: String)
    var suggestionNotice by mutableStateOf<SuggestionNotice?>(null)
    /** Camera and mic shown over the words until the next key. */
    var tools by mutableStateOf(false)
    var chatApp by mutableStateOf(false)
    /** The strip's translations are polite in this app. */
    var polite by mutableStateOf(false)
    var password by mutableStateOf(false)
    var privatePreview by mutableStateOf(false)
    var keysHeightDp by mutableFloatStateOf(212f)
    var strip by mutableStateOf<uk.ccez.keys.learn.StripView?>(null)
    var card by mutableStateOf<uk.ccez.keys.learn.CardView?>(null)
    var tip by mutableStateOf<uk.ccez.keys.learn.Tip?>(null)
    /** A field keeps its word while a translation or correction covers it. */
    class ReviewSlot(val previous: Pair<String, String>? = null, val swiped: Boolean = false) {
        var face by mutableStateOf<Review.Face?>(null)
        var revision = -1L

        fun fillMeaning(word: Review.Face, meaning: String) {
            if (face === word && word.meaning.isBlank() && meaning.isNotBlank()) face = word.copy(meaning = meaning)
        }
    }
    private var reviewSlot by mutableStateOf<ReviewSlot?>(null)
    val activeReview: ReviewSlot? get() =
        if (strip == null && tip == null && ask == null && !password && !privatePreview &&
            (panel == Panel.KEYS || panel == Panel.FACE)) reviewSlot else null
    val review: Review.Face? get() = activeReview?.face

    fun allowReview(allowed: Boolean) {
        if (!allowed) reviewSlot = null
        else if (reviewSlot == null) reviewSlot = ReviewSlot()
    }

    /** A late grade may advance its own word under a translation, never another field's. */
    fun advanceReview(slot: ReviewSlot, swiped: Boolean = false): Boolean {
        if (reviewSlot !== slot) return false
        val face = slot.face ?: return false
        if (card?.review == true) card = null
        reviewSlot = ReviewSlot(face.lang to face.word, swiped)
        return true
    }

    fun removeFromReview(lang: String, word: String) {
        val slot = reviewSlot ?: return
        val face = slot.face ?: return
        if (face.lang == lang && face.word == word) advanceReview(slot)
    }

    /** A kaomoji worth offering (chat apps). */
    var face by mutableStateOf<String?>(null)
    var voice by mutableStateOf<uk.ccez.keys.learn.VoiceState?>(null)
    /** An Ask chat is open: the keys type into it. */
    var ask by mutableStateOf<uk.ccez.keys.learn.AskState?>(null)
    /** A picture held in the clipboard panel, shown large. */
    var bigPicture by mutableStateOf<android.net.Uri?>(null)
}

/** The keyboard. Compose needs a lifecycle, which an input method doesn't have, so it gets one. */
class KeysService : InputMethodService(), LifecycleOwner, SavedStateRegistryOwner {
    private val lifecycleRegistry = LifecycleRegistry(this)
    private val savedState = SavedStateRegistryController.create(this)
    override val lifecycle: Lifecycle get() = lifecycleRegistry
    override val savedStateRegistry: SavedStateRegistry get() = savedState.savedStateRegistry

    val ui = UiState()
    lateinit var typist: Typist
        private set
    private var clipboard: ClipboardManager? = null
    private val onClip = ClipboardManager.OnPrimaryClipChangedListener { readClip() }
    /** Only an open clipboard panel needs to reload thumbnails. */
    private val onMedia = object : android.database.ContentObserver(android.os.Handler(android.os.Looper.getMainLooper())) {
        override fun onChange(selfChange: Boolean) { if (ui.panel == Panel.CLIPS) ui.inboxVersion++ }
    }

    override fun onCreate() {
        super.onCreate()
        savedState.performRestore(null)
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_CREATE)
        typist = Typist(this, ui)
        App.instance.tick = { typist.tick() }
        App.instance.keymap = { typist.view.keymap() }
        App.instance.onRecovered = { runCatching { ui.panel = Panel.KEYS; ui.popup = null; typist.recover() } }
        clipboard = getSystemService(ClipboardManager::class.java)?.also { it.addPrimaryClipChangedListener(onClip) }
        runCatching { contentResolver.registerContentObserver(android.provider.MediaStore.Images.Media.EXTERNAL_CONTENT_URI, true, onMedia) }
        App.instance.log("info", "keyboard-created")
    }

    override fun onCreateInputView(): View {
        window.window?.decorView?.let {
            it.setViewTreeLifecycleOwner(this)
            it.setViewTreeSavedStateRegistryOwner(this)
        }
        // The app still gets the tap, including a tap at the current cursor position.
        window.window?.let { w ->
            w.addFlags(android.view.WindowManager.LayoutParams.FLAG_WATCH_OUTSIDE_TOUCH)
            val inner = w.callback
            if (inner != null && inner !is KeyboardTouches) w.callback = KeyboardTouches(
                inner,
                onOutside = {
                    ui.card = null
                    if (ui.panel == Panel.FACE) typist.showKeys()
                },
                onCancel = { typist.voice.release(released = false) },
            )
        }
        return ComposeView(this).apply {
            setViewTreeLifecycleOwner(this@KeysService)
            setViewTreeSavedStateRegistryOwner(this@KeysService)
            setContent { KeyboardUi(ui, typist) }
        }
    }

    private val fills = AutofillRow<View> { ui.autofill = it }

    override fun onStartInput(attribute: EditorInfo, restarting: Boolean) {
        fills.clear()
        super.onStartInput(attribute, restarting)
    }

    @RequiresApi(30)
    override fun onCreateInlineSuggestionsRequest(uiExtras: Bundle): InlineSuggestionsRequest? {
        if (!currentInputEditorInfo.acceptsContactAutofill()) return null
        return contactRequest(this)
    }

    @RequiresApi(30)
    override fun onInlineSuggestionsResponse(response: InlineSuggestionsResponse): Boolean {
        val editor = currentInputEditorInfo
        if (!editor.acceptsContactAutofill()) {
            fills.clear()
            return false
        }
        showContactSuggestions(this, editor, response, fills)
        return true
    }

    override fun onFinishInput() {
        fills.clear()
        super.onFinishInput()
    }

    private val wordChanges = uk.ccez.words.client.WordChanges({
        App.instance.engine.setting("words.server").trim('"')
    }) { uk.ccez.keys.learn.WordSync.soon(0) }

    override fun onStartInputView(info: EditorInfo, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        Updater.typing()
        if (lifecycleRegistry.currentState != Lifecycle.State.DESTROYED) lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_RESUME)
        // Compose moves between fields with a restart: only a field that was
        // already asking is the same chat, reset after a message.
        val opened = !restarting || !typist.listens
        typist.start(info, restarting)
        if (ui.password || ui.privatePreview) wordChanges.stop() else wordChanges.start()
        uk.ccez.keys.learn.WordSync.maybe()
        App.instance.pendingInsert?.let { t ->
            App.instance.pendingInsert = null
            typist.paste(t)
        }
        if (opened) typist.listenIfAsked()
    }

    /** The chat's own microphone button, while the keys are already up. */
    override fun onAppPrivateCommand(action: String?, data: Bundle?) {
        super.onAppPrivateCommand(action, data)
        if (action == LISTEN && isInputViewShown) typist.listenIfAsked()
    }

    override fun onFinishInputView(finishingInput: Boolean) {
        wordChanges.stop()
        fills.clear()
        super.onFinishInputView(finishingInput)
        // The keyboard just closed: a good moment for an update.
        Updater.closed(this) { !isInputViewShown && !uk.ccez.keys.learn.Voice.reading }
        typist.finish()
        if (lifecycleRegistry.currentState.isAtLeast(Lifecycle.State.RESUMED)) lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_PAUSE)
    }

    override fun onUpdateSelection(oldSelStart: Int, oldSelEnd: Int, newSelStart: Int, newSelEnd: Int, candidatesStart: Int, candidatesEnd: Int) {
        super.onUpdateSelection(oldSelStart, oldSelEnd, newSelStart, newSelEnd, candidatesStart, candidatesEnd)
        typist.onSelection(oldSelStart, newSelStart, newSelEnd, candidatesStart, candidatesEnd)
    }

    override fun onDestroy() {
        wordChanges.stop()
        fills.clear()
        clipboard?.removePrimaryClipChangedListener(onClip)
        runCatching { contentResolver.unregisterContentObserver(onMedia) }
        // Android finishes the input view inside super.onDestroy (a pause): destroyed after that.
        super.onDestroy()
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_DESTROY)
    }

    /** Text copied anywhere, unless the app marked it sensitive (password managers). */
    private fun readClip() {
        ui.inboxVersion++
        val clip = runCatching { clipboard?.primaryClip }.getOrNull() ?: return
        val sensitive = Build.VERSION.SDK_INT >= 33 &&
            clip.description.extras?.getBoolean(ClipDescription.EXTRA_IS_SENSITIVE) == true
        if (sensitive || clip.itemCount == 0) return
        val picture = clip.description.hasMimeType("image/*") || (clip.getItemAt(0).uri != null && clip.getItemAt(0).text == null)
        if (picture) {
            clip.getItemAt(0).uri?.let { uk.ccez.keys.learn.Clips.pictureCopied(this, it) }
            return
        }
        val text = clip.getItemAt(0).coerceToText(this)?.toString()?.trim().orEmpty().take(10_000)
        // Never keep a key or token, even when the source didn't mark it sensitive.
        if (text.isNotEmpty() && !uk.ccez.keys.core.looksSecret(text)) uk.ccez.keys.learn.Clips.add(this, text)
    }
}

private class KeyboardTouches(
    private val inner: android.view.Window.Callback,
    private val onOutside: () -> Unit,
    private val onCancel: () -> Unit,
) : android.view.Window.Callback by inner {
    override fun dispatchTouchEvent(event: android.view.MotionEvent): Boolean {
        if (event.actionMasked == android.view.MotionEvent.ACTION_OUTSIDE) { onOutside(); return true }
        // After a long press, Compose can report ACTION_CANCEL as a release.
        // Discard a held recording before the gesture sees that synthetic up.
        if (event.actionMasked == android.view.MotionEvent.ACTION_CANCEL) onCancel()
        return inner.dispatchTouchEvent(event)
    }
}
