package uk.ccez.keys

import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import org.junit.Assert.assertEquals
import org.junit.Test
import uk.ccez.keys.core.Ruby
import uk.ccez.keys.core.StripWord
import uk.ccez.keys.core.WordStatus
import uk.ccez.keys.learn.reading
import uk.ccez.keys.learn.stripText
import uk.ccez.keys.learn.swipeOrder
import uk.ccez.keys.learn.withKanaReading
import uk.ccez.keys.learn.articleFrom
import uk.ccez.keys.learn.bare
import uk.ccez.keys.learn.inContext
import uk.ccez.keys.ui.AboveThumb

class StripTest {
    @Test fun swipesWrapOnceAndSkipMissingAndRepeatedTranslations() {
        val lines = listOf("Bahnhof", null, "GARE.", "駅", "estación")
        fun next(at: Int, by: Int) = swipeOrder(at, lines.size, by)
            .firstNotNullOfOrNull { stripText("gare", lines[it]) }
        assertEquals("駅", next(0, 1))
        assertEquals("Bahnhof", next(3, -1))
        assertEquals("estación", next(0, -1))
        assertEquals("Bahnhof", next(4, 1))
        assertEquals(listOf(1, 0, 3), swipeOrder(2, 4, -1))
        assertEquals(emptyList<Int>(), swipeOrder(0, 1, 1))
    }

    @Test fun noReplacementForBlankAndEcho() {
        for (line in listOf(null, "", "   ", "。", "Radio", " RADIO. ")) {
            assertEquals(null, stripText("radio", line))
        }
        assertEquals("駅", stripText("gare", "駅。"))
        assertEquals("¿Dónde está la estación?", stripText("Où est la gare ?", "¿Dónde está la estación?"))
    }

    @Test fun readingsForKanjiKatakanaAndChinese() {
        fun word(text: String, rt: String = "") = StripWord(text, true, "", listOf(Ruby(text, rt)), WordStatus.NEW)
        assertEquals(word("クール", "くーる"), withKanaReading(word("クール")))
        assertEquals(word("ケーキ", "けーき"), withKanaReading(word("ケーキ")))
        for (w in listOf(word("涼", "すず"), word("パン", "ぱん"), word("かな"), word("駅ビル"), word("ー"))) {
            assertEquals(w, withKanaReading(w))
        }
        val cool = word("涼しい").copy(ruby = listOf(Ruby("涼", "すず"), Ruby("しい", "")))
        assertEquals("すずしい", cool.reading("ja"))
        assertEquals("くーる", withKanaReading(word("クール")).reading("ja"))
        val station = word("车站").copy(ruby = listOf(Ruby("车", "chē"), Ruby("站", "zhàn")))
        assertEquals("chē zhàn", station.reading("zh"))
        assertEquals("", word("かな").reading("ja"))
        assertEquals("", word("駅").reading("ja"))
    }

    @Test fun popupFollowsTouchAcrossTheStripAndStaysInsideBothEdges() {
        val strip = IntRect(20, 0, 420, 44)
        fun at(x: Int) = AboveThumb(x, 8).calculatePosition(
            strip, IntSize(440, 800), LayoutDirection.Ltr, IntSize(120, 60),
        )
        assertEquals(IntOffset(28, -76), at(1))
        assertEquals(IntOffset(160, -76), at(200))
        assertEquals(IntOffset(292, -76), at(399))
    }

    @Test fun pairedSentencesAndContextualRewrites() {
        val line = "Où se trouve la gare ?"
        assertEquals(true, uk.ccez.keys.learn.preferMac(true, false, line))
        assertEquals(true, uk.ccez.keys.learn.preferMac(true, false, "最寄りの駅はどこですか。"))
        assertEquals(false, uk.ccez.keys.learn.preferMac(false, false, line))
        assertEquals(false, uk.ccez.keys.learn.preferMac(true, true, line))
        assertEquals(false, uk.ccez.keys.learn.preferMac(true, false, "Schadenfreude"))
    }

    @Test fun endPunctuationGoes() {
        assertEquals("テスト", bare("テスト・"))
        assertEquals("chat", bare("chat."))
        assertEquals("¿qué", bare("¿qué?"))
        assertEquals("l'eau", bare("l'eau"))
    }

    @Test fun meaningInTheSentenceComesFirst() {
        val livre = listOf("book", "(Europe, informal) metrical pound, half a kilogramme", "third-person singular of livrer (to deliver)")
        assertEquals("book", inContext(livre, "I read a book")[0])
        assertEquals(livre[1], inContext(livre, "a pound of butter")[0])
        assertEquals(livre[2], inContext(livre, "they deliver it today")[0])
        // Nothing matching: the dictionary's order.
        assertEquals(livre, inContext(livre, "hello"))
    }

    @Test fun articleFromTheSentence() {
        assertEquals("la", articleFrom("fr", "une", "livre"))
        assertEquals("le", articleFrom("fr", "un", "livre"))
        assertEquals("l'", articleFrom("fr", "une", "eau"))
        assertEquals("el", articleFrom("es", "un", "libro"))
        assertEquals("a", articleFrom("pt", "uma", "casa"))
        assertEquals(null, articleFrom("fr", "les", "livres"))
        assertEquals(null, articleFrom("de", "ein", "Buch"))
    }

    @Test fun reviewArticles() {
        assertEquals("", uk.ccez.keys.learn.Review.article("l'ardoise", "une"))
        assertEquals("", uk.ccez.keys.learn.Review.article("la gare", "la"))
        assertEquals("la", uk.ccez.keys.learn.Review.article("gare", "la"))
        assertEquals("", uk.ccez.keys.learn.Review.article("Bahnhof", ""))
        assertEquals("el", uk.ccez.keys.learn.Review.article("libro", "el"))
    }

    @org.junit.Test
    fun aNewMessageStartingWithTheSameLetterIsANewSentence() {
        // The owner's case: the strip kept its language from "I" into "Idk how it works".
        org.junit.Assert.assertFalse(uk.ccez.keys.learn.sameSentenceAs("I", "Idk how it works"))
        org.junit.Assert.assertFalse(uk.ccez.keys.learn.sameSentenceAs("Really", "Ready to go"))
        // Typed on, or a little taken back: the same.
        org.junit.Assert.assertTrue(uk.ccez.keys.learn.sameSentenceAs("Je pen", "Je pense que oui"))
        org.junit.Assert.assertTrue(uk.ccez.keys.learn.sameSentenceAs("Je pense que oui", "Je pense"))
        org.junit.Assert.assertTrue(uk.ccez.keys.learn.sameSentenceAs("Je", "Je pense"))
        org.junit.Assert.assertFalse(uk.ccez.keys.learn.sameSentenceAs("", "Je"))
    }

    @Test
    fun askAboutSkipsRepeatedWordAndBlankContext() {
        assertEquals("影响", uk.ccez.keys.ui.askAbout("影响", null))
        assertEquals("影响", uk.ccez.keys.ui.askAbout("影响", ""))
        assertEquals("影响", uk.ccez.keys.ui.askAbout("影响", "影响"))
        assertEquals("Freund", uk.ccez.keys.ui.askAbout("Freund", " freund "))
        assertEquals("影响 (这对我很有影响)", uk.ccez.keys.ui.askAbout("影响", "这对我很有影响"))
    }
}
