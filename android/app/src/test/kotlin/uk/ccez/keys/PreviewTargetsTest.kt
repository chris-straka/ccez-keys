package uk.ccez.keys

import org.junit.Assert.assertEquals
import org.junit.Test
import uk.ccez.keys.learn.previewTargets
import uk.ccez.keys.learn.swipeOrder

class PreviewTargetsTest {
    @Test fun frenchDetectedOnEnglishKeyboardUsesOtherVisibleLanguagesForEverySwipe() {
        val visible = listOf("fr", "de", "en", "es", "EN-us", "ja")
        fun targets(source: String) = previewTargets(source, "en") { if (it == "en") visible else listOf("en") }
        val french = targets("fr")
        assertEquals(listOf("de", "es", "ja"), french)
        assertEquals(listOf("es", "ja"), swipeOrder(0, french.size, 1).map(french::get))
        assertEquals(listOf("ja", "es"), swipeOrder(0, french.size, -1).map(french::get))
        assertEquals(listOf("fr", "de", "es", "ja"), targets("en"))
    }

    @Test fun neverFallsBackToEnglishOrTheSourceWhenNoOtherLanguageIsVisible() {
        assertEquals(emptyList<String>(), previewTargets("fr", "en") { listOf("en", "fr") })
        assertEquals(listOf("de"), previewTargets("fr", "de") { listOf("de") })
        assertEquals(listOf("ja"), previewTargets("de", "de") { listOf("en", "ja") })
    }
}
