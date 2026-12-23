package uk.ccez.keys

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.nio.file.Files
import uk.ccez.keys.core.LearningWord
import uk.ccez.keys.learn.Review
import uk.ccez.keys.learn.ReviewMeanings

class ReviewTest {
    private val words = listOf(LearningWord("fr", "hibou"), LearningWord("fr", "marteau"), LearningWord("es", "halcón"))
    private val keys = words.map { "${it.lang}|${it.word}" }

    @Test fun cutoffIsLocalMidnightEvenOnShortAndLongDays() {
        val zone = java.time.ZoneId.of("Europe/Paris")
        for (day in listOf("2026-03-29", "2026-10-25")) {
            val date = java.time.LocalDate.parse(day)
            val atNight = date.atTime(23, 30).atZone(zone).toInstant()
            assertEquals(date.atStartOfDay(zone).toEpochSecond(), Review.midnight(atNight, zone))
        }
    }

    @Test fun practiceNeverReintroducesAnExcludedWordFromAnEarlierRound() {
        assertEquals(keys.drop(1), Review.round(words.drop(1), keys, null) { _, _ -> false })
        assertEquals(emptyList<String>(), Review.round(emptyList(), keys, null) { _, _ -> false })
        val swipe = Review.round(words.drop(1), keys, keys[1], swiped = true) { _, word -> word == "marteau" }
        assertEquals(listOf(keys[2]), swipe)
    }

    @Test fun swipingTheOnlyDueWordBorrowsAnotherLearningWordWithoutLosingTheReview() {
        val only = keys.first()
        val practice = Review.round(words, keys.drop(1), only, swiped = true) { _, word -> word == "hibou" }
        assertEquals(keys[1], practice.first())
        val next = Review.round(words, practice.drop(1), practice.first()) { _, word -> word == "hibou" }
        assertEquals(only, next.first())
        val fresh = Review.round(words, emptyList(), only, swiped = true) { _, word -> word == "hibou" }
        assertNotEquals(only, fresh.first())
        // A new field may still remember the last word shown. Only an explicit swipe skips it.
        assertEquals(only, Review.round(words, emptyList(), only) { _, word -> word == "hibou" }.first())
    }

    @Test fun swipesPreferOtherDueWordsAndRespectASingleEntry() {
        val next = Review.round(words, keys.reversed(), keys.first(), swiped = true) { lang, _ -> lang == "fr" }
        assertEquals("fr|marteau", next.first())
        assertEquals(keys.take(1), Review.round(words.take(1), keys, keys.first(), swiped = true) { _, _ -> true })
    }

    @Test fun meaningsSurviveRestartButNeverCrossLanguagesOrSaveBlanks() {
        val dir = Files.createTempDirectory("significados").toFile()
        try {
            val cache = ReviewMeanings(dir)
            cache.save("fr", "es", "hibou", "búho")
            cache.save("fr", "es", "hibou", " ")
            cache.save("fr", "es", "gare", "")
            val reopened = ReviewMeanings(dir)
            assertEquals("búho", reopened.read("fr", "es", "hibou"))
            assertNull(reopened.read("fr", "de", "hibou"))
            assertNull(reopened.read("es", "es", "hibou"))
            assertNull(reopened.read("fr", "es", "gare"))
            assertEquals(1, dir.listFiles()!!.size)
        } finally { dir.deleteRecursively() }
    }

    @Test fun theCacheIsBoundedAndOptional() {
        val dir = Files.createTempDirectory("significados").toFile()
        try {
            val cache = ReviewMeanings(dir, limit = 1)
            cache.save("es", "fr", "búho", "hibou")
            val file = dir.listFiles()!!.single()
            file.setLastModified(1000)
            val blocked = ReviewMeanings(file)
            blocked.save("es", "fr", "tren", "train")
            assertNull(blocked.read("es", "fr", "tren"))
            cache.save("es", "fr", "tren", "train")
            assertEquals("train", cache.read("es", "fr", "tren"))
            assertNull(cache.read("es", "fr", "búho"))
            assertEquals(1, dir.listFiles()!!.size)
        } finally { dir.deleteRecursively() }
    }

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
