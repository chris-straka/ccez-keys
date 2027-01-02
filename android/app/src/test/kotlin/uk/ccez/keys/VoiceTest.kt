package uk.ccez.keys

import android.text.InputType
import android.view.inputmethod.EditorInfo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import androidx.compose.ui.unit.dp
import uk.ccez.keys.ui.dictationHeight
import uk.ccez.keys.ui.dictationLimit
import uk.ccez.keys.learn.VoiceState
import uk.ccez.keys.learn.PhraseSendGate
import uk.ccez.keys.learn.corrected
import uk.ccez.keys.learn.SpokenChoice
import uk.ccez.keys.learn.speechChoices
import uk.ccez.keys.learn.speechTokens
import uk.ccez.keys.learn.spokenInsertion
import uk.ccez.keys.learn.spokenReplacement
import uk.ccez.keys.learn.SpeechAudio
import uk.ccez.keys.learn.SpeechLevel
import uk.ccez.keys.learn.SpeechDraft
import uk.ccez.keys.learn.capitalized
import uk.ccez.keys.learn.hearingLimit
import uk.ccez.keys.learn.installedSpeechTag
import uk.ccez.keys.learn.recognizerBar

class VoiceTest {
    @Test fun dictationStartsAtTheConfiguredKeyboardHeightAndLeavesRoomForTheApp() {
        assertEquals(302.dp, dictationHeight(212.dp, strip = true))
        assertEquals(258.dp, dictationHeight(212.dp, strip = false))
        assertEquals(360.dp, dictationHeight(270.dp, strip = true))
        assertEquals(576.dp, dictationLimit(800.dp, 302.dp))
        assertEquals(302.dp, dictationLimit(360.dp, 302.dp))
        assertEquals(280.dp, dictationLimit(280.dp, 302.dp))
    }

    @Test fun spokenCorrectionOnlyChangesTheTappedOccurrence() {
        val d = SpeechDraft("fr")
        d.endPhrase("Une gare, une gare !", listOf(SpokenChoice(14, "gare", listOf("garde"))))
        val target = d.select(4, "gare")!!
        val state = VoiceState("fr", heard = d.text, selected = target, redoing = true)
        val next = state.corrected(d, target, "Plage.")
        assertEquals("Une plage, une gare !", next.heard)
        assertEquals("plage", next.heard.substring(next.changed!!))
        assertEquals(null, next.selected)
        assertFalse(next.redoing)
        assertEquals(15, d.choices.single { it.word == "gare" }.start)
        d.endRecording("On arrive.")
        assertEquals("Une plage, une gare ! On arrive.", d.text)
    }

    @Test fun emptyCancelledAndSupersededAttemptsLeaveTheDraftAlone() {
        val d = SpeechDraft("fr")
        d.endRecording("Bonsoir, Léa.")
        val old = d.select(0, "Bonsoir")!!
        val waiting = VoiceState("fr", heard = d.text, selected = old, redoing = true)
        assertEquals(old, waiting.corrected(d, old, "…").selected)
        assertEquals(old, waiting.corrected(d, old, "").selected)
        val cancelled = waiting.copy(redoing = false)
        assertEquals(cancelled, cancelled.corrected(d, old, "Salut"))
        val current = old.copy()
        val retry = waiting.copy(selected = current)
        assertEquals(retry, retry.corrected(d, old, "Adieu"))
        assertEquals("Bonsoir, Léa.", d.text)
        assertEquals("Salut, Léa.", retry.corrected(d, current, "salut !").heard)
    }

    @Test fun correctionStartsWithFreshAudioIncludingWhenItFollowsSilence() {
        val sound = SpeechAudio(held = false)
        sound.append(ByteArray(6400), 6400)
        assertFalse(sound.drain()!!.heard)
        val word = ByteArray(6400) { if (it % 2 == 0) 0 else 5 }
        sound.append(word, word.size)
        assertTrue(word.contentEquals(sound.drain()!!.heardOnly()))
        assertEquals(null, sound.drain())
    }

