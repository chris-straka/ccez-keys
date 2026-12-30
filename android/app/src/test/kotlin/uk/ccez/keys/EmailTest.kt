package uk.ccez.keys

import android.text.InputType
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class EmailTest {
    private val lea = "lea.dupont+velo@example.org"
    private val luc = "luc_martin@example.org"
    private val addresses = listOf(lea, luc)
    private fun match(before: String, after: String = "", threshold: Int = 3) =
        emailMatch(before, after, addresses, threshold)

    @Test fun matchesTheWholeAddressAcrossPunctuationAndCase() {
        for (address in addresses) {
            for (n in 3 until address.length) {
                val prefix = address.take(n).uppercase()
                assertEquals(EmailMatch(prefix, listOf(address)), match("Écris à <$prefix", ">"))
            }
            assertEquals(EmailMatch(address, emptyList()), match(address))
        }
        assertEquals(EmailMatch("luc_", listOf(luc)), match("lea@example.org,luc_", ", ensuite"))
        assertEquals(EmailMatch("Lea", listOf(lea)), match("Lea", ". "))
    }

    @Test fun requiresARealPrefixAndTokenBoundary() {
        assertNull(match("le"))
        assertNull(match("LEA", ".autre"))
        assertNull(match("LEA", "n"))
        assertNull(match("lea", "@autre.fr"))
        assertNull(match("lea "))
        assertNull(match("lui@lea"))
        assertNull(match("https://lea"))
        assertNull(emailMatch("lea", "", emptyList(), 3))
        assertEquals(EmailMatch("l", addresses), match("l", threshold = 1))
        assertEquals(EmailMatch("lea", listOf(lea)), match("lea"))
    }

    @Test fun privateAndNonTextFieldsNeverQualify() {
        val text = InputType.TYPE_CLASS_TEXT
        val off = InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        assertEquals(3, emailThreshold(text, false))
        assertNull(emailThreshold(text or off, false))
        for (variation in listOf(InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS, InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS)) {
            assertEquals(1, emailThreshold(text or variation or off, false))
            assertNull(emailThreshold(text or variation, true))
        }
        for (type in listOf(InputType.TYPE_NULL, InputType.TYPE_CLASS_NUMBER, InputType.TYPE_CLASS_PHONE,
            InputType.TYPE_CLASS_DATETIME, text or InputType.TYPE_TEXT_VARIATION_PASSWORD,
            text or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD, text or InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD,
            text or InputType.TYPE_TEXT_VARIATION_URI)) assertNull(emailThreshold(type, false))
        assertNull(emailThreshold(text, true))
    }
}
