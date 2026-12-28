package uk.ccez.keys.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import uk.ccez.keys.App
import uk.ccez.keys.Colors
import uk.ccez.keys.KeyboardView
import uk.ccez.keys.Popup
import uk.ccez.keys.Shift
import uk.ccez.keys.Typist
import uk.ccez.keys.core.Key
import uk.ccez.keys.core.KeyKind
import uk.ccez.keys.core.Page
import uk.ccez.keys.learn.SpokenChoice
import uk.ccez.keys.shown

/** A separate canvas keeps every tap, including Enter and Delete, out of the app's editor. */
@Composable
internal fun WordReplacement(
    typist: Typist, lang: String, target: SpokenChoice, status: String, listening: Boolean, onBack: () -> Unit,
) {
    var replacement by remember(target) { mutableStateOf("") }
    fun apply() {
        if (replacement.isNotBlank()) typist.voice.replaceWord(target, replacement)
    }
    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        Row(Modifier.fillMaxWidth().height(46.dp).padding(horizontal = 10.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
            Text("Back", color = Colors.fg, fontWeight = FontWeight.Medium,
                modifier = Modifier.clickable(role = Role.Button, onClick = onBack).padding(10.dp))
            Text(if (listening) "●  $status" else status, fontSize = 14.sp, color = if (listening) Colors.accent else Colors.muted)
            Text("Apply", color = if (replacement.isBlank()) Colors.dim else Colors.accent, fontWeight = FontWeight.SemiBold,
                modifier = Modifier.clickable(enabled = replacement.isNotBlank(), role = Role.Button) { apply() }.padding(10.dp))
        }
        Row(Modifier.fillMaxWidth().height(36.dp).padding(horizontal = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(target.word + " →", color = Colors.muted, fontSize = 15.sp, textAlign = TextAlign.End,
                modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(replacement + "│", color = Colors.fg, fontSize = 18.sp, modifier = Modifier.weight(1f),
                maxLines = 1, overflow = TextOverflow.StartEllipsis)
        }
        AndroidView(modifier = Modifier.fillMaxWidth(), factory = { context ->
            val listener = object : KeyboardView.Listener {
                lateinit var keyboard: KeyboardView
                var page = Page.LETTERS
                fun show(next: Page) {
                    page = next
                    keyboard.shift = Shift.OFF
                    keyboard.layout = Typist.withoutFace(App.instance.engine.layout(lang, next), true)
                }
                fun erase() {
                    if (replacement.isNotEmpty()) replacement = replacement.dropLast(
                        Character.charCount(replacement.codePointBefore(replacement.length)))
                }
                override fun onKey(key: Key) {
                    when (key.kind) {
                        KeyKind.CHAR -> {
                            val shifted = keyboard.shift != Shift.OFF && key.alt.isNotEmpty()
                            onChoice(if (shifted) key.alt else shown(key.text, keyboard.shift, page == Page.LETTERS))
                        }
                        KeyKind.SHIFT -> keyboard.shift = if (keyboard.shift == Shift.OFF) Shift.ONCE else Shift.OFF
                        KeyKind.SPACE -> onChoice(" ")
                        KeyKind.BACKSPACE -> erase()
                        KeyKind.SYMBOLS -> show(Page.SYMBOLS)
                        KeyKind.MORE -> show(Page.SYMBOLS_MORE)
                        KeyKind.LETTERS -> show(Page.LETTERS)
                        KeyKind.ENTER -> apply()
                        KeyKind.FACE -> Unit
                    }
                }
                override fun onChoice(text: String) { replacement += text; keyboard.shift = Shift.OFF }
                override fun onPress(key: Key) = typist.onPress(key)
                override fun onPopup(popup: Popup?) = typist.onPopup(popup)
                override fun onRepeat(key: Key, heldMs: Long) = erase()
                override fun onSpaceSwipe(step: Int) = Unit
                override fun onLanguage(code: String) = Unit
                override fun onHoldSymbols() = Unit
                override fun onSwipe(path: String) = Unit
            }
            KeyboardView(context, listener).also {
                listener.keyboard = it
                it.language = lang
                it.scale = typist.view.scale
                it.spaceLabel = Langs.of(context, lang)?.own ?: lang
                listener.show(Page.LETTERS)
            }
        })
    }
}
