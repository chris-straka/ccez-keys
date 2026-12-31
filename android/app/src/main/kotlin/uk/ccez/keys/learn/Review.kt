package uk.ccez.keys.learn

import android.content.Context
import java.time.Instant
import java.time.ZoneId
import kotlinx.coroutines.delay
import uk.ccez.keys.App
import uk.ccez.keys.core.LearningWord
import uk.ccez.keys.core.Ruby
import uk.ccez.keys.core.WordStatus
import uk.ccez.keys.core.rubySplit
import uk.ccez.keys.ui.Langs

/**
 * Words to review, one at a time: the owner's Learning words (from every app,
 * through ccez-words) in a shuffled round kept in prefs, so each comes up.
 * The keyboard shows one until a translation or tip is ready, answered easy,
 * medium or hard on the screen words' FSRS schedule (the core's review,
 * synced through ccez-words, so the Mac and the phone share it; owner,
 * 2026-11-14). (The prefs are still called "widget": they kept the
 * home-screen widget's round, replaced by the words on screen.)
 */
object Review {

    /** A word to show: its flag, article, reading, form tag and meaning. */
    data class Face(
        val lang: String,
        val word: String,
        val flag: String,
        val article: String,
        val reading: String,
        val ruby: List<Ruby>,
        val form: String,
        val meaning: String,
    )

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("widget", Context.MODE_PRIVATE)
    /** "lang|word" → "due millis,step": words put off with the old Later, kept off until then. */
    private fun later(ctx: Context) = ctx.getSharedPreferences("widget-later", Context.MODE_PRIVATE)

    // The local calendar day can be 23 or 25 hours. Do not subtract a fixed day.
    internal fun midnight(now: Instant, zone: ZoneId): Long =
        now.atZone(zone).toLocalDate().atStartOfDay(zone).toEpochSecond()

    private fun candidates(now: Instant) =
        App.instance.engine.practiceWords(midnight(now, ZoneId.systemDefault()).toULong(), now.epochSecond.toULong())

    fun stillAvailable(face: Face) = candidates(Instant.now()).any { it.lang == face.lang && it.word == face.word }

    /** Due words go first. Keep the rest of a practice round when a review comes due. */
    internal fun round(
        learning: List<LearningWord>,
        remaining: List<String>,
        previous: String?,
        swiped: Boolean = false,
        isDue: (String, String) -> Boolean,
    ): List<String> {
        val words = learning.associateBy { "${it.lang}|${it.word}" }
        val due = words.filterValues { isDue(it.lang, it.word) }.keys
        // Swipe past a lone due word for one pick. A new field still starts with it.
        val pool = if (swiped && due.size == 1 && previous in due) words.keys else due.ifEmpty { words.keys }
        val (pending, practice) = remaining.filter { it in words && it != previous }.partition { it in pool }
        if (pending.isNotEmpty()) return pending + practice
        // At the end of a round, let the other words come up before the one just shown.
        val (last, others) = pool.shuffled().partition { it == previous }
        return others + last + practice
    }

    /** Leave a pick in the round until [seen]. Words explicitly postponed with Later stay out. */
    fun next(ctx: Context, shown: Pair<String, String>?, swiped: Boolean): Pair<String, String>? = synchronized(this) {
        val now = System.currentTimeMillis()
        val off = later(ctx)
        val e = App.instance.engine
        val words = candidates(Instant.ofEpochMilli(now)).filter { (l, w) ->
            (off.getString("$l|$w", null)?.substringBefore(',')?.toLongOrNull() ?: 0L) <= now
        }
        val p = prefs(ctx)
        val previous = shown?.let { "${it.first}|${it.second}" } ?: p.getString("last", null)
        val saved = p.getString("order", "").orEmpty().split('\n')
        val order = round(words, saved, previous, swiped, e::reviewDue)
        val k = order.firstOrNull() ?: return null
        if (order != saved) p.edit().putString("order", order.joinToString("\n")).apply()
        return k.split('|', limit = 2).let { it[0] to it[1] }
    }

    /** A word was put on screen: off the round until it comes round again (one never shown stays). */
    fun seen(ctx: Context, lang: String, word: String) = synchronized(this) {
        val p = prefs(ctx)
        val order = p.getString("order", "").orEmpty().split('\n').filter { it.isNotEmpty() && it != "$lang|$word" }
        p.edit().putString("order", order.joinToString("\n")).putString("last", "$lang|$word").apply()
    }

