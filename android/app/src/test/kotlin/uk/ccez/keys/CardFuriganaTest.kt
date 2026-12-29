package uk.ccez.keys

import androidx.compose.ui.graphics.Color
import java.io.File
import java.io.IOException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test
import uk.ccez.keys.core.Ruby
import uk.ccez.keys.learn.CardView
import uk.ccez.keys.learn.compoundRuby
import uk.ccez.keys.learn.withFurigana
import uk.ccez.keys.ui.Ink
import uk.ccez.keys.ui.furiganaColors

class CardFuriganaTest {
    private fun pairs(word: String, kana: String) =
        compoundRuby(word, kana) { File("src/main/assets/furigana.bin").inputStream() }

    @Test fun matchesTheReadingAsWellAsTheSpelling() {
        assertEquals(listOf(Ruby("首", "しゅ"), Ruby("相", "しょう")), pairs("首相", "しゅしょう"))
        assertEquals(listOf(Ruby("学", "がっ"), Ruby("校", "こう")), pairs("学校", "がっこう"))
        assertEquals(listOf(Ruby("今", "こん"), Ruby("日", "にち")), pairs("今日", "こんにち"))
        assertNull(pairs("今日", "きょう"))
        assertNull(pairs("大人", "おとな"))
        assertNull(pairs("首相", "しゅしょ"))
        assertNull(compoundRuby("首相", "しゅしょう") { throw IOException() })
    }

    @Test fun plainKanaStayWhiteAndDoNotConsumeAColor() {
        val parts = requireNotNull(pairs("思い浮かべる", "おもいうかべる"))
        assertEquals(listOf(Ruby("思", "おも"), Ruby("い", ""), Ruby("浮", "う"), Ruby("かべる", "")), parts)
        val pink = Color(0xFFFFAEC1)
        val blue = Color(0xFF98CFFF)
        assertEquals(listOf(pink, Ink, blue, Ink), furiganaColors(parts))
        assertEquals(listOf(pink, blue, pink), furiganaColors(listOf(Ruby("日", "にち"), Ruby("曜", "よう"), Ruby("日", "び"))))
    }

    @Test fun skipsMissingReadingsAndReadingsFromAnotherFormOrLanguage() {
        for (c in listOf(
            CardView("ja", "首相", "", null, null, review = true),
            CardView("ja", "食べた", "食べる", null, null, "たべた"),
            CardView("zh", "明天", "", null, null, "míng tiān"),
        )) assertSame(c, c.withFurigana { error("unexpected lookup") })
    }
}
