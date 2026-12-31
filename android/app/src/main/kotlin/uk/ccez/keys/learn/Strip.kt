package uk.ccez.keys.learn

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uk.ccez.keys.App
import uk.ccez.keys.Connect
import uk.ccez.keys.core.OccurrenceReading
import uk.ccez.keys.UiState
import uk.ccez.keys.core.Card
import uk.ccez.keys.core.Ruby
import uk.ccez.keys.core.StripWord
import uk.ccez.keys.core.WordStatus
import uk.ccez.keys.ui.Langs
import uk.ccez.words.client.OfflineAnswer

/** A guard can reject an edit, never set its status. Direct results must first
 * be reconciled by Words. Dictionary and local model guesses stay display-only. */
internal fun OfflineAnswer?.saveGuard(): OccurrenceReading? {
    val answer = this ?: return null
    if (answer.source != "cache" && answer.source != "direct") return null
    val word = answer.word?.takeIf { it.isNotBlank() } ?: return null
    return OccurrenceReading(word, answer.meaning, WordStatus.NEW)
}

/** What the learning strip shows. */
data class StripView(
    val lang: String,
    val flag: String,
    /** The next languages' flags, small, under the current one. */
    val next: List<String>,
    val words: List<StripWord>,
    val text: String,
    /** The AI's wording (else ML Kit's quick one). */
    val refined: Boolean = false,
    /** The AI is rewording it now. */
    val pending: Boolean = false,
    /** The sentence it translates. */
    val source: String = "",
    /** How it got this language: 1 on down the owner's list, -1 back up (for the slide). */
    val moved: Int = 1,
    /** The same in the next languages, as many as fit ("chat | Katze | gato"). */
    val more: List<Segment> = emptyList(),
    /** When the owner last swiped to another language (uptime ms): its flag lights up a moment. */
    val switchedAt: Long = 0,
    /** Private search: no word actions, speech, saved translations or remote lookups. */
    val localOnly: Boolean = false,
    val from: String = "",
    val dimKnown: Boolean = false,
)

/** One language's translation of a single word, after the first. */
data class Segment(val lang: String, val flag: String, val words: List<StripWord>, val text: String)

private fun StripView.segment(language: String) =
    if (lang == language) Segment(lang, flag, words, text) else more.firstOrNull { it.lang == language }

/** A card is about a single occurrence. The same spelling can appear twice
 * with different meanings, even on the same line. Android counts UTF-16. */
private fun Segment.indexOf(card: CardView): Int {
    if (lang != card.lang || text != card.context) return -1
    var start = 0u
    for ((i, word) in words.withIndex()) {
        if (start == card.start && word.word && word.text == card.word) return i
        start += word.text.length.toUInt()
    }
    return -1
}

internal fun StripView.withStatus(card: CardView, status: WordStatus): StripView {
    if (localOnly || card.review) return this
    val segment = segment(card.lang) ?: return this
    val at = segment.indexOf(card)
    if (at < 0 || segment.words[at].status == status) return this
    val updated = segment.words.toMutableList()
    updated[at] = updated[at].copy(status = status)
    return if (lang == card.lang) copy(words = updated)
        else copy(more = more.map { if (it === segment) it.copy(words = updated) else it })
}

internal data class WordGloss(val here: String?, val note: String?, val marked: String?)

private val marksLine = Regex("""^TASHKEEL\s*[=:]\s*(.*)$""", RegexOption.IGNORE_CASE)

internal fun wordGloss(lang: String, word: String, raw: String?): WordGloss {
    val lines = raw.orEmpty().lines().map { it.trim() }.filter { it.isNotEmpty() }
    val (marks, text) = lines.partition { lang == "ar" && marksLine.matches(it) }
    val candidate = marks.singleOrNull()?.let { marksLine.matchEntire(it)?.groupValues?.get(1) }
    return WordGloss(text.firstOrNull(), text.drop(1).joinToString(" ").ifEmpty { null }, tashkeel(word, candidate))
}

/** A katakana loanword can be the entire translation. Give it a hiragana reading, too. */
internal fun withKanaReading(w: StripWord): StripWord {
    if (!w.word || w.ruby.any { it.rt.isNotEmpty() } ||
        w.text.none { it in 'ァ'..'ヶ' } || w.text.any { it !in 'ァ'..'ヶ' && it != 'ー' }) return w
    val hira = buildString { for (c in w.text) append(if (c == 'ー') c else c - ('ァ' - 'ぁ')) }
    return w.copy(ruby = listOf(Ruby(w.text, hira)))
}

/** Keep Japanese endings with their stem, and separate the pinyin syllables. */
internal fun StripWord.reading(lang: String): String {
    if (ruby.none { it.rt.isNotBlank() }) return ""
    return ruby.joinToString(if (lang == "zh") " " else "") { it.rt.ifEmpty { it.text } }
}

