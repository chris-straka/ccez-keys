package uk.ccez.keys

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import java.io.File
import org.junit.Assert.*
import org.junit.Test
import uk.ccez.keys.learn.HanBook
import uk.ccez.keys.learn.Speech
import uk.ccez.keys.learn.SpeechPlayback
import uk.ccez.keys.learn.arabicCardWord
import uk.ccez.keys.learn.highlightIntervalMs
import uk.ccez.keys.learn.hindiComparisons
import uk.ccez.keys.learn.hindiPartHint
import uk.ccez.keys.learn.hindiSound
import uk.ccez.keys.learn.inspectSpelling
import uk.ccez.keys.learn.arabicSound
import uk.ccez.keys.learn.inspectWord
import uk.ccez.keys.learn.tashkeel
import uk.ccez.keys.learn.wordGloss
import uk.ccez.keys.ui.cardSwipe
import uk.ccez.keys.ui.letterAt

class InspectTest {
    @Test fun aSwipeOffEitherEndOfTheWordGoesBackButSlidingBetweenLettersStays() {
        val first = Offset(40f, 25f)
        val last = Offset(270f, 25f)
        fun swipe(from: Offset, to: Offset) = cardSwipe(from, to, density = 2f, elapsedMs = 400, wordWidth = 300)
        assertTrue(swipe(first, Offset(330f, 30f)))
        assertTrue(swipe(last, Offset(-30f, 25f)))
        assertFalse(swipe(first, last))
        assertFalse(swipe(last, first))
        assertFalse(swipe(first, Offset(307f, 25f)))
        assertFalse(swipe(last, Offset(-8f, 25f)))
        assertFalse(swipe(last, Offset(330f, 25f)))
    }

    @Test fun cardAndTileSwipesUseTheFullHorizontalDistanceInEitherDirection() {
        val start = Offset(180f, 100f)
        assertTrue(cardSwipe(start, Offset(324f, 112f), 3f, 400))
        assertTrue(cardSwipe(start, Offset(36f, 90f), 3f, 400))
        assertFalse(cardSwipe(start, Offset(323f, 100f), 3f, 400))
        assertFalse(cardSwipe(start, Offset(340f, 320f), 3f, 400))
        assertFalse(cardSwipe(start, start, 3f, 50))
    }

    @Test fun shortHorizontalFlicksGoBackButSlowDragsAndTapJitterDoNot() {
        for (density in listOf(1f, 2f, 3f)) {
            fun swipe(dx: Int, dy: Int, ms: Long) =
                cardSwipe(Offset.Zero, Offset(dx * density, dy * density), density, ms)
            assertTrue(swipe(24, 4, 90))
            assertTrue(swipe(-24, -4, 90))
            assertTrue(swipe(16, 0, 80))
            assertFalse(swipe(24, 4, 280))
            assertFalse(swipe(-24, 4, 500))
            assertFalse(swipe(15, 0, 25))
            assertFalse(swipe(24, 20, 80))
            assertFalse(swipe(24, 45, 80))
        }
    }

    @Test fun aShortFlickMustLeaveTheWordToDismissInspect() {
        fun flick(x: Int, to: Int) =
            cardSwipe(Offset(x.toFloat(), 80f), Offset(to.toFloat(), 80f), 3f, 85, wordWidth = 360)
        assertTrue(flick(332, 404))
        assertTrue(flick(28, -44))
        assertFalse(flick(152, 224))
        assertFalse(flick(248, 176))
        assertFalse(flick(302, 374))
    }

    @Test fun onlyRecentKeysPlaybackCanTriggerASecondAudioCheck() {
        val voice = SpeechPlayback()
        assertFalse(voice.recentlyPlaying(0L))
        voice.update(null, 100L)
        assertFalse(voice.recentlyPlaying(120L))
        for (duration in listOf(0, 720)) {
            voice.update(duration, 200L)
            assertTrue(voice.recentlyPlaying(350L))
            voice.update(null, 450L)
            voice.update(null, 550L)
            assertTrue(voice.recentlyPlaying(600L))
            assertFalse(voice.recentlyPlaying(640L))
            assertFalse(Speech.Letter.allowed { true })
        }
    }

