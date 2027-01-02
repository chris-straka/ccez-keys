package uk.ccez.keys

import uk.ccez.keys.learn.SpokenChoice
import uk.ccez.keys.learn.DictationSend
import uk.ccez.keys.learn.spokenInsertion
import uk.ccez.keys.learn.spokenReplacement
import uk.ccez.keys.learn.ImageDelivery
import uk.ccez.keys.learn.Emoji
import uk.ccez.keys.learn.Review

import android.media.AudioManager
import android.os.Build
import android.os.SystemClock
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.text.InputType
import android.view.HapticFeedbackConstants
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import java.text.BreakIterator
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uk.ccez.keys.core.Key
import uk.ccez.keys.core.KeyKind
import uk.ccez.keys.core.Layout
import uk.ccez.keys.core.Page
import uk.ccez.keys.core.Suggestions

/** What the bar above the keys shows. */
sealed interface Bar {
    data object Buttons : Bar
    /** Japanese/Chinese: words for what's typed, the first the likeliest. */
    data class Convert(val words: List<uk.ccez.keys.core.Conversion>) : Bar
    /** Only populated cells share the row. A plain-word emoji leaves the typed spelling available. */
    data class Words(
        val left: String?, val mid: String?, val right: String?,
        val typed: String? = null, val emoji: String? = null, val byName: Boolean = false,
        val emailPrefix: String? = null,
        val contactPrefix: String? = null,
    ) : Bar {
        fun visible(face: String?): List<String> =
            listOfNotNull(left, mid, emoji ?: face ?: right).distinct()
    }
}

private fun String.choiceKey() = lowercase().replace('’', '\'').replace('‘', '\'').replace('ʼ', '\'')

/** Keep a literal tap target for this edit, even for spellings excluded
 * from the dictionary and future predictions. */
internal fun wordChoices(typed: String, s: Suggestions, emoji: String?): Bar.Words {
    val first = s.words.firstOrNull() ?: typed
    val mid = if (s.preferFirst) first else s.correction ?: if (s.typedKnown) typed else first
    val middle = mid.choiceKey()
    val literal = typed.choiceKey()
    val rest = s.words.filterNot { it.choiceKey() == middle }
    // A German noun can differ from the literal input only by its capital.
    // Keep this option in the left slot even when an emoji fills the right.
    val capitalized = s.words.firstOrNull { it != typed && it.equals(typed, ignoreCase = true) }
    val left = when {
        !s.preferFirst && mid == typed && capitalized != null -> capitalized
        s.preferFirst && middle == literal -> rest.firstOrNull()
        s.preferFirst -> rest.firstOrNull { it.choiceKey() == literal } ?: typed
        s.correction != null || !s.typedKnown && mid != typed -> typed
        else -> rest.firstOrNull()
    }
    val other = left?.choiceKey()
    val right = rest.firstOrNull { it.choiceKey().let { key -> key != other && key != literal } }
    return Bar.Words(left, mid, right, typed, emoji)
}

internal fun sameField(a: EditorInfo?, b: EditorInfo) = a != null && a.packageName == b.packageName &&
    a.fieldId == b.fieldId && a.fieldName == b.fieldName && a.inputType == b.inputType &&
    a.imeOptions == b.imeOptions && a.hintText?.toString() == b.hintText?.toString()

/** Only a field explicitly offering Send can send hands-free. */
internal fun dictationSendAllowed(enabled: Boolean, privateField: Boolean, inputType: Int, options: Int): Boolean =
    enabled && !privateField && (inputType and InputType.TYPE_MASK_CLASS) == InputType.TYPE_CLASS_TEXT &&
        (options and EditorInfo.IME_MASK_ACTION) == EditorInfo.IME_ACTION_SEND &&
        (options and EditorInfo.IME_FLAG_NO_ENTER_ACTION) == 0

/** A chat field of the owner's own apps asks for the microphone as it opens.
 * No other app can start one. */
internal const val LISTEN = "uk.ccez.keys.listen"

internal fun asksToListen(app: String?, options: String?): Boolean =
    app?.startsWith("uk.ccez.") == true && options.orEmpty().split(',').any { it.trim() == LISTEN }

/**
 * Turns keys into text: the word being typed stays "composing" (underlined
 * in the app) until a space or a mark ends it, and then it's corrected if
 * the core says so. Backspace right after a correction puts the typed word
 * back and trusts it from then on.
 */
class Typist(private val service: KeysService, private val ui: UiState) : KeyboardView.Listener {
    private val app = App.instance
    private val engine get() = app.engine
    val view: KeyboardView = KeyboardView(service, this)
    val strip = uk.ccez.keys.learn.Strip(ui)
    val tips = uk.ccez.keys.learn.Tips(ui)
    val ask = uk.ccez.keys.learn.Ask(ui)
    val voice = uk.ccez.keys.learn.Voice(
        service,
        onState = { v -> ui.voice = v; ui.panel = if (v != null) Panel.VOICE else if (ui.panel == Panel.VOICE) Panel.KEYS else ui.panel },
        canAutoSend = ::canAutoSend,
        doneSends = ::doneSends,
        onText = ::dictated,
    )

    private var spokenChoices = emptyList<SpokenChoice>()

    /** Words that never reached their field wait on the Clipboard page. */
    private fun keep(draft: String) {
        if (!password && !noLearn) saver()(draft)
    }

    /** Saves one draft, then its fuller versions in the same place. An address
     * in it looks like a secret, but these words were spoken into an open field. */
    private fun saver(): (String) -> Unit {
        var kept: String? = null
        return { draft ->
            val words = draft.trim()
            if (words.isNotEmpty()) {
                kept = uk.ccez.keys.learn.Clips.renew(app, words, kept)
                app.log("info", "dictation-kept", "chars" to words.length)
            }
        }
    }

    /** The field is going. Cancel is the only way to throw a draft away. */
    private fun closeVoice() {
        // Ask now. By the time the last words are read, this is another field.
        if (password || noLearn) voice.close() else voice.leave(saver())
    }

    private fun canAutoSend() = canSend(DictationSend.current() != DictationSend.MANUAL)

    /** The tick is Send in a chat that opened the microphone. */
    private fun doneSends() = canSend(listens)

    private fun canSend(enabled: Boolean): Boolean {
        val info = editor ?: return false
        if (!dictationSendAllowed(enabled, noLearn, info.inputType, info.imeOptions) ||
            service.currentInputEditorInfo !== info || !service.isInputViewShown) return false
        return fieldEmpty()
    }

    /** Don't submit an existing message, a selection, or a field we can't inspect. */
    private fun fieldEmpty(): Boolean {
        val connection = service.currentInputConnection ?: return false
        return connection.getTextBeforeCursor(1, 0)?.isEmpty() == true &&
            connection.getTextAfterCursor(1, 0)?.isEmpty() == true && connection.getSelectedText(0).isNullOrEmpty()
    }

    val listens get() = editor?.let { asksToListen(it.packageName, it.privateImeOptions) } == true && !password && !noLearn

    /** Opens a chat on the microphone. Its ✓ sends; × brings the keys. */
    fun listenIfAsked() {
        if (listens && ui.voice == null && app.flag("buttons.mic") && voice.allowed() && fieldEmpty()) voice.start(currentLanguage())
    }

    /** Dictated text, spaced and capitalised like typed text. */
    private fun dictated(text: String, choices: List<SpokenChoice>, send: Boolean) {
        // A delayed result belongs only to the field that opened the mic.
        if (password || editor == null || service.currentInputEditorInfo !== editor || !service.isInputViewShown) return keep(text)
        val ic = ic ?: return keep(text)
        acted()
        endWord(correct = false)
        ui.tools = false
        val selected = ic.getSelectedText(0)?.toString().orEmpty()
        val before = ic.getTextBeforeCursor(1, 0)?.lastOrNull()
        val insert = if (selected.isNotEmpty()) {
            spokenReplacement(selected, text, before, ic.getTextAfterCursor(4, 0)?.toString().orEmpty())
        } else {
            val words = if (shift == Shift.OFF) text.trim() else uk.ccez.keys.learn.capitalized(text.trim())
            spokenInsertion(words, before, ic.getTextAfterCursor(1, 0)?.firstOrNull(), noSpaces())
        }
        if (insert.isBlank()) return
        val start = if (choices.isEmpty() || noLearn || noCorrect) null else selectionNow()?.let { minOf(it.first, it.second) }
        val committed = ic.commitText(if (send) insert.trimEnd() else insert, 1)
        if (!committed) return keep(text)
        // As with a suggestion, a following comma goes before our space.
        // Never swap a space belonging to the original selection.
        autoSpace = committed && !send && selected.isEmpty() && insert.endsWith(' ')
        if (committed && send && service.currentInputEditorInfo === editor) {
            ic.performEditorAction(EditorInfo.IME_ACTION_SEND)
        }
        if (committed && !send && start != null && start >= 0) {
            val offset = start + insert.takeWhile { it.isWhitespace() }.length
            spokenChoices = choices.map { it.copy(start = offset + it.start) }
        }
        updateShift()
        updateBar()
    }

    private var lang = engine.currentLanguage()
    private var page = Page.LETTERS
    private val word = StringBuilder()
    /** Japanese: kana so far and romaji waiting for a vowel. Chinese: pinyin letters (in `conv`). */
    private val conv = StringBuilder()
    private var romaji = ""
    private fun converting() = lang == "ja" || lang == "zh"

    init {
        service.lifecycleScope.launch {
            uk.ccez.keys.learn.Dictionaries.changes.collect { changed ->
                strip.refreshTokens(changed)
                if (lang == changed && conv.isNotEmpty() && engine.hasConverter(lang)) updateConversions()
            }
        }
        service.lifecycleScope.launch {
            uk.ccez.keys.learn.WordSync.reviews.collect { strip.refreshTokens() }
        }
    }

    /** What the converter is given: kana (a last "n" as ん) or pinyin. */
    private fun convInput(): String =
        if (lang == "ja") conv.toString() + engine.romaji(romaji, true).kana else conv.toString()

    private fun showConv() {
        val ic = ic ?: return
        val shown = conv.toString() + romaji
        if (shown.isEmpty()) {
            ic.setComposingText("", 1)
            ui.bar = Bar.Buttons
            return
        }
        ic.setComposingText(shown, 1)
        // No converter yet (or an old one): fetch and build it; kana meanwhile.
        if (!engine.hasConverter(lang)) lang.let { code -> app.scope.launch { uk.ccez.keys.learn.Dictionaries.ensure(code) } }
        updateConversions()
    }

    // A pack notification can refresh candidates, never rewrite the editor.
    private fun updateConversions() {
        val words = engine.convert(lang, convInput())
        ui.bar = if (words.isEmpty()) Bar.Buttons else Bar.Convert(words)
    }

    /** A candidate picked: it goes in, the rest of the input stays to convert. */
    fun pickConversion(c: uk.ccez.keys.core.Conversion) {
        val ic = ic ?: return
        acted()
        val waiting = romaji
        val input = convInput()
        var rest = input.drop(c.consumed.toInt())
        ic.commitText(c.text, 1)
        // Letters still waiting for a vowel go back to waiting (a last "n" too, shown as ん).
        var back = ""
        if (lang == "ja" && waiting.isNotEmpty()) {
            val shown = engine.romaji(waiting, true).kana
            if (shown.isNotEmpty() && rest.endsWith(shown)) { rest = rest.dropLast(shown.length); back = waiting }
        }
        conv.setLength(0)
        conv.append(rest)
        romaji = back
        if (rest.isEmpty() && back.isEmpty()) {
            ui.bar = Bar.Buttons
            updateBar()
        } else {
            showConv()
        }
    }