/** A tapped word's card. */
data class CardView(
    val lang: String,
    val word: String,
    val lemma: String,
    val card: Card?,
    val meaning: String?,
    val reading: String = "",
    /** The AI: what it means in this sentence, and at most one short note. */
    val here: String? = null,
    val note: String? = null,
    /** The AI is being asked. */
    val asking: Boolean = false,
    /** The article the sentence gives it ("une livre": la), over the dictionary's. */
    val article: String? = null,
    /** Opened from the word to review (else from the strip's line). */
    val review: Boolean = false,
    /** Shared by updates to this opening only, including an arriving AI gloss. */
    val opening: Any = Any(),
    /** Keep the reading tied to this sentence. Copy and vocabulary always use the original spelling. */
    val context: String? = null,
    val start: UInt? = null,
    val selectedStatus: WordStatus? = null,
    val linked: Boolean = false,
    val preview: OccurrenceReading? = null,
    val offline: OfflineAnswer? = null,
    val marked: String? = null,
    val furigana: List<Ruby> = emptyList(),
) {
    val canMark get() = !linked || preview != null || offline.saveGuard() != null
    val provisional get() = linked && preview == null
    val pronunciation get() = marked ?: word
    val headword get() = preview?.word ?: offline?.word ?: card?.lemma?.ifEmpty { null } ?: lemma.ifEmpty { word }
    val headReading get() = card?.reading?.takeIf { it.isNotBlank() && it != headword }
        ?: reading.takeUnless { lang == "ja" && headword != word }.orEmpty()
}

/**
 * Whether the card is still about a word on show: the word to review it
 * was opened from, or a word of the strip's line. When that moves on (a
 * grade brings the next word, typing changes the line) the card goes
 * (owner, 2026-12-10: 정부's card stayed up over "le faucon").
 */
internal fun cardCurrent(c: CardView, strip: StripView?, review: Review.Face?): Boolean =
    if (c.review) {
        review != null && review.lang == c.lang && review.word == c.word
    } else {
        strip?.segment(c.lang)?.let { segment ->
            if (c.start != null) segment.indexOf(c) >= 0
            else (c.context == null || segment.text == c.context) && segment.words.any { it.text == c.word }
        } == true
    }

/**
 * The definite article the word before shows ("une livre" → la, "un livre"
 * → le), for French, Spanish, Italian and Portuguese; null when it says nothing.
 */
internal fun articleFrom(lang: String, before: String, word: String): String? {
    val b = before.lowercase().trim().replace('’', '\'')
    val vowel = word.firstOrNull()?.lowercaseChar()?.let { it in "aeiouyhàâéèêëîïôûœ" } == true
    val g: Char = when (lang) {
        "fr" -> when (b) { "un", "le", "ce", "cet", "mon", "ton", "son", "du", "au" -> 'm'; "une", "la", "cette", "ma", "ta", "sa" -> 'f'; else -> return null }
        "es" -> when (b) { "un", "el", "este", "ese", "del", "al" -> 'm'; "una", "la", "esta", "esa" -> 'f'; else -> return null }
        "it" -> when (b) { "un", "uno", "il", "lo", "del", "dello", "questo" -> 'm'; "una", "la", "della", "questa" -> 'f'; else -> return null }
        "pt" -> when (b) { "um", "o", "do", "no", "este", "esse" -> 'm'; "uma", "a", "da", "na", "esta", "essa" -> 'f'; else -> return null }
        else -> return null
    }
    return when (lang) {
        "fr" -> if (vowel) "l'" else if (g == 'm') "le" else "la"
        "es" -> if (g == 'm') "el" else "la"
        "it" -> if (g == 'f') (if (vowel) "l'" else "la") else if (vowel) "l'" else "il"
        else -> if (g == 'm') "o" else "a"
    }
}

/**
 * The meanings that match a word of the sentence typed come first: "I read
 * a book" puts livre's "book" before "delivers".
 */
internal fun inContext(meanings: List<String>, said: String): List<String> {
    val split = Regex("[^\\p{L}']+")
    val words = said.lowercase().split(split).filter { it.length >= 3 }.toSet()
    if (words.isEmpty()) return meanings
    fun hits(m: String) = m.lowercase().split(split).count { it in words || words.any { w -> it.length >= 4 && (w.startsWith(it) || it.startsWith(w)) } }
    return meanings.withIndex().sortedWith(compareByDescending<IndexedValue<String>> { hits(it.value) > 0 }.thenBy { it.index }).map { it.value }
}

/** Without punctuation left at the end ("テスト・", "chat."). */
internal fun bare(t: String) = t.trimEnd { it.isWhitespace() || Character.getType(it).toByte().let { k -> k == Character.OTHER_PUNCTUATION || k == Character.DASH_PUNCTUATION || k == Character.CONNECTOR_PUNCTUATION } }

/** At most one lap, excluding the translation already on screen. */
internal fun swipeOrder(at: Int, count: Int, by: Int) =
    (1 until count).map { (at + by * it + count) % count }

/** A blank or an echo, including a change of case or end punctuation, can't replace the line. */
internal fun stripText(source: String, translation: String?): String? {
    val text = translation?.trim() ?: return null
    val word = bare(text)
    if (word.isBlank() || word.equals(bare(source), ignoreCase = true)) return null
    return if (source.none { it.isWhitespace() }) word else text
}

internal fun englishPreview(code: String) =
    code.substringBefore('-').substringBefore('_').equals("en", ignoreCase = true)

/** English stays available as a typing language and for glosses. If the
 * normal reverse translation would be English, use the other visible
 * learning languages instead. This list also drives swipes and prefetch. */