    @Test fun autoSendIsOptInAndOnlyForAnExplicitMessageAction() {
        val text = InputType.TYPE_CLASS_TEXT
        val send = EditorInfo.IME_ACTION_SEND
        assertTrue(dictationSendAllowed(true, false, text, send))
        assertFalse(dictationSendAllowed(false, false, text, send))
        assertFalse(dictationSendAllowed(true, true, text, send))
        assertFalse(dictationSendAllowed(true, false, InputType.TYPE_CLASS_NUMBER, send))
        for (other in listOf(EditorInfo.IME_ACTION_GO, EditorInfo.IME_ACTION_DONE,
            EditorInfo.IME_ACTION_NEXT, EditorInfo.IME_ACTION_SEARCH, EditorInfo.IME_ACTION_NONE,
            EditorInfo.IME_ACTION_UNSPECIFIED, send or EditorInfo.IME_FLAG_NO_ENTER_ACTION)) {
            assertFalse(dictationSendAllowed(true, false, text, other))
        }
    }

    @Test fun onlyOurOwnAppsCanOpenTheKeyboardListening() {
        assertTrue(asksToListen("uk.ccez.tube", LISTEN))
        assertTrue(asksToListen("uk.ccez.tube", "nm, $LISTEN"))
        assertFalse(asksToListen("uk.ccez.tube", null))
        assertFalse(asksToListen("uk.ccez.tube", "$LISTEN.not"))
        assertFalse(asksToListen("com.example.chat", LISTEN))
        assertFalse(asksToListen("uk.ccezz", LISTEN))
        assertFalse(asksToListen(null, LISTEN))
    }

    @Test fun aDelayedFinalCannotRearmAutoSendAfterEditing() {
        val gate = PhraseSendGate()
        assertFalse(gate.allows(0, 0))
        assertTrue(gate.allows(1, 1))
        gate.edited(1)
        assertFalse(gate.allows(1, 1))
        assertFalse(gate.allows(1, 2))
        assertTrue(gate.allows(2, 2))
        // Even if another phrase started while the replacement keyboard was up.
        gate.edited(3)
        assertFalse(gate.allows(2, 3))
        assertFalse(gate.allows(3, 3))
        assertTrue(gate.allows(4, 4))
    }

    @Test fun retryKeepsTheChosenMicAndNeverAutoSendsAHeldRecording() {
        val held = VoiceState("fr", tools = true, held = true, problem = "none").retry()
        assertTrue(held.tools)
        assertFalse(held.held)
        assertTrue(held.retry().manualOnly)
        assertEquals(null, held.problem)
        assertTrue(VoiceState("fr", tools = true).retry().tools)
        assertFalse(VoiceState("fr", tools = true).retry().manualOnly)
        assertFalse(VoiceState("fr").retry().tools)
    }

    @Test fun preferOnlyInstalledPacksForTheRequestedLanguage() {
        assertEquals(null, installedSpeechTag("fr", emptyList()))
        assertEquals(null, installedSpeechTag("fr", listOf("de-DE", "fi-FI")))
        assertEquals("fr-FR", installedSpeechTag("fr", listOf("fr-CA", "fr_FR")))
        assertEquals("nb-NO", installedSpeechTag("no", listOf("nb-NO")))
        assertEquals("hy-AM", installedSpeechTag("hy", listOf("hy")))
    }

    @Test fun useAnInstalledRegionalVariantWithoutChangingScript() {
        assertEquals("fr-CA", installedSpeechTag("fr", listOf("fr-CA")))
        assertEquals("pt-BR", installedSpeechTag("pt", listOf("pt-BR")))
        assertEquals("zh-CN", installedSpeechTag("zh", listOf("zh-CN")))
        assertEquals("cmn-Hans-CN", installedSpeechTag("zh", listOf("cmn-Hant-TW", "cmn-Hans-CN")))
        assertEquals(null, installedSpeechTag("zh", listOf("cmn-Hant-TW", "zh-TW")))
    }

    private fun SpeechLevel.feed(frames: Int, level: Int = 0): Float {
        val chunk = ByteArray(640 * frames) { (if (it % 2 == 0) level else level shr 8).toByte() }
        return read(chunk, chunk.size)
    }

    @Test fun noTranscriptionForSilenceOrAnIsolatedTap() {
        val p = SpeechLevel()
        assertEquals(1f, p.feed(1, 12000))
        assertEquals(0f, p.feed(450))
        assertFalse(p.heard)
    }

    @Test fun quietSpeechAboveRoomNoiseOpensTheMicWithoutAGainChange() {
        val p = SpeechLevel()
        p.feed(200, 6)
        for (v in listOf(31, -54, 27, 40, -72, 44)) p.feed(1, v)
        assertTrue(p.heard)
        p.feed(34, 5)
        p.feed(2, 17)
        p.feed(43, 5)
        assertFalse(p.betweenPhrases)
        p.feed(2, 5)
        assertTrue(p.betweenPhrases)
    }