    @Test fun quietPhoneOnlyForAutomaticSpeech() {
        var playing = false
        fun ready() = Speech.Automatic.allowed { playing }
        assertTrue(ready())
        assertTrue(Speech.Letter.allowed { playing })
        assertTrue(Speech.Comparison.allowed { playing })
        assertTrue(Speech.Comparison.part)
        playing = true // e.g. music started before the paired voice arrived
        assertFalse(ready())
        assertFalse(Speech.Letter.allowed { playing })
        assertFalse(Speech.Comparison.allowed { playing })
        assertTrue(Speech.Button.allowed { playing })
        playing = false
        assertTrue(ready())
    }

    @Test fun letterTapsUseTheSoundWithoutChangingTheSpelling() {
        fun sounds(word: String): List<String> {
            val units = inspectWord("ar", word)
            val sounds = units.indices.map { arabicSound(units, it) }
            assertEquals(word, units.joinToString("") { it.say })
            return sounds
        }
        assertEquals(listOf("سُ", "ؤَ", "آَ", "لْ"), sounds("سُؤَال"))
        assertEquals(listOf("يَ", "وْ", "مْ"), sounds("يَوْم"))
        assertEquals(listOf("فِ", "إِي"), sounds("فِي"))
        assertEquals(listOf("نُ", "أُو", "رْ"), sounds("نُور"))
        assertEquals("سُّ", sounds("السُّؤَالُ")[2])
        assertEquals("تٌ", sounds("كُرَةٌ").last())
    }

    @Test fun wordPlaybackGivesEachLetterOneTurnIncludingItsMarks() {
        val count = inspectWord("ar", "سُؤَال").size
        assertEquals(4, count)
        assertEquals(175L, highlightIntervalMs(900, count))
        assertTrue(highlightIntervalMs(0, count) > 0)
        assertTrue(highlightIntervalMs(40, 60) > 0)
    }

    @Test fun onlyShowInspectForSupportedLetters() {
        assertTrue(inspectWord("fr", "déjà").isEmpty())
        assertTrue(inspectWord("ar", "١٢٣").isEmpty())
        assertTrue(inspectWord("hi", "।").isEmpty())
        assertTrue(inspectWord("zh", "，。").isEmpty())
        assertEquals(listOf("明", "天"), inspectWord("zh", "明天！").map { it.glyph })
    }

    @Test fun offlineHanziHaveStrokesAndNavigableParts() {
        val book = HanBook { File("src/main/assets", it).inputStream() }
        val ming = book.lookup('明')
        assertEquals("míng", ming.reading)
        assertEquals(8, ming.strokes.size)
        assertEquals(listOf("日", "月"), ming.parts.map { it.glyph })
        assertEquals(listOf("rì", "yuè"), ming.parts.map { it.reading })
        assertEquals(4, book.lookup(ming.parts.first().glyph.single()).strokes.size)
        assertEquals(listOf("meaning", "sound"), book.lookup('语').parts.map { it.note })
        assertEquals("水", book.lookup('水').glyph)
        assertEquals("㐀", book.lookup('㐀').glyph)
        assertEquals("⺍", book.lookup('学').parts.first().glyph)
    }

