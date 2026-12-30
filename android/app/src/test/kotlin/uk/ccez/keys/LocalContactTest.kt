package uk.ccez.keys

import android.text.InputType
import android.view.inputmethod.EditorInfo
import org.junit.Assert.*
import org.junit.Test

class LocalContactTest {
    private val street = "125 rue des Lilas"
    private val full = "$street, Montréal, QC H2X 1Y4, Canada"
    private val profile = LocalContact("+1", "5145550123", street, "Montréal", "QC", "H2X 1Y4", "Canada")
    private fun match(before: String, after: String = "", field: ContactField = ContactField.TEXT) =
        profile.match(before, after, field)

    @Test fun phoneWithOrWithoutCountryCode() {
        assertEquals("5145550123", match("Tél. 514")?.primary)
        assertEquals("+15145550123", match("Tel: +1 (514) 55")?.primary)
        assertEquals("15145550123", match("1514")?.primary)
        assertEquals("5145550123", match("(514) 555-")?.primary)
        assertNull(match("51"))
        assertNull(match("+1"))
        assertEquals("5145550123", match("5", field = ContactField.PHONE)?.primary)
        assertNull(match("514", field = ContactField.POSTAL))
        assertTrue(match("+15145550123")!!.choices.isEmpty())
    }

    @Test fun addressOffersStreetOrFullAndMatchesPostalSeparately() {
        for (n in 3 until street.length) {
            val part = street.take(n).uppercase()
            val hit = match("Chez moi : $part", ", merci")!!
            assertEquals(part, hit.prefix)
            assertEquals(listOf(street, FULL_ADDRESS), hit.choices)
            assertEquals(street, hit.resolve(street))
            assertEquals(full, hit.resolve(FULL_ADDRESS))
            assertNull(hit.resolve("Autre"))
        }
        assertEquals(listOf(FULL_ADDRESS), match(street)!!.choices)
        assertTrue(match(full)!!.choices.isEmpty())
        assertEquals(listOf("H2X 1Y4"), match("h2x1")?.choices)
        assertEquals(listOf("H2X 1Y4"), match("h2X 1")?.choices)
        assertNull(match("12"))
        assertNull(match("125", field = ContactField.PHONE))
        assertEquals(street, match("12", field = ContactField.POSTAL)?.primary)
    }

    @Test fun existingTextAndUnrelatedNumbersAreNotReplaced() {
        for (other in listOf("x514", "4514", "abc@514", "https://125", "5149", "125 bd", "H2Z", "1250", "+514"))
            assertNull(other, match(other))
        for (tail in listOf("5", "a", "@", ".com", "/")) assertNull(match("514", tail))
        assertEquals("514", match("Téléphone 514", ". ")?.prefix)
    }

    @Test fun privateFieldsAndCodesAreExcluded() {
        val text = InputType.TYPE_CLASS_TEXT
        for (type in listOf(InputType.TYPE_CLASS_PHONE, text, text or InputType.TYPE_TEXT_VARIATION_POSTAL_ADDRESS,
            text or InputType.TYPE_TEXT_VARIATION_WEB_EDIT_TEXT)) {
            assertNotNull(localContactField(type, 0))
            assertNull(localContactField(type, EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING))
        }
        for (type in listOf(InputType.TYPE_NULL, InputType.TYPE_CLASS_NUMBER, InputType.TYPE_CLASS_DATETIME,
            text or InputType.TYPE_TEXT_VARIATION_URI, text or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS,
            text or InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS, text or InputType.TYPE_TEXT_VARIATION_PASSWORD,
            text or InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD, text or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
            text or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS, InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_VARIATION_PASSWORD))
            assertNull(localContactField(type, 0))
        assertEquals(ContactField.TEXT, localContactField(0x480a1, 0x12000005))
    }

    @Test fun privateAfterInsertionAndMoreTyping() {
        for (text in listOf("Chez moi : $street, merci", "Adresse : $full.", "Tél. +1 (514) 555-0123, merci", "h2x1y4."))
            assertTrue(profile.containsPrivateText(text))
        assertFalse(profile.containsPrivateText("Rendez-vous à midi"))
    }
}
