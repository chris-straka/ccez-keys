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

internal fun inspectSpelling(lang: String, word: String): String =
    if (lang == "ar") arabicSpelling(word) else Normalizer.normalize(word, Normalizer.Form.NFC)

internal fun inspectWord(lang: String, word: String): List<Piece> {
    val text = inspectSpelling(lang, word)
    return when (lang) {
        "zh" -> text.filter { it in '㐀'..'䶿' || it in '一'..'鿿' }.map { Piece(it.toString()) }
        "ko" -> text.filter { it in '가'..'힣' }.map(::hangul)
        "ar" -> arabic(text)
        "hi" -> {
            val syllables = clusters(text, 'ऀ'..'ॿ', virama = '्')
            val starts = clusterStarts(text, syllables)
            syllables.mapIndexed { i, syllable ->
                val span = starts[i] until starts[i] + syllable.length
                val last = i > 0 && starts[i - 1] + syllables[i - 1].length == span.first &&
                    starts.getOrNull(i + 1) != span.last + 1
                hindi(syllable, last).copy(span = span)
            }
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

// Tanwin, short vowels, shadda, sukun and superscript alif. Hamza and
// madda are part of the spelling, including in their decomposed forms.
private fun Char.isTashkeel() = this in '\u064b'..'\u0652' || this == '\u0670'

internal fun arabicCardWord(word: String) = arabicSpelling(word).filterNot { it.isTashkeel() }

/** Only additions to the exact spelling are allowed. Compare each letter
 * with its own marks, including when the same letter occurs twice. */
internal fun tashkeel(word: String, candidate: String?): String? {
    if (candidate.isNullOrEmpty() || candidate.length > word.length * 4) return null
    val source = arabicSpelling(word)
    val marked = Normalizer.normalize(candidate, Normalizer.Form.NFC)
    if (marked.none { it.isTashkeel() }) return null
    var i = 0
    var j = 0
    while (i < source.length) {
        val base = source[i++]
        if (base !in 'ء'..'غ' && base !in 'ف'..'ي' && base != 'ٱ') return null
        if (marked.getOrNull(j++) != base) return null
        val start = j
        while (j < marked.length && marked[j].isTashkeel()) j++
        val marks = marked.substring(start, j)
        if (marks.toSet().size != marks.length || marks.count { it != 'ّ' && it != 'ٰ' } > 1) return null
        if ('ٰ' in marks && marks.any { it !in "َّٰ" }) return null
        if ('ْ' in marks && 'ّ' in marks) return null
        while (i < source.length && source[i].isTashkeel()) {
            if (source[i++] !in marks) return null
        }
    }
    return marked.takeIf { j == it.length }
}

/** The voice spells bare letters aloud. Keep any vowel on the selected
 * letter, otherwise ask for a consonant with no vowel. The substitutions
 * below are speech only, never a change to the spelling or the mark tiles. */
internal fun arabicSound(units: List<Piece>, index: Int): String {
    val unit = units[index].say
    val previous = units.getOrNull(index - 1)?.say.orEmpty()
    val marks = unit.drop(1)
    return when {
        unit.first() == 'ة' -> if (marks.any { it in '\u064b'..'\u0650' }) "ت$marks" else "هْ"
        marks.isNotEmpty() -> unit
        unit == "إ" -> "إِ"
        unit == "أ" || unit == "ٱ" || (unit == "ا" && index == 0) -> "أَ"
        unit == "ا" || unit == "ى" || unit == "آ" -> "آَ"
        unit == "و" && 'ُ' in previous -> "أُو"
        unit == "ي" && 'ِ' in previous -> "إِي"
        else -> "${unit}ْ"
    }
}

/** Neither voice exposes phoneme boundaries. Spread the highlights over
 * the recording, excluding the paired voice's roughly 200 ms of silence
 * at the end. The live phone voice only reports start and stop. */
internal fun highlightIntervalMs(durationMs: Int, count: Int): Long {
    if (durationMs <= 0) return 145L
    val speech = durationMs - minOf(200, durationMs / 3)
    return (speech / count).coerceAtLeast(1).toLong()
}

private const val NO_NEXT_JOIN = "ءآأؤإاةدذرزوىٱ"

// Names are only revealed on hold. A hamza stays part of its letter.
private val arabicNames = mapOf(
    'ء' to "هَمْزَة", 'آ' to "أَلِف مَمْدُودَة", 'أ' to "هَمْزَة فَوْقَ أَلِف", 'إ' to "هَمْزَة تَحْتَ أَلِف",
    'ؤ' to "هَمْزَة عَلَى وَاو", 'ئ' to "هَمْزَة عَلَى يَاء", 'ٱ' to "هَمْزَة الْوَصْل",
    'ا' to "أَلِف", 'ب' to "بَاء", 'ة' to "تَاء مَرْبُوطَة", 'ت' to "تَاء", 'ث' to "ثَاء",
    'ج' to "جِيم", 'ح' to "حَاء", 'خ' to "خَاء", 'د' to "دَال", 'ذ' to "ذَال",
    'ر' to "رَاء", 'ز' to "زَاي", 'س' to "سِين", 'ش' to "شِين", 'ص' to "صَاد", 'ض' to "ضَاد",
    'ط' to "طَاء", 'ظ' to "ظَاء", 'ع' to "عَيْن", 'غ' to "غَيْن", 'ف' to "فَاء", 'ق' to "قَاف",
    'ك' to "كَاف", 'ل' to "لَام", 'م' to "مِيم", 'ن' to "نُون", 'ه' to "هَاء",
    'و' to "وَاو", 'ى' to "أَلِف مَقْصُورَة", 'ي' to "يَاء",
)

private val arabicMarks = mapOf(
    'َ' to ("a" to "فَتْحَة"), 'ِ' to ("i" to "كَسْرَة"), 'ُ' to ("u" to "ضَمَّة"),
    'ً' to ("an" to "تَنْوِين الْفَتْح"), 'ٍ' to ("in" to "تَنْوِين الْكَسْر"), 'ٌ' to ("un" to "تَنْوِين الضَّمّ"),
    'ّ' to ("double" to "شَدَّة"), 'ْ' to ("no vowel" to "سُكُون"), 'ٰ' to ("ā" to "أَلِف خَنْجَرِيَّة"),
)

private fun clusterStarts(text: String, letters: List<String>): List<Int> {
    var offset = 0
    return letters.map { letter ->
        text.indexOf(letter, offset).also { offset = it + letter.length }
    }
}

private fun arabic(text: String): List<Piece> {
    val letters = clusters(text, '؀'..'ۿ')
    val starts = clusterStarts(text, letters)
    return letters.mapIndexed { i, unit ->
        val c = unit.take(1)
        val base = Piece(c)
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
        val marks = unit.drop(1).mapNotNull { mark ->
            arabicMarks[mark]?.let { (sound, name) -> Piece("◌$mark", reading = sound, meaning = name) }
        }
        Piece(shape, meaning = arabicNames[unit.first()].orEmpty(), note = position, say = unit,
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

// A bare ending like ब in किताब needs its preceding vowel to sound
// like the end of the word.
internal fun hindiSound(units: List<Piece>, index: Int): String {
    val piece = units[index]
    val previous = units.getOrNull(index - 1)
    val bare = piece.glyph.first() in consonants && piece.glyph.drop(1).all { it == '़' }
    val final = units.getOrNull(index + 1)?.span?.first != piece.span.last + 1
    return if (bare && final && previous != null && previous.span.last + 1 == piece.span.first)
        previous.glyph + piece.glyph else piece.say
}

// A vowel is easier to compare on the same consonant. Keep the rest
// of the cluster, including the half letters in a conjunct, unchanged.
private val hindiSigns = listOf("िी", "ुू", "ेै", "ोौ", "ंँ")
private val hindiLetters = listOf(
    "बव", "पफ", "डढ", "दध", "टठ", "नत", "थध", "भम", "शषस", "घध", "रव", "ङड",
    "अआ", "इई", "उऊ", "एऐ", "ओऔ",
)

internal fun hindiComparisons(unit: Piece, part: Piece): List<Piece> {
    val c = part.glyph.last()
    val group = hindiSigns.firstOrNull { c in it }
    val base = if (c == '़') unit.glyph.substringBefore('़').lastOrNull() else c
    val choices = when {
        c == 'ा' -> listOf(unit.glyph, unit.glyph.replace("ा", ""))
        group != null -> group.map { unit.glyph.replace(c, it) }
        base in nukta && (c == '़' || c in "कखगज") -> listOf("$base", "${base}़")
        else -> hindiLetters.firstOrNull { c in it }?.map { it.toString() }.orEmpty()
    }
    val current = when {
        group != null || c == 'ा' -> unit.glyph
        c == '़' -> "${base}़"
        else -> part.glyph
    }
    return choices.sortedBy { it != current }.map { sound ->
        val piece = hindi(sound, last = false)
        // The voice can make कि and की sound alike in isolation.
        val example = when (sound) {
            "कि" -> "किताब"
            "की" -> "कीमत"
            else -> return@map piece
        }
        Piece(example, reading = piece.reading, span = sound.indices)
    }
}

internal fun hindiPartHint(part: Piece): String = when {
    part.glyph.last() in vowelSigns -> "${part.say} की मात्रा · ${part.reading}"
    part.glyph.first() in consonants -> part.reading + "a"
    else -> part.meaning.ifEmpty { part.reading }
}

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
    // Without a separator the voice expands लि to "limited".
    return Piece(unit, reading, note = "Devanagari", say = if (unit == "लि") "लि-" else unit, parts = parts)
}
