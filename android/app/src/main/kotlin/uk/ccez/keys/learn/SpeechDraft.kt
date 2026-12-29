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
    var text = ""
        private set

    fun preview(words: String) {
        if (words.isBlank()) return
        val raw = words.trim()
        val from = boundary?.endIn(raw, joined) ?: 0
        latestRaw = raw
        val subject = if (lang == "en") questionSubject(raw) else null
        // Infer a sentence break only between results. Recompute it as the partial
        // changes so a revised first word or a spoken mark can replace the guess.
        val gap = when {
            from > 0 || joined || stable.isEmpty() || raw.first() in ",.!?…。，！？、:;،؛؟।" -> ""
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
        if (end > stable.length) {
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
        val tokens = speechTokens(words).toList()
        if (tokens.isEmpty()) return false
        val raw = words.substring(tokens.first().range.first, tokens.last().range.last + 1)
        val value = matchCase(target.word, raw)
        return value != target.word && replace(target, value)
    }

    /** The complete recording supersedes any tentative suffix, even
     * when the decoder discarded a filler or shortened an edited phrase. */
    fun endRecording(words: String) {
        text = stable
        endPhrase(words)
    }

    /** Some recognizers report no match after already showing a usable partial. */
    fun endPhrase(words: String = "", alternatives: List<SpokenChoice> = emptyList()) {
        preview(words)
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
        val cut = (1..costs.lastIndex).minWith(
            compareBy<Int> { costs[it] }
                .thenByDescending { matches(n - 1, start + it - 1) }
                .thenByDescending { next != null && next.equals(words.getOrNull(start + it)?.value, true) }
                .thenBy { kotlin.math.abs(start + it - n) }
        )
        return words[start + cut - 1].range.last + 1
    }
}

private const val AUXILIARY = "(?:Am|Are|Is|Was|Were|Can|Could|Will|Would|Should|Do|Does|Did|Have|Has|Had|May|Might)"
private const val SUBJECT = "(?:It|He|She|We|You|They)\\b"
private val questionLead = Regex("(?:^|[.!?] )$AUXILIARY$")
private val subjectPronoun = Regex("^$SUBJECT")
private val questionOpening = Regex("^$AUXILIARY ($SUBJECT)")

/** Character offsets are relative to the transcript until insertion into an editor. */
data class SpokenChoice(val start: Int, val word: String, val alternatives: List<String>)

private val token = Regex("""[\p{L}\p{M}\p{N}]+(?:[-'’][\p{L}\p{M}\p{N}]+)*""")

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

/** A spoken correction replaces the selection exactly. Preserve spaces the editor selected. */
internal fun spokenReplacement(selected: String, replacement: String): String {
    val core = selected.trim()
    if (core.isEmpty()) return replacement.trim()
    val raw = replacement.trim()
    // Only strip a recognizer's sentence ending. Symbols in names,
    // amounts and percentages belong to the replacement.
    val bare = raw.trimEnd { it.isWhitespace() || it in ".!?…。，！？؟।" }
    val words = when {
        token.matches(core) && token.matches(bare) -> matchCase(core, bare)
        core.first().isUpperCase() -> raw.replaceFirstChar(Char::uppercase)
        else -> raw
    }
    return selected.takeWhile { it.isWhitespace() } + words + selected.takeLastWhile { it.isWhitespace() }
}

private fun matchCase(original: String, raw: String) = when {
    original.first().isUpperCase() -> raw.replaceFirstChar(Char::uppercase)
    original.first().isLowerCase() && raw.drop(1).none(Char::isUpperCase) -> raw.replaceFirstChar(Char::lowercase)
    else -> raw
}