internal fun previewTargets(
    typing: String,
    default: String,
    focus: Boolean = false,
    supported: (String) -> Boolean = { true },
    languages: (String) -> List<String>,
): List<String> {
    if (focus) {
        // Ask for the visible order before excluding the source. Typing
        // French shouldn't silently switch a French preview to German.
        val visible = languages("").filter { !englishPreview(it) && supported(it) }
        if (visible.firstOrNull() == typing) return emptyList()
        return visible.filterNot { it == typing }
    }
    val choices = languages(if (englishPreview(default)) default else typing)
    return choices.filter { it != typing && !englishPreview(it) && supported(it) }
}

internal fun previewOrder(
    all: List<String>, focus: Boolean, pinned: String?, swipe: Int, start: Int, keep: Boolean,
): List<Int> = when {
    all.isEmpty() -> emptyList()
    swipe != 0 -> swipeOrder(start, all.size, swipe)
    pinned != null && pinned in all -> listOf(all.indexOf(pinned))
    focus -> listOf(0)
    keep -> listOf(start % all.size)
    else -> (0 until minOf(all.size, SEARCH)).toList()
}

/**
 * The learning strip: the sentence being typed, in another language.
 *
 * One language keeps the first visible translation even if all its words
 * are known. With that off, the lead is worked out afresh on every refresh, never
 * carried along (owner, 2026-11-13: the line wandered to Chinese and
 * Hindi): the first of the owner's languages, in their order, whose line
 * has a word not yet known, among the first [SEARCH]; none of those, the
 * first. A language swiped to stays for that sentence. Before, the strip
 * kept a position that walked on by itself (an all-known line moved on
 * after a pause, a translator handing a letter back moved on at once) and
 * stayed put for the rest of the sentence, and a new message starting
 * with the same letter counted as the same sentence.
 */
class Strip(private val ui: UiState) {
    private val app = App.instance
    private val engine get() = app.engine
    private var job: Job? = null
    /** The language shown: its place in [targets]. */
    private var index = 0
    /** A language swiped to and the sentence it was swiped on. */
    private var pin: Pair<String, String>? = null
    /** The way the last change of language went (1 down the list, -1 up). */
    private var moved = 1
    private var switchedAt = 0L
    private var source = ""
    private var typing = ""
    /** The keyboard's language (what [typing] falls back to when the guess gives nothing). */
    private var keyboard = ""

    private fun defaultLang() = app.text("languages.default")

    /** Where the strip translates to, in turn. */
    private fun targets(typing: String, focus: Boolean = app.flag("learning.strip_focus")): List<String> =
        previewTargets(typing, defaultLang(), focus, Translator::supports, engine::stripLanguages)

    private data class PreviewSettings(val enabled: Boolean, val focus: Boolean, val order: List<String>, val default: String)
    private fun previewSettings() = PreviewSettings(
        app.flag("learning.strip"), app.flag("learning.strip_focus"), engine.stripLanguages(""), defaultLang(),
    )
    private var settings = previewSettings()

    fun settingsChanged() {
        ui.strip = ui.strip?.copy(dimKnown = app.flag("learning.dim_known"))
        val next = previewSettings()
        if (next == settings) return
        settings = next
        pin = null
        job?.cancel()
        refineJob?.cancel()
        ui.strip = null
        if (next.enabled && source.isNotEmpty()) {
            job = app.scope.launch {
                typing = written(source, keyboard)
                show()
            }
        }
    }

