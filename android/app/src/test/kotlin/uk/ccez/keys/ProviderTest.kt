package uk.ccez.keys

import org.junit.Assert.*
import org.junit.Test
import uk.ccez.keys.core.DeepSeekModels
import uk.ccez.keys.keyring.*
import uk.ccez.keys.learn.saveGuard
import uk.ccez.words.client.OfflineAnswer
import uk.ccez.words.client.Selection
import uk.ccez.words.client.SelectionPrompt
import org.json.JSONObject

class ProviderTest {
    @Test fun directApiUsesFlashNameAndPreservesTheExactSelectionPrompt() {
        val sentence = "Camille livre un livre."
        val selection = Selection("fr", "livre", sentence, sentence.indexOf("livre"))
        for (flash in listOf("deepseek-flash", "deepseek-test-flash")) {
            val body = directSelectionBody(selection, DeepSeekModels(flash, "deepseek-test-pro"))
            assertEquals(flash, JSONObject(body).getString("model"))
            val prompt = SelectionPrompt(selection).request()
            assertEquals("deepseek-v4.1-flash", SelectionPrompt.MODEL)
            assertEquals(prompt.put("model", flash).toString(), body)
        }
    }

    @Test fun onlyDeepSeekKeyRepliesIncludeCurrentModelIds() {
        val out = mutableMapOf<String, String>()
        includeModels("gemini", { error("Unexpected lookup") }) { k, v -> out[k] = v }
        assertTrue(out.isEmpty())
        val ids = DeepSeekModels("deepseek-test-flash", "deepseek-test-pro")
        includeModels("deepseek", { ids }) { k, v -> out[k] = v }
        assertEquals(mapOf("model" to ids.flash, "proModel" to ids.pro), out)
    }

    private val models = "ab1fc83b71bc0740ca41d31f65e35675ee38ff9550b45e8c2ecd1b423e229d57"
    private val words = "68197af00801574d4f0aba3eaa8e9649c2ad3bc5f6070e718b096e80acfa9c08"

    @Test fun approvalDescribesOnlyTheVerifiedWordsRelay() {
        val text = requireNotNull(approvalMessage("uk.ccez.words", words))
        assertTrue(text.contains("DeepSeek"))
        assertTrue(text.contains("won’t receive your API key"))
        assertNull(approvalMessage("uk.ccez.words", models))
        assertNull(approvalMessage("uk.ccez.words", null))
        assertEquals("wants your keys", approvalMessage("uk.ccez.tube", models))
    }

    @Test fun exactCallerAndOwnerGrant() {
        assertTrue(trustedModels("uk.ccez.whisper", models))
        assertFalse(trustedModels("uk.ccez.words", models))
        assertFalse(trustedModels("uk.ccez.whisper", null))
        assertFalse(trustedModels("uk.ccez.whisper", words))
        assertTrue(trustedWords("uk.ccez.words", words, true))
        assertFalse(trustedWords("uk.ccez.words", words, false))
        assertFalse(trustedWords("uk.ccez.words", models, true))
        assertFalse(trustedWords("uk.ccez.whisper", words, true))
    }

    @Test fun provisionalGuessesNeverGuardSaves() {
        val answer = OfflineAnswer("feel", "sentir", "direct")
        assertEquals("sentir", answer.saveGuard()?.word)
        assertEquals("feel", answer.copy(source = "cache").saveGuard()?.meaning)
        for (source in listOf("local", "dictionary", "unknown")) {
            assertNull(answer.copy(source = source).saveGuard())
        }
        assertNull(answer.copy(word = null).saveGuard())
    }
}
