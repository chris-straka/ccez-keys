package uk.ccez.keys.learn

/** One tap can span many recognition requests. Only Done delivers the draft to the field. */
internal class SpeechDraft(private val lang: String) {
    private val joined = lang == "zh" || lang == "ja" || lang == "th"
    val choices = mutableListOf<SpokenChoice>()
    // A tap can happen in a phrase Android is still rewriting. Keep the draft
    // through that word stable and accept subsequent revisions after it.
    private var stable = ""
    private var latestRaw = ""
    private var boundary: EditBoundary? = null
    private var group = 0
    /** The last words of this group the decoder finished with. */
    private var settled = ""
    var text = ""
        private set

    // A highlighted partial must stay tappable while recognition advances.
    // Keep the recognition result too, until the user really edits the word.
    private var unedited: SpeechDraft? = null

    private fun copyFrom(other: SpeechDraft) {
        stable = other.stable
        latestRaw = other.latestRaw
        boundary = other.boundary
        text = other.text
        choices.clear()
        choices.addAll(other.choices)
    }

    fun dismissSelection() {
        unedited?.let(::copyFrom)
        unedited = null
    }

    fun preview(words: String) {
        unedited?.preview(words)
        revise(words)
    }

    private fun revise(words: String) {
        if (words.isBlank()) return
        val trimmed = words.trim()
        val edit = boundary
        val from = edit?.endIn(trimmed, joined) ?: 0
        val raw = if (edit != null && from == 0) edit.restoreContinuation(trimmed) else trimmed
        latestRaw = raw
        val subject = if (lang == "en") questionSubject(raw) else null
        // Infer a sentence break only between results. Recompute it as the partial
        // changes so a revised first word or a spoken mark can replace the guess.
        val gap = when {
            from > 0 || joined || stable.isEmpty() || raw.first() in ",.!?…。，！？、:;،؛؟।" -> ""
            edit != null -> " "
            subject == 0 -> " "
            stable.last().isLetterOrDigit() && raw.first().isUpperCase() -> ". "
            else -> " "
        }
        val phrase = if (subject != null && subject >= from)
            raw.replaceRange(subject, subject + 1, raw[subject].lowercase()) else raw
        text = stable + gap + phrase.substring(from)
    }

    // A question can restart between the auxiliary and its pronoun, or
    // arrive with both capitalized. Leave names and acronyms as spoken.
    private fun questionSubject(raw: String): Int? {
        if (subjectPronoun.containsMatchIn(raw) && questionLead.containsMatchIn(stable)) return 0
        return questionOpening.find(raw)?.groups?.get(1)?.range?.first
    }

    fun select(start: Int, word: String): SpokenChoice? {
        val end = start + word.length
        if (!text.startsWith(word, start) || word.isEmpty()) return null
        // Switching to another word also dismisses the previous suggestion.
        val revised = unedited
        if (revised != null) {
            val shifted = revised.text.length - (text.length - start)
            val position = if (revised.text.endsWith(text.substring(start))) shifted else start
            val sameWord = speechTokens(revised.text).firstOrNull { it.range.first >= position }
            if (sameWord?.range?.first == position && sameWord.value == word) {
                dismissSelection()
                return select(position, word)
            }
        }
        if (end > stable.length) {
            if (unedited == null) unedited = SpeechDraft(lang).also { it.copyFrom(this) }
            // The untouched suffix still matches the source even after an
            // earlier edit changed the number of words or characters.
            val split = latestRaw.length - (text.length - end)
            boundary = EditBoundary(latestRaw.take(split), latestRaw.drop(split))
            stable = text.take(end)
        }
        return choices.firstOrNull { it.start == start && it.word == word } ?: SpokenChoice(start, word, emptyList())
    }

    fun replace(target: SpokenChoice, replacement: String): Boolean {
        val start = target.start
        val end = start + target.word.length
        val value = replacement.trim()
        if (value.isEmpty() || !stable.startsWith(target.word, start)) return false
        unedited = null
        stable = stable.replaceRange(start, end, value)
        text = text.replaceRange(start, end, value)
        choices.removeAll { it.start in start until end }
        for (i in choices.indices) {
            val item = choices[i]
            if (item.start >= end) choices[i] = item.copy(start = item.start + value.length - target.word.length)
        }
        if (token.matches(value)) {
            val previous = (listOf(target.word) + target.alternatives).filterNot { it.equals(value, true) }
            choices.add(SpokenChoice(start, value, previous.distinct().take(3)))
        }
        return true
    }

    /** A recognizer may capitalize and punctuate an isolated word as a
     * sentence. Keep the draft's surrounding marks and the selected case. */
    fun replaceSpoken(target: SpokenChoice, words: String): Boolean {
        val raw = spokenFragment(words)
        if (!token.containsMatchIn(raw)) return false
        val end = target.start + target.word.length
        if (!text.startsWith(target.word, target.start)) return false
        val value = fitSymbols(matchCase(target.word, raw), text.getOrNull(target.start - 1),
            text.substring(end, minOf(text.length, end + 4)))
        return value != target.word && replace(target, value)
    }

