package uk.ccez.keys

import android.content.Context
import android.graphics.drawable.Icon
import android.text.InputType
import android.util.Size
import android.util.TypedValue
import android.view.View
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InlineSuggestionsRequest
import android.view.inputmethod.InlineSuggestionsResponse
import android.widget.inline.InlinePresentationSpec
import androidx.annotation.RequiresApi
import androidx.autofill.inline.UiVersions
import androidx.autofill.inline.common.TextViewStyle
import androidx.autofill.inline.common.ViewStyle
import androidx.autofill.inline.v1.InlineSuggestionUi
import kotlin.math.roundToInt

/** Only Android's explicit field types. Never infer an address from typed
 * text or an app's label, or treat a numeric PIN as a phone number. */
internal fun contactField(type: Int): Boolean = when (type and InputType.TYPE_MASK_CLASS) {
    InputType.TYPE_CLASS_PHONE -> true
    InputType.TYPE_CLASS_TEXT -> type and InputType.TYPE_MASK_VARIATION == InputType.TYPE_TEXT_VARIATION_POSTAL_ADDRESS
    else -> false
}

internal fun acceptsContactAutofill(type: Int, options: Int) =
    options and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING == 0 && contactField(type)

internal fun EditorInfo?.acceptsContactAutofill() = this != null && acceptsContactAutofill(inputType, imeOptions)

private const val MAX_CHOICES = 6

@RequiresApi(30)
internal fun contactRequest(context: Context): InlineSuggestionsRequest {
    val metrics = context.resources.displayMetrics
    fun dp(value: Int) = (value * metrics.density).roundToInt()
    val height = dp(40)
    val maxWidth = (metrics.widthPixels - dp(96)).coerceAtLeast(height)
    val style = InlineSuggestionUi.newStyleBuilder()
        .setChipStyle(ViewStyle.Builder().setBackground(Icon.createWithResource(context, R.drawable.autofill_chip))
            .setPadding(dp(12), 0, dp(12), 0).build())
        .setTitleStyle(TextViewStyle.Builder().setTextColor(Colors.FG)
            .setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f).build())
        .setSubtitleStyle(TextViewStyle.Builder().setTextColor(Colors.MUTED)
            .setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f).build())
        .build()
    val spec = InlinePresentationSpec.Builder(Size(height, height), Size(maxWidth, height))
        .setStyle(UiVersions.newStylesBuilder().addStyle(style).build()).build()
    return InlineSuggestionsRequest.Builder(listOf(spec)).setMaxSuggestionCount(MAX_CHOICES).build()
}

/** Inflation is asynchronous. Accept only the newest response in this
 * field, restoring provider order even when views arrive out of order. */
internal class AutofillRow<T : Any>(private val display: (List<T>) -> Unit) {
    private var revision = 0L

    fun clear() {
        revision++
        display(emptyList())
    }

    fun begin(count: Int): (Int, T?) -> Unit {
        clear()
        val current = revision
        val slots = MutableList<T?>(count) { null }
        return { index, item ->
            if (current == revision && item != null) {
                slots[index] = item
                display(slots.filterNotNull())
            }
        }
    }
}

@RequiresApi(30)
internal fun showContactSuggestions(
    service: KeysService, editor: EditorInfo?, response: InlineSuggestionsResponse, row: AutofillRow<View>,
) {
    val choices = response.inlineSuggestions.take(MAX_CHOICES)
    val ready = row.begin(choices.size)
    for ((index, suggestion) in choices.withIndex()) {
        try {
            suggestion.inflate(service, Size(WRAP_CONTENT, WRAP_CONTENT), service.mainExecutor) { view ->
                if (service.currentInputEditorInfo === editor && editor.acceptsContactAutofill()) ready(index, view)
            }
        } catch (_: RuntimeException) {
            // An expired provider view must not take down typing or other choices.
        }
    }
}
