package uk.ccez.keys

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test
import uk.ccez.keys.core.LearningWord
import uk.ccez.keys.learn.Review

class ReviewTest {
    private val words = listOf(LearningWord("fr", "hibou"), LearningWord("fr", "marteau"), LearningWord("es", "halcón"))
    private val keys = words.map { "${it.lang}|${it.word}" }

    @Test fun afterTheLastGradeEachLearningWordComesUpOncePerRound() {
        var previous = keys.last()
        var remaining = emptyList<String>()
        repeat(3) {
            val shown = mutableListOf<String>()
            repeat(words.size) {
                val order = Review.round(words, remaining, previous) { _, _ -> false }
                assertNotEquals(previous, order.first())
                previous = order.first()
                shown.add(previous)
                remaining = order.drop(1)
            }
            assertEquals(keys.toSet(), shown.toSet())
        }
    }

    @Test fun aNewlyDueWordInterruptsPracticeAndTheRestResumeAfterGrading() {
        val due = Review.round(words, keys.drop(1), keys.first()) { _, word -> word == "hibou" }
        assertEquals(keys.first(), due.first())
        val practice = Review.round(words, due.drop(1), due.first()) { _, _ -> false }
        assertEquals(keys.drop(1), practice)
    }

    @Test fun onlyDueWordsCycleWhileReviewsRemain() {
        val first = Review.round(words, keys.reversed(), null) { lang, _ -> lang == "fr" }
        assertEquals("fr|marteau", first.first())
        val next = Review.round(words, first.drop(1), first.first()) { lang, _ -> lang == "fr" }
        assertEquals("fr|hibou", next.first())
        val wrapped = Review.round(words, next.drop(1), next.first()) { lang, _ -> lang == "fr" }
        assertEquals("fr|marteau", wrapped.first())
    }

    @Test fun removedWordsDropOutAndASingleLearningWordStillShows() {
        assertEquals(listOf(keys.first()), Review.round(words.take(1), keys, keys.first()) { _, _ -> false })
        assertEquals(emptyList<String>(), Review.round(emptyList(), keys, null) { _, _ -> false })
    }
}