    @Test fun steadyRoomNoiseAndATapArentQuietSpeech() {
        val p = SpeechLevel()
        p.feed(20)
        p.feed(30, 85)
        p.feed(1, 2300)
        p.feed(100, 85)
        assertFalse(p.heard)
        val held = SpeechAudio(held = true)
        held.append(ByteArray(32000), 32000)
        assertEquals(null, held.drain()!!.heardOnly())
    }

    @Test fun quietSpeechBelowTheOldPeakCutoffReachesTheDecoder() {
        val audio = SpeechAudio(held = false)
        val quiet = ByteArray(640)
        repeat(20) { audio.append(quiet, quiet.size) }
        val speech = ByteArray(640 * 10) { if (it % 2 == 1) 0 else if (it / 640 % 2 == 0) 38 else 75 }
        audio.append(speech, speech.size)
        assertEquals(1, audio.phrasesStarted)
        assertTrue(audio.drain()!!.pcm.takeLast(speech.size).toByteArray().contentEquals(speech))
    }

    @Test fun meterFollowsRealAudioAcrossLongPauses() {
        val p = SpeechLevel()
        assertEquals(0f, p.feed(500))
        val strong = p.feed(6, -1800)
        assertTrue(strong in 0.7f..1f)
        assertEquals(0f, p.feed(500))
        assertTrue(p.heard)
        val softer = p.feed(8, 600)
        assertTrue(softer > 0.4f && softer < strong)
    }

    @Test fun whisperedSyllablesMoveTheMeterBeforeAPhraseIsRecognized() {
        val p = SpeechLevel()
        assertEquals(0f, p.feed(20, 5))
        assertEquals(0f, p.feed(1, -6))
        val quiet = p.feed(1, 20)
        val louder = p.feed(1, -68)
        assertTrue(quiet > 0.18f && louder > quiet + 0.12f)
        assertFalse(p.heard)
        assertEquals(0f, p.feed(1, 0))
        assertEquals(1f, p.feed(1, -32768))
    }

    @Test fun ambientNoiseStaysFlatAndAWhisperStandsOut() {
        val p = SpeechLevel()
        assertEquals(0f, p.feed(100, 22))
        assertEquals(0f, p.feed(2, 25))
        assertTrue(p.feed(1, 72) > 0.3f)
        assertEquals(0f, p.feed(1, 20))
    }

    @Test fun meterKeepsAShortPeakForOneDisplayIntervalOnly() {
        val audio = SpeechAudio(held = false)
        val quiet = ByteArray(1280)
        val burst = ByteArray(1280) { if (it < 640 && it % 2 == 0) 42 else 0 }
        audio.append(quiet, quiet.size)
        audio.append(burst, burst.size)
        val peak = audio.level
        assertTrue(peak > 0.3f)
        audio.append(quiet, quiet.size)
        assertEquals(peak, audio.level)
        audio.append(quiet, quiet.size)
        assertEquals(0f, audio.level)
        assertEquals(0, audio.phrasesStarted)
        assertFalse(audio.drain()!!.heard)
    }

    @Test fun androidMeterOnlyBoostsReportedActivity() {
        assertEquals(0f, recognizerBar(-2f))
        assertEquals(0f, recognizerBar(0f))
        assertTrue(recognizerBar(1f) in 0.3f..0.4f)
        assertEquals(1f, recognizerBar(14f))
    }

    @Test fun readBoundariesDontChangeSpeechDetection() {
        val p = SpeechLevel()
        val speech = ByteArray(3210) { if (it % 2 == 0) 0 else 10 }
        p.read(speech, 1560)
        assertFalse(p.heard)
        p.read(speech, 1640)
        assertTrue(p.heard)
    }

    @Test fun partialsAreRevisedAndNoMatchPreservesTheDraft() {
        val draft = SpeechDraft("fr")
        draft.preview("On")
        assertEquals("On", draft.text)
        draft.preview("On peut")
        assertEquals("On peut", draft.text)
        draft.preview("On veut")
        assertEquals("On veut", draft.text)
        draft.endPhrase("On peut se voir")
        draft.endPhrase()
        draft.preview("demain")
        draft.preview("")
        assertEquals("On peut se voir demain", draft.text)
        draft.endPhrase("")
        draft.endPhrase("à midi")
        assertEquals("On peut se voir demain à midi", draft.text)
    }

    @Test fun repeatedWordsAndLongMessagesSurvive() {
        val draft = SpeechDraft("hi")
        repeat(400) { draft.endPhrase("बार बार") }
        assertEquals(List(800) { "बार" }.joinToString(" "), draft.text)
    }

