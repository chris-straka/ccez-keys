package uk.ccez.keys.learn

import java.io.InputStream
import java.util.zip.GZIPInputStream

/** Read just the pages needed for this glyph and its immediate parts, off
 * the UI thread. The keyboard never retains a history of inspected words. */
internal class HanBook(private val open: (String) -> InputStream) {
    private val pages = object : LinkedHashMap<String, Map<Char, String>>(4, .75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, Map<Char, String>>?) = size > 3
    }

    private fun row(table: String, c: Char): List<String> {
        val file = "inspect/$table${c.code shr 12}.bin"
        val page = pages.getOrPut(file) {
            GZIPInputStream(open(file)).bufferedReader().useLines { lines ->
                lines.filter { it.getOrNull(1) == '\t' }.associate { it.first() to it.substring(2) }
            }
        }
        return page[c]?.split('\t').orEmpty()
    }

    private fun entry(c: Char, fields: List<String>, note: String): Piece {
        val meaning = fields.getOrNull(1).orEmpty().substringBefore(';')
        return Piece(c.toString(), fields.firstOrNull().orEmpty(), meaning, note)
    }

    @Synchronized
    fun lookup(c: Char): Piece {
        val fields = row("han", c)
        val strokes = row("strokes", c)
        val count = fields.getOrNull(3)?.toIntOrNull() ?: strokes.size
        val note = listOfNotNull(
            fields.getOrNull(2)?.takeIf { it.isNotEmpty() }?.let { "$it radical" },
            if (count == 1) "1 stroke" else if (count > 1) "$count strokes" else null,
        ).joinToString(" · ")
        val parts = fields.getOrNull(4).orEmpty().map { part ->
            val role = when (part.toString()) {
                fields.getOrNull(5) -> "meaning"
                fields.getOrNull(6) -> "sound"
                else -> ""
            }
            entry(part, row("han", part), role)
        }
        return entry(c, fields, note).copy(parts = parts, strokes = strokes)
    }
}
