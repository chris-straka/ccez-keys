package uk.ccez.keys

import org.junit.Assert.assertEquals
import org.junit.Test
import uk.ccez.keys.learn.previewOrder
import uk.ccez.keys.learn.previewTargets
import uk.ccez.keys.learn.swipeOrder

class PreviewTargetsTest {
    @Test fun focusOnlyTriesTheFirstTranslationEvenWhenAllKnownOrMissing() {
        val visible = listOf("en", "hy", "fr", "de", "ja")
        fun targets(source: String) = previewTargets(source, "en", focus = true, supported = { it != "hy" }) { visible }
        val all = targets("es")
        assertEquals(listOf("fr", "de", "ja"), all)
        assertEquals(emptyList<String>(), targets("fr"))
        assertEquals(listOf("fr", "ja"), targets("de"))
        fun order(focus: Boolean = true, pin: String? = null, swipe: Int = 0, keep: Boolean = false) =
            previewOrder(all, focus, pin, swipe, start = 0, keep = keep).map(all::get)
        assertEquals(listOf("fr"), order())
        assertEquals(listOf("de", "ja"), order(swipe = 1))
        assertEquals(listOf("ja"), order(pin = "ja", keep = true))
        assertEquals(listOf("fr"), order(pin = "it"))
        assertEquals(all, order(focus = false))
    }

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