    @Test fun aCapitalAfterAPauseGetsNoPeriod() {
        val d = SpeechDraft("fr")
        d.endPhrase("Je suis au parc")
        d.endPhrase()
        d.preview("Tu")
        assertEquals("Je suis au parc Tu", d.text)
        d.preview("Tu arrives")
        d.endPhrase("Tu arrives bientôt ?")
        d.endPhrase("À demain")
        assertEquals("Je suis au parc Tu arrives bientôt ? À demain", d.text)
    }

    @Test fun revisedSpeechAndExplicitPunctuationTakePrecedence() {
        val d = SpeechDraft("fr")
        d.endPhrase("Je rentre")
        d.preview("Demain")
        d.preview("demain matin")
        assertEquals("Je rentre demain matin", d.text)
        d.endPhrase(", demain matin.")
        d.endPhrase("Tu viens,")
        d.endPhrase("Léa ?")
        assertEquals("Je rentre, demain matin. Tu viens, Léa ?", d.text)
    }

    @Test fun correctionsStayInPlaceWhenEditingLive() {
        val d = SpeechDraft("fr")
        d.endPhrase("On y va")
        d.preview("Elle vient en mai")
        assertTrue(d.replace(d.select(d.text.indexOf("Elle"), "Elle")!!, "Léa"))
        val phrase = "Elle vient en mai"
        d.endPhrase(phrase, listOf(SpokenChoice(phrase.indexOf("mai"), "mai", listOf("juin"))))
        assertEquals("On y va Léa vient en mai", d.text)
        val choice = d.select(d.text.indexOf("mai"), "mai")!!
        assertEquals(listOf("juin"), choice.alternatives)
        assertTrue(d.replace(choice, "juin"))
        assertEquals("On y va Léa vient en juin", d.text)
    }

    @Test fun noBreakInsideOneResultOrBetweenUnspacedPhrases() {
        val d = SpeechDraft("de")
        d.preview("Wir treffen")
        d.endPhrase("Wir treffen Anna im Park")
        assertEquals("Wir treffen Anna im Park", d.text)
        val ja = SpeechDraft("ja")
        ja.endPhrase("明日は")
        ja.endPhrase("JRで行く")
        assertEquals("明日はJRで行く", ja.text)
    }

    @Test fun keepPunctuationAndJoinWithoutSpacesWhereAppropriate() {
        val draft = SpeechDraft("ja")
        draft.endPhrase("明日は")
        draft.preview("花火です。")
        assertEquals("明日は花火です。", draft.text)
        val fr = SpeechDraft("fr")
        fr.endPhrase("Demain")
        fr.endPhrase(", à midi.")
        assertEquals("Demain, à midi.", fr.text)
    }

    @Test fun alternativeMatchesTheExactWordEvenAfterSeveralPhrases() {
        val draft = SpeechDraft("fr")
        draft.endPhrase("Cette fois,")
        val phrase = " à cette heure."
        val choices = speechChoices(phrase, listOf("à sept heures.", "à sept heure.", "à ses heure."),
            listOf(SpokenChoice(3, "cette", listOf("sept", "cette", "ces", "ces mots"))))
        draft.endPhrase(phrase, choices)
        val choice = draft.choices.single()
        assertEquals(draft.text.indexOf("cette"), choice.start)
        assertEquals(listOf("sept", "ces", "ses"), choice.alternatives)
    }

    @Test fun noSuggestionCanRewriteTheRestOfThePhrase() {
        assertTrue(speechChoices("Je viens", listOf("On part", "Je reviens demain"),
            listOf(SpokenChoice(0, "Je viens", listOf("Viens")))).isEmpty())
    }

    @Test fun redictatingASelectionDoesNotInsertExtraSpaces() {
        assertEquals("sept", spokenReplacement("cette", " sept "))
        assertEquals("Sept ", spokenReplacement("Cette ", "sept"))
        assertEquals("花火", spokenReplacement("花見", "花火"))
    }

    @Test fun aSingleWordInTheEditorKeepsItsSurroundingPunctuation() {
        assertEquals("bus", spokenReplacement("train", "Bus."))
        assertEquals(" bus ", spokenReplacement(" train ", "Bus !"))
        assertEquals("Bus", spokenReplacement("Train", "bus."))
        assertEquals("SNCF", spokenReplacement("train", "SNCF."))
        assertEquals("20 %", spokenReplacement("vingt", "20 %"))
        assertEquals("C++", spokenReplacement("langage", "C++"))
        assertEquals("Le bus.", spokenReplacement("Un train.", "le bus."))
        assertEquals("bus express", spokenReplacement("train", "bus express"))
    }