    private var polite = false
    private var refineJob: Job? = null
    private var selectionJob: Job? = null
    @Volatile private var field = 0L
    private val mac = java.util.Collections.synchronizedMap(object : LinkedHashMap<String, String>(64, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, String>?) = size > 64
    })

    fun leaveField() {
        Speaker.stop()
        selectionJob?.cancel()
        ai = false
        field++
        source = ""
        pin = null
        job?.cancel()
        refineJob?.cancel()
        ui.strip = null
        ui.card = null
    }
    /** Wordings and glosses asked for and not yet back: never asked twice at once. */
    private val asking: MutableSet<String> = java.util.Collections.synchronizedSet(HashSet())
    /**
     * AI wordings already fetched: (from, to, polite, text) → translation. Kept
     * on disk, so going back to a sentence (or the keyboard restarting) never
     * asks the AI twice.
     */
    private val refined = object : LinkedHashMap<String, String>(64, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, String>?) = size > 500
    }
    private val refinedFile by lazy { java.io.File(app.filesDir, "refined.json") }
    private var saveJob: Job? = null

    init {
        app.scope.launch {
            runCatching {
                val o = org.json.JSONObject(refinedFile.readText())
                synchronized(refined) { o.keys().forEach { k -> if (!refined.containsKey(k)) refined[k] = o.getString(k) } }
            }
        }
    }

    private fun remember(key: String, value: String) {
        synchronized(refined) { refined[key] = value }
        saveJob?.cancel()
        saveJob = app.scope.launch {
            delay(2000)
            val text = synchronized(refined) { org.json.JSONObject(refined as Map<*, *>).toString() }
            val tmp = java.io.File(refinedFile.path + ".tmp")
            runCatching { tmp.writeText(text); tmp.renameTo(refinedFile) }
        }
    }

    /** `ai`: the AI may reword it (never in a field that asks for no learning). */
    private var ai = false
    /** The last word is done (a space after it, or a word as it stands): the AI may be asked. */
    private var settled = true
    /** No space after the last word yet: the AI waits longer. */
    private var midWord = false

    /**
     * `settled`: the sentence doesn't end in a word still being typed that
     * isn't one yet ("Je voudrais un caf"): the AI waits for it (owner,
     * 2026-12-10: "too many DeepSeek requests").
     */
    fun update(sentence: String, typingLang: String, allowed: Boolean, polite: Boolean = false, ai: Boolean = true, settled: Boolean = true, midWord: Boolean = false) {
        if (sentence != source || !allowed || !ai || !settled || this.polite != polite) refineJob?.cancel()
        this.polite = polite
        this.ai = ai
        this.settled = settled
        this.midWord = midWord
        // Nothing to translate (romaji on English, a stray letter): no line
        // (owner, 2026-11-12: "Surunara m" came back as "SURUNARA M").
        // A language swiped to holds for its sentence only.
        if (pin?.let { (start, _) -> !sameSentence(start, sentence) } == true) pin = null
        if (!allowed || !app.flag("learning.strip") || sentence.isBlank() || !Translator.supports(typingLang) || !engine.hasWords(sentence)) {
            job?.cancel()
            // Why a line went (never the words): blank strips are reported, the reason helps.
            if (ui.strip != null) {
                val why = when {
                    !allowed -> "not-here"
                    !app.flag("learning.strip") -> "off"
                    sentence.isBlank() -> "no-sentence"
                    !Translator.supports(typingLang) -> "unsupported"
                    else -> "no-words"
                }
                app.log("info", "strip-off", "why" to why, "from" to typingLang, "chars" to sentence.length)
            }
            // No sentence now: a model or an answer arriving later doesn't bring the old one back.
            source = ""
            ui.strip = null
            return
        }
        source = sentence
        keyboard = typingLang
        job?.cancel()
        job = app.scope.launch {
            delay(180)
            // The sentence's own language (the keyboard may be on another):
            // English typed on Français still shows the learning languages.
            typing = written(sentence, typingLang)
            show()
        }
    }

    /**
     * `now` is the sentence `before` typed on (or a little taken back), not a
     * new one: one starts with the other, and they share their first word
     * at least ("I" doesn't make "Idk how it works" the sentence before).
     */
    private fun sameSentence(before: String, now: String): Boolean = sameSentenceAs(before, now)

    /** One language-ID client for the keyboard's life (each one holds native memory). */
    private val langId by lazy { com.google.mlkit.nl.languageid.LanguageIdentification.getClient() }

    /** The language `sentence` is in, among those typed; the keyboard's when unsure. */
    private suspend fun written(sentence: String, keyboard: String): String {
        // One word: the keyboard's language (it switches itself when the word is clearly another's).
        if (sentence.length < 4 || sentence.none { it.isWhitespace() }) return keyboard
        val typed = engine.typingLanguages()
        val found = runCatching { langId.identifyPossibleLanguages(sentence).await() }.getOrNull().orEmpty()
        val best = found.filter { it.languageTag in typed }.maxByOrNull { it.confidence } ?: return keyboard
        return if (best.languageTag != keyboard && best.confidence >= 0.6f) best.languageTag else keyboard
    }

    /** The next (1) or previous (-1) language. */
    fun step(by: Int, shown: StripView) {
        if (shown.source != source) return
        val all = targets(typing)
        val start = all.indexOf(shown.lang)
        if (start < 0 || all.size < 2) return
        app.log("info", "strip-step", "why" to "swipe", "by" to by, "index" to start, "from" to typing, "of" to all.size)
        // Keep the current line and pin until another language actually has a translation.
        job?.cancel()
        job = app.scope.launch { show(swipe = by, start = start) }
    }

    private fun words(lang: String, text: String): List<StripWord> {
        val tokens = engine.stripWords(lang, text)
        return if (lang == "ja") tokens.map(::withKanaReading) else tokens
    }

    /** A language's line, as tried for the lead. */
    private class Tried(val at: Int, val lang: String, val text: String, val better: String?, val words: List<StripWord>)

    /**
     * The line in the language that leads (see the class): the one swiped
     * to, the same one again ([keep]: a redraw), or the first of the first
     * [SEARCH] with a word not yet known.
     */
    private suspend fun show(keep: Boolean = false, swipe: Int = 0, start: Int = index) {
        // This sentence and language, read once: typing goes on while this runs.
        val session = field
        val src = source
        val localOnly = ui.privatePreview
        val from = typing
        val focus = app.flag("learning.strip_focus")
        val all = targets(from, focus)
        if (all.isEmpty()) {
            app.log("info", "strip-off", "why" to "no-languages", "from" to from)
            withContext(Dispatchers.Main) { if (session == field && source == src) ui.strip = null }
            return
        }
        val pinned = pin?.second?.takeIf { it in all }
        val order = previewOrder(all, focus, pinned, swipe, start, keep)
        var first: Tried? = null
        var lead: Tried? = null
        for ((n, k) in order.withIndex()) {
            currentCoroutineContext().ensureActive()
            val lang = all[k]
            // A full stop added isn't a new sentence for the AI: the key leaves end marks out.
            val lookup = "$from|$lang|$polite|${bare(src)}"
            val better = if (localOnly) null else stripText(src, synchronized(refined) { refined[lookup] } ?: mac[lookup])
            // Swipes skip missing models, even while one downloads in the background.
            val got = better ?: Translator.translate(src, from, lang, download = swipe == 0 && n == 0, useCache = !localOnly)
            val text = better ?: stripText(src, got)
            if (text == null) {
                app.log("info", "strip-step", "lang" to lang, "why" to if (got == null) "no-translation" else "echo", "index" to k)
                continue
            }
            val words = words(lang, text)
            val ws = words.filter { it.word }
            val known = ws.count { it.status == WordStatus.KNOWN }
            // Languages and counts only, never the words (a keyboard's log).
            app.log("info", "strip-step", "lang" to lang, "why" to "tried", "index" to k, "from" to from, "of" to all.size, "words" to ws.size, "known" to known)
            val t = Tried(k, lang, text, better, words)
            if (first == null) first = t
            if (swipe != 0 || pinned != null || keep || ws.isEmpty() || known < ws.size) {
                lead = t
                break
            }
        }
        val pick = lead ?: first ?: run {
            if (swipe != 0 || ui.strip?.source == src) return
            // Taken for another language it isn't in: try the keyboard's language once.
            if (!keep && from != keyboard && keyboard.isNotEmpty() && src == source) {
                typing = keyboard
                return show()
            }
            withContext(Dispatchers.Main) {
                if (session == field && source == src && ui.strip?.source != src) {
                    app.log("info", "strip-off", "why" to "no-line", "from" to from, "of" to all.size)
                    ui.strip = null
                }
            }
            return
        }
        val lang = pick.lang
        val text = pick.text
        val key = "$from|$lang|$polite|${bare(src)}"
        withContext(Dispatchers.Main) {
            if (session != field || src != source) return@withContext
            if (swipe != 0) {
                pin = src to pick.lang
                moved = swipe
                switchedAt = android.os.SystemClock.uptimeMillis()
            } else if (pick.at != index) moved = if (pick.at > index) 1 else -1
            index = pick.at
            // Keep the other languages until their new wording is ready.
            val more = ui.strip?.takeIf { !focus && !localOnly && it.lang == lang && it.source == src }?.more.orEmpty()
            ui.strip = StripView(lang, flag(lang), emptyList(), pick.words, text, refined = pick.better != null,
                source = src, moved = moved, more = more, switchedAt = switchedAt, localOnly = localOnly, from = from,
                dimKnown = app.flag("learning.dim_known"))
        }
        // The private line ends at the phone's translation. Even warming a
        // voice can synthesize a sample to disk or contact a paired device.
        if (localOnly || session != field || src != source) return
        val pending = pick.better == null && refine(key, src, from, lang, if (focus) listOf(lang) else all, session)
        ensureDictionary(lang)
        if (pending) {
            // Shown as pending once the pause has come and the AI is asked.
            app.scope.launch {
                delay(1200)
                if (refineJob?.isActive != true) return@launch
                withContext(Dispatchers.Main) {
                    ui.strip?.takeIf { it.source == src && it.lang == lang && it.text == text && !it.refined }
                        ?.let { ui.strip = it.copy(pending = true) }
                }
            }
        }
        if (!focus) prefetch(all, index, src, from)
        // The voice ready before a word is tapped (the speech engine on the main thread, as taps are).
        withContext(Dispatchers.Main) { Speaker.warm(app, lang, text) }
        if (!focus) addMore(all, lang, text, src)
    }

    private fun flag(lang: String) = Langs.of(app, lang)?.flag ?: lang

    /**
     * The sentence in the languages after the one shown, "… | Das Haus ist groß | …",
     * skipping those where it's all known; the line shows what fits.
     */
    private suspend fun addMore(all: List<String>, shownLang: String, shownText: String, src: String) {
        val segs = mutableListOf<Segment>()
        // Keep a little more than a screenful available for a sideways drag.
        var room = 52 - shownText.length
        var warmed = false
        for (k in 1 until all.size) {
            if (room <= 0 || segs.size >= 5) break
            val lang = all[(index + k) % all.size]
            // Only models already on the phone: no downloads for these.
            val key = "$typing|$lang|$polite|${bare(src)}"
            val better = stripText(src, synchronized(refined) { refined[key] } ?: mac[key])
            val got = better ?: Translator.translate(src, typing, lang, download = false)
            if (got == null) {
                // Its model isn't on the phone yet: fetched quietly (one at a time, on Wi-Fi),
                // the line fills in after.
                if (!warmed) { warmed = true; Translator.warm(typing, lang) { if (source == src) redraw() } }
                continue
            }
            val t = bare(better ?: stripText(src, got) ?: continue)
            val words = words(lang, t)
            val ws = words.filter { it.word }
            if (ws.isNotEmpty() && ws.all { it.status == WordStatus.KNOWN }) continue
            segs += Segment(lang, flag(lang), words, t)
            room -= t.length + 4
        }
        // All at once: one change to the line, not one per language.
        withContext(Dispatchers.Main) {
            ui.strip?.takeIf { it.source == src && it.lang == shownLang }?.let { ui.strip = it.copy(more = segs.toList()) }
        }
        for (seg in segs) if (seg.lang == "ja" || seg.lang == "zh") ensureDictionary(seg.lang)
    }

    /** A secondary language needs its dictionary for readings, too. */
    private fun ensureDictionary(lang: String) {
        app.scope.launch { Dictionaries.ensure(lang) }
    }

    /** Retokenize the visible translation only. No new translation or AI request. */
    fun refreshTokens(lang: String? = null) {
        val shown = ui.strip ?: return
        if (lang != null && shown.segment(lang) == null) return
        app.scope.launch {
            val updated = shown.copy(
                words = if (lang == null || lang == shown.lang) words(shown.lang, shown.text) else shown.words,
                more = shown.more.map { if (lang == null || it.lang == lang) it.copy(words = words(it.lang, it.text)) else it },
            )
            withContext(Dispatchers.Main) {
                if (ui.strip !== shown) return@withContext
                ui.strip = updated
                val card = ui.card?.takeUnless { it.review || it.asking || it.provisional } ?: return@withContext
                val segment = updated.segment(card.lang) ?: return@withContext
                val selected = segment.words.getOrNull(segment.indexOf(card)) ?: return@withContext
                ui.card = card.copy(selectedStatus = selected.status)
            }
        }
    }

    /** The languages either side, translated ahead so a swipe shows them at once. */
    private fun prefetch(all: List<String>, at: Int, text: String, from: String) {
        if (all.size < 2) return
        val n = all.size
        // Part of the strip's job: cancelled with it when typing goes on.
        val parent = job ?: return
        kotlinx.coroutines.CoroutineScope(parent + Dispatchers.IO).launch {
            for (d in listOf(1, -1)) Translator.translate(text, from, all[((at + d) % n + n) % n], download = false)
        }
    }

    /**
     * Once typing pauses, the AI's wording (natural, in the app's register)
     * replaces ML Kit's literal one. True when the AI will be asked.
     */
    private fun refine(key: String, source: String, from: String, to: String, all: List<String>, session: Long): Boolean {
        // Already on its way (a redraw, the same sentence again): its answer redraws the line.
        if (key in asking) return true
        // Not sent yet: the sentence moved on, so no need.
        refineJob?.cancel()
        if (!ai || !app.flag("learning.refine") || !settled || synchronized(refined) { refined.containsKey(key) }) return false
        // Sentences, and single uncommon words ("gerrymandering": ML Kit made it a verb).
        // A common word or two keeps ML Kit's plain translation (owner, 2026-11-08:
        // "worth" became a whole phrase).
        val single = source.none { it.isWhitespace() }
        val rare = single && source.length >= 6 && !engine.commonWord(from, source)
        if (!rare) {
            if (source.split(Regex("\\s+")).count { it.isNotBlank() } < 3 && source.none { it in '\u3040'..'\u9fff' }) return false
            if (single && source.length < 6) return false
        }
        // A rare word: the languages after it on the line too, all replaced at once.
        val also = if (rare) (1 until minOf(all.size, 5)).map { all[(index + it) % all.size] } else emptyList()
        // The same privacy gates as AI. Keep tone-sensitive rewrites and
        // unusual single words on the existing contextual path.
        val useMac = preferMac(uk.ccez.keys.Connect.paired(app), polite, source)
        val aiKey = Secrets.get(app)
        if (!useMac && aiKey == null) return false
        val polite = polite
        val wait = if (midWord) LONG_PAUSE else 1200L
        refineJob = app.scope.launch {
            val pause = if (useMac && !midWord) 450L else wait
            delay(pause)
            if (session != field || source != this@Strip.source || !ai || !settled ||
                !app.flag("learning.refine") || !app.flag("learning.strip") || uk.ccez.keys.core.looksSecret(source)) return@launch
            if (useMac) {
                val result = uk.ccez.keys.Connect.translate(app, from, to, source)
                kotlinx.coroutines.currentCoroutineContext().ensureActive()
                if (session != field || source != this@Strip.source || !ai || !settled) return@launch
                val got = result.getString("text")
                if (!got.isNullOrBlank() && !bare(got).equals(bare(source), ignoreCase = true)) {
                    mac[key] = got
                    redraw()
                    return@launch
                }
                // Offline or unsupported: retain ML Kit, without a new cloud request.
                withContext(Dispatchers.Main) { ui.strip?.takeIf { it.source == source && it.lang == to }?.let { ui.strip = it.copy(pending = false) } }
                return@launch
            }
            if (aiKey == null) return@launch
            if (synchronized(refined) { refined.containsKey(key) } || !asking.add(key)) return@launch
            // Sent from here on: the answer is kept and shown even if typing goes on
            // (a request can't be called back; going back to the sentence finds it).
            withContext(kotlinx.coroutines.NonCancellable) {
                // The other languages asked alongside, in the same request (one wait, one change on the line).
                val others = also.filter { lang -> synchronized(refined) { !refined.containsKey("$from|$lang|$polite|${bare(source)}") } }
                val langs = listOf(to) + others
                uk.ccez.keys.Stats.ai.incrementAndGet()
                val got = runCatching { engine.translateAiMany(source, from, langs, polite, aiKey) }
                    .onFailure { app.log("warn", "refine-failed", "error" to it.message) }
                    .getOrNull().orEmpty()
                asking.remove(key)
                val t = got.firstOrNull()?.trim()?.takeIf { it.isNotBlank() }
                if (t == null) {
                    // Offline or failed: ML Kit's wording stays, without the pulse.
                    withContext(Dispatchers.Main) { ui.strip?.takeIf { it.pending && it.source == source }?.let { ui.strip = it.copy(pending = false) } }
                    return@withContext
                }
                remember(key, t)
                langs.zip(got).drop(1).forEach { (lang, v) -> v.trim().takeIf { it.isNotEmpty() }?.let { remember("$from|$lang|$polite|${bare(source)}", it) } }
                if (ui.strip?.lang == to && this@Strip.source == source) redraw()
            }
        }
        return true
    }

    /** A model download must not block Inspect or the speaker. Never replace
     * a newer card, even if the user reopened the same word. */
    private fun fillMissingMeaning(view: CardView) {
        if (!view.card?.meanings.isNullOrEmpty()) return
        app.scope.launch {
            val text = Translator.translate(view.lemma.ifEmpty { view.word }, view.lang, defaultLang()) ?: return@launch
            withContext(Dispatchers.Main) {
                ui.card?.takeIf { it.opening === view.opening }?.let { ui.card = it.copy(meaning = text) }
            }
        }
    }

    /** A word's card with no sentence around it (a word to review). */
    fun openWord(lang: String, word: String) {
        ui.card?.let { c -> if (c.lang == lang && c.word == word) { ui.card = null; return } }
        Speaker.say(app, word, lang, Speech.Automatic)
        app.scope.launch {
            val card = engine.wordCard(lang, word, "")
            val reading = card?.reading?.takeIf { it.isNotEmpty() && it != word }.orEmpty()
            val view = CardView(lang, word, card?.lemma.orEmpty(), card, null, reading, article = Review.article(word, card?.article.orEmpty()), review = true)
                .withFurigana { app.assets.open("furigana.bin") }
            // Only if that word is still the one to review.
            withContext(Dispatchers.Main) {
                if (cardCurrent(view, null, ui.review)) {
                    val ready = ui.review?.meaning?.takeIf { it.isNotBlank() }
                    ui.card = view.copy(meaning = ready)
                    if (ready == null) fillMissingMeaning(view)
                }
            }
        }
    }

    internal fun pronounce(word: String, lang: String, speech: Speech, playback: SpeechPlayback? = null) {
        val review = speech == Speech.Button && ui.card?.review == true
        val allowMac = !ui.password && (review || (ai && !uk.ccez.keys.core.looksSecret(source)))
        Speaker.say(app, word, lang, speech, allowMac, playback)
    }

    private fun glossKey(lang: String, word: String, context: String) =
        if (lang == "ar") "gloss-ar-v2|$word|$context" else "gloss|$lang|$word|$context"

    internal fun hearPreview(lang: String, word: String) {
        if (ui.privatePreview || ui.password) return
        val marked = if (lang == "ar") ui.strip?.segment(lang)?.let {
            val key = glossKey(lang, word, it.text)
            wordGloss(lang, word, synchronized(refined) { refined[key] }).marked
        } else null
        pronounce(marked ?: word, lang, Speech.Automatic)
    }

    fun open(lang: String, w: StripWord) {
        selectionJob?.cancel()
        if (ui.privatePreview || ui.password) return
        val segment = ui.strip?.takeUnless { it.localOnly }?.segment(lang) ?: return
        val at = segment.words.indexOfFirst { it === w }
        if (at < 0) return
        val start = segment.words.take(at).sumOf { it.text.length }
        val context = segment.text
        if (!context.startsWith(w.text, start)) return
        ui.card?.let { c ->
            if (c.lang == lang && c.word == w.text && c.context == context && c.start == start.toUInt()) {
                ui.card = null
                return
            }
        }
        // An older cached Arabic reading can still supply vowel marks to Inspect and speech.
        val marked = if (lang == "ar") {
            val key = glossKey(lang, w.text, context)
            val raw = synchronized(refined) { refined[key] ?: refined["gloss|ar|${w.text}|$context"] }
            wordGloss(lang, w.text, raw).marked
        } else null
        if (engine.wordsLinked()) {
            if (!ai || uk.ccez.keys.core.looksSecret(source) || uk.ccez.keys.core.looksSecret(context)) return
            val openedIn = field
            val view = CardView(lang, w.text, "", null, null, w.reading(lang), asking = true,
                context = context, start = start.toUInt(), selectedStatus = w.status, linked = true, marked = marked)
            ui.card = view
            pronounce(marked ?: w.text, lang, Speech.Automatic)
            fun current() = openedIn == field && ai && !ui.privatePreview && !ui.password &&
                ui.card?.opening === view.opening && ui.strip?.localOnly == false && cardCurrent(view, ui.strip, null)
            selectionJob = app.scope.launch {
                if (!withContext(Dispatchers.Main) { current() }) return@launch
                val reply = Connect.previewOccurrence(app, lang, w.text, context, start.toUInt())
                val result = reply.reading
                val hint = if (reply.unavailable && result == null && withContext(Dispatchers.Main) { current() }) {
                    Connect.offlineHint(app, lang, w.text, context, start.toUInt())
                } else null
                // Only the book button exposes the dictionary, never the main gloss.
                val book = result?.let { engine.wordCard(lang, it.word, "") }
                val shown = view.copy(asking = false, preview = result, offline = hint, card = book,
                    here = result?.meaning ?: hint?.meaning ?: "—", selectedStatus = result?.status ?: w.status)
                    .withFurigana { app.assets.open("furigana.bin") }
                withContext(Dispatchers.Main) {
                    if (current() && engine.wordsLinked()) {
                        ui.card = shown
                        if (result != null) ui.strip = ui.strip?.withStatus(shown, result.status)
                    }
                }
            }
            return
        }
        // With Words disabled the card stays on-device.
        pronounce(marked ?: w.text, lang, Speech.Automatic)
        val said = source
        val openedIn = field
        app.scope.launch {
            val card = engine.wordCard(lang, w.text, w.lemma)?.let { c -> c.copy(meanings = inContext(c.meanings, said)) }
            val reading = w.reading(lang)
            // The word before it in the line, for its article.
            val line = segment.words
            val before = (at - 1 downTo 0).map { line[it] }.firstOrNull { it.word }?.text.orEmpty()
            val article = articleFrom(lang, before, card?.lemma?.ifEmpty { null } ?: w.text)
            val view = CardView(lang, w.text, w.lemma, card, null, reading,
                article = article, context = context, marked = marked,
                start = start.toUInt(), selectedStatus = engine.occurrenceStatus(lang, w.text, context, start.toUInt()))
                .withFurigana { app.assets.open("furigana.bin") }
            // Only if the word is still on the line (typing may have moved it on meanwhile).
            val shown = withContext(Dispatchers.Main) { (openedIn == field && !engine.wordsLinked() && cardCurrent(view, ui.strip, null)).also { if (it) ui.card = view } }
            if (!shown) return@launch
            fillMissingMeaning(view)
        }
    }


    fun setStatus(card: CardView, status: WordStatus): Boolean {
        val lang = card.lang
        if (card.review) {
            if (!engine.setWordStatus(lang, card.word, status)) return false
        } else {
            val line = card.context ?: return false
            val start = card.start ?: return false
            if (ui.strip?.localOnly != false || !cardCurrent(card, ui.strip, null)) return false
            if (card.linked != engine.wordsLinked() || !card.canMark) return false
            val guard = card.preview ?: card.offline.saveGuard()
            val saved = if (card.offline?.source == "direct" && guard != null) {
                engine.saveDirectPreview(lang, card.word, line, start, status, guard)
            } else engine.saveWithPreview(lang, card.word, line, start, status, guard)
            if (!saved) return false
            ui.strip = ui.strip?.withStatus(card, status)
        }
        WordSync.soon(0)
        if (!app.flag("learning.strip_focus") && status == WordStatus.KNOWN && ui.strip?.lang == lang) {
            // Worked out again: everything shown now known, the next language leads.
            job?.cancel()
            job = app.scope.launch { show() }
        } else if (!card.review && !card.linked) refreshTokens(lang)
        return true
    }

    /** The same language again, without moving on. */
    private fun redraw() {
        // From any thread (a model's download, an AI answer): the job is the main thread's.
        app.scope.launch(Dispatchers.Main) {
            // A download or refinement finishing mustn't interrupt a swipe or new input.
            val current = job
            current?.join()
            if (job !== current || source.isEmpty() || ui.strip?.source != source) return@launch
            job = app.scope.launch { show(keep = true) }
        }
    }
}

