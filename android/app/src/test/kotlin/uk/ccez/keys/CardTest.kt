package uk.ccez.keys

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uk.ccez.keys.core.Fix
import uk.ccez.keys.core.FixKind
import uk.ccez.keys.core.FixPart
import uk.ccez.keys.core.StripWord
import uk.ccez.keys.core.WordStatus
import uk.ccez.keys.learn.CardView
import uk.ccez.keys.learn.Review
import uk.ccez.keys.learn.Segment
import uk.ccez.keys.learn.StripView
import uk.ccez.keys.learn.cardCurrent
import uk.ccez.keys.learn.withEnd

class CardTest {
    private fun w(t: String) = StripWord(t, true, t, emptyList(), WordStatus.NEW)
    private fun card(lang: String, word: String, review: Boolean = false) = CardView(lang, word, word, null, null, review = review)
    private fun face(lang: String, word: String) = Review.Face(lang, word, "", "", "", emptyList(), "", "")

    // Owner, 2026-12-10: 정부's card stayed up while the strip had moved on to "le faucon".
    @Test fun aReviewCardGoesWithItsWord() {
        val c = card("ko", "정부", review = true)
        assertTrue(cardCurrent(c, null, face("ko", "정부")))
        assertFalse(cardCurrent(c, null, face("fr", "faucon")))
        assertFalse(cardCurrent(c, null, null))
    }

    @Test fun aStripCardStaysWhileItsWordIsOnTheLine() {
        val line = StripView("fr", "", emptyList(), listOf(w("le"), w("faucon")), "le faucon", more = listOf(Segment("de", "", listOf(w("Falke")), "Falke")))
        assertTrue(cardCurrent(card("fr", "faucon"), line, null))
        assertTrue(cardCurrent(card("de", "Falke"), line, null))
        assertFalse(cardCurrent(card("fr", "marteau"), line, null))
        assertFalse(cardCurrent(card("fr", "faucon"), null, face("fr", "faucon")))
    }

    @Test fun aFixKeepsTheEndMarkTypedSince() {
        val fix = Fix("Je suis là", "là: adverb", listOf(FixPart(FixKind.SAME, "Je suis "), FixPart(FixKind.INS, "là")))
        assertEquals("Je suis là.", withEnd(fix, "Je suis la.").text)
        assertEquals("Je suis là", withEnd(fix, "Je suis la").text)
    }

    @Test fun aMarkedWordBelongsToItsSentenceAndKeepsItsOriginalSpelling() {
        val line = StripView("ar", "", emptyList(), listOf(w("علم")), "علم البلاد")
        val c = card("ar", "علم").copy(context = line.text)
        val marked = c.copy(marked = "عَلَم")
        assertEquals("علم", c.pronunciation)
        assertEquals("علم", marked.word)
        assertEquals("عَلَم", marked.pronunciation)
        assertTrue(marked.opening === c.opening)
        assertTrue(cardCurrent(marked, line, null))
        assertFalse(cardCurrent(marked, line.copy(text = "علم الفلك"), null))
    }
}