    @Test fun joiningAndVowelsBelongToTheirArabicLetter() {
        val units = inspectWord("ar", "كِتَاب")
        assertEquals(listOf("initial", "medial", "final", "isolated"), units.map { it.note })
        assertEquals("كِـ", units.first().glyph)
        assertEquals("كِ", units.first().say)
        assertEquals("كَسْرَة", units.first().parts.single().meaning)
        assertEquals("ب", units.last().say)
        assertEquals(listOf("isolated", "initial", "medial", "final"), units.last().forms.map { it.note })
        assertEquals(2, units[2].forms.size)
        val day = inspectWord("ar", "يوم")
        assertEquals(listOf("يـ", "ـو", "م"), day.map { it.glyph })
        for (unit in day) assertEquals(unit.glyph, unit.forms.single { it.note == unit.note }.glyph)
        assertTrue(day.all { it.parts.isEmpty() && it.reading.isEmpty() })
        assertEquals(listOf("يَاء", "وَاو", "مِيم"), day.map { it.meaning })
        assertEquals(3, inspectWord("ar", "شَّ").single().span.count())
        assertEquals(4, units.first().forms.size)
        val word = "الكهرومغناطيسية"
        val long = inspectWord("ar", word)
        assertEquals(word, long.joinToString("") { word.substring(it.span) })
        assertEquals("كِ", "كِتَاب".substring(units.first().span))
    }

    @Test fun theCardIsPlainButInspectKeepsTheVowelsOnTheirLetters() {
        assertEquals("يوم", arabicCardWord("يَوْم"))
        assertEquals("أمل", arabicCardWord("أَمَلٌ"))
        assertEquals("آثار", arabicCardWord("آثَار"))
        assertEquals("إلى", arabicCardWord("ا\u0655ِلَى"))
        assertEquals("هذا", arabicCardWord("هَٰذَا"))
        val word = "يَوْم"
        val pieces = inspectWord("ar", word)
        assertEquals(listOf("يَ", "وْ", "م"), pieces.map { word.substring(it.span) })
        assertTrue(pieces.all { it.reading.isEmpty() })
        assertEquals(listOf("◌َ", "◌ْ"), pieces.flatMap { it.parts }.map { it.glyph })
    }

    @Test fun namesAndMarkReadingsAreSeparateFromTheJoinedSpelling() {
        val hamza = inspectWord("ar", "سُؤَال")[1]
        assertEquals("هَمْزَة عَلَى وَاو", hamza.meaning)
        assertEquals("ؤَ", hamza.say)
        assertEquals(listOf("isolated", "final"), hamza.forms.map { it.note })
        val sign = hamza.parts.single()
        assertEquals("◌َ", sign.glyph)
        assertEquals("a", sign.reading)
        assertEquals("فَتْحَة", sign.meaning)
        assertTrue(inspectWord("ar", "سؤال")[1].parts.isEmpty())
        val doubled = inspectWord("ar", "السُّؤَال")[2]
        assertEquals("سِين", doubled.meaning)
        assertEquals(mapOf("ضَمَّة" to "u", "شَدَّة" to "double"), doubled.parts.associate { it.meaning to it.reading })
        for (base in "ءآأؤإئابتةثجحخدذرزسشصضطظعغفقكلمنهويىٱ") {
            val letter = inspectWord("ar", "$base").single()
            assertTrue(letter.meaning.isNotEmpty() && letter.meaning.none { it in 'a'..'z' })
            assertTrue(letter.parts.isEmpty())
        }
        assertEquals(listOf("an", "un", "in", "a", "u", "i", "double", "no vowel", "ā"),
            "ًٌٍَُِّْٰ".map { inspectWord("ar", "ب$it").single().parts.single().reading })
    }

    @Test fun marksCanOnlyAddToTheOriginalLetters() {
        assertEquals("يَوْم", tashkeel("يوم", "يَوْم"))
        assertEquals("عَلَم", tashkeel("عَلم", "عَلَم"))
        assertEquals("عِلْم", tashkeel("علم", "عِلْم"))
        assertEquals("هَٰذَا", tashkeel("هذا", "هَٰذَا"))
        assertNotNull(tashkeel("مدّ", "مَدَّ"))
        assertNull(tashkeel("عَلم", "عِلْم"))
        assertNull(tashkeel("مدّ", "مَدَ"))
        assertNull(tashkeel("كتَب", "كَتب"))
        assertNull(tashkeel("أمل", "اَمَل"))
        for (candidate in listOf("يوم", "يَوْ", "يَوْمًا", "يَوْم غَد", "يَوْم.", "َيوم", "يَُوم", "يََوم", "يّّوم", "يَـوم", "يَو\u202Eم")) {
            assertNull(candidate, tashkeel("يوم", candidate))
        }
    }

