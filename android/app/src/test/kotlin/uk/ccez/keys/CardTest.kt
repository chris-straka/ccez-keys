package uk.ccez.keys

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import uk.ccez.keys.core.Fix
import uk.ccez.keys.core.FixKind
import uk.ccez.keys.core.FixPart
import uk.ccez.keys.core.OccurrenceReading
import uk.ccez.keys.core.StripWord
import uk.ccez.keys.core.WordStatus
import uk.ccez.keys.learn.CardView
import uk.ccez.keys.learn.Review
import uk.ccez.keys.learn.Segment
import uk.ccez.keys.learn.StripView
import uk.ccez.keys.learn.Tip
import uk.ccez.keys.learn.cardCurrent
import uk.ccez.keys.learn.withEnd
import uk.ccez.keys.learn.withStatus
import uk.ccez.keys.ui.dimmed

class CardTest {
    private fun w(t: String) = StripWord(t, true, t, emptyList(), WordStatus.NEW)
    private fun card(lang: String, word: String, review: Boolean = false) = CardView(lang, word, word, null, null, review = review)
    private fun face(lang: String, word: String) = Review.Face(lang, word, "", "", "", emptyList(), "", "")

    @Test fun knownLearningAndClearUpdateTheSelectedWordImmediately() {
        val line = StripView("fr", "", emptyList(), listOf(w("À mon ").copy(word = false), w("avis")), "À mon avis")
        val selected = card("fr", "avis").copy(context = line.text, start = 6u, linked = true)
        val known = line.withStatus(selected, WordStatus.KNOWN)
        assertEquals(WordStatus.KNOWN, known.words.last().status)
        assertFalse(known.words.last().dimmed(known.dimKnown))
        assertTrue(known.words.last().dimmed(true))
        assertTrue(w(".").copy(word = false).dimmed(false))
        val learning = known.withStatus(selected, WordStatus.LEARNING)
        assertEquals(WordStatus.LEARNING, learning.words.last().status)
        assertFalse(learning.words.last().dimmed(true))
        assertEquals(line, learning.withStatus(selected, WordStatus.NEW))
        assertSame(line, line.withStatus(selected.copy(context = "Ton avis"), WordStatus.KNOWN))
        assertSame(line, line.withStatus(selected.copy(start = 5u), WordStatus.KNOWN))
        val privateLine = line.copy(localOnly = true)
        assertSame(privateLine, privateLine.withStatus(selected, WordStatus.KNOWN))
    }

    @Test fun repeatedWordsInASecondaryTranslationKeepTheirOwnStatus() {
        val segment = Segment("fr", "", listOf(w("🌿 Je "), w("sens"), w(" le "), w("sens")), "🌿 Je sens le sens")
        val line = StripView("es", "", emptyList(), listOf(w("sentido")), "sentido", more = listOf(segment))
        val selected = card("fr", "sens").copy(context = segment.text, start = 14u)
        val updated = line.withStatus(selected, WordStatus.KNOWN)
        assertSame(line.words, updated.words)
        assertEquals(WordStatus.NEW, updated.more.single().words[1].status)
        assertEquals(WordStatus.KNOWN, updated.more.single().words[3].status)
    }

    @Test fun aLinkedCardWaitsForTheExactPreviewBeforeMarking() {
        val opening = card("fr", "sens").copy(context = "Je sens le sens.", start = 3u, linked = true)
        assertFalse(opening.canMark)
        val offline = opening.copy(here = "feel")
        assertTrue(offline.provisional)
        assertFalse(offline.canMark)
        val reading = OccurrenceReading("sentir", "feel", WordStatus.KNOWN)
        val shown = opening.copy(preview = reading)
        assertTrue(shown.canMark)
        assertFalse(shown.provisional)
        assertEquals("sentir", shown.headword)
        assertSame(opening.opening, shown.opening)
        assertEquals(3u, shown.start)
        assertTrue(card("fr", "sens").canMark)
    }

    @Test fun aPartialWordKeepsTheReviewUntilARealPreviewArrives() {
        val ui = UiState()
        ui.allowReview(true)
        val pending = requireNotNull(ui.activeReview)
        ui.allowReview(true)
        assertSame(pending, ui.activeReview)
        val word = face("fr", "faucon")
        pending.face = word
        ui.allowReview(true)
        assertSame(word, ui.review)
        ui.strip = StripView("es", "", emptyList(), listOf(w("fresco")), "fresco")
        assertNull(ui.review)
        assertFalse(cardCurrent(card("fr", "faucon", review = true), ui.strip, ui.review))
        ui.tip = Tip("frai", "fr", Fix("frais", "", emptyList()))
        ui.strip = null
        assertNull(ui.review)
        ui.tip = null
        assertSame(word, ui.review)
        ui.removeFromReview("fr", "faucon")
        assertNull(ui.review)
    }

    @Test fun aLateMeaningDoesNotReplaceAnotherWordOrInvalidateAGrade() {
        val ui = UiState()
        ui.allowReview(true)
        val first = requireNotNull(ui.activeReview)
        val hibou = face("fr", "hibou")
        first.face = hibou
        first.fillMeaning(hibou, "búho")
        assertEquals("búho", ui.review?.meaning)
        assertTrue(ui.advanceReview(first))
        val next = requireNotNull(ui.activeReview)
        val marteau = face("fr", "marteau")
        next.face = marteau
        next.fillMeaning(hibou, "búho")
        assertSame(marteau, ui.review)
        assertTrue(ui.advanceReview(next, swiped = true))
        assertTrue(ui.activeReview!!.swiped)
        assertFalse(ui.advanceReview(first))
    }

    @Test fun aGradeAdvancesOnlyItsOwnReviewEvenWhenATranslationArrived() {
        val ui = UiState()
        ui.allowReview(true)
        val old = face("fr", "marteau")
        val slot = requireNotNull(ui.activeReview)
        slot.face = old
        ui.strip = StripView("es", "", emptyList(), listOf(w("fresco")), "fresco")
        val translationCard = card("es", "fresco")
        ui.card = translationCard
        assertTrue(ui.advanceReview(slot))
        assertSame(translationCard, ui.card)
        ui.strip = null
        assertNull(ui.review)
        assertEquals("fr" to "marteau", ui.activeReview!!.previous)
        ui.allowReview(false)
        ui.allowReview(true)
        val next = old.copy()
        ui.activeReview!!.face = next
        assertFalse(ui.advanceReview(slot))
        assertSame(next, ui.review)
    }

    @Test fun reviewStaysOutOfPrivateFieldsAndHiddenPanels() {
        val ui = UiState()
        assertNull(ui.activeReview)
        ui.allowReview(true)
        val word = face("fr", "hibou")
        ui.activeReview!!.face = word
        ui.panel = Panel.SETTINGS
        assertNull(ui.review)
        ui.panel = Panel.FACE
        assertSame(word, ui.review)
        ui.password = true
        assertNull(ui.review)
        ui.password = false
        ui.privatePreview = true
        assertNull(ui.review)
        ui.privatePreview = false
        ui.allowReview(false)
        assertNull(ui.activeReview)
    }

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
