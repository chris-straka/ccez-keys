package uk.ccez.keys.learn

/** One tap can span many recognition requests. Only Done delivers the draft to the field. */
internal class SpeechDraft(lang: String) {
    private val joined = lang == "zh" || lang == "ja" || lang == "th"
    val choices = mutableListOf<SpokenChoice>()
    // A tap can happen in a phrase Android is still rewriting. Keep the draft
    // through that word stable and accept subsequent revisions after it.
    private var stable = ""
    private var consumed = 0
    private var rawPrefix = ""
    var text = ""
        private set

    fun preview(words: String) {
        if (words.isBlank()) return
        val raw = words.trim()
        val from = when {
            consumed == 0 -> 0
            joined && raw.startsWith(rawPrefix) -> rawPrefix.length
            else -> speechTokens(raw).elementAtOrNull(consumed - 1)?.range?.last?.plus(1) ?: return
        }
        rawPrefix = raw.take(from)
        val gap = if (from > 0 || joined || stable.isEmpty() || raw.first() in ",.!?…。，！？、") "" else " "
        text = stable + gap + raw.substring(from)
    }

    fun select(start: Int, word: String): SpokenChoice? {
        val end = start + word.length
        if (!text.startsWith(word, start) || word.isEmpty()) return null
        if (end > stable.length) {
            val newlyStable = text.substring(stable.length, end)
            rawPrefix += newlyStable
            consumed = speechTokens(rawPrefix).count()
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

    /** Some recognizers report no match after already showing a usable partial. */
    fun endPhrase(words: String = "", alternatives: List<SpokenChoice> = emptyList()) {
        preview(words)
        val offset = text.length - words.trimEnd().length
        for (choice in alternatives) {
            val start = choice.start + offset
            if (start >= stable.length && text.startsWith(choice.word, start)) {
                choices.add(choice.copy(start = start))
            }
        }
        stable = text
        consumed = 0
        rawPrefix = ""
    }
}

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
    val words = replacement.trim().let {
        if (core.first().isUpperCase()) it.replaceFirstChar(Char::uppercase) else it
    }
    return selected.takeWhile { it.isWhitespace() } + words + selected.takeLastWhile { it.isWhitespace() }
}