/** Called only after the normal privacy, word count and pause checks. */
internal fun preferMac(paired: Boolean, polite: Boolean, text: String): Boolean =
    paired && !polite && (text.any { it.isWhitespace() } ||
        (text.length >= 6 && text.any { it in '\u3040'..'\u9fff' }))

/** Languages tried for the lead on each refresh, at most (each one a translation). */
private const val SEARCH = 4

/** The pause before the AI is asked about text whose last word has no space after it yet (ms). */
internal const val LONG_PAUSE = 2500L

/**
 * Whether [now] is the sentence [before] typed on (or a little taken back):
 * one starts with the other and they share their first word, whole. "I"
 * then "Idk how it works" are two sentences; "Je pen" then "Je pense" one.
 */
internal fun sameSentenceAs(before: String, now: String): Boolean {
    val a = before.trim()
    val b = now.trim()
    if (a.isEmpty() || b.isEmpty()) return false
    if (!a.startsWith(b) && !b.startsWith(a)) return false
    val shorter = if (a.length <= b.length) a else b
    val longer = if (a.length <= b.length) b else a
    // The shorter one's first word is the longer one's whole first word.
    val word = shorter.takeWhile { !it.isWhitespace() }
    return longer.length == word.length || longer.getOrNull(word.length)?.isWhitespace() == true || shorter.contains(' ')
}
