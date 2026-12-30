package uk.ccez.keys

import android.text.InputType
import android.view.inputmethod.EditorInfo

internal enum class ContactField { PHONE, POSTAL, TEXT }

internal fun localContactField(type: Int, options: Int): ContactField? {
    if (options and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING != 0) return null
    return when (type and InputType.TYPE_MASK_CLASS) {
        InputType.TYPE_CLASS_PHONE -> ContactField.PHONE
        InputType.TYPE_CLASS_TEXT -> when (type and InputType.TYPE_MASK_VARIATION) {
            InputType.TYPE_TEXT_VARIATION_POSTAL_ADDRESS -> ContactField.POSTAL
            InputType.TYPE_TEXT_VARIATION_NORMAL, InputType.TYPE_TEXT_VARIATION_WEB_EDIT_TEXT,
            InputType.TYPE_TEXT_VARIATION_SHORT_MESSAGE, InputType.TYPE_TEXT_VARIATION_LONG_MESSAGE ->
                if (type and InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS == 0) ContactField.TEXT else null
            else -> null
        }
        else -> null
    }
}

internal const val FULL_ADDRESS = "Full address"

internal class ContactMatch(val prefix: String, val primary: String?, private val full: String? = null) {
    val choices = listOfNotNull(primary, full?.let { FULL_ADDRESS })
    fun resolve(label: String): String? = when (label) {
        primary -> primary
        FULL_ADDRESS -> full
        else -> null
    }
}

/** One manually provisioned profile. Never stringify this object or use its
 * contents as settings, clipboard text, translation input or learned words. */
internal class LocalContact(
    dial: String, private val national: String, private val street: String,
    city: String, region: String, private val postal: String, country: String,
) {
    private val international = dial + national
    private val digits = international.drop(1)
    private val full = "$street, $city, $region $postal, $country"
    private val compactPostal = postal.filterNot(Char::isWhitespace)

    init {
        require(dial.matches(Regex("""\+[1-9][0-9]{0,2}""")) && national.matches(Regex("[0-9]{6,14}")) && digits.length <= 15)
        require(listOf(street, city, region, postal, country).all { it.isNotBlank() && it.none(Char::isISOControl) })
        require(full.length < CachedInput.READ && street.length >= 3 && compactPostal.length >= 3)
    }

    /** Only consume a complete token at the cursor. Try longer prefixes first
     * so a space in a street or a formatted number cannot split the match. */
    fun match(before: String, after: String, field: ContactField): ContactMatch? {
        if (before.isEmpty() || !endsToken(after)) return null
        val minimum = if (field == ContactField.TEXT) 3 else 1
        val first = maxOf(0, before.length - maxOf(32, full.length, postal.length))
        for (i in first until before.length) {
            if (i > 0 && !before[i - 1].isWhitespace() && before[i - 1] !in ",;:([{\"«“‘") continue
            val c = before[i]
            if (field != ContactField.PHONE) {
                if (c.equals(street.first(), ignoreCase = true)) {
                    val part = before.substring(i)
                    if (part.count(Char::isLetterOrDigit) >= minimum && full.startsWith(part, ignoreCase = true)) {
                        return ContactMatch(part, street.takeIf { part.length < it.length }, full.takeIf { part.length < it.length })
                    }
                }
                if (c.equals(compactPostal.first(), ignoreCase = true)) {
                    val part = before.substring(i)
                    val code = part.filterNot(Char::isWhitespace)
                    if (code.length >= minimum && compactPostal.startsWith(code, ignoreCase = true)) {
                        return ContactMatch(part, postal.takeIf { code.length < compactPostal.length })
                    }
                }
            }
            if (field == ContactField.POSTAL || before.length - i > 32 ||
                c != '+' && c != '(' && c != national.first() && c != digits.first()) continue
            val part = before.substring(i)
            if (part.endsWith(' ') || part.drop(if (c == '+') 1 else 0).any { !it.isDigit() && it !in " ()-." }) continue
            val n = part.filter(Char::isDigit)
            if (n.length < minimum) continue
            val number = when {
                c != '+' && national.startsWith(n) -> national
                digits.startsWith(n) -> if (c == '+') international else digits
                else -> continue
            }
            return ContactMatch(part, number.takeIf { n.length < number.count(Char::isDigit) })
        }
        return null
    }

    /** Also protect a completion after punctuation, more typing or an editor
     * restart. A completed value is no longer necessarily under the cursor. */
    fun containsPrivateText(text: String): Boolean {
        if (text.isEmpty()) return false
        if (text.contains(street, ignoreCase = true) || text.contains(postal, ignoreCase = true) ||
            text.contains(compactPostal, ignoreCase = true)) return true
        return text.any(Char::isDigit) && text.filter(Char::isDigit).contains(national)
    }

    private fun endsToken(after: String): Boolean {
        val c = after.firstOrNull() ?: return true
        return c.isWhitespace() || c in ",;:!?)]}>\"»”’。！？、" ||
            (c == '.' && after.getOrNull(1)?.isWhitespace() != false)
    }
}
