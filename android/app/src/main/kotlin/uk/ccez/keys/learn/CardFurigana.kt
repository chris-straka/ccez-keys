package uk.ccez.keys.learn

import java.io.DataInputStream
import java.io.IOException
import java.io.InputStream
import java.util.zip.GZIPInputStream
import uk.ccez.keys.core.Ruby
import uk.ccez.keys.core.rubySplit

/** The core matches kana endings and keeps contiguous kanji together.
 * Only refine those runs for an exact spelling AND pronunciation. Read
 * one page on the card's IO worker, before the heading becomes visible. */
internal fun CardView.withFurigana(open: () -> InputStream): CardView {
    if (lang != "ja") return this
    val kana = headReading.substringBefore(", ").trim()
    if (kana.isEmpty() || kana == headword) return this
    val runs = rubySplit(headword, kana)
    if (runs.none { it.rt.isNotEmpty() }) return this // Keep the kana-only pronunciation line.
    val parts = if (runs.any { it.rt.isNotEmpty() && it.text.length > 1 }) {
        compoundRuby(headword, kana, open) ?: runs
    } else runs
    return copy(furigana = parts)
}

/** scripts/tools card-furigana prefixes the gzip pages with their byte offsets. */
internal fun compoundRuby(word: String, reading: String, open: () -> InputStream): List<Ruby>? {
    val index = (word.codePointAt(0) and 255) * 4
    val key = "$word\t$reading\t"
    return try {
        val page = DataInputStream(open()).use { input ->
            input.skipBytes(index)
            val start = input.readInt()
            val end = input.readInt()
            input.skipBytes(start - index - 8)
            ByteArray(end - start).also(input::readFully)
        }
        GZIPInputStream(page.inputStream()).bufferedReader().useLines { rows ->
            val row = rows.firstOrNull { it.startsWith(key) } ?: return null
            row.substring(key.length).split('\t').chunked(2).map { (text, rt) -> Ruby(text, rt) }
        }
    } catch (_: IOException) {
        null // The core's grouping is still valid without the extra dictionary.
    }
}