    /** The complete recording supersedes any tentative suffix, even
     * when the decoder discarded a filler or shortened an edited phrase. */
    fun endRecording(words: String) {
        unedited?.endRecording(words)
        text = stable
        complete(words, emptyList())
    }

    /** A phrase the decoder may still revise when more is said. Words from
     * a new [group] leave everything before them as it is. */
    fun preview(words: String, group: Int) {
        enter(group)
        preview(words)
    }

    /** As [endRecording], but the phrase stays open. */
    fun settle(words: String, group: Int) {
        enter(group)
        rewrite(words)
        settled = words
    }

    private fun rewrite(words: String) {
        unedited?.rewrite(words)
        text = stable
        revise(words)
    }

    private fun enter(next: Int) {
        if (next == group) return
        // A preview still on screen belongs to the phrase about to be written.
        rewrite(settled)
        commit()
        group = next
    }

    /** Nothing said later changes the draft so far. */
    fun commit() {
        unedited?.commit()
        settled = ""
        stable = text
        boundary = null
        latestRaw = ""
    }

    /** Some recognizers report no match after already showing a usable partial. */
    fun endPhrase(words: String = "", alternatives: List<SpokenChoice> = emptyList()) {
        unedited?.endPhrase(words, alternatives)
        complete(words, alternatives)
    }

    private fun complete(words: String, alternatives: List<SpokenChoice>) {
        revise(words)
        val offset = text.length - words.trimEnd().length
        for (choice in alternatives) {
            val start = choice.start + offset
            if (start >= stable.length && text.startsWith(choice.word, start, ignoreCase = true)) {
                choices.add(choice.copy(start = start, word = text.substring(start, start + choice.word.length)))
            }
        }
        stable = text
        boundary = null
        latestRaw = ""
    }
}

/** A later transcript may drop a filler or add a missed word before an
 * edit. Locate the end of the original prefix again instead of skipping
 * a fixed number of words. Always compare to the preview the user tapped. */
private class EditBoundary(private val prefix: String, tail: String) {
    private val before = speechTokens(prefix).map { it.value }.toList()
    private val next = speechTokens(tail).firstOrNull()?.value

    // The recognizer may capitalize the next word when it removes the
    // entire opening. That word still follows the user's replacement.
    fun restoreContinuation(raw: String) =
        if (next != null && raw.startsWith(next, ignoreCase = true)) next + raw.drop(next.length) else raw

    fun endIn(raw: String, joined: Boolean): Int {
        if (joined && raw.startsWith(prefix)) return prefix.length
        val n = before.size
        if (n == 0) return 0
        val words = speechTokens(raw).take(n + 12).toList()
        if (words.isEmpty()) return raw.length
        fun matches(i: Int, j: Int) = before[i].equals(words[j].value, ignoreCase = true)
        if (words.size >= n && (0 until n).all { matches(it, it) }) return words[n - 1].range.last + 1

        // One row of word edit distances, bounded even for a long monologue.
        // Repeated words can yield equal costs. Prefer the same word and
        // its right neighbor, then the closest original position.
        val start = (n - 24).coerceAtLeast(0)
        if (words.size <= start) return raw.length
        val costs = IntArray(words.size - start + 1) { it }
        for (i in start until n) {
            var diagonal = costs[0]
            costs[0]++
            for (j in 1..costs.lastIndex) {
                val above = costs[j]
                costs[j] = if (matches(i, start + j - 1)) diagonal
                    else 1 + minOf(diagonal, above, costs[j - 1])
                diagonal = above
            }
        }
        // A deleted opening has a real zero-length match. Only allow it
        // when we recognize the word that used to follow the selection.
        val first = if (start == 0 && next != null && next.equals(words.first().value, true)) 0 else 1
        val cut = (first..costs.lastIndex).minWith(
            compareBy<Int> { costs[it] }
                .thenByDescending { it > 0 && matches(n - 1, start + it - 1) }
                .thenByDescending { next != null && next.equals(words.getOrNull(start + it)?.value, true) }
                .thenBy { kotlin.math.abs(start + it - n) }
        )
        return if (cut == 0) 0 else words[start + cut - 1].range.last + 1
    }
}

private const val AUXILIARY = "(?:Am|Are|Is|Was|Were|Can|Could|Will|Would|Should|Do|Does|Did|Have|Has|Had|May|Might)"
private const val SUBJECT = "(?:It|He|She|We|You|They)\\b"
private val questionLead = Regex("(?:^|[.!?] )$AUXILIARY$")
private val subjectPronoun = Regex("^$SUBJECT")
private val questionOpening = Regex("^$AUXILIARY ($SUBJECT)")

/** Character offsets are relative to the transcript until insertion into an editor. */
data class SpokenChoice(val start: Int, val word: String, val alternatives: List<String>)

// Keep decimal and grouping separators between digits in a single tap target.
private val token = Regex("""[\p{L}\p{M}\p{N}]+(?:(?:[-'’]|(?<=\p{Nd})[.,٫٬](?=\p{Nd}))[\p{L}\p{M}\p{N}]+)*""")

