package uk.ccez.keys

import android.text.InputType
import android.view.inputmethod.EditorInfo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ContactAutofillTest {
    @Test fun onlyDeclaredPhoneAndPostalFields() {
        val text = InputType.TYPE_CLASS_TEXT
        val postal = text or InputType.TYPE_TEXT_VARIATION_POSTAL_ADDRESS
        for (type in listOf(InputType.TYPE_CLASS_PHONE, postal, postal or InputType.TYPE_TEXT_FLAG_MULTI_LINE)) {
            assertTrue(acceptsContactAutofill(type, EditorInfo.IME_ACTION_NEXT))
            assertFalse(acceptsContactAutofill(type, EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING))
        }
        for (type in listOf(InputType.TYPE_NULL, text, InputType.TYPE_CLASS_NUMBER, InputType.TYPE_CLASS_DATETIME,
            InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_VARIATION_PASSWORD,
            text or InputType.TYPE_TEXT_VARIATION_SHORT_MESSAGE, text or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS,
            text or InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS, text or InputType.TYPE_TEXT_VARIATION_WEB_EDIT_TEXT,
            text or InputType.TYPE_TEXT_VARIATION_URI, text or InputType.TYPE_TEXT_VARIATION_PERSON_NAME,
            text or InputType.TYPE_TEXT_VARIATION_PASSWORD, text or InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD,
            text or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD)) {
            assertFalse(acceptsContactAutofill(type, 0))
        }
    }

    @Test fun providerOrderSurvivesDelayedOrMissingViews() {
        var shown = emptyList<String>()
        val row = AutofillRow<String> { shown = it }
        val ready = row.begin(3)
        ready(2, "Bureau")
        assertEquals(listOf("Bureau"), shown)
        ready(1, null)
        ready(0, "Maison")
        assertEquals(listOf("Maison", "Bureau"), shown)
    }

    @Test fun staleViewsCannotReturnAfterEmptyResponseOrFieldChange() {
        var shown = emptyList<String>()
        val row = AutofillRow<String> { shown = it }
        val phone = row.begin(2)
        phone(0, "Portable")
        row.begin(0)
        phone(1, "Bureau")
        assertTrue(shown.isEmpty())
        val address = row.begin(2)
        address(0, "Maison")
        phone(1, "Portable")
        assertEquals(listOf("Maison"), shown)
        row.clear()
        address(1, "Bureau")
        assertTrue(shown.isEmpty())
    }
}
