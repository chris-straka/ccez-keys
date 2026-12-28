package uk.ccez.keys.learn

/** One tap can span many recognition requests. Only Done delivers the draft to the field. */
internal class SpeechDraft(lang: String) {
    private val joined = lang == "zh" || lang == "ja" || lang == "th"
    val choices = mutableListOf<SpokenChoice>()
    private var complete = ""
    private var partial = ""

    val text: String get() = when {
        partial.isEmpty() -> complete
        complete.isEmpty() -> partial
        joined || partial.first() in ",.!?…。，！？、" -> complete + partial
        else -> "$complete $partial"
    }

    fun preview(words: String) {
        if (words.isNotBlank()) partial = words.trim()
    }

    /** Some recognizers report no match after already showing a usable partial. */
    fun endPhrase(words: String = "", alternatives: List<SpokenChoice> = emptyList()) {
        preview(words)
        complete = text
        val offset = complete.length - partial.length - words.takeWhile { it.isWhitespace() }.length
        for (choice in alternatives) choices.add(choice.copy(start = choice.start + offset))
        partial = ""
    }
}

/** Character offsets are relative to the transcript until insertion into an editor. */
data class SpokenChoice(val start: Int, val word: String, val alternatives: List<String>)

private val token = Regex("""[\p{L}\p{M}\p{N}]+(?:[-'’][\p{L}\p{M}\p{N}]+)*""")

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