    @Test fun insertAtTheCursorWithoutDoublingSpacesOrPunctuation() {
        fun insert(before: String, speech: String, after: String) =
            before + spokenInsertion(speech, before.lastOrNull(), after.firstOrNull(), false) + after
        assertEquals("On part demain.", insert("On part", "demain", "."))
        assertEquals("On part demain.", insert("On part ", "demain.", "."))
        assertEquals("On part demain matin", insert("On part", "demain", " matin"))
        assertEquals("On part demain matin", insert("On part ", "demain", "matin"))
        assertEquals("(demain)", insert("(", "demain", ")"))
        assertEquals("l’avion ", insert("l’", "avion", ""))
        assertEquals("À demain\n", insert("À", "demain", "\n"))
        assertEquals("À ,5 km", insert("À", ",5", " km"))
        assertEquals("明日", spokenInsertion("明日。", 'は', '。', true))
        assertEquals("la plage", spokenReplacement("la gare", "la plage.", after = "."))
    }

    @Test fun spokenAmountsAndNamesKeepTheSymbolsThatChangeTheirMeaning() {
        for (value in listOf("20 %", "−15 °C", "C++", "50 €", "−3,5", "C#", ",5")) {
            val d = SpeechDraft("fr")
            d.endRecording("Je choisis ceci.")
            val picked = d.select(d.text.indexOf("ceci"), "ceci")!!
            assertTrue(d.replaceSpoken(picked, "$value."))
            assertEquals("Je choisis $value.", d.text)
            assertEquals(value, spokenReplacement("ceci", "$value."))
        }
    }

    @Test fun repeatingTheUnitWhileCorrectingTheNumberDoesNotDoubleIt() {
        assertEquals("20", spokenReplacement("15", "-20 °C.", '−', " °C."))
        for ((before, after) in listOf("" to " %", "−" to " °C", "€" to "", "" to "€")) {
            val d = SpeechDraft("fr")
            d.endRecording("Je choisis ${before}15$after.")
            val picked = d.select(d.text.indexOf("15"), "15")!!
            val said = "${before}20$after."
            assertTrue(d.replaceSpoken(picked, said))
            assertEquals("Je choisis $said", d.text)
            assertEquals("20", spokenReplacement("15", said, before.lastOrNull(), after + "."))
        }
    }

    @Test fun dismissingSuggestionsNeverCommitsAPartial() {
        for (closeFirst in listOf(false, true)) {
            val d = SpeechDraft("fr")
            d.preview("On voit un cha")
            d.select(d.text.indexOf("cha"), "cha")!!
            if (closeFirst) d.dismissSelection()
            d.endRecording("On voit un chat.")
            d.dismissSelection()
            assertEquals("On voit un chat.", d.text)
        }
    }

    @Test fun closingAnUnchangedSelectionRestoresTheFinalAndLaterPhrases() {
        val d = SpeechDraft("fr")
        d.preview("Il part")
        d.select(0, "Il")!!
        val choice = SpokenChoice(5, "part", listOf("parle"))
        d.endPhrase("Elle part.", listOf(choice))
        d.endRecording("Je reste.")
        d.dismissSelection()
        assertEquals("Elle part. Je reste.", d.text)
        assertEquals(listOf(choice), d.choices)
    }

    @Test fun anEmptyFinalDropsAnInspectedPreviewButKeepsAnEarlierEdit() {
        val d = SpeechDraft("fr")
        d.preview("Elle arrive")
        assertTrue(d.replace(d.select(0, "Elle")!!, "Léa"))
        d.preview("Elle arrive demain")
        d.select(d.text.indexOf("demain"), "demain")!!
        d.endRecording("")
        d.dismissSelection()
        assertEquals("Léa", d.text)
    }

    @Test fun switchingToALaterWordTracksTheRevisedPrefix() {
        val d = SpeechDraft("fr")
        d.preview("Il part demain")
        d.select(0, "Il")!!
        d.endRecording("Elle part demain.")
        val choice = d.select(d.text.indexOf("demain"), "demain")!!
        assertEquals("Elle part ".length, choice.start)
        assertTrue(d.replace(choice, "lundi"))
        d.dismissSelection()
        assertEquals("Elle part lundi.", d.text)
    }