    @Test fun hamzaStaysWithItsSeatAndKeepsTheVowel() {
        for (letter in "ءأإؤئآ") {
            val word = letter.toString()
            assertEquals(word, arabicCardWord(word))
            assertEquals(word, inspectWord("ar", word).single().forms.first().glyph)
        }
        val marked = tashkeel("سؤال", "سُؤَال")!!
        val letters = inspectWord("ar", marked)
        assertEquals(listOf("سُ", "ؤَ", "ا", "ل"), letters.map { marked.substring(it.span) })
        assertEquals(listOf("initial", "final", "isolated", "isolated"), letters.map { it.note })
        assertEquals(listOf("ؤ", "ـؤ"), letters[1].forms.map { it.glyph })
        assertEquals("isolated", inspectWord("ar", "مَاء").last().note)
        assertEquals("medial", inspectWord("ar", "بِئْر")[1].note)
        assertEquals(letters, inspectWord("ar", "سُو\u0654َال"))
        assertNull(tashkeel("سؤال", "سُوَال"))
    }

    @Test fun thumbTracksUnequalRtlGlyphsAndBothHalvesOfLamAlif() {
        fun box(left: Int, right: Int) = Rect(left.toFloat(), 0f, right.toFloat(), 60f)
        // سُؤَال
        val boxes = listOf(box(73, 120), box(45, 73), box(37, 45), box(0, 37))
        assertEquals(listOf(0, 0, 1, 2, 3, 3, 2, 1, 0),
            listOf(133, 74, 72, 44, 35, -8, 40, 51, 105).map { letterAt(boxes, it.toFloat(), rtl = true) })
        for (second in listOf(box(0, 0), box(0, 50))) {
            val pair = listOf(box(0, 50), second)
            assertEquals(0, letterAt(pair, 35f, rtl = true))
            assertEquals(1, letterAt(pair, 10f, rtl = true))
        }
    }

    @Test fun extractMarksWithoutLeakingTheControlLineIntoTheCard() {
        val gloss = wordGloss("ar", "يوم", "jour\n\nnom\nTASHKEEL=يَوْم")
        assertEquals("jour", gloss.here)
        assertEquals("nom", gloss.note)
        assertEquals("يَوْم", gloss.marked)
        val bad = wordGloss("ar", "يوم", "jour\nTASHKEEL=أَيَّام")
        assertEquals("jour", bad.here)
        assertNull(bad.marked)
        assertNull(bad.note)
        assertNull(wordGloss("ar", "يوم", "jour\nTASHKEEL=-").marked)
        assertNull(wordGloss("ar", "يوم", null).marked)
        assertEquals("nom", wordGloss("fr", "jour", "Tag\nnom").note)
    }

    @Test fun hindiSignsAndConjunctsStayTogether() {
        val hindi = inspectWord("hi", "हिन्दी")
        assertEquals(listOf("हि", "न्दी"), hindi.map { it.glyph })
        assertEquals(listOf("hi", "ndī"), hindi.map { it.reading })
        assertEquals("इ", hindi.first().parts.last().say)
        assertEquals(listOf("न", "◌्", "द", "◌ी"), hindi.last().parts.map { it.glyph })
        assertEquals("स्ते", inspectWord("hi", "नमस्ते").last().glyph)
        assertEquals("kṣi", inspectWord("hi", "क्षि").single().reading)
        assertEquals("fī", inspectWord("hi", "फ़ी").single().reading)
        assertEquals("r", inspectWord("hi", "घर").last().reading)
    }