internal fun speechTokens(text: String) = token.findAll(text)

/** Use another hypothesis only if it changes a single word in the same sentence. */
internal fun speechChoices(first: String, others: List<String>, spans: List<SpokenChoice>): List<SpokenChoice> {
    if (others.isEmpty() && spans.isEmpty()) return emptyList()
    val words = token.findAll(first).toList()
    val options = mutableMapOf<Int, MutableList<String>>()
    for (span in spans) {
        if (words.any { it.range.first == span.start && it.value == span.word }) {
            options.getOrPut(span.start) { mutableListOf() }.addAll(span.alternatives)
        }
    }
    for (other in others) {
        val tokens = token.findAll(other).toList()
        if (tokens.size != words.size) continue
        val i = words.indices.singleOrNull { !words[it].value.equals(tokens[it].value, true) } ?: continue
        options.getOrPut(words[i].range.first) { mutableListOf() }.add(tokens[i].value)
    }
    return words.mapNotNull { match ->
        val alternatives = options[match.range.first]?.filter {
            token.matches(it) && !it.equals(match.value, true)
        }?.distinctBy { it.lowercase() }?.take(3)
        if (alternatives.isNullOrEmpty()) null else SpokenChoice(match.range.first, match.value, alternatives)
    }
}

private const val MARKS = ".,!?…。，！？、:;،؛؟।"
private const val CLOSING = MARKS + ")]}»”’"
private const val QUOTES = "\"“”«»"
private val units = listOf("°C", "°F", "++", "%", "‰", "€", "$", "£", "¥", "#", "°")
private val amount = Regex("""[−+\-€$£¥]?\s*\d+(?:[.,]\d+)?\s*(?:°[CF]|[%‰€$£¥])?""")

private fun String.startsWithFraction() =
    length >= 2 && first() in ".," && this[1].isDigit()

// Remove sentence punctuation supplied for an isolated utterance. Keep
// the decimal separator in a fraction such as ",5".
private fun spokenFragment(words: String): String {
    val bare = words.trimStart { it.isWhitespace() || it in QUOTES }
        .trimEnd { it.isWhitespace() || it in MARKS || it in QUOTES }
    return if (bare.startsWithFraction()) bare else bare.trimStart { it.isWhitespace() || it in MARKS }
}

// Only the token was highlighted. A spoken sign or unit may already
// surround it in the draft or editor, as when correcting the 15 in −15 °C.
private fun fitSymbols(value: String, before: Char?, after: String): String {
    val repeatedSign = when (before) {
        '−', '-' -> value.startsWith('−') || value.startsWith('-')
        '+', '€', '$', '£', '¥' -> value.firstOrNull() == before
        else -> false
    }
    val body = if (repeatedSign) value.drop(1).trimStart() else value
    val tail = after.trimStart()
    val unit = units.firstOrNull { tail.startsWith(it) && body.endsWith(it) } ?: return body
    return body.dropLast(unit.length).trimEnd()
}

/** Use punctuation and spaces already present on either side of the cursor. */
internal fun spokenInsertion(words: String, before: Char?, after: Char?, joined: Boolean): String {
    val text = withoutDuplicateMark(words, after)
    if (text.isEmpty() || joined) return text
    val prefix = if (before != null && !before.isWhitespace() && before !in "([{«“‘'’¿¡" &&
        (text.first() !in CLOSING || text.startsWithFraction())) " " else ""
    val suffix = if (after == null || (!after.isWhitespace() && after !in CLOSING)) " " else ""
    return prefix + text + suffix
}

private fun withoutDuplicateMark(words: String, after: Char?): String {
    if (after == null || after !in MARKS) return words
    return if (words.lastOrNull() == after || words.endsWith('.')) words.dropLast(1).trimEnd() else words
}

/** A spoken correction replaces the selection exactly. Preserve spaces the editor selected. */
internal fun spokenReplacement(selected: String, replacement: String, before: Char? = null, after: String = ""): String {
    val core = selected.trim()
    if (core.isEmpty()) return replacement.trim()
    val raw = withoutDuplicateMark(replacement.trim(), after.firstOrNull())
    val bare = spokenFragment(raw)
    val words = when {
        token.matches(core) && (speechTokens(bare).singleOrNull() != null || amount.matches(bare)) ->
            fitSymbols(matchCase(core, bare), before, after)
        core.first().isUpperCase() -> raw.replaceFirstChar(Char::uppercase)
        else -> raw
    }
    return selected.takeWhile { it.isWhitespace() } + words + selected.takeLastWhile { it.isWhitespace() }
}

private fun matchCase(original: String, raw: String) = when {
    original.first().isUpperCase() -> raw.replaceFirstChar(Char::uppercase)
    original.first().isLowerCase() && raw.drop(1).none { it.isUpperCase() || it == '+' || it == '#' } ->
        raw.replaceFirstChar(Char::lowercase)
    else -> raw
}
