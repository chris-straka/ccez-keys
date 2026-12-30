package uk.ccez.keys

import android.text.InputType

/** An explicit email editor often disables spelling suggestions. Never
 * override a private field, or a normal editor that opts out of suggestions. */
internal fun emailThreshold(inputType: Int, privateField: Boolean): Int? {
    if (privateField || inputType and InputType.TYPE_MASK_CLASS != InputType.TYPE_CLASS_TEXT) return null
    return when (inputType and InputType.TYPE_MASK_VARIATION) {
        InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS, InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS -> 1
        InputType.TYPE_TEXT_VARIATION_PASSWORD, InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
        InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD, InputType.TYPE_TEXT_VARIATION_URI -> null
        else -> if (inputType and InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS == 0) 3 else null
    }
}

internal data class EmailMatch(val prefix: String, val choices: List<String>)

/** Read the entire token, even across composing boundaries at a dot or @.
 * A cursor inside another word/address must not replace just its first half. */
internal fun emailMatch(before: String, after: String, addresses: List<String>, threshold: Int): EmailMatch? {
    if (addresses.isEmpty() || before.isEmpty()) return null
    val next = after.firstOrNull()
    if (next != null && !next.isWhitespace() && next !in ",;:!?)]}>\"»”’。！？、") {
        if (next != '.' || after.getOrNull(1)?.let { !it.isWhitespace() } == true) return null
    }
    val token = before.takeLastWhile { !it.isWhitespace() && it !in ",;(<[{\"«“‘、" }
    if (token.isEmpty() || token.length < threshold && '@' !in token) return null
    val matches = addresses.filter { it.startsWith(token, ignoreCase = true) }
    if (matches.isEmpty()) return null
    // A completed address still suppresses spelling, learning and preview.
    return EmailMatch(token, matches.filter { it.length > token.length }.take(3))
}