    @Test fun devanagariHitTargetsIncludeVowelSignsAndConjuncts() {
        val book = inspectWord("hi", "किताब")
        assertEquals(listOf(0..1, 2..3, 4..4), book.map { it.span })
        val boxes = listOf(0f to 44f, 44f to 91f, 91f to 118f).map { Rect(it.first, 0f, it.second, 52f) }
        assertEquals(listOf(0, 0, 0, 1, 1, 2, 2), listOf(-5, 2, 42, 44, 76, 100, 142).map { letterAt(boxes, it.toFloat(), rtl = false) })
        for (word in listOf("क्षि", "हिन्दी", "शिक्षार्थी", "क़िला", "क्‍षि", "क्‌ष", "कि-कि", "हिंदी", "किताबें")) {
            val text = inspectSpelling("hi", word)
            val parts = inspectWord("hi", word)
            assertTrue(parts.isNotEmpty())
            assertTrue(parts.all { it.glyph == text.substring(it.span) })
            assertTrue(parts.zipWithNext().all { (a,b) -> a.span.last < b.span.first })
        }
    }

    @Test fun hindiSoundKeepsClosingConsonantsInContext() {
        fun sounds(word: String) = inspectWord("hi", word).let { parts -> parts.indices.map { hindiSound(parts, it) } }
        assertEquals(listOf("कि", "ता", "ताब"), sounds("किताब"))
        assertEquals(listOf("का", "नू", "नून"), sounds("कानून"))
        assertEquals("लि-", sounds("चलिए")[1])
        assertEquals("लि", inspectWord("hi", "चलिए")[1].glyph)
        assertEquals(listOf("क", "ब"), sounds("क-ब"))
    }

    @Test fun hindiShortAndLongIUseSpokenExamplesOnKa() {
        fun examples(word: String) = inspectWord("hi", word).first().let { hindiComparisons(it, it.parts[1]) }
        val pair = examples("किताब")
        assertEquals(listOf("किताब", "कीमत"), pair.map { it.glyph })
        assertEquals(pair.map { it.glyph }, pair.map { it.say })
        assertEquals(listOf("कि", "की"), pair.map { it.glyph.substring(it.span) })
        assertEquals(listOf("ki", "kī"), pair.map { it.reading })
        assertEquals(pair.reversed(), examples("कीमत"))
        assertEquals("की", hindiSound(inspectWord("hi", "कीमत"), 0))
    }

    @Test fun hindiComparisonChangesOnePartAndLeavesTheWordAlone() {
        fun pairs(word: String, part: Int) = inspectWord("hi", word).first().let { hindiComparisons(it, it.parts[part]) }
        assertEquals(listOf("ति", "ती"), pairs("ति", 1).map { it.glyph })
        assertEquals(listOf("नू", "नु"), pairs("नू", 1).map { it.say })
        assertEquals(listOf("ता", "त"), pairs("ता", 1).map { it.glyph })
        assertEquals(listOf("क्षि", "क्षी"), pairs("क्षि", 3).map { it.glyph })
        assertEquals(listOf("ब", "व"), pairs("ब", 0).map { it.say })
        assertEquals(listOf("श", "ष", "स"), pairs("श", 0).map { it.say })
        assertEquals(listOf("क़", "क"), pairs("क़", 1).map { it.glyph })
        assertTrue(pairs("क्ष", 1).isEmpty())
        val parts = inspectWord("hi", "किताब").first().parts
        assertEquals(listOf("ka", "इ की मात्रा · i"), parts.map { hindiPartHint(it) })
        assertEquals(listOf("क", "इ"), parts.map { it.say })
    }

    @Test fun koreanLettersKeepTheirRoleAndName() {
        val korean = inspectWord("ko", "한국어")
        assertEquals(listOf("han", "guk", "eo"), korean.map { it.reading })
        assertEquals(listOf("ㅎ", "ㅏ", "ㄴ"), korean.first().parts.map { it.glyph })
        assertEquals("silent", korean.last().parts.first().reading)
        assertEquals("이응", korean.last().parts.first().say)
        assertEquals("ㅄ", inspectWord("ko", "값").single().parts.last().glyph)
        for (c in '가'..'힣') {
            val parts = inspectWord("ko", "$c").single().parts
            assertTrue(parts.all { it.say.isNotEmpty() })
            assertEquals("$c", Hangul.compose(parts.joinToString("") { it.glyph }))
        }
    }
}
