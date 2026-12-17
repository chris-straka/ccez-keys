package uk.ccez.keys.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import uk.ccez.keys.learn.Piece
import uk.ccez.keys.learn.arabicSpelling

/** A single shaped run. Only the colour changes at the selected letter.
 * Keep the viewport in physical coordinates so glyph bounds and scroll
 * positions use the same origin, even when the card itself is RTL. */
@Composable
internal fun ArabicWord(
    word: String, modifier: Modifier, onInspect: (() -> Unit)? = null,
    units: List<Piece> = emptyList(), index: Int = 0, select: (Int) -> Unit = {},
) {
    val text = remember(word) { arabicSpelling(word) }
    val range = units.getOrNull(index)?.span
    val annotated = remember(text, range) {
        buildAnnotatedString {
            append(text)
            if (range != null) addStyle(SpanStyle(color = Peach), range.first, range.last + 1)
        }
    }
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
        BoxWithConstraints(modifier, contentAlignment = Alignment.CenterEnd) {
            val measurer = rememberTextMeasurer()
            val width = constraints.maxWidth
            val base = if (units.isEmpty()) 26f else 32f
            val style = TextStyle(fontSize = base.sp, textDirection = TextDirection.Rtl)
            val natural = measurer.measure(text, style, softWrap = false).size.width.coerceAtLeast(1)
            val size = (base * width / natural).coerceIn(22f, base)
            val scroll = rememberScrollState(Int.MAX_VALUE)
            var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
            LaunchedEffect(range, width, layout) {
                val bounds = layout?.getBoundingBox(range?.first ?: return@LaunchedEffect) ?: return@LaunchedEffect
                if (bounds.left < scroll.value || bounds.right > scroll.value + width) {
                    scroll.animateScrollTo((bounds.center.x - width / 2).toInt().coerceAtLeast(0))
                }
            }
            val taps = when {
                onInspect != null -> Modifier.combinedClickable(onClick = onInspect, onLongClick = onInspect, onLongClickLabel = "Inspect")
                range == null -> Modifier
                else -> Modifier.pointerInput(units) {
                    detectTapGestures { point ->
                        val result = layout ?: return@detectTapGestures
                        units.indices.minByOrNull { i ->
                            kotlin.math.abs(result.getBoundingBox(units[i].span.first).center.x - point.x)
                        }?.let(select)
                    }
                }
            }
            Text(
                annotated, color = Ink, style = style.copy(fontSize = size.sp), maxLines = 1, softWrap = false,
                modifier = Modifier.horizontalScroll(scroll).then(taps), onTextLayout = { layout = it },
            )
        }
    }
}

@Composable
internal fun ColumnScope.ArabicInspector(
    word: String, units: List<Piece>, index: Int, select: (Int) -> Unit, speak: (String) -> Unit, close: () -> Unit,
) {
    val letter = units[index]
    var mark by remember(index) { mutableStateOf<Piece?>(null) }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        WordAudio(selection = { speak((mark ?: letter).say) }) { speak(word) }
        ArabicWord(word, Modifier.weight(1f), units = units, index = index, select = select)
        CardAction(Icons.backRtl, "Back to card", tap = close)
    }
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
        if (units.size > 1) {
            for (delta in listOf(1, -1)) {
                val enabled = index + delta in units.indices
                Box(
                    Modifier.size(44.dp).clip(Tile).background(Well)
                        .clickable(enabled = enabled, role = Role.Button) { select(index + delta) },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(if (delta > 0) Icons.next else Icons.previous, if (delta > 0) "Next letter" else "Previous letter",
                        tint = if (enabled) Ink else Secondary.copy(alpha = .4f), modifier = Modifier.size(19.dp))
                }
            }
        }
        val detail = mark ?: letter
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.End)) {
            Text(detail.reading, color = Peach, fontSize = 16.sp, modifier = Modifier.alignByBaseline())
            Text(detail.meaning, color = Ink, fontSize = 21.sp, modifier = Modifier.alignByBaseline())
        }
    }
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
        Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                for (form in letter.forms) {
                    val used = form.note == letter.note
                    Column(
                        Modifier.weight(1f).clip(Tile).background(if (used) Highlight else Well)
                            .semantics { selected = used }.heightIn(min = 62.dp).padding(vertical = 4.dp),
                        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
                    ) {
                        Text(form.glyph, color = if (used) Peach else Ink, fontSize = 22.sp)
                        Text(form.note, color = if (used) Peach else Secondary, fontSize = 12.sp)
                    }
                }
            }
            if (letter.parts.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                for (vowel in letter.parts) {
                    Text("${vowel.glyph}  ${vowel.reading}", color = if (mark == vowel) Peach else Ink, fontSize = 16.sp,
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f).clip(Tile).background(Well).clickable {
                            mark = if (mark == vowel) null else vowel
                        }.padding(8.dp))
                }
            }
        }
    }
}
