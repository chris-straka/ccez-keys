package uk.ccez.keys

import org.junit.Assert.assertEquals
import org.junit.Test
import uk.ccez.keys.core.Suggestions

class WordChoicesTest {
    @Test fun literalIsTappableEvenWhenItCannotBeLearned() {
        val choices = listOf("j'ai", "jamais", "jardin")
        for (correction in listOf("j'ai", null)) {
            val s = Suggestions(choices, correction, false, true)
            assertEquals(listOf("jai", "j'ai", "jamais"), wordChoices("jai", s, null).visible(null))
        }
    }

    @Test fun knownPrefixLeavesBothSidesForCompletions() {
        val s = Suggestions(listOf("j'aime", "jeune", "je", "jeu"), null, true, false)
        assertEquals(listOf("j'aime", "je", "jeune"), wordChoices("je", s, null).visible(null))
    }

    @Test fun theWordInTheMiddleDoesNotRepeatWithAnotherApostrophe() {
        val s = Suggestions(listOf("j'ai", "jamais", "jardin"), null, true, false)
        assertEquals(listOf("jamais", "j’ai", "jardin"), wordChoices("j’ai", s, null).visible(null))
    }

    @Test fun preferredCapitalsDoNotDisplaceAnotherChoice() {
        val s = Suggestions(listOf("UE", "une", "un"), "UE", true, true)
        assertEquals(listOf("une", "UE", "un"), wordChoices("ue", s, null).visible(null))
    }

    @Test fun germanCapitalsSurviveWithAutocorrectOffAndAnEmoji() {
        val s = Suggestions(listOf("Haus", "hause", "haushalt"), null, true, false)
        assertEquals(listOf("Haus", "haus", "🏠"), wordChoices("haus", s, "🏠").visible(null))
        assertEquals(listOf("Haus", "haus", "hause"), wordChoices("haus", s, null).visible(null))
        assertEquals(listOf("haus", "Haus", "🏠"), wordChoices("haus", s.copy(correction = "Haus"), "🏠").visible(null))
    }
}