    /** Known: known everywhere (synced), out of the round. */
    fun known(ctx: Context, lang: String, word: String): Boolean {
        if (!App.instance.engine.setWordStatus(lang, word, WordStatus.KNOWN)) return false
        WordSync.soon()
        later(ctx).edit().remove("$lang|$word").apply()
        return true
    }

    /** Easy, medium or hard: FSRS's Easy, Good and Again (hard comes back in minutes). Synced with the statuses. */
    fun grade(ctx: Context, lang: String, word: String, g: uk.ccez.keys.core.Grade): Boolean {
        if (!App.instance.engine.gradeScreenWord(lang, word, g)) return false
        later(ctx).edit().remove("$lang|$word").apply()
        WordSync.soon()
        return true
    }

    /** Articles a saved word may already start with ("l'ardoise", "la gare"): no second one goes before it. */
    private val ARTICLES = listOf("l'", "l’", "d'", "d’", "le ", "la ", "les ", "un ", "une ", "el ", "los ", "las ", "der ", "die ", "das ", "ein ", "eine ", "il ", "lo ", "gli ", "o ", "os ", "as ", "de ", "het ")

    /** The article to show before `word`: none when it already has one. */
    fun article(word: String, article: String): String =
        if (article.isEmpty() || ARTICLES.any { word.lowercase().startsWith(it) }) "" else article

    /** A meaning that only names its word's form ("past participle of unterhalten"). */
    private fun isForm(meaning: String) = uk.ccez.keys.core.formTag(meaning).isNotEmpty()

    private val translations by lazy { ReviewMeanings(App.instance.cacheDir.resolve("review-meanings")) }

    /** Local entries always win, including a dictionary installed since the last review. */
    fun face(ctx: Context, lang: String, word: String): Face {
        val app = App.instance
        val card = runCatching { app.engine.wordCard(lang, word, "") }.getOrNull()
        val meanings = card?.meanings.orEmpty()
        val lemma = card?.lemma?.takeIf { it.isNotEmpty() && it != word }
        // As ccez-lang does: "past participle of …" is the form (a small tag),
        // the meaning (its word's, if need be) the line. Only a form of the
        // card's own word is tagged ("gare" is a word, though also a form of "garer").
        val pointer = lemma?.let { l -> meanings.firstOrNull { uk.ccez.keys.core.formTag(it).endsWith(" · $l") } }
        // The card's meaning, as the Mac shows it ("to reach", not "to reach
        // [with à]"; the owner's own wording first), else the dictionary's.
        val meaning = runCatching { app.engine.cardMeaning(lang, word) }.getOrNull()?.takeIf { it.isNotBlank() }
            ?: meanings.firstOrNull { it.isNotBlank() && !isForm(it) }
            ?: lemma?.let { l -> runCatching { app.engine.wordCard(lang, l, "") }.getOrNull()?.meanings?.firstOrNull { it.isNotBlank() && !isForm(it) } }
            ?: translations.read(lang, app.text("languages.default"), word)
            ?: ""
        val article = article(word, card?.article.orEmpty())
        val reading = card?.reading?.takeIf { it.isNotEmpty() && it != word }.orEmpty()
        val ruby = if (lang == "ja") rubySplit(word, reading) else listOf(Ruby(word, reading))
        return Face(
            lang = lang,
            word = word,
            flag = Langs.of(ctx, lang)?.flag ?: lang,
            article = article,
            reading = reading,
            ruby = ruby,
            form = pointer?.let { uk.ccez.keys.core.formTag(it) }.orEmpty(),
            meaning = meaning,
        )
    }

    /** Fill a missing meaning after the word is visible. Only fetch a model over Wi-Fi
     * if the word stays up long enough, never for words being swiped past. */
    suspend fun translate(face: Face, target: String): String? {
        if (face.lang == target) return null
        val text = Translator.translate(face.word, face.lang, target, download = false) ?: run {
            delay(750)
            Translator.translate(face.word, face.lang, target, download = true)
        }
        val meaning = text?.trim()?.takeIf { it.isNotEmpty() && !it.equals(face.word, ignoreCase = true) } ?: return null
        translations.save(face.lang, target, face.word, meaning)
        return meaning
    }
}