    @Test fun aSuccessfulRedoWinsEvenWhenTheOriginalFinalArrivesFirst() {
        val d = SpeechDraft("fr")
        d.preview("On voit un cha")
        val target = d.select(d.text.indexOf("cha"), "cha")!!
        d.endRecording("On voit un chat.")
        assertTrue(d.replaceSpoken(target, "Chien."))
        d.dismissSelection()
        assertEquals("On voit un chien.", d.text)
    }

    @Test fun aDecimalIsOneTapTargetWithoutTheFollowingSentenceMark() {
        for (separator in listOf(",", ".", "٫")) {
            val d = SpeechDraft("fr")
            d.endRecording("Le prix est de 15${separator}5 €.")
            val price = speechTokens(d.text).last()
            assertEquals("15${separator}5", price.value)
            val target = d.select(price.range.first, price.value)!!
            assertTrue(d.replaceSpoken(target, "20${separator}5 €."))
            assertEquals("Le prix est de 20${separator}5 €.", d.text)
        }
        assertEquals(listOf("3", "puis", "5,25"), speechTokens("3,puis 5,25.").map { it.value }.toList())
    }

    @Test fun aDeletedOpeningDoesNotConsumeTheFirstSurvivingWord() {
        val d = SpeechDraft("fr")
        d.preview("Euh je pars demain")
        assertTrue(d.replace(d.select(0, "Euh")!!, "Donc"))
        d.preview("Je pars demain")
        assertEquals("Donc je pars demain", d.text)
        val second = d.select(d.text.indexOf("demain"), "demain")!!
        assertTrue(d.replaceSpoken(second, "Lundi."))
        d.endRecording("Je pars demain matin.")
        assertEquals("Donc je pars lundi matin.", d.text)
    }

    @Test fun aDifferentFirstWordStillStaysReplaced() {
        val d = SpeechDraft("fr")
        d.preview("Marie part demain")
        assertTrue(d.replace(d.select(0, "Marie")!!, "Léa"))
        d.endRecording("Marion part demain.")
        assertEquals("Léa part demain.", d.text)
    }

    @Test fun aFillerRemovedBeforeASpokenCorrectionDoesNotEatTheNextWord() {
        val d = SpeechDraft("fr")
        d.preview("Euh je prends le train demain")
        val target = d.select(d.text.indexOf("train"), "train")!!
        d.endRecording("Je prends le train demain.")
        assertTrue(d.replaceSpoken(target, "Bus."))
        assertEquals("Euh je prends le bus demain.", d.text)
    }

    @Test fun earlierInsertionsAndDeletionsDoNotShiftRepeatedWordsOrLoseLaterEdits() {
        val d = SpeechDraft("fr")
        d.preview("Je prends le train puis le train demain")
        assertTrue(d.replace(d.select(d.text.lastIndexOf("train"), "train")!!, "bus express"))
        d.preview("Je prends donc le train puis le train demain")
        assertEquals("Je prends le train puis le bus express demain", d.text)
        d.preview("Je prends le train puis le train demain matin")
        assertEquals("Je prends le train puis le bus express demain matin", d.text)
        assertTrue(d.replace(d.select(d.text.indexOf("demain"), "demain")!!, "lundi"))
        d.endRecording("Je prends le train, le train demain matin.")
        assertEquals("Je prends le train puis le bus express lundi matin.", d.text)
        d.endRecording("À bientôt.")
        assertTrue(d.text.endsWith("lundi matin. À bientôt."))
    }

    @Test fun matchingTheTailAlsoWorksWhenTheFinalRevisesTheSelectedWord() {
        val d = SpeechDraft("fr")
        d.preview("Je prends le train demain")
        val target = d.select(d.text.indexOf("train"), "train")!!
        assertTrue(d.replace(target, "bus"))
        d.endRecording("Je prends donc le tram demain.")
        assertEquals("Je prends le bus demain.", d.text)
    }

    @Test fun fixAnUnfinishedPhraseAndKeepListening() {
        val d = SpeechDraft("fr")
        d.endPhrase("On se retrouve")
        d.preview("à cette heure")
        val target = d.select(d.text.indexOf("cette"), "cette")!!
        d.preview("à cette heures devant")
        assertTrue(d.replace(target, "sept"))
        d.endPhrase("à cette heures devant le cinéma.")
        d.endPhrase()
        d.endPhrase("À demain.")
        assertEquals("On se retrouve à sept heures devant le cinéma. À demain.", d.text)
    }

