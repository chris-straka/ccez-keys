package uk.ccez.keys.learn

import android.content.Context
import org.json.JSONObject

/**
 * In chat apps, a kaomoji when the message fits a mood (data/kaomoji-triggers.json):
 * a saved joyful face or the first available from that mood.
 */
object Kaomoji {
    /** Every expression in each pose, interleaved to vary the first screen. */
    val designs by lazy {
        val faces = listOf(
            "˶˃ ᵕ ˂˶", "˶ᵔ ᵕ ᵔ˶", "｡•̀ᴗ-", "˶◎ ᵕ ◎˶", "๑˃ᴗ˂๑",
            "˶◍ ᵕ ◍˶", "˶@ ᵕ @˶", "˶ᵕ ᴗ ᵕ˶", "˶◉ ᵕ ◉˶", "˶꩜ ᵕ ꩜˶",
            "˶ᵒ ᵕ ᵒ˶", "˶• ᴗ •˶", "˶> ᵕ <˶", "˶˘ ³˘˶", "˶✧ ᵕ ✧˶",
            "◕‿◕✿", "@_@", ",,> ᴗ <,,", "๑❛ᴗ❛๑", "๑•ᴗ•๑",
        )
        val featured = listOf(
            "٩(◕‿◕✿)۶", "(っ˶˃ ᵕ ˂˶)っ☆", "(ﾉ,,> ᴗ <,,)ﾉ✧",
            "ヾ(๑❛ᴗ❛๑)ノ⋆", "(づ@_@)づ☆", "(˶ᵔ ᵕ ᵔ˶)و ̑̑",
            "(◕‿◕✿)", "(@_@)", "(,,> ᴗ <,,)", "٩(๑❛ᴗ❛๑)۶",
            "⊹ ₊  ⁺‧₊˚ ♡ ପ(๑•ᴗ•๑)ଓ ♡˚₊‧⁺ ₊ ⊹",
        )
        val poses = listOf<(String) -> String>(
            { "٩($it)۶" }, { "(っ$it)っ☆" }, { "(ﾉ$it)ﾉ✧" },
            { "ヾ($it)ノ⋆" }, { "(づ$it)づ☆" }, { "($it)و ̑̑" },
            { "٩($it)و" }, { "ପ($it)ଓ✧" }, { "($it)" },
        )
        val variations = poses.indices.flatMap { pass ->
            faces.mapIndexed { i, f -> poses[(i + pass) % poses.size](f) }
        }
        (featured + variations).distinct()
    }

    /** Per mood: one pattern for all its words (compiled once), and its faces. */
    private var moods: List<Pair<Regex, List<String>>> = emptyList()

    private fun load(ctx: Context) {
        if (moods.isNotEmpty()) return
        val faces = JSONObject(ctx.assets.open("faces.json").bufferedReader().readText()).getJSONArray("kaomoji")
        val t = JSONObject(ctx.assets.open("kaomoji-triggers.json").bufferedReader().readText())
        val names = t.getJSONArray("moods")
        val words = t.getJSONObject("words")
        moods = (0 until names.length()).map { i ->
            val w = words.getJSONArray(names.getString(i)).let { a -> (0 until a.length()).map { a.getString(it).lowercase() } }
            val f = faces.getJSONArray(i).let { a -> (1 until a.length()).map(a::getString) }
            // Words match whole ("thanks", not inside "thanksgiving"); marks like ":)" anywhere.
            val alts = w.map { x -> if (x.all { it.isLetter() || it == '\'' || it == ' ' }) "(?<![\\p{L}])" + Regex.escape(x) + "(?![\\p{L}])" else Regex.escape(x) }
            Regex(alts.joinToString("|")) to f
        }
    }

    fun suggest(ctx: Context, sentence: String): String? {
        if (sentence.isBlank()) return null
        load(ctx)
        val s = " " + sentence.lowercase() + " "
        // The mood whose word comes last wins.
        var best: Pair<Int, List<String>>? = null
        for ((pattern, faces) in moods) {
            val at = pattern.findAll(s).lastOrNull()?.range?.first ?: continue
            if (best == null || at > best.first) best = at to faces
        }
        val faces = best?.second ?: return null
        val picker = uk.ccez.keys.ui.Faces
        if (faces === moods.first().second) picker.saved(ctx).firstOrNull { it.length <= 14 }?.let { return it }
        val hidden = picker.hidden(ctx)
        return faces.firstOrNull { it !in hidden }
    }
}
