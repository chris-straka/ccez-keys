package uk.ccez.keys.learn

import java.text.Normalizer
import uk.ccez.keys.Hangul

/** A unit in the word, or one of its parts. Display and speech can differ,
 * e.g. a joined Arabic letter, a stand-alone vowel mark or a jamo. */
internal data class Piece(
    val glyph: String,
    val reading: String = "",
    val meaning: String = "",
    val note: String = "",
    val say: String = glyph,
    val parts: List<Piece> = emptyList(),
    val strokes: List<String> = emptyList(),
    val forms: List<Piece> = emptyList(),
    val span: IntRange = IntRange.EMPTY,
)

internal fun arabicSpelling(word: String): String = Normalizer.normalize(word, Normalizer.Form.NFKC)

internal fun inspectWord(lang: String, word: String): List<Piece> {
    val text = Normalizer.normalize(word, Normalizer.Form.NFC)
    return when (lang) {
        "zh" -> text.filter { it in '㐀'..'䶿' || it in '一'..'鿿' }.map { Piece(it.toString()) }
        "ko" -> text.filter { it in '가'..'힣' }.map(::hangul)
        "ar" -> arabic(arabicSpelling(text))
        "hi" -> {
            val syllables = clusters(text, 'ऀ'..'ॿ', virama = '्')
            syllables.mapIndexed { i, syllable -> hindi(syllable, i > 0 && i == syllables.lastIndex) }
        }
        else -> emptyList()
    }
}

private val initial = "g kk n d tt r m b pp s ss - j jj ch k t p h".split(" ")
private val medial = "a ae ya yae eo e yeo ye o wa wae oe yo u wo we wi yu eu ui i".split(" ")
private val finals = "- k k k n n n t l k m p l l p l m p p t t ng t t k t p t".split(" ")
private val jamoNames = "기역 쌍기역 기역시옷 니은 니은지읒 니은히읗 디귿 쌍디귿 리을 리을기역 리을미음 리을비읍 리을시옷 리을티읕 리을피읖 리을히읗 미음 비읍 쌍비읍 비읍시옷 시옷 쌍시옷 이응 지읒 쌍지읒 치읓 키읔 티읕 피읖 히읗 아 애 야 얘 어 에 여 예 오 와 왜 외 요 우 워 웨 위 유 으 의 이".split(" ")

// Isolated syllable values. No guesses about sound changes between syllables.
private fun hangul(c: Char): Piece {
    val n = c - '가'
    val sounds = listOf(initial[n / 588], medial[n / 28 % 21], finals[n % 28])
    val parts = Hangul.letters(c).mapIndexed { i, j ->
        Piece(j.toString(), sounds[i].replace("-", "silent"), jamoNames[j - 'ㄱ'], listOf("initial", "vowel", "final")[i], jamoNames[j - 'ㄱ'])
    }
    return Piece(c.toString(), sounds.filterNot { it == "-" }.joinToString(""), note = "Hangul", parts = parts)
}

private fun Char.mark() = category == CharCategory.NON_SPACING_MARK || category == CharCategory.COMBINING_SPACING_MARK

/** Keep combining marks on their base even on phones whose ICU splits
 * Devanagari conjuncts. Explicit non-joiners break the cluster. */
private fun clusters(text: String, script: CharRange, virama: Char? = null): List<String> {
    val result = mutableListOf<String>()
    val current = StringBuilder()
    fun finish() {
        if (current.isNotEmpty()) result.add(current.toString())
        current.clear()
    }
    for (c in text) {
        when {
            c == '\u200d' && current.isNotEmpty() -> current.append(c)
            c !in script -> finish()
            c.mark() -> if (current.isNotEmpty()) current.append(c)
            c.isLetter() && c != 'ـ' -> {
                if (virama == null || current.lastOrNull { it != '\u200d' } != virama) finish()
                current.append(c)
            }
            c != 'ـ' -> finish()
        }
    }
    finish()
    return result
}

private val arabicLetters = mapOf(
    "ء" to ("hamza" to "همزة"), "آ" to ("alif madda" to "ألف مَدّ"),
    "أ" to ("alif hamza" to "ألف بهمزة"), "ؤ" to ("wāw hamza" to "واو بهمزة"),
    "إ" to ("alif hamza" to "ألف بهمزة"), "ئ" to ("yāʾ hamza" to "ياء بهمزة"),
    "ا" to ("alif" to "ألف"), "ب" to ("bāʾ" to "باء"),
    "ة" to ("tāʾ marbūṭa" to "تاء مربوطة"), "ت" to ("tāʾ" to "تاء"),
    "ث" to ("thāʾ" to "ثاء"), "ج" to ("jīm" to "جيم"),
    "ح" to ("ḥāʾ" to "حاء"), "خ" to ("khāʾ" to "خاء"),
    "د" to ("dāl" to "دال"), "ذ" to ("dhāl" to "ذال"),
    "ر" to ("rāʾ" to "راء"), "ز" to ("zāy" to "زاي"),
    "س" to ("sīn" to "سين"), "ش" to ("shīn" to "شين"),
    "ص" to ("ṣād" to "صاد"), "ض" to ("ḍād" to "ضاد"),
    "ط" to ("ṭāʾ" to "طاء"), "ظ" to ("ẓāʾ" to "ظاء"),
    "ع" to ("ʿayn" to "عين"), "غ" to ("ghayn" to "غين"),
    "ف" to ("fāʾ" to "فاء"), "ق" to ("qāf" to "قاف"),
    "ك" to ("kāf" to "كاف"), "ل" to ("lām" to "لام"),
    "م" to ("mīm" to "ميم"), "ن" to ("nūn" to "نون"),
    "ه" to ("hāʾ" to "هاء"), "و" to ("wāw" to "واو"),
    "ى" to ("alif maqṣūra" to "ألف مقصورة"), "ي" to ("yāʾ" to "ياء"),
    "ٱ" to ("alif waṣla" to "ألف الوصل"),
)
private val arabicMarks = mapOf(
    'َ' to ("a" to "فَتْحَة"), 'ِ' to ("i" to "كَسْرَة"), 'ُ' to ("u" to "ضَمَّة"),
    'ً' to ("an" to "تنوين الفتح"), 'ٍ' to ("in" to "تنوين الكسر"), 'ٌ' to ("un" to "تنوين الضم"),
    'ّ' to ("double" to "شَدَّة"), 'ْ' to ("no vowel" to "سُكُون"), 'ٰ' to ("ā" to "ألف خنجرية"),
)