    @Test fun editEarlierWordsWithoutMovingSuggestionsToAnotherOccurrence() {
        val d = SpeechDraft("fr")
        d.endPhrase("Elle arrive", listOf(SpokenChoice(5, "arrive", listOf("arrivait"))))
        d.preview("quand elle arrive")
        val target = d.select(0, "Elle")!!
        d.preview("quand elle arrive demain")
        assertTrue(d.replace(target, "Marianne"))
        assertEquals("Marianne arrive quand elle arrive demain", d.text)
        assertEquals(listOf("arrivait"), d.select(9, "arrive")!!.alternatives)
        assertTrue(d.select(d.text.lastIndexOf("arrive"), "arrive")!!.alternatives.isEmpty())
        assertFalse(d.replace(target, "Léa"))
    }

    @Test fun twoEditsInTheSamePartialSurviveFinalPunctuation() {
        val d = SpeechDraft("fr")
        d.preview("une mer bleue")
        assertTrue(d.replace(d.select(0, "une")!!, "la grande"))
        d.preview("une mer bleue ici")
        assertTrue(d.replace(d.select(d.text.indexOf("bleue"), "bleue")!!, "verte"))
        d.endPhrase("une mer bleue ici.")
        assertEquals("la grande mer verte ici.", d.text)
    }

    @Test fun whisperHandsOffEachPhraseWhileKeepingTheMicrophoneOpen() {
        val audio = SpeechAudio(held = false)
        val speech = ByteArray(3200) { if (it % 2 == 0) 0 else 10 }
        val quiet = ByteArray(3200)
        repeat(100) { assertEquals(null, audio.append(quiet, quiet.size)) }
        assertEquals(0, audio.phrasesStarted)
        repeat(2) { index ->
            assertEquals(null, audio.append(speech, speech.size))
            assertEquals(index + 1, audio.phrasesStarted)
            repeat(8) { assertEquals(null, audio.append(quiet, quiet.size)) }
            val phrase = audio.append(quiet, quiet.size)
            assertEquals(index + 1, audio.phrasesStarted)
            assertTrue(phrase!!.heard && phrase.pcm.any { it != 0.toByte() })
            assertFalse(audio.full)
        }
        assertFalse(audio.drain()!!.heard)
        audio.append(speech, speech.size)
        assertEquals(speech.size, audio.drain()?.pcm?.size)
    }

    // RMS of a room and of speech at arm's length, without gain control.
    private fun sound(seconds: Double, vararg levels: Int): ByteArray {
        val random = java.util.Random(7)
        return ByteArray((seconds * 50).toInt() * 640).also { pcm ->
            for (i in pcm.indices step 2) {
                val sample = (random.nextGaussian() * levels[i / 640 / 2 % levels.size]).toInt()
                pcm[i] = sample.toByte()
                pcm[i + 1] = (sample shr 8).toByte()
            }
        }
    }

    private fun clips(audio: SpeechAudio, pcm: ByteArray) = buildList {
        for (at in pcm.indices step 1280) {
            val chunk = pcm.copyOfRange(at, minOf(at + 1280, pcm.size))
            audio.append(chunk, chunk.size)?.let(::add)
        }
        audio.drain()?.let(::add)
    }

    @Test fun quieterSpeechAfterAPauseReachesTheDecoder() {
        for (pause in listOf(0.5, 1.0, 2.0, 4.0)) {
            val before = sound(0.5, 25) + sound(2.0, 200, 300, 90)
            val softer = sound(3.0, 48, 40, 54)
            val pcm = before + sound(pause, 25) + softer
            val clips = clips(SpeechAudio(held = false), pcm)
            assertTrue(clips.first().heard)
            // The meter alone misses it, and Done comes right after the last word.
            assertFalse(clips.last().heard)
            assertTrue(clips.last().pcm.size >= softer.size - 28_800)
            assertTrue(pcm.contentEquals(clips.map { it.pcm }.reduce(ByteArray::plus)))
        }
    }

    @Test fun longSilenceIsHandedOverInPartsWithoutLosingAnything() {
        val pcm = sound(50.0, 25) + sound(1.0, 200, 300, 90)
        val clips = clips(SpeechAudio(held = false), pcm)
        assertTrue(clips.all { it.pcm.size <= 640_000 })
        assertEquals(listOf(false, false, true), clips.map { it.heard })
        assertTrue(pcm.contentEquals(clips.map { it.pcm }.reduce(ByteArray::plus)))
        // Whisper invents words in silence. It gets the phrase and a short lead-in.
        assertTrue(clips.last().heardOnly()!!.size <= 96_000)
        assertEquals(null, clips.first().heardOnly())
    }