    /** Leaves the input as typed (kana or pinyin letters). */
    private fun commitConv() {
        val ic = ic ?: return
        val shown = if (lang == "ja") convInput() else conv.toString()
        if (shown.isNotEmpty()) ic.commitText(shown, 1)
        conv.setLength(0)
        romaji = ""
    }

    /** Korean: the letters typed, which `word` shows joined into syllables. */
    private val jamo = StringBuilder()
    /** What `word` held before the jamo (a digit, a restored word): kept in front of them. */
    private var jamoBase = ""

    /** Vietnamese with Telex: the letters typed, which `word` shows as Telex writes them. */
    private val telexRaw = StringBuilder()
    private fun telexOn() = lang == "vi" && app.flag("typing.telex")

    private fun clearWord() {
        dismissedTyped = null
        beforeApostrophe = null
        resumed = null
        resumedEnd = -1
        word.setLength(0)
        jamo.setLength(0)
        jamoBase = ""
        telexRaw.setLength(0)
        conv.setLength(0)
        romaji = ""
    }
    private var shift = Shift.OFF
    private var lastShiftTap = 0L
    /** Shift was tapped (not set by where the cursor is): late news of the text leaves it be. */
    private var shiftByHand = false
    /** When enter last sent a new line as a key (the app takes it in a moment). */
    private var newlineAt = 0L
    /** A key typed now takes its capital: shift is on and the letters are up (π on the symbols page stays π). */
    private val caps get() = shift != Shift.OFF && page == Page.LETTERS
    private var lastSpaceAt = 0L
    // A correction is provisional until the chance to undo it ends. [after] is
    // what ended the word: a space, or a mark and the space put in after it.
    private data class PendingFix(
        val typed: String, val replacement: String, val language: String, val previous: String?,
        val wordEnd: Int, val after: String = " ",
    ) {
        val end get() = wordEnd + after.length
    }
    private var fix: PendingFix? = null

    private fun keepFix() {
        keepSwipe()
        val pending = fix ?: return
        fix = null
        if (pending.previous != null && learnsHere()) {
            learn(pending.language, pending.previous, lastWordOf(pending.replacement).second, false)
        }
    }

    private var autoSpace = false
    private var beforeApostrophe: PickedWord? = null
    private var editor: EditorInfo? = null
    private val suggestionsAllowed get() = editor?.let { allowsSuggestions(it.inputType) } == true && !password
    private val activeEditor get() = editor != null && !password && service.currentInputEditorInfo === editor && service.isInputViewShown
    private val activeBar get() = activeEditor && suggestionsAllowed
    private var password = false
    /** The field is one sentences are written in: they start with a capital (the core decides). */
    private var sentenceCaps = false
    private var emailMinimum: Int? = null
    private var addressToken = false
    private var contactMode: ContactField? = null
    private var contactContext = false
    private fun locked() = service.getSystemService(android.app.KeyguardManager::class.java)?.isDeviceLocked != false
    private var noLearn = false
    /** What's typed here may go to the AI (the core decides: never passwords,
     * no-learning fields, addresses, numbers or codes). */
    private var aiField = false
    private var noCorrect = false
    /** Number, phone and date fields: digits go straight in, never composed. */
    private var numeric = false
    /** Fields with no text model (terminals): keys go as key events. */
    private var rawKeys = false

    /** When the typist last did something here (a key, a pick): selection news soon after is ours. */
    private var actedAt = 0L
    /** A cursor move asks for alternatives even for a correctly spelled word. */
    private var editingWord = false
    /** The last key was delete: the text is being taken back, the AI not asked about it yet. */
    private var deleting = false
    private fun acted() {
        spokenChoices = emptyList()
        actedAt = SystemClock.uptimeMillis()
        editingWord = false
        deleting = false
        ui.pictureNotice = null
    }

    /** The field's connection, its text around the cursor remembered between edits (CachedInput). */
    private var cached: CachedInput? = null
    private val ic: CachedInput? get() {
        val raw = service.currentInputConnection ?: return null
        if (raw is CachedInput) return raw
        return cached?.takeIf { it.base === raw } ?: CachedInput(raw).also { it.base = raw; cached = it }
    }

    private var inbox: kotlinx.coroutines.Job? = null

    fun start(info: EditorInfo, restarting: Boolean = false) {
        spokenChoices = emptyList()
        // Apps reset a field at any time, also while someone is dictating into it.
        if (restarting && sameField(editor, info)) voice.fieldReset() else closeVoice()
        inbox?.cancel()
        editingWord = false
        deleting = false
        strip.leaveField()
        editor = info
        // Another field, or this one reset (a sent message): its text afresh,
        // not what the last one held (Chrome keeps one connection for all its fields).
        cached?.forget()
        val cls = info.inputType and InputType.TYPE_MASK_CLASS
        val variation = info.inputType and InputType.TYPE_MASK_VARIATION
        password = (cls == InputType.TYPE_CLASS_TEXT && variation in PASSWORDS) ||
            (cls == InputType.TYPE_CLASS_NUMBER && variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD)
        // An autofill service can insert a whole address in one edit. Keep
        // these fields out of word learning and previews even without a provider.
        val contact = contactField(info.inputType)
        noLearn = password || contact || info.imeOptions and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING != 0
        contactMode = localContactField(info.inputType, info.imeOptions)?.takeUnless { locked() }
        contactContext = false
        emailMinimum = emailThreshold(info.inputType, noLearn)
        addressToken = false
        ui.privatePreview = noLearn && !password &&
            uk.ccez.keys.core.privatePreview(info.inputType, info.imeOptions, info.hintText?.toString().orEmpty())
        aiField = !noLearn && uk.ccez.keys.core.aiAllowed(info.inputType, info.imeOptions)
        noCorrect = !suggestionsAllowed || contact || variation in ADDRESSES
        numeric = cls == InputType.TYPE_CLASS_NUMBER || cls == InputType.TYPE_CLASS_PHONE || cls == InputType.TYPE_CLASS_DATETIME
        rawKeys = info.inputType == InputType.TYPE_NULL
        sentenceCaps = uk.ccez.keys.core.sentenceCapitals(info.inputType, info.imeOptions, info.hintText?.toString().orEmpty())
        lastSpaceAt = 0L
        swiped = null
        page = if (cls == InputType.TYPE_CLASS_NUMBER || cls == InputType.TYPE_CLASS_PHONE || cls == InputType.TYPE_CLASS_DATETIME) Page.SYMBOLS else Page.LETTERS
        clearWord()
        lastFace = null
        fix = null
        autoSpace = false
        recent.clear()
        // The language last typed in this app, else the current one.
        val remembered = appLang(info.packageName)?.takeIf { it in engine.typingLanguages() }
        if (remembered != null && remembered != engine.currentLanguage()) engine.setCurrentLanguage(remembered)
        lang = engine.currentLanguage().also { l -> app.scope.launch { app.ensureWords(l) } }
        // Japanese words, to notice Japanese typed in romaji on another keyboard.
        if ("ja" in engine.typingLanguages()) app.scope.launch { app.ensureWords("ja") }
        romajiSwitch = null
        // A recording that outlived a reset keeps its panel, and a held mic its button.
        ui.panel = if (ui.voice != null) Panel.VOICE else Panel.KEYS
        ui.tools = ui.voice?.held == true
        ui.face = null
        ui.pictureNotice = null
        ui.suggestionNotice = null
        ui.bigPicture = null
        lastSuggest = null
        ui.password = password
        ui.chatApp = info.packageName in app.strings("apps.chat")
        ui.polite = info.packageName in app.strings("apps.polite")
        ui.allowReview(false)
        refresh()
        updateShift()
        updateBar()
        if (!ContactStore.ready) app.scope.launch {
            ContactStore.load(app)
            withContext(Dispatchers.Main) {
                if (editor === info && service.isInputViewShown && ui.panel == Panel.KEYS && ui.ask == null) updateBar()
            }
        }
        if (emailMinimum != null) app.scope.launch {
            val previous = Connect.senders
            Connect.refreshSenders(app)
            if (previous != Connect.senders) withContext(Dispatchers.Main) {
                if (editor === info && service.isInputViewShown && ui.panel == Panel.KEYS && ui.ask == null) updateBar()
            }
        }
        if (!noLearn && !rawKeys && !numeric && app.flag("buttons.clipboard")) {
            inbox = Incoming.listen(app) { ui.inboxVersion++ }
        }
    }

    /** The word put back to edit after a delete (not learned again unless it changes). */
    private var resumed: String? = null

    /** Load once per field or explicit advance. Typing doesn't skip the word. */
    suspend fun loadReview(slot: UiState.ReviewSlot, revision: Long) {
        val shown = slot.face
        if (shown != null && slot.revision != revision) {
            val available = withContext(Dispatchers.IO) { runCatching { Review.stillAvailable(shown) }.getOrDefault(true) }
            if (ui.activeReview !== slot) return
            if (!available) {
                ui.advanceReview(slot)
                return
            }
        }
        slot.revision = revision
        if (slot.face == null) {
            val pick = withContext(Dispatchers.IO) {
                runCatching {
                    Review.next(service, slot.previous, slot.swiped)?.let { (lang, word) ->
                        uk.ccez.keys.learn.Dictionaries.openInstalled(lang)
                        Review.face(service, lang, word)
                    }
                }.getOrNull()
            } ?: return
            if (ui.activeReview !== slot) return
            slot.face = pick
            Review.seen(service, pick.lang, pick.word)
        }
        val face = slot.face?.takeIf { it.meaning.isBlank() } ?: return
        val target = app.text("languages.default")
        val meaning = withContext(Dispatchers.IO) { Review.translate(face, target) } ?: return
        if (ui.activeReview === slot && target == app.text("languages.default")) slot.fillMeaning(face, meaning)
    }

    fun reviewOpen() = ui.review?.let { strip.openWord(it.lang, it.word) }

    fun reviewKnown() = saveReview { lang, word -> Review.known(service, lang, word) }

    fun reviewGrade(g: uk.ccez.keys.core.Grade) = saveReview { lang, word -> Review.grade(service, lang, word, g) }