private const val NO_NEXT_JOIN = "ءآأؤإاةدذرزوىٱ"

private fun arabic(text: String): List<Piece> {
    val letters = clusters(text, '؀'..'ۿ')
    var offset = 0
    val starts = letters.map { letter ->
        text.indexOf(letter, offset).also { offset = it + letter.length }
    }
    return letters.mapIndexed { i, unit ->
        val c = unit.take(1)
        val (reading, name) = arabicLetters[c] ?: ("" to c)
        val base = Piece(c, reading, name, "letter", name)
        val marks = unit.drop(1).mapNotNull { m ->
            arabicMarks[m]?.let { (sound, label) -> Piece("◌$m", sound, label, "mark", label) }
        }
        fun joins(k: Int) = k in 0 until letters.lastIndex && letters[k].first() !in NO_NEXT_JOIN &&
            letters[k + 1].first() != 'ء' && starts[k] + letters[k].length == starts[k + 1]
        val before = joins(i - 1)
        val after = joins(i)
        val position = if (before && after) "medial" else if (before) "final" else if (after) "initial" else "isolated"
        // Tatweel shows where the letter joins even if the outer paragraph
        // is LTR and the shaper discards a trailing zero-width joiner.
        val shape = (if (before) "ـ" else "") + unit + (if (after) "ـ" else "")
        val forms = buildList {
            add(base.copy(note = "isolated"))
            if (c.first() !in NO_NEXT_JOIN) {
                add(base.copy(glyph = "${c}ـ", note = "initial"))
                add(base.copy(glyph = "ـ${c}ـ", note = "medial"))
            }
            if (c != "ء") add(base.copy(glyph = "ـ$c", note = "final"))
        }
        Piece(shape, reading, name, position, if (marks.isEmpty()) name else unit,
            parts = marks, forms = forms, span = starts[i] until starts[i] + unit.length)
    }
}

private val vowels = "अआइईउऊऋॠऌॡएऐओऔऑऍ".toList().zip("a ā i ī u ū ṛ ṝ ḷ ḹ e ai o au ô ê".split(" ")).toMap()
private val vowelSigns = "ािीुूृॄॢॣेैोौॉॅ".toList().zip(vowels.keys.drop(1)).toMap()
private val consonants = "कखगघङचछजझञटठडढणतथदधनपफबभमयरलवशषसहळ".toList()
    .zip("k kh g gh ṅ ch chh j jh ñ ṭ ṭh ḍ ḍh ṇ t th d dh n p ph b bh m y r l v ś ṣ s h ḷ".split(" ")).toMap()
private val nukta = "कखगजडढफय".toList().zip("q ḳh ġ z ṛ ṛh f y".split(" ")).toMap()
private val signs = mapOf(
    '्' to ("halant" to "हलन्त"), 'ं' to ("ṃ" to "अनुस्वार"), 'ँ' to ("̃" to "चंद्रबिंदु"),
    'ः' to ("ḥ" to "विसर्ग"), '़' to ("nukta" to "नुक्ता"),
)

private fun hindi(unit: String, last: Boolean): Piece {
    val parts = mutableListOf<Piece>()
    val reading = buildString {
        var inherent = false
        for ((i, c) in unit.withIndex()) {
            val vowel = vowelSigns[c]
            val mark = signs[c]
            when {
                c in consonants -> {
                    val sound = (if (unit.getOrNull(i + 1) == '़') nukta[c] else null) ?: consonants.getValue(c)
                    append(sound)
                    inherent = true
                    parts.add(Piece(c.toString(), consonants.getValue(c), note = "consonant"))
                }
                vowel != null || c in vowels -> {
                    val sound = vowels.getValue(vowel ?: c)
                    append(sound)
                    inherent = false
                    parts.add(Piece(if (vowel == null) "$c" else "◌$c", sound, vowel?.toString().orEmpty(), if (vowel == null) "vowel" else "mātrā", (vowel ?: c).toString()))
                }
                mark != null -> {
                    if (c == '्') inherent = false
                    if (c in "ंँः") {
                        if (inherent) append("a")
                        inherent = false
                        append(mark.first)
                    }
                    parts.add(Piece("◌$c", mark.first, mark.second, "mark", mark.second))
                }
            }
        }
        if (inherent && !last) append("a")
    }
    return Piece(unit, reading, note = "Devanagari", parts = parts)
}