    @Test fun aPhraseEndsInTheQuietNotInsideTheNextWord() {
        val pcm = sound(0.5, 8) + sound(1.0, 200, 300, 90) + sound(0.6, 8) + sound(1.0, 14, 13)
        val clips = clips(SpeechAudio(held = false), pcm)
        assertEquals(2, clips.size)
        val split = clips.first().pcm.size / 32_000.0
        assertTrue("$split", split in 1.5..2.1)
    }

    @Test fun previewsCoalesceAndNeverConsumeOrCrossPhrases() {
        val audio = SpeechAudio(held = false)
        val speech = ByteArray(3200) { if (it % 2 == 0) 0 else 10 }
        repeat(10) { audio.append(speech, speech.size) }
        assertTrue(audio.requestPreview())
        repeat(4) { audio.append(speech, speech.size) }
        assertFalse(audio.requestPreview())
        assertEquals(14 * speech.size, audio.takePreview(1)?.pcm?.size)
        assertFalse(audio.requestPreview())
        repeat(10) { audio.append(speech, speech.size) }
        assertTrue(audio.requestPreview())
        assertEquals(24 * speech.size, audio.drain()?.pcm?.size)
        repeat(10) { audio.append(speech, speech.size) }
        assertEquals(null, audio.takePreview(1))
        assertTrue(audio.requestPreview())
        assertEquals(10 * speech.size, audio.takePreview(2)?.pcm?.size)
    }

    @Test fun completeRecordingSupersedesOnlyTheUneditedPartial() {
        val draft = SpeechDraft("fr")
        draft.endRecording("Bonsoir.")
        draft.preview("Euh")
        draft.endRecording("")
        assertEquals("Bonsoir.", draft.text)
        draft.preview("On voit la mer")
        val selected = draft.select(draft.text.indexOf("voit"), "voit")!!
        draft.replace(selected, "voit bien")
        draft.endRecording("On voit la lune.")
        assertEquals("Bonsoir. On voit bien la lune.", draft.text)
    }

    @Test fun holdGestureKeepsOneRecording() {
        val audio = SpeechAudio(held = true)
        val speech = ByteArray(3200) { if (it % 2 == 0) 0 else 10 }
        audio.append(speech, speech.size)
        repeat(40) { assertEquals(null, audio.append(ByteArray(3200), 3200)) }
        assertEquals(41 * 3200, audio.drain()?.pcm?.size)
    }

    @Test fun aPhraseIsRewrittenAcrossAPauseButNotAcrossAGroup() {
        val d = SpeechDraft("fr")
        d.settle("Je ne sais pas si...", 0)
        d.preview("Je ne sais pas si ma voix", 0)
        d.settle("Je ne sais pas si ma voix passe.", 0)
        assertEquals("Je ne sais pas si ma voix passe.", d.text)
        d.preview("On verra", 1)
        d.settle("On verra demain.", 1)
        assertEquals("Je ne sais pas si ma voix passe. On verra demain.", d.text)
    }

    @Test fun anEditDuringAPauseSurvivesTheRestOfThePhrase() {
        val d = SpeechDraft("fr")
        d.settle("Je prends le train...", 0)
        assertTrue(d.replace(d.select(13, "train")!!, "tram"))
        d.preview("Je prends le train demain", 0)
        d.settle("Je prends le train demain matin.", 0)
        assertEquals("Je prends le tram demain matin.", d.text)
    }

    @Test fun aSpokenCorrectionClosesThePhraseAroundIt() {
        val d = SpeechDraft("fr")
        d.settle("Je prends le train.", 0)
        val word = d.select(13, "train")!!
        d.commit()
        assertTrue(d.replaceSpoken(word, "Tram."))
        d.settle("À demain.", 1)
        assertEquals("Je prends le tram. À demain.", d.text)
    }

    @Test fun namesKeepTheirOwnCapitals() {
        assertEquals("iPhone", capitalized("iPhone"))
        assertEquals("Demain", capitalized("demain"))
        assertEquals("À demain", capitalized("à demain"))
        assertEquals("", capitalized(""))
    }

    @Test fun aStuckServiceGetsTimeForLongRecordingsButNotForever() {
        assertEquals(47_000L, hearingLimit(32_000))
        assertEquals(1_245_000L, hearingLimit(600 * 32_000))
    }
}