    /** Keep the card until its grade or Known status is on disk. Ignore repeat taps while saving. */
    private var grading: kotlinx.coroutines.Job? = null
    private fun saveReview(save: (String, String) -> Boolean) {
        val slot = ui.activeReview ?: return
        val face = slot.face ?: return
        if (grading?.isActive == true) return
        grading = app.scope.launch(kotlinx.coroutines.Dispatchers.IO) {
            val saved = save(face.lang, face.word)
            kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) {
                if (!saved) {
                    toast("Review not saved. Check storage")
                } else if (ui.advanceReview(slot)) {
                    buzz(HapticFeedbackConstants.CONFIRM)
                }
            }
        }
    }

    fun reviewNext() { ui.activeReview?.let { ui.advanceReview(it, swiped = true) } }

    /** After a recovered error: the word as typed so far, and a clean slate. */
    fun recover() {
        closeVoice()
        runCatching { ic?.finishComposingText() }
        clearWord()
        fix = null
        autoSpace = false
        runCatching { refresh(); updateShift(); updateBar() }
    }

    fun finish() {
        keepFix()
        spokenChoices = emptyList()
        inbox?.cancel()
        strip.leaveField()
        lastSuggest = null
        Stats.flush()
        // An Ask chat goes with its field: left open, the next field's keys
        // (a password's too) went into it and Enter sent them to the AI.
        if (ui.ask != null) ask.close()
        // A held-mic answer still on its way isn't for the next field.
        closeVoice()
        ui.allowReview(false)
        if (!noLearn) rememberLang()
        // What's composing stays as typed (it'd be replaced by the next field's text otherwise).
        runCatching { if (conv.isNotEmpty() || romaji.isNotEmpty()) commitConv() else if (word.isNotEmpty()) ic?.finishComposingText() }
        clearWord()
        cached?.forget()
        emailMinimum = null
        contactMode = null
        contactContext = false
        recent.clear()
        editor = null
        ui.face = null
        ui.bar = Bar.Buttons
        autoSpace = false
        swiped = null
        app.saveWords()
    }

    /** A setting can change the bar and what Space will do to an unfinished word. */
    fun settingsChanged() {
        refresh()
        if (word.isNotEmpty()) updateBar()
    }

    fun refresh() {
        // `keys use` may have changed it.
        if (lang != engine.currentLanguage() && word.isEmpty() && conv.isEmpty() && romaji.isEmpty()) {
            lang = engine.currentLanguage()
        }
        // The converter is several MB: loaded off the main thread before the first kana.
        if (converting()) lang.let { l -> app.scope.launch { uk.ccez.keys.learn.Dictionaries.ensure(l); engine.convert(l, "") } }
        val face = app.flag("buttons.face")
        // Scripts without capitals (Thai, Korean, Hindi) put other letters on shift: no capitals by themselves.
        cased = engine.layout(lang, Page.LETTERS).rows.any { r -> r.keys.any { k -> k.kind == KeyKind.CHAR && k.text.lowercase() != k.text.uppercase() } }
        // Another language (`keys use`, a swipe): its capitals afresh.
        if (lang != shiftLang) { shiftLang = lang; if (shift != Shift.LOCK) updateShift() }
        var layout = withoutFace(engine.layout(lang, page), !face)
        if (page == Page.LETTERS && app.flag("typing.numbers")) layout = withNumbers(layout)
        view.layout = layout
        view.scale = (engine.setting("keyboard.height").toIntOrNull() ?: 100) / 100f
        view.swipe = app.flag("typing.swipe") && suggestionsAllowed && !converting() && !rawKeys && !numeric
        view.countTaps = learnsHere() && !numeric && !rawKeys
        val langs = engine.typingLanguages()
        view.spaceLabel = uk.ccez.keys.ui.Langs.of(service, lang)?.own ?: lang
        view.showArrows = langs.size > 1
        view.languages = langs.map { it to (uk.ccez.keys.ui.Langs.of(service, it)?.flag ?: it) }
        view.language = lang
        ui.keysHeightDp = keysHeightDp(view.scale, layout.rows.size)
    }

    // --- keys ---

    override fun onPress(key: Key) {
        buzz(HapticFeedbackConstants.KEYBOARD_TAP)
        if (app.flag("typing.sound")) {
            val am = service.getSystemService(AudioManager::class.java)
            am?.playSoundEffect(
                when (key.kind) {
                    KeyKind.BACKSPACE -> AudioManager.FX_KEYPRESS_DELETE
                    KeyKind.SPACE -> AudioManager.FX_KEYPRESS_SPACEBAR
                    KeyKind.ENTER -> AudioManager.FX_KEYPRESS_RETURN
                    else -> AudioManager.FX_KEYPRESS_STANDARD
                },
            )
        }
    }

    override fun onPopup(popup: Popup?) {
        val before = ui.popup
        ui.popup = popup
        when {
            popup != null && before == null -> buzz(HapticFeedbackConstants.LONG_PRESS)
            popup != null && before != null && popup.selected != before.selected -> buzz(HapticFeedbackConstants.CLOCK_TICK)
        }
    }

    private val vibrator: Vibrator? =
        if (Build.VERSION.SDK_INT >= 31) service.getSystemService(VibratorManager::class.java)?.defaultVibrator
        else @Suppress("DEPRECATION") service.getSystemService(Vibrator::class.java)

    /**
     * Through the vibrator itself: View.performHapticFeedback is skipped
     * when the phone's touch feedback is off, and the owner felt nothing.
     */
    private fun buzz(kind: Int) {
        if (!app.flag("typing.vibrate")) return
        val v = vibrator ?: return
        if (!v.hasVibrator()) return
        val (primitive, scale, fallback) = when (kind) {
            HapticFeedbackConstants.KEYBOARD_TAP -> Triple(VibrationEffect.Composition.PRIMITIVE_TICK, 0.7f, VibrationEffect.EFFECT_TICK)
            HapticFeedbackConstants.CLOCK_TICK -> Triple(VibrationEffect.Composition.PRIMITIVE_TICK, 0.4f, VibrationEffect.EFFECT_TICK)
            else -> Triple(VibrationEffect.Composition.PRIMITIVE_CLICK, 0.8f, VibrationEffect.EFFECT_CLICK)
        }
        val effect = if (Build.VERSION.SDK_INT >= 30 && v.areAllPrimitivesSupported(primitive)) {
            VibrationEffect.startComposition().addPrimitive(primitive, scale).compose()
        } else if (Build.VERSION.SDK_INT >= 29) {
            VibrationEffect.createPredefined(fallback)
        } else {
            VibrationEffect.createOneShot(if (fallback == VibrationEffect.EFFECT_TICK) 8L else 16L, VibrationEffect.DEFAULT_AMPLITUDE)
        }
        runCatching { v.vibrate(effect) }
    }

    override fun onChoice(text: String) = type(text)

    override fun onHoldSymbols() {
        if (lang != "ja" && lang != "zh") return
        buzz(HapticFeedbackConstants.LONG_PRESS)
        if (conv.isNotEmpty() || romaji.isNotEmpty()) commitConv()
        ui.panel = Panel.DRAW
    }

    /** A drawn character picked: in it goes. */
    fun putDrawn(text: String) {
        acted()
        ic?.commitText(text, 1)
        updateBar()
    }

    /** The last swiped word, while a pick from the bar may still replace it. */
    private data class Swipe(val text: String, val gap: String, val lang: String, val prev: String?, val end: Int?)
    private var swiped: Swipe? = null

    private fun keepSwipe() {
        val choice = swiped ?: return
        swiped = null
        noticeLanguage(choice.text)
        if (choice.prev != null && learnsHere()) learn(choice.lang, choice.prev, choice.text, false)
    }

    override fun onSwipe(path: String) {
        if (ui.ask != null || !activeBar || rawKeys || numeric) return
        keepSwipe()
        val words = swipeChoices(engine.swipe(lang, path), shift != Shift.OFF)
        if (words.isEmpty()) return
        val ic = ic ?: return
        acted()
        endWord(correct = true)
        val before = ic.getTextBeforeCursor(1, 0)?.toString().orEmpty()
        val w = words[0]
        val prev = prevWord(0)
        val gap = spaceAfterPick(ic.getTextAfterCursor(1, 0)?.firstOrNull(), noSpaces())
        val lead = if (!noSpaces() && before.isNotEmpty() && !before[0].isWhitespace()) " " else ""
        if (!ic.commitText(lead + w + gap, 1)) return
        lastSpaceAt = if (gap.isEmpty()) 0L else SystemClock.uptimeMillis()
        swiped = Swipe(w, gap, lang, prev.takeIf { learnsHere() }, selectionNow().caretPosition())
        if (shift == Shift.ONCE) setShift(Shift.OFF)
        // The strip, tips and capitals as after any word; then the swipe's other words in the bar.
        updateShift()
        updateBar()
        ui.bar = Bar.Words(words.getOrNull(1), w, words.getOrNull(2))
        ui.face = null
        autoSpace = gap.isNotEmpty()
    }

    override fun onRepeat(key: Key, heldMs: Long) {
        acted()
        deleting = true
        deleteWord()
        buzz(HapticFeedbackConstants.CLOCK_TICK)
    }

    /** Back to the start of the word (or the run of marks) before the cursor. */
    private fun deleteWord() {
        ui.ask?.let { a ->
            val t = a.input.trimEnd()
            val keep = t.dropLastWhile(::isWordChar).let { if (it.length == t.length) t.dropLast(1) else it }
            ui.ask = a.copy(input = keep)
            return
        }
        val ic = ic ?: return
        fix = null
        autoSpace = false
        if (conv.isNotEmpty() || romaji.isNotEmpty()) {
            clearWord()
            ic.setComposingText("", 1)
            ui.bar = Bar.Buttons
        } else if (word.isNotEmpty()) {
            clearWord()
            ic.setComposingText("", 1)
        } else {
            val before = ic.getTextBeforeCursor(64, 0)?.toString().orEmpty()
            val n = uk.ccez.keys.core.deleteSpan(before).toInt()
            if (n > 0) ic.deleteSurroundingTextInCodePoints(n, 0)
        }
        updateShift()
        updateBar()
    }

    override fun onKey(key: Key) {
        val t0 = System.nanoTime()
        try { handleKey(key) } finally { Stats.key(System.nanoTime() - t0) }
    }

    private fun handleKey(key: Key) {
        acted()
        deleting = key.kind == KeyKind.BACKSPACE
        ui.tools = false
        if (key.kind == KeyKind.BACKSPACE) swiped = null else if (key.kind !in PAGE_KEYS) keepSwipe()
        if (key.kind != KeyKind.BACKSPACE) romajiSwitch = null
        if (key.kind != KeyKind.BACKSPACE) lastFace = null
        // Changing pages types nothing, nor does a space where one was put in already.
        val silent = key.kind in PAGE_KEYS || key.kind == KeyKind.SPACE && autoSpace && word.isEmpty()
        if (key.kind != KeyKind.BACKSPACE && !silent) keepFix()
        when (key.kind) {
            KeyKind.CHAR -> type(if (shift != Shift.OFF && key.alt.isNotEmpty()) key.alt else key.text)
            KeyKind.SHIFT -> {
                val now = SystemClock.uptimeMillis()
                shift = when {
                    now - lastShiftTap < 300 -> Shift.LOCK
                    shift == Shift.OFF -> Shift.ONCE
                    else -> Shift.OFF
                }
                lastShiftTap = now
                view.shift = shift
                shiftByHand = shift != Shift.OFF
            }
            KeyKind.BACKSPACE -> backspace()
            KeyKind.SYMBOLS -> setPage(Page.SYMBOLS)
            KeyKind.MORE -> setPage(Page.SYMBOLS_MORE)
            KeyKind.LETTERS -> setPage(Page.LETTERS)
            KeyKind.FACE -> {
                endWord(correct = false)
                ui.panel = Panel.FACE
            }
            KeyKind.SPACE -> space()
            KeyKind.ENTER -> enter()
        }
    }

    private fun appLang(pkg: String?): String? =
        pkg?.let { service.getSharedPreferences("app-languages", android.content.Context.MODE_PRIVATE).getString(it, null) }

    private fun rememberLang() {
        val pkg = editor?.packageName ?: return
        service.getSharedPreferences("app-languages", android.content.Context.MODE_PRIVATE).edit().putString(pkg, lang).apply()
    }

    fun polite() = ui.polite

    /** Hold 🔊: this app's translations switch between casual and polite. */
    fun flipRegister() {
        val pkg = editor?.packageName ?: return
        val l = app.strings("apps.polite")
        val next = if (pkg in l) l - pkg else l + pkg
        engine.setSetting("apps.polite", org.json.JSONArray(next).toString())
        app.settingsChanged()
        buzz(HapticFeedbackConstants.CONTEXT_CLICK)
        ui.polite = pkg in next
        updateBar()
    }

    override fun onLanguage(code: String) {
        view.auto = false
        if (code == lang) return
        if (code == "ja" || code == "zh") app.scope.launch { uk.ccez.keys.learn.Dictionaries.ensure(code) }
        buzz(HapticFeedbackConstants.CONTEXT_CLICK)
        endWord(correct = false)
        engine.setCurrentLanguage(code)
        lang = code
        recent.clear()
        app.scope.launch { app.ensureWords(lang) }
        refresh()
        updateShift()
        updateBar()
    }

    override fun onSpaceSwipe(step: Int) {
        view.auto = false
        buzz(HapticFeedbackConstants.CONTEXT_CLICK)
        endWord(correct = false)
        lang = engine.stepLanguage(step)
        recent.clear()
        app.scope.launch { app.ensureWords(lang) }
        refresh()
        updateShift()
        updateBar()
    }

    private fun setPage(p: Page) {
        page = p
        refresh()
    }

    fun type(text: String) {
        keepFix()
        acted()
        lastFace = null
        ui.ask?.let { a ->
            val t = if (caps) text.uppercase() else text
            ui.ask = a.copy(input = a.input + t)
            if (shift == Shift.ONCE) setShift(Shift.OFF)
            return
        }
        val ic = ic ?: return
        if (rawKeys) {
            val t = if (caps) text.uppercase() else text
            cached?.forget()
            t.forEach { service.sendKeyChar(it) }
            if (shift == Shift.ONCE) setShift(Shift.OFF)
            return
        }
        if (converting() && !noCorrect && text.length == 1 && text[0].isLetter() && text[0].code < 128) {
            autoSpace = false
            if (lang == "ja") {
                val r = engine.romaji(romaji + text.lowercase(), false)
                conv.append(r.kana)
                romaji = r.pending
            } else {
                conv.append(text.lowercase())
            }
            if (shift == Shift.ONCE) setShift(Shift.OFF)
            updateBar()
            return
        }
        if (converting() && (conv.isNotEmpty() || romaji.isNotEmpty())) commitConv()
        if (telexOn() && !noCorrect && text.length == 1 && text[0].isLetter() && text[0].code < 128) {
            autoSpace = false
            if (telexRaw.isEmpty() && word.isNotEmpty()) telexRaw.append(word)
            telexRaw.append(if (caps) text.uppercase() else text)
            word.setLength(0)
            word.append(engine.telex(telexRaw.toString()))
            ic.setComposingText(word, 1)
            if (shift == Shift.ONCE) setShift(Shift.OFF)
            updateBar()
            return
        }
        if (text.length == 1 && Hangul.isJamo(text[0]) && !password) {
            autoSpace = false
            if (jamo.isEmpty()) jamoBase = word.toString()
            jamo.append(text)
            word.setLength(0)
            word.append(jamoBase).append(Hangul.compose(jamo))
            ic.setComposingText(word, 1)
            if (shift == Shift.ONCE) setShift(Shift.OFF)
            updateBar()
            return
        }
        // "3." + "1": the space put in after the mark goes ("3.14").
        if (autoSpace && word.isEmpty() && text.length == 1 && text[0].isDigit() &&
            uk.ccez.keys.core.digitJoins(ic.getTextBeforeCursor(3, 0)?.toString().orEmpty())
        ) {
            ic.deleteSurroundingText(1, 0)
            autoSpace = false
        }
        if (autoSpaceSwap(text, ic)) return
        if (text.length <= 2 && text.all(::isWordChar) && !password && !numeric) {
            val t = if (caps) text.uppercase() else text
            // A non-letter amid Korean or Telex letters: what's shown so far is the word now.
            jamo.setLength(0)
            jamoBase = ""
            telexRaw.setLength(0)
            if (word.isNotEmpty() || !resumeWord(ic, t)) {
                if (ic.setComposingText(word.toString() + t, 1)) {
                    word.append(t)
                } else if (word.isEmpty()) {
                    beforeApostrophe = null
                    ic.commitText(t, 1)
                }
            }
            if (shift == Shift.ONCE) setShift(Shift.OFF)
            updateBar()
            return
        }
        // A separator within a sender address must not correct the first
        // part of the name or add a space after a dot.
        val joining = text.length == 1 && text[0] in "._+@" && currentEmail(ic, text) != null
        endWord(correct = !joining, joiningEmail = joining, undoable = true)
        val t = if (caps && text.length == 1) text.uppercase() else text
        // A space after . , ! ? and what closes ) ] } " (not in addresses, numbers, or scripts without spaces).
        val spaced = !joining && text.length == 1 && !noCorrect && !numeric && !noSpaces() &&
            uk.ccez.keys.core.spaceAfterMark(ic.getTextBeforeCursor(CachedInput.READ, 0)?.toString().orEmpty() + t)
        val ending = if (spaced) "$t " else t
        if (ic.commitText(ending, 1)) {
            fix = fix?.copy(after = ending)
        } else keepFix()
        if (shift == Shift.ONCE) setShift(Shift.OFF)
        autoSpace = spaced
        updateShift()
        updateBar()
    }

    /**
     * Letters typed right after a word (the cursor put back at its end) go on
     * with it: "swim" + "m" is "swimm", and the bar offers "swimming".
     */
    private fun resumeWord(ic: InputConnection, addition: String): Boolean {
        if (noSpaces()) return false
        val before = ic.getTextBeforeCursor(40, 0)?.toString().orEmpty()
        val tail = before.takeLastWhile(::isWordChar)
        if (tail.isEmpty() || tail.length >= 40) return false
        val after = ic.getTextAfterCursor(1, 0) ?: return false
        if (after.isNotEmpty() && isWordChar(after[0])) return false
        val end = selectionNow().caretPosition() ?: return false
        if (!ic.replaceAtCaret(end, tail, replacement = tail + addition, composing = true)) return false
        word.append(tail).append(addition)
        resumedEnd = end + addition.length
        return true
    }

    // Wait for a boundary. The first letter of a quoted word can look
    // exactly like a suffix until the rest of the word arrives.
    private fun joinSuffix(ic: InputConnection, picked: PickedWord) {
        val suffix = word.toString()
        if (!picked.takes(suffix)) return
        val end = picked.end + suffix.length
        if (ic.replaceAtCaret(selectionNow().caretPosition(), picked.text + " " + suffix,
                replacement = picked.text + suffix, composing = true, expectedEnd = end)) {
            word.insert(0, picked.text)
            resumedEnd = end - 1
        } else {
            // The suffix was already entered. Keep the field intact on refusal.
            ic.finishComposingText()
            clearWord()
        }
    }

    /** After a word we spaced ourselves, ".,!?" go before that space. */
    private fun autoSpaceSwap(text: String, ic: InputConnection): Boolean {
        if (!autoSpace || word.isNotEmpty()) { autoSpace = false; return false }
        autoSpace = false
        val before = ic.getTextBeforeCursor(CachedInput.READ, 0)?.toString().orEmpty()
        val quote = lang == "en" && (text == "'" || text == "’") && before.endsWith(' ')
        val closes = quote && closesSingleQuote(before)
        if (quote && !closes) {
            val stem = before.dropLast(1).takeLastWhile { it.isLetter() }
            if (stem.length in 1..39) {
                beforeApostrophe = selectionNow().caretPosition()?.let { PickedWord(stem, it) }
                return false
            }
        }
        val swap = if (closes) "$text " else uk.ccez.keys.core.markAfterSpace(lang, text, before)
        if (swap != null) {
            if (before.endsWith(" ")) {
                ic.deleteSurroundingText(1, 0)
                ic.commitText(swap, 1)
                updateShift()
                autoSpace = true
                updateBar()
                return true
            }
        }
        return false
    }

    /** Commits the composing word, corrected when `correct`. Returns it. */
    private fun endWord(correct: Boolean, joiningEmail: Boolean = false, undoable: Boolean = false): String? {
        keepFix()
        // Kana or pinyin not yet converted goes in as typed.
        if (conv.isNotEmpty() || romaji.isNotEmpty()) { commitConv(); return null }
        if (word.isEmpty()) return null
        val ic = ic ?: return null
        val resumedWord = resumed
        if (joiningEmail || addressToken) {
            val literal = word.toString()
            ic.commitText(literal, 1)
            clearWord()
            fix = null
            return literal
        }
        beforeApostrophe?.let { joinSuffix(ic, it) }
        if (word.isEmpty()) return null
        // A selection callback can invalidate the window used for the bar
        // before Space arrives. Recheck the offset before accepting a fix.
        if (correct && !noCorrect && learnsHere() && !noSpaces()) ic.readForSuggestions(word.toString())
        // Letters after the cursor: the word goes on there, and isn't corrected as if it ended here.
        val inside = ic.getTextAfterCursor(1, 0)?.toString().orEmpty().let { it.isNotEmpty() && isWordChar(it[0]) }
        @Suppress("NAME_SHADOWING") val correct = correct && !inside
        val (head, typed) = lastWordOf(word.toString())
        val prev = if (head.isNotEmpty()) lastWordOf(head).second else prevWord(word.length)
        val proposed = if (correct && !noCorrect) suggestFor(typed).correction?.let { head + it } else null
        val end = if (undoable && proposed != null) correctionEnd(selectionNow(), head + typed, proposed) else null
        val fixed = proposed?.takeIf { !undoable || end != null }
        val out = fixed ?: (head + typed)
        val committed = ic.commitText(out, 1)
        if (fixed != null && committed) Stats.fixes.incrementAndGet()
        clearWord()
        // What was typed tells the language, not what it became; the word is
        // learned in the language it turned out to be ("chez" in French, never
        // in English, where it would stop counting as foreign).
        noticeLanguage(typed)
        val canLearn = committed && learnsHere() && out != resumedWord && (proposed == null || fixed != null)
        if (end != null && committed) {
            fix = PendingFix(head + typed, out, lang, prev.takeIf { canLearn }, end)
        } else if (canLearn) {
            learn(lang, prev, lastWordOf(out).second, false)
        }
        return out
    }

    /** Japanese noticed in romaji: the language before and the word as typed, while backspace can undo it. */
    private var romajiSwitch: Pair<String, String>? = null

    /** "konnichiha" typed on another keyboard: on to Japanese, the word as kana to convert. */
    private fun toJapanese(kana: String, typed: String) {
        val before = lang
        clearWord()
        lang = "ja"
        engine.setCurrentLanguage("ja")
        recent.clear()
        view.auto = true
        refresh()
        conv.append(kana)
        romajiSwitch = before to typed
        updateBar()
        app.log("info", "romaji-noticed", "from" to before)
    }

    /** Backspace right after: back to the language before, the word as typed and kept. */
    private fun undoJapanese(): Boolean {
        val (before, typed) = romajiSwitch ?: return false
        romajiSwitch = null
        if (romaji.isNotEmpty() || conv.toString() != engine.romaji(typed, true).kana) return false
        val ic = ic ?: return false
        clearWord()
        lang = before
        engine.setCurrentLanguage(before)
        view.auto = false
        refresh()
        word.append(typed)
        resumed = typed
        ic.setComposingText(word, 1)
        if (learnsHere()) learn(lang, prevWord(typed.length), typed, true)
        buzz(HapticFeedbackConstants.CONTEXT_CLICK)
        updateBar()
        return true
    }

    /** The last suggestions asked for: a word's are asked while typing it and again as it ends. */
    private var lastSuggest: Triple<String, String, Suggestions>? = null

    /** Ordered with the text before in mind (the word before, the paragraph). */
    private fun suggestFor(typed: String): Suggestions {
        val context = ic?.predictionContext(CachedInput.READ)
        val before = context.orEmpty()
        val key = "${app.settingsVersion.value}\u0000${app.dictionaryVersion}\u0000$lang\u0000$before"
        val suggestions = lastSuggest?.takeIf { it.first == key && it.second == typed }?.third
            ?: engine.suggestIn(lang, typed, before).also { lastSuggest = Triple(key, typed, it) }
        // Let a spelling restored with Backspace survive the next Space,
        // even when the contraction will lead again in a new word.
        return when {
            context == null -> suggestions.copy(correction = null)
            typed != resumed -> suggestions
            suggestions.preferFirst -> suggestions.copy(correction = null, preferFirst = false, typedKnown = true)
            // Backspace only took back a space. A dictated name stays as it was said.
            else -> suggestions.copy(correction = null)
        }
    }

    /**
     * Words typed here may be learned: not where learning is refused, nor
     * where addresses, usernames and codes go (email and web fields, a single
     * line with no suggestions). Those went into the word store and the
     * nightly backup (review, 2026-11-13).
     */
    private fun learnsHere() = !noLearn && !noCorrect && ContactStore.ready && !contactContext

    /** What the core learns changes its suggestions: the last ones are dropped. */
    private fun learn(l: String, prev: String, w: String, strong: Boolean) {
        lastSuggest = null
        // A new word at a sentence's start (nothing before it on the line, or a
        // mark) has the capital the start gave it, not its own: learned without.
        val own = if (prev.isBlank() && w.length > 1 && w[0].isUpperCase() && w.drop(1).none { it.isUpperCase() } && !engine.knowsWord(l, w)) {
            w[0].lowercase() + w.substring(1)
        } else w
        engine.learn(l, prev, own, strong)
        // On disk now and then too, not only when the keyboard closes (Android may end it first).
        if (strong || ++learned % 25 == 0) app.saveWords()
    }
    private var learned = 0

    /** The last words typed in this field, for noticing their language. */
    private val recent = ArrayDeque<String>()

    private fun noticeLanguage(w: String) {
        if (noLearn || !suggestionsAllowed || !w.any { it.isLetter() }) return
        recent.addLast(w)
        while (recent.size > 2) recent.removeFirst()
        // One clearly foreign word, else the last two together.
        val to = engine.detectLanguage(lang, listOf(w)) ?: engine.detectLanguage(lang, recent.toList()) ?: return
        lang = to
        engine.setCurrentLanguage(to)
        app.scope.launch { app.ensureWords(to) }
        recent.clear()
        view.auto = true
        refresh()
        app.log("info", "language-noticed", "to" to to)
    }

    private fun space() {
        ui.ask?.let { a -> ui.ask = a.copy(input = a.input + " "); return }
        val ic = ic ?: return
        if (rawKeys) { cached?.forget(); service.sendKeyChar(' '); return }
        if (converting() && (conv.isNotEmpty() || romaji.isNotEmpty())) {
            (ui.bar as? Bar.Convert)?.words?.firstOrNull()?.let { pickConversion(it) } ?: run { commitConv(); updateBar() }
            return
        }
        val now = SystemClock.uptimeMillis()
        if (word.isNotEmpty()) {
            val typed = word.toString()
            if (autoRomaji(app.flag("typing.autocorrect"), noCorrect || noLearn || addressToken, typed, resumed)) {
                engine.romajiWord(lang, typed)?.let { kana -> toJapanese(kana, typed); return }
            }
            endWord(correct = true, undoable = true)
            if (!ic.commitText(" ", 1)) keepFix()
        } else if (autoSpace && ic.getTextBeforeCursor(2, 0)?.toString()?.let { it.length == 2 && it[1] == ' ' && it[0] in AUTO_SPACED } == true) {
            // The space after a mark is there already.
        } else {
            val before = ic.getTextBeforeCursor(2, 0)?.toString().orEmpty()
            val period = periodShortcut(lastSpaceAt, now, noCorrect || noLearn || numeric || noSpaces()) &&
                app.flag("typing.double_space_period") && uk.ccez.keys.core.spaceMakesStop(before)
            if (!period || !ic.replaceAtCaret(selectionNow().caretPosition(), " ", replacement = ". ")) {
                ic.commitText(" ", 1)
            }
        }
        lastSpaceAt = now
        autoSpace = false
        updateShift()
        updateBar()
    }

    private fun backspace() {
        Stats.deletes.incrementAndGet()
        deleteOne()
    }

    private fun deleteOne() {
        ui.ask?.let { a -> if (a.input.isNotEmpty()) ui.ask = a.copy(input = a.input.substring(0, a.input.offsetByCodePoints(a.input.length, -1))); return }
        val ic = ic ?: return
        if (undoJapanese()) return
        if (converting() && (conv.isNotEmpty() || romaji.isNotEmpty())) {
            if (romaji.isNotEmpty()) romaji = romaji.dropLast(1) else conv.setLength(conv.length - 1)
            showConv()
            if (conv.isEmpty() && romaji.isEmpty()) updateBar()
            return
        }
        autoSpace = false
        beforeApostrophe = null
        val face = lastFace
        lastFace = null
        if (face != null && word.isEmpty() && ic.getTextBeforeCursor(face.length, 0)?.toString() == face) {
            ic.deleteSurroundingText(face.length, 0)
            updateShift()
            updateBar()
            return
        }
        val f = fix
        if (f != null && word.isEmpty()) {
            val mark = f.after.trimEnd()
            val end = selectionNow().caretPosition()
            if (ic.replaceAtCaret(end, f.replacement + f.after, expectedEnd = f.end,
                    replacement = f.typed + mark, composing = mark.isEmpty())) {
                fix = null
                if (mark.isEmpty()) {
                    word.append(f.typed)
                    resumed = f.typed
                } else updateShift()
                Stats.undone.incrementAndGet()
                if (f.previous != null && learnsHere()) learn(f.language, f.previous, f.typed, true)
                buzz(HapticFeedbackConstants.CONTEXT_CLICK)
                updateBar()
                return
            }
            // A failed undo at the original caret isn't acceptance.
            if (end != null && end != f.end) keepFix() else fix = null
        }
        if (telexRaw.isNotEmpty()) {
            telexRaw.setLength(telexRaw.length - 1)
            word.setLength(0)
            word.append(engine.telex(telexRaw.toString()))
            ic.setComposingText(word, 1)
            if (word.isEmpty()) updateShift()
            updateBar()
            return
        }
        if (jamo.isNotEmpty()) {
            jamo.setLength(jamo.length - 1)
            word.setLength(0)
            word.append(jamoBase).append(Hangul.compose(jamo))
            if (jamo.isEmpty()) jamoBase = ""
            ic.setComposingText(word, 1)
            updateBar()
            return
        }
        if (word.isNotEmpty()) {
            word.setLength(word.offsetByCodePoints(word.length, -1))
            ic.setComposingText(word, 1)
            updateBar()
            if (word.isEmpty()) updateShift()
            return
        }
        if (!ic.getSelectedText(0).isNullOrEmpty()) {
            ic.commitText("", 1)
        } else {
            val before = ic.getTextBeforeCursor(16, 0)?.toString().orEmpty()
            if (before.isEmpty()) {
                cached?.forget()
                service.sendDownUpKeyEvents(android.view.KeyEvent.KEYCODE_DEL)
            } else {
                // One whole character, emoji and flags included.
                val it = BreakIterator.getCharacterInstance()
                it.setText(before)
                val start = it.preceding(before.length).coerceAtLeast(0)
                val deleted = ic.deleteSurroundingText(before.length - start, 0)
                // Back onto a word (its space deleted): it's being typed again, with its corrections offered.
                if (deleted && before.substring(start) == " " && !noCorrect && !numeric && !converting() &&
                    resumeWord(ic, "")) resumed = word.toString()
            }
        }
        updateShift()
        updateBar()
    }

    private fun enter() {
        if (ui.ask != null) { ask.send(); return }
        val ic = ic ?: return
        if (converting() && (conv.isNotEmpty() || romaji.isNotEmpty())) { commitConv(); updateBar(); return }
        endWord(correct = false)
        val info = editor
        val action = (info?.imeOptions ?: 0) and EditorInfo.IME_MASK_ACTION
        val noAction = (info?.imeOptions ?: 0) and EditorInfo.IME_FLAG_NO_ENTER_ACTION != 0
        val multiLine = (info?.inputType ?: 0) and InputType.TYPE_TEXT_FLAG_MULTI_LINE != 0
        if (!noAction && !multiLine && action != EditorInfo.IME_ACTION_NONE && action != EditorInfo.IME_ACTION_UNSPECIFIED) {
            ic.performEditorAction(action)
            updateShift()
        } else {
            cached?.forget()
            newlineAt = SystemClock.uptimeMillis()
            service.sendKeyChar('\n')
            // The app takes the key in a moment: the new line is counted on.
            updateShift(pending = "\n")
            updateBar(newLine = true)
            return
        }
        updateBar()
    }

    // --- the bar ---

    private fun currentEmail(input: CachedInput, extra: String = ""): EmailMatch? {
        val minimum = emailMinimum ?: return null
        val senders = Connect.senders
        if (senders.isEmpty()) return null
        val before = input.getTextBeforeCursor(CachedInput.READ, 0)?.toString() ?: return null
        val after = input.getTextAfterCursor(2, 0)?.toString() ?: return null
        return emailMatch(before + extra, after, senders, if (extra.isEmpty()) minimum else 1)
    }

    private fun currentContact(input: CachedInput): ContactMatch? {
        val mode = contactMode ?: return null
        val profile = ContactStore.profile ?: return null
        val before = input.getTextBeforeCursor(CachedInput.READ, 0)?.toString() ?: return null
        val after = input.getTextAfterCursor(2, 0)?.toString() ?: return null
        return profile.match(before, after, mode)
    }

    /** Re-read the editor on tap. Both kinds of completion bypass word
     * learning and auto-spacing. Only the matched prefix is replaced. */
    fun pickCompletion(bar: Bar.Words, label: String) {
        val input = ic ?: return
        val info = editor ?: return
        if (!activeEditor || bar !== ui.bar || label !in bar.visible(null)) return
        input.forget()
        val prefix = bar.contactPrefix ?: bar.emailPrefix ?: return
        val address = if (bar.contactPrefix != null) {
            if (locked() || contactMode != localContactField(info.inputType, info.imeOptions)) return
            currentContact(input)?.takeIf { it.prefix == prefix }?.resolve(label)
        } else {
            if (noLearn) return
            currentEmail(input)?.takeIf { it.prefix == prefix && label in it.choices }?.let { label }
        }
        if (address == null || !input.getSelectedText(0).isNullOrEmpty()) {
            updateBar()
            return
        }
        acted()
        lastFace = null
        fix = null
        autoSpace = false
        swiped = null
        input.beginBatchEdit()
        try {
            input.finishComposingText()
            clearWord()
            if (input.deleteSurroundingText(prefix.length, 0)) {
                if (input.commitText(address, 1)) {
                    tick()
                    Stats.picks.incrementAndGet()
                } else input.commitText(prefix, 1)
            }
        } finally {
            input.endBatchEdit()
        }
        updateShift()
        updateBar()
    }

    /** A cell tapped: that word, then a space. */
    fun pick(text: String, isTyped: Boolean) {
        val ic = ic ?: return
        val bar = ui.bar as? Bar.Words ?: return
        if (!activeBar || text !in bar.visible(ui.face) || isTyped != (text == bar.typed)) return
        ic.forget()
        val swipe = swiped
        swiped = null
        keepFix()
        tick()
        Stats.picks.incrementAndGet()
        acted()
        lastFace = null
        if (swipe != null) {
            val end = selectionNow().caretPosition()
            if (ic.replaceAtCaret(end, swipe.text + swipe.gap, expectedEnd = swipe.end,
                    replacement = text + swipe.gap)) {
                noticeLanguage(text)
                if (swipe.prev != null && learnsHere()) learn(swipe.lang, swipe.prev, text, true)
            } else {
                noticeLanguage(swipe.text)
                if (swipe.prev != null && learnsHere()) learn(swipe.lang, swipe.prev, swipe.text, false)
            }
            updateShift()
            updateBar()
            return
        }
        colon?.let { name ->
            colon = null
            if (word.toString() == name && ic.replaceAtCaret(selectionNow().caretPosition(), ":$name", replacement = text)) {
                clearWord()
                updateShift()
            }
            updateBar()
            return
        }
        runsInto?.let { after ->
            runsInto = null
            val next = ic.getTextAfterCursor(after.length + 1, 0)?.getOrNull(after.length)
            val prev = prevWord(word.length)
            // Move past a single existing space, preserving other separators.
            val existing = if (next == ' ') " " else ""
            val gap = spaceAfterPick(next, noSpaces())
            if (word.isNotEmpty() && (next == null || !isWordChar(next)) &&
                ic.replaceAtCaret(selectionNow().caretPosition(), word.toString(), after + existing, text + gap + existing)) {
                clearWord()
                autoSpace = gap.isNotEmpty()
                lastSpaceAt = if (autoSpace) SystemClock.uptimeMillis() else 0L
                if (learnsHere()) learn(lang, prev, text, true)
                updateShift()
            }
            updateBar()
            return
        }
        // A fix for the word the cursor was put in: it takes that word's place.
        around?.let { (before, after) ->
            around = null
            // Still the word it was worked out for (the cursor may have moved since).
            val now = ic.getSelectedText(0).isNullOrEmpty() &&
                ic.getTextBeforeCursor(40, 0)?.toString()?.takeLastWhile(::isWordChar) == before &&
                ic.getTextAfterCursor(40, 0)?.toString()?.takeWhile(::isWordChar) == after
            if (!now) {
                updateBar()
                return
            }
            if (ic.replaceAtCaret(selectionNow().caretPosition(), before, after, text)) {
                if (learnsHere()) learn(lang, prevWord(text.length), text, true)
                updateShift()
            }
            updateBar()
            return
        }
        // Thai: the pick takes the last word's place; the words before it stay.
        val head = lastWordOf(word.toString()).first
        val prev = if (head.isNotEmpty()) lastWordOf(head).second else prevWord(word.length)
        // A prediction right after a word (no space yet) gets one; Japanese,
        // Chinese and Thai take none.
        val gap = if (word.isEmpty() && !noSpaces()) ic.getTextBeforeCursor(1, 0)?.toString()?.lastOrNull()?.takeIf(::isWordChar)?.let { " " } ?: "" else ""
        val tail = spaceAfterPick(ic.getTextAfterCursor(1, 0)?.firstOrNull(), noSpaces())
        if (!ic.getSelectedText(0).isNullOrEmpty() ||
            word.isNotEmpty() && ic.getTextBeforeCursor(word.length, 0)?.toString() != word.toString() ||
            !ic.commitText(head + gap + text + tail, 1)) {
            updateBar()
            return
        }
        val context = pickContext(prev, resumed, text)
        clearWord()
        if (learnsHere()) learn(lang, context, text, isTyped)
        autoSpace = tail.isNotEmpty()
        lastSpaceAt = if (autoSpace) SystemClock.uptimeMillis() else 0L
        updateShift()
        updateBar()
    }

    // The literal spelling normally stays available even outside the dictionary.
    // Hide it for this composition too if it was the one the owner just removed.
    private var dismissedTyped: String? = null

    fun holdWord(text: String) {
        val bar = ui.bar as? Bar.Words ?: return
        if (!activeBar || !learnsHere() || bar.emailPrefix != null || bar.contactPrefix != null || bar.byName || text == bar.emoji || text !in bar.visible(ui.face)) return
        holdBuzz()
        if (!engine.removeWord(lang, text)) {
            ui.suggestionNotice = UiState.SuggestionNotice("Can’t delete this word")
            return
        }
        if (text == bar.typed) dismissedTyped = text
        lastSuggest = null
        updateBar()
        app.saveWords { saved ->
            ui.suggestionNotice = UiState.SuggestionNotice(if (saved) "Deleted" else "Couldn’t save deletion")
        }
    }

    private fun toast(text: String) = runCatching { android.widget.Toast.makeText(service, text, android.widget.Toast.LENGTH_SHORT).show() }

    /** Same delivery and feedback in the bar and the clipboard panel. */
    fun sendShot(uri: android.net.Uri, current: Boolean = false): Boolean {
        buzz(HapticFeedbackConstants.KEYBOARD_TAP)
        val result = runCatching {
            val input = checkNotNull(ic)
            val info = checkNotNull(editor)
            check(!password)
            acted()
            endWord(correct = false)
            uk.ccez.keys.learn.Shots.send(service, input, info, uri, current)
        }.getOrDefault(ImageDelivery.FAILED)
        // The system may suppress an IME's toast. Use the clipboard's own
        // status instead, including when a paste was only dispatched.
        ui.pictureNotice = when (result) {
            ImageDelivery.INSERTED -> null
            ImageDelivery.PASTE_REQUESTED -> "Paste requested"
            ImageDelivery.COPIED -> "Copied only"
            ImageDelivery.FAILED -> "Couldn’t paste"
        }
        return result == ImageDelivery.INSERTED || result == ImageDelivery.PASTE_REQUESTED
    }

    /** Read at tap time. History can be stale, truncated or trimmed, and
     * the newest screenshot might never have been copied at all. */
    fun pasteCurrent() {
        if (password || !app.flag("buttons.clipboard")) return
        val clip = runCatching { service.getSystemService(android.content.ClipboardManager::class.java)?.primaryClip }.getOrNull()
        if (clip == null || clip.itemCount == 0) {
            ui.pictureNotice = "Clipboard empty"
            return
        }
        val item = clip.getItemAt(0)
        val text = item.text
        val image = item.uri?.takeIf { clip.description.hasMimeType("image/*") }
        ui.pictureNotice = null
        ui.tools = false
        if (clip.itemCount == 1 && image != null) {
            if (!sendShot(image, current = true)) return
        } else if (clip.itemCount == 1 && !text.isNullOrEmpty()) {
            paste(text.toString())
        } else {
            // Let the editor handle other rich content and multiple items.
            acted()
            tick()
            endWord(correct = false)
            if (ic?.performContextMenuAction(android.R.id.paste) != true) {
                ui.pictureNotice = "Couldn’t paste"
                return
            }
        }
        if (ui.panel != Panel.KEYS) showKeys()
    }

    /** A copy tapped in the clipboard: in it goes, with a tick. */
    fun paste(text: String) {
        acted()
        lastFace = null
        autoSpace = false
        keepFix()
        buzz(HapticFeedbackConstants.KEYBOARD_TAP)
        endWord(correct = false)
        ic?.commitText(text, 1)
        updateShift()
        updateBar()
    }

    /** The face just put in, as it went in (spaces too): backspace right after takes it all. */
    private var lastFace: String? = null

    /** Before space, replace only the word still being composed. After space, append. */
    fun pickEmoji(bar: Bar.Words) {
        val face = bar.emoji ?: return
        if (!activeBar || ui.bar !== bar) return
        if (bar.typed == null) {
            insertFace(face)
            return
        }
        val input = ic ?: return
        val (head, typed) = lastWordOf(word.toString())
        if (typed != bar.typed || input.getTextBeforeCursor(typed.length, 0)?.toString() != typed ||
            !input.getSelectedText(0).isNullOrEmpty() || input.getTextAfterCursor(1, 0)?.firstOrNull()?.let(::isWordChar) == true) return
        acted()
        tick()
        input.commitText(head + face, 1)
        clearWord()
        lastFace = face
        fix = null
        autoSpace = false
        updateShift()
        updateBar()
    }

    fun insertFace(text: String) {
        acted()
        endWord(correct = false)
        val ic = ic ?: return
        buzz(HapticFeedbackConstants.KEYBOARD_TAP)
        val before = ic.getTextBeforeCursor(1, 0)?.toString().orEmpty()
        val after = ic.getTextAfterCursor(1, 0)?.toString().orEmpty()
        // A kaomoji gets a space on each side (owner, 2026-11-15), an emoji
        // none: one character as seen (a flag, a skin tone, a joined family)
        // is an emoji, however many UTF-16 units it takes.
        val kaomoji = graphemes(text) > 1
        val gap = if (kaomoji && before.isNotEmpty() && !before[0].isWhitespace()) " " else ""
        val tail = if (kaomoji && (after.isEmpty() || !after[0].isWhitespace())) " " else ""
        val out = gap + text + tail
        ic.commitText(out, 1)
        lastFace = out
        updateShift()
        updateBar()
    }

    /** A tick for a button tapped in a panel or settings. */
    fun tick() = buzz(HapticFeedbackConstants.KEYBOARD_TAP)

    private fun graphemes(t: String): Int {
        val it = android.icu.text.BreakIterator.getCharacterInstance()
        it.setText(t)
        var n = 0
        while (it.next() != android.icu.text.BreakIterator.DONE) n++
        return n
    }

    fun currentLanguage() = lang

    fun openCamera() {
        endWord(correct = false)
        service.startActivity(android.content.Intent(service, CameraActivity::class.java)
            .putExtra("vocabulary", aiField && !ui.password && !ui.privatePreview && !noLearn)
            .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    /** For the face panel's own bottom row. */
    fun press(kind: KeyKind) {
        acted()
        if (kind != KeyKind.BACKSPACE) lastFace = null
        when (kind) {
            KeyKind.SPACE -> space()
            KeyKind.BACKSPACE -> backspace()
            KeyKind.ENTER -> enter()
            else -> {}
        }
    }

    fun showKeys(target: Page = page) {
        page = target
        ui.bigPicture = null
        ui.tools = false
        ui.panel = Panel.KEYS
        refresh()
    }

    private fun updateBar(newLine: Boolean = false) {
        if (editor == null) return
        ui.card = null
        val inConversion = converting() && (conv.isNotEmpty() || romaji.isNotEmpty())
        if (!inConversion && word.isNotEmpty() && learnsHere() && !numeric && !rawKeys && !noSpaces()) {
            ic?.readForSuggestions(word.toString())
        }
        val input = ic.takeUnless { password || newLine || rawKeys }
        val contact = if (inConversion) null else input?.let { currentContact(it) }
        // Keep a saved value private even when punctuation or another word
        // follows it. Do not give a partial or completed match to the strip.
        val profile = ContactStore.profile
        val before = if (profile != null) input?.getTextBeforeCursor(CachedInput.READ, 0)?.toString().orEmpty() else ""
        contactContext = contact != null || profile?.containsPrivateText(before) == true
        val sentence = if (input == null || contactContext || !ContactStore.ready) "" else sentence()
        val email = if (!inConversion && contact == null) input?.let { currentEmail(it) } else null
        addressToken = contact != null || email?.prefix?.any { it in "._+@" } == true
        val plain = !contactContext && ContactStore.ready && email == null && stripHere(sentence)
        ui.allowReview(plain && !noLearn && !numeric && !rawKeys)
        if (inConversion) {
            // Kana or pinyin not yet converted: the AI waits for the words.
            strip.update(sentence, lang, allowed = plain, polite = polite(), ai = aiField, settled = false)
            showConv()
            return
        }
        // When the AI may be asked (owner, 2026-12-10: "too many DeepSeek requests"):
        // not while text is being deleted, nor over a last word still being typed
        // that isn't one yet ("caf" of café); a last word with no space after it
        // only after a longer pause ("rest" may become "restaurant").
        val midWord = aiField && !newLine && ic?.getTextBeforeCursor(1, 0)?.lastOrNull()?.let(::isWordChar) == true
        val settled = !deleting && (!midWord || prevWord(0).let { w -> w.isEmpty() || engine.knowsWord(lang, w) })
        strip.update(sentence, lang, allowed = plain, polite = polite(), ai = aiField, settled = settled, midWord = midWord)
        tips.update(if (aiField) sentence else "", lang, allowed = plain && aiField, ended = sentence.trimEnd().lastOrNull()?.let { it in ".!?。！？" } == true, settled = settled, midWord = midWord)
        if (password) { ui.face = null; ui.bar = Bar.Buttons; return }
        if (contact != null) {
            around = null
            colon = null
            runsInto = null
            ui.face = null
            val choices = contact.choices
            ui.bar = if (choices.isEmpty()) Bar.Buttons
                else Bar.Words(null, choices.first(), choices.getOrNull(1), contactPrefix = contact.prefix)
            return
        }
        if (email != null) {
            around = null
            colon = null
            runsInto = null
            ui.face = null
            val choices = email.choices
            if (choices.isEmpty()) { ui.bar = Bar.Buttons; return }
            val typed = email.prefix.takeIf { !noCorrect && it == word.toString() && choices.size == 1 }
            ui.bar = Bar.Words(typed ?: choices.getOrNull(1), choices.first(), choices.getOrNull(2),
                typed = typed, emailPrefix = email.prefix)
            return
        }
        // Dedicated email/contact completions have their own field checks.
        if (!suggestionsAllowed) { ui.face = null; ui.bar = Bar.Buttons; return }
        updateWords(newLine)
        ui.face = if (ui.chatApp && !noLearn && colon == null && (ui.bar as? Bar.Words)?.emoji == null && app.flag("buttons.face")) {
            uk.ccez.keys.learn.Kaomoji.suggest(service, sentence)
        } else null
    }

    /**
     * The word the cursor sits in or at the end of, when the bar offers its
     * fixes (owner, 2026-11-12: the cursor put in "tran|dlate", a tap fixes
     * it): letters before and after the cursor that a pick replaces.
     */
    private var around: Pair<String, String>? = null

    /** ":pizza": the name typed after a colon, while the bar offers its emoji. */
    private var colon: String? = null
    /** Letters after the cursor the word being typed runs into ("dictatio|n"), while the bar offers whole words. */
    private var runsInto: String? = null

    private fun updateWords(newLine: Boolean) {
        around = null
        colon = null
        runsInto = null
        var insideWord = false
        if (word.isNotEmpty() && !password && !numeric) {
            val ic = ic
            val typed = word.toString()
            // ":pizza" (owner, 2026-11-15): the emoji by that name, a tap away.
            if (ic?.getTextBeforeCursor(typed.length + 1, 0)?.toString() == ":$typed") {
                val found = uk.ccez.keys.learn.Emoji.named(typed)
                if (found.isNotEmpty()) {
                    colon = typed
                    ui.bar = Bar.Words(found.getOrNull(1), found[0], found.getOrNull(2), byName = true)
                    return
                }
            }
            // Typed in front of a word's end (owner, 2026-11-15: "dictatio|n"): whole words, the end in mind.
            val after = if (noSpaces() || noCorrect) "" else ic?.getTextAfterCursor(40, 0)?.toString().orEmpty().takeWhile(::isWordChar)
            insideWord = after.isNotEmpty()
            if (after.isNotEmpty() && after.length < 40) {
                val w = engine.suggestAround(lang, lastWordOf(typed).second, after, 3u)
                if (w.isNotEmpty()) {
                    runsInto = after
                    ui.bar = Bar.Words(w.getOrNull(1), w[0], w.getOrNull(2))
                    return
                }
            }
        }
        if (!newLine && word.isEmpty() && !password && !numeric && !rawKeys && !noCorrect && !noSpaces()) {
            val ic = ic
            val before = ic?.getTextBeforeCursor(CachedInput.READ, 0)?.toString().orEmpty()
            val tail = before.takeLast(40).takeLastWhile(::isWordChar)
            val head = if (editingWord || tail.isNotEmpty()) ic?.getTextAfterCursor(40, 0)?.toString().orEmpty().takeWhile(::isWordChar) else ""
            val whole = tail + head
            if ((editingWord || tail.isNotEmpty()) && whole.length in 2..39 && whole.any { it.isLetter() } &&
                ic?.getSelectedText(0).isNullOrEmpty()) {
                // Backspace in committed text asks for fixes just like a cursor tap.
                val edits = if (editingWord || deleting || head.isNotEmpty()) {
                    val fixes = engine.correctionsAt(lang, before, tail, head)
                    val spoken = if (editingWord && spokenChoices.isNotEmpty()) {
                        val cursor = selectionNow()?.first
                        spokenChoices.firstOrNull { it.start + tail.length == cursor && it.word.equals(whole, true) }
                    } else null
                    if (spoken == null) fixes else {
                        val suggestions = spoken.alternatives.map {
                            if (whole.first().isUpperCase()) it.replaceFirstChar(Char::uppercase) else it
                        }
                        (suggestions + fixes).distinctBy { it.lowercase() }
                    }
                } else emptyList()
                val offered = if (edits.isNotEmpty() || editingWord || head.isNotEmpty()) edits else {
                    // Keep completions for partial words when there is no whole-word fix.
                    val s = suggestFor(whole)
                    if (s.correction == null && s.typedKnown) emptyList()
                    else (listOfNotNull(s.correction) + s.words).filterNot { it.equals(whole, ignoreCase = true) }
                        .distinctBy { it.choiceKey() }
                }
                if (offered.isNotEmpty()) {
                    around = tail to head
                    ui.bar = Bar.Words(offered.getOrNull(1), offered[0], offered.getOrNull(2))
                    return
                }
            }
        }
        if (word.isNotEmpty()) {
            val typed = lastWordOf(word.toString()).second
            val s = suggestFor(typed)
            val emoji = if (learnsHere() && !insideWord) Emoji.forWord(typed)?.takeIf { app.flag("buttons.face") } else null
            val bar = wordChoices(typed, s, emoji)
            ui.bar = if (typed != dismissedTyped) bar else {
                val remaining = listOfNotNull(bar.left, bar.mid, bar.right).filterNot { it.equals(typed, ignoreCase = true) }
                if (remaining.isEmpty() && emoji == null) Bar.Buttons
                else Bar.Words(remaining.getOrNull(1), remaining.firstOrNull(), remaining.getOrNull(2), typed, emoji)
            }
            return
        }
        val prev = when {
            noLearn || numeric || rawKeys -> ""
            newLine -> if (sentenceCaps && !noCorrect) SENTENCE_START else ""
            else -> prevWord(0)
        }
        val next = if (prev.isEmpty()) emptyList() else engine.predict(lang, prev).map {
            if (prev == SENTENCE_START && caps) it.replaceFirstChar { c -> c.uppercase() } else it
        }
        val emoji = if (prev.isNotBlank() && learnsHere() && app.flag("buttons.face") &&
            ic?.getTextBeforeCursor(1, 0)?.lastOrNull() == ' ') Emoji.forWord(prev) else null
        ui.bar = if (next.isEmpty() && emoji == null) Bar.Buttons
        else Bar.Words(next.getOrNull(1), next.firstOrNull(), next.getOrNull(2), emoji = emoji)
    }

    // --- capitals and the selection ---

    private fun setShift(s: Shift) {
        shift = s
        shiftByHand = false
        view.shift = s
    }

    /** The language's letters have capitals. */
    private var cased = true
    private var shiftLang = ""

    /** `pending`: text sent that the app may not have taken yet (a new line). */
    private fun updateShift(pending: String = "") {
        if (shift == Shift.LOCK) return
        val info = editor ?: return
        val auto = app.flag("typing.capitals") && cased && word.isEmpty() && !password && capsHere(info, pending)
        setShift(if (auto) Shift.ONCE else Shift.OFF)
    }

    /**
     * A capital next: where the field asks for one (each word, every letter),
     * or where a sentence starts (the core's rule: the field's start, a new
     * line, after a full stop and a space) in a field sentences are written
     * in, asked or not (the core's sentence_capitals: a web comment box, a
     * message, a plain line; never a search, an address or a code).
     */
    private fun capsHere(info: EditorInfo, pending: String): Boolean {
        val t = info.inputType
        if (t and InputType.TYPE_MASK_CLASS != InputType.TYPE_CLASS_TEXT) return false
        val ic = ic ?: return false
        val words = t and (InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS or InputType.TYPE_TEXT_FLAG_CAP_WORDS)
        if (words != 0 && pending.isEmpty() && ic.getCursorCapsMode(words) != 0) return true
        if (!sentenceCaps) return false
        val before = ic.getTextBeforeCursor(CachedInput.READ, 0) ?: return false
        return uk.ccez.keys.core.startsSentence(before.toString() + pending)
    }

    /** Where the word being typed ends in the app now (-1: none), when it can say. */
    private var composingEnd = -1
    /** Where a word taken up again ends (the cursor after it). */
    private var resumedEnd = -1

    /** The app's selection now, when it can say (news of it arrives late, after the next keys). */
    private fun selectionNow(): Pair<Int, Int>? {
        val ic = ic ?: return null
        composingEnd = -1
        if (Build.VERSION.SDK_INT >= 33) {
            runCatching { ic.takeSnapshot() }.getOrNull()?.let { composingEnd = it.compositionEnd; return it.selectionStart to it.selectionEnd }
        }
        val et = runCatching { ic.getExtractedText(android.view.inputmethod.ExtractedTextRequest().apply { hintMaxChars = 0 }, 0) }.getOrNull() ?: return null
        if (et.selectionStart < 0 || et.selectionEnd < 0 || et.startOffset < 0) return null
        return (et.startOffset + et.selectionStart) to (et.startOffset + et.selectionEnd)
    }

    fun onSelection(oldStart: Int, newStart: Int, newEnd: Int, candStart: Int, candEnd: Int) {
        if (editor == null || editor !== service.currentInputEditorInfo) return
        // The text may have changed without us (the app, another cursor): read it afresh.
        cached?.forget()
        // The editor already confirmed our composition. A synchronous snapshot
        // couldn't change this decision, even if the next key has arrived.
        val composing = word.isNotEmpty() || conv.isNotEmpty() || romaji.isNotEmpty()
        if (composing && candEnd != -1 && newStart == candEnd && newEnd == candEnd) return
        val now = selectionNow()
        // Old news (from an edit before the last keys): a newer report is on its way.
        if (now != null && (now.first != newStart || now.second != newEnd)) return
        // A quick tap back into an earlier word can arrive within the
        // usual grace period for a key's own selection notification.
        val movedBack = !deleting && newStart in 0 until oldStart && newStart == newEnd
        val anchored = fix?.end ?: swiped?.end
        // A shorter correction can itself move the cursor backwards.
        val ours = newStart == newEnd && if (anchored != null) newStart == anchored
            else !movedBack && SystemClock.uptimeMillis() - actedAt < 400
        if (composing) {
            // Late news of an edit before the word was taken up again: the app has it composing, the cursor at its end.
            val end = if (composingEnd != -1) composingEnd else resumedEnd
            if (ours && now != null && end != -1 && now.first == end && now.second == end) return
            // Without a way to check, a report just after a key is taken as ours.
            if (now == null && ours) return
            // The cursor moved away from the word: keep it as typed.
            ic?.finishComposingText()
            clearWord()
        } else if (ours || candStart != -1 && newStart == newEnd && anchored == null) {
            // The app may have changed the text after our key (a message sent on
            // enter empties the field): capitals for what's there now, at once.
            // (Not just after a new line: the app may not have it yet, and it's counted on.)
            if (!shiftByHand && SystemClock.uptimeMillis() - newlineAt > 400) updateShift()
            return
        }
        // The cursor really moved: what was about the last word no longer applies.
        editingWord = newStart >= 0 && newStart == newEnd
        lastSpaceAt = 0L
        keepFix()
        lastFace = null
        autoSpace = false
        swiped = null
        recent.clear()
        updateShift()
        updateBar()
    }

    /** The sentence being typed (the last one, when the cursor sits just after its end). */
    /** The sentence being typed (the rule is the core's: text.rs, tested there). */
    private fun sentence(): String = uk.ccez.keys.core.sentenceOf(ic?.getTextBeforeCursor(300, 0)?.toString().orEmpty())

    /** A strip replacement must still match this field and the sentence that produced it. */
    fun replaceSentence(text: String, of: String): Boolean {
        if (noLearn || editor == null || service.currentInputEditorInfo !== editor || !service.isInputViewShown) return false
        val ic = ic ?: return false
        ic.forget()
        val end = selectionNow().caretPosition() ?: return false
        val before = ic.getTextBeforeCursor(300, 0)?.toString() ?: return false
        val original = uk.ccez.keys.core.sentenceOf(before)
        if (original.isEmpty() || original.trim() != of.trim()) return false
        val at = before.lastIndexOf(original)
        if (at < 0 || !ic.replaceAtCaret(end, before.substring(at),
                replacement = text + before.substring(at + original.length))) return false
        acted()
        clearWord()
        fix = null
        swiped = null
        autoSpace = false
        buzz(HapticFeedbackConstants.CONTEXT_CLICK)
        updateShift()
        updateBar()
        return true
    }

    /** Record a correction only when the editor accepted it. */
    fun applyTip() {
        val t = ui.tip ?: return
        ui.tip = null
        if (aiField && lang == t.lang && replaceSentence(t.fix.text, of = t.sentence)) {
            engine.noteMistake(t.lang, t.sentence, t.fix.text, t.fix.why)
        }
    }

    /** Private searches have a local, read-only line. No password or secret gets a preview. */
    private fun stripHere(sentence: String) =
        !password && (!noLearn || ui.privatePreview) && !uk.ccez.keys.core.looksSecret(sentence)

    fun openAsk(about: String, title: String = about, reading: String = "") {
        // Ask sends what was typed to the AI: only from a field it may hear.
        if (!aiField || contactContext || !ContactStore.ready || uk.ccez.keys.core.looksSecret(about)) return
        ui.card = null
        endWord(correct = false)
        ask.open(about, title, reading)
    }

    fun closeAsk() {
        ask.close()
        updateShift()
    }

    /** The buzz of a hold. */
    fun holdBuzz() = buzz(HapticFeedbackConstants.LONG_PRESS)

    fun setStatus(card: uk.ccez.keys.learn.CardView, status: uk.ccez.keys.core.WordStatus) {
        if (noLearn || ui.password || ui.privatePreview || ui.card?.opening !== card.opening) return
        if (!card.review && !aiField) return
        if (!strip.setStatus(card, status)) {
            toast("Couldn’t save")
            return
        }
        tick()
        ui.card = null
        if (card.review && status != uk.ccez.keys.core.WordStatus.LEARNING) ui.removeFromReview(card.lang, card.word)
    }

    fun engineStatus(lang: String, word: String) = engine.wordStatus(lang, word)

    /**
     * A word tapped in the strip, copied as shown (a Japanese or Chinese word
     * whole), as the Mac's preview does (owner, 2026-11-12). A normal copy:
     * the clipboard panel takes it like any other. Never in a
     * no-learning field; a password field has no strip, checked here too.
     */
    fun copyWord(word: String) {
        if (!app.flag("learning.copy_click")) return
        copyText(word, buzz = false)
    }

    /**
     * A word copied on purpose (the card's copy button, a word to review
     * held): whatever `learning.copy_click` says. True when it was.
     */
    fun copyText(word: String, buzz: Boolean = true): Boolean {
        if (password || noLearn || word.isBlank()) return false
        val cm = service.getSystemService(android.content.ClipboardManager::class.java) ?: return false
        runCatching { cm.setPrimaryClip(android.content.ClipData.newPlainText("word", word)) }.onFailure { return false }
        // Android 13 and later show the copy themselves.
        if (Build.VERSION.SDK_INT < 33) android.widget.Toast.makeText(service, "Copied", android.widget.Toast.LENGTH_SHORT).show()
        if (buzz) buzz(HapticFeedbackConstants.CONFIRM)
        return true
    }


    /** The word before the cursor, skipping `skip` characters of the word being typed. */
    private fun prevWord(skip: Int): String {
        val before = ic?.predictionContext(64 + skip) ?: return ""
        val prefix = before.dropLast(skip)
        // Test before trimming: a newline must break the previous word's context.
        if (sentenceCaps && learnsHere() && !numeric && !rawKeys &&
            (uk.ccez.keys.core.startsSentence(prefix) || prefix.trimEnd().lastOrNull() in SENTENCE_MARKS)) return SENTENCE_START
        val t = prefix.trimEnd()
        if (noSpaces()) {
            // Japanese, Chinese, Thai: no spaces between words; ICU (in Android) finds the last one.
            if (t.isEmpty() || !isWordChar(t.last())) return ""
            val it = android.icu.text.BreakIterator.getWordInstance(android.icu.util.ULocale.forLanguageTag(lang))
            it.setText(t)
            val start = it.preceding(t.length).coerceAtLeast(0)
            return t.substring(start)
        }
        return uk.ccez.keys.core.wordBefore(before, skip.toUInt())
    }

    /**
     * Thai has no spaces between words, so what's being typed can run on for
     * several: ICU finds the last one, which suggestions and fixes are for.
     * Elsewhere the whole word is the last one.
     */
    private fun lastWordOf(w: String): Pair<String, String> {
        if (lang != "th" || w.length < 2) return "" to w
        val it = android.icu.text.BreakIterator.getWordInstance(android.icu.util.ULocale.forLanguageTag("th"))
        it.setText(w)
        val start = it.preceding(w.length).coerceAtLeast(0)
        return w.substring(0, start) to w.substring(start)
    }

    /** Languages written without spaces between words. */
    private fun noSpaces() = lang == "ja" || lang == "zh" || lang == "th"

    companion object {
        private val PASSWORDS = setOf(
            InputType.TYPE_TEXT_VARIATION_PASSWORD,
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
            InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD,
        )
        /** Marks a space goes in after (text.rs, space_after_mark). */
        private val PAGE_KEYS = setOf(KeyKind.SYMBOLS, KeyKind.MORE, KeyKind.LETTERS, KeyKind.SHIFT)
        private const val AUTO_SPACED = ".,!?)]}»”’\""
        private const val SENTENCE_START = "\n"
        private val SENTENCE_MARKS = setOf('。', '！', '？', '؟', '।')

        private val ADDRESSES = setOf(
            InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS,
            InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS,
            InputType.TYPE_TEXT_VARIATION_URI,
        )

        fun isWordChar(c: Char) = c.isLetterOrDigit() || c == '\'' || c == '’' || c == '-' || isMark(c)

        /** Vowel signs and other marks (Hindi ि, Thai ิ) and the joiners: part of the word. */
        private fun isMark(c: Char) = c == '\u200C' || c == '\u200D' || when (Character.getType(c).toByte()) {
            Character.NON_SPACING_MARK, Character.COMBINING_SPACING_MARK, Character.ENCLOSING_MARK -> true
            else -> false
        }

        fun keysHeightDp(scale: Float, rows: Int = 4) = 6 + KeySize.BOTTOM + rows * KeySize.HEIGHT * scale + (rows - 1) * 8

        /** SwiftKey's row of digits over the letters (Settings: Numbers). */
        private fun withNumbers(l: Layout): Layout {
            val digits = "1234567890".map { d -> Key(KeyKind.CHAR, d.toString(), d.toString(), "", "", emptyList(), 1f) }
            val top = l.rows.first().let { r -> r.copy(keys = r.keys.map { it.copy(hint = "", popups = it.popups.drop(1)) }) }
            return Layout(listOf(uk.ccez.keys.core.Row(digits), top) + l.rows.drop(1))
        }

        internal fun withoutFace(l: Layout, drop: Boolean): Layout {
            if (!drop) return l
            return Layout(
                l.rows.map { r ->
                    val face = r.keys.firstOrNull { it.kind == KeyKind.FACE } ?: return@map r
                    r.copy(keys = r.keys.filter { it !== face }.map { if (it.kind == KeyKind.SPACE) it.copy(width = it.width + face.width) else it })
                },
            )
        }
    }
}
