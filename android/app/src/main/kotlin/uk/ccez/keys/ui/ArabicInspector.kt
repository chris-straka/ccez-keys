package uk.ccez.keys.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uk.ccez.keys.learn.Piece
import uk.ccez.keys.learn.arabicSpelling

/** One box per base letter, in reading order. A ligature such as لا can
 * share one box, leaving the second letter with zero advance. */
internal fun arabicLetterAt(boxes: List<Rect>, x: Float): Int {
    var i = 0
    while (i < boxes.lastIndex) {
        val box = boxes[i]
        var end = i + 1
        while (end < boxes.size && (boxes[end].width == 0f || boxes[end] == box)) end++
        if (x >= box.left || end == boxes.size) {
            val fraction = (box.right - x) / box.width.coerceAtLeast(1f)
            return i + (fraction * (end - i)).toInt().coerceIn(0, end - i - 1)
        }
        i = end
    }
    return i
}

/** Consume the gesture before the surrounding card can treat it as a
 * swipe to dismiss. Keep the pointer across a late tashkeel update. */
@Composable
private fun Modifier.followLetter(onPoint: (Float?) -> Unit): Modifier {
    val point by rememberUpdatedState(onPoint)
    return pointerInput(Unit) {
        awaitEachGesture {
            val down = awaitFirstDown(pass = PointerEventPass.Initial)
            down.consume()
            try {
                point(down.position.x)
                while (true) {
                    val change = awaitPointerEvent(PointerEventPass.Initial).changes.firstOrNull { it.id == down.id } ?: break
                    change.consume()
                    point(change.position.x)
                    if (!change.pressed) break
                }
            } finally {
                point(null)
            }
        }
    }
}

/** A single shaped run. Only the colour changes at the selected letter.
 * Keep the viewport in physical coordinates so glyph bounds and scroll
 * positions use the same origin, even when the card itself is RTL. */
@Composable
internal fun ArabicWord(
    word: String, modifier: Modifier, onInspect: (() -> Unit)? = null,
    units: List<Piece> = emptyList(), index: Int = 0, select: (Int) -> Unit = {},
    onLetterHold: (() -> Unit)? = null,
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
            val base = if (units.isEmpty()) 26f else 56f
            val style = TextStyle(fontSize = base.sp, textDirection = TextDirection.Rtl)
            val natural = measurer.measure(text, style, softWrap = false).size.width.coerceAtLeast(1)
            val size = (base * width / natural).coerceIn(if (units.isEmpty()) 22f else 28f, base)
            val scroll = rememberScrollState(Int.MAX_VALUE)
            var layout by remember(text) { mutableStateOf<TextLayoutResult?>(null) }
            val boxes = remember(layout, units) {
                layout?.let { result -> units.map { result.getBoundingBox(it.span.first) } }.orEmpty()
            }
            var finger by remember { mutableStateOf<Float?>(null) }
            val holdNow by rememberUpdatedState(onLetterHold)
            val timeout = LocalViewConfiguration.current.longPressTimeoutMillis
            // A slide can settle into a hold. Restart the timer on each new
            // letter, including when a wide word pans beneath the thumb.
            LaunchedEffect(index, finger != null) {
                if (finger != null) {
                    delay(timeout)
                    holdNow?.invoke()
                }
            }
            fun pick(x: Float) {
                if (boxes.isNotEmpty()) select(arabicLetterAt(boxes, x + scroll.value))
            }
            // A word wider than the viewport pans while the thumb stays
            // near an edge. A quick tap still selects just that letter.
            val edge = with(LocalDensity.current) { 18.dp.toPx() }
            val pan = when {
                finger == null || scroll.maxValue == 0 -> 0
                finger!! < edge -> -1
                finger!! > width - edge -> 1
                else -> 0
            }
            val pickNow by rememberUpdatedState(::pick)
            LaunchedEffect(pan) {
                if (pan == 0) return@LaunchedEffect
                delay(220)
                while (scroll.scrollBy(pan * edge / 5) != 0f) {
                    pickNow(finger ?: break)
                    delay(32)
                }
            }
            LaunchedEffect(range, width, boxes, finger != null) {
                if (finger != null) return@LaunchedEffect
                val bounds = boxes.getOrNull(index) ?: return@LaunchedEffect
                if (bounds.left < scroll.value || bounds.right > scroll.value + width) {
                    scroll.animateScrollTo((bounds.center.x - width / 2).toInt().coerceAtLeast(0))
                }
            }
            val taps = when {
                onInspect != null -> Modifier.combinedClickable(onClick = onInspect, onLongClick = onInspect, onLongClickLabel = "Inspect")
                range == null -> Modifier
                else -> Modifier.followLetter { x ->
                    finger = x
                    if (x != null) pick(x)
                }.semantics {
                    stateDescription = "${index + 1} / ${units.size}"
                    if (onLetterHold != null) onLongClick("Letter name") { onLetterHold(); true }
                    customActions = buildList {
                        if (index < units.lastIndex) add(CustomAccessibilityAction("Next letter") { select(index + 1); true })
                        if (index > 0) add(CustomAccessibilityAction("Previous letter") { select(index - 1); true })
                    }
                }
            }
            Text(
                annotated, color = Ink, style = style.copy(fontSize = size.sp), maxLines = 1, softWrap = false,
                modifier = taps.horizontalScroll(scroll, enabled = units.isEmpty()), onTextLayout = { layout = it },
            )
        }
    }
}

@Composable
internal fun ColumnScope.ArabicInspector(
    word: String, units: List<Piece>, index: Int, select: (Int) -> Unit, speak: (String) -> Unit, close: () -> Unit,
) {
    val letter = units[index]
    val scope = rememberCoroutineScope()
    var dismiss by remember { mutableStateOf<Job?>(null) }
    var hint by remember(index) { mutableStateOf("") }
    fun reveal(value: String) {
        dismiss?.cancel()
        hint = value
        dismiss = scope.launch {
            delay(2500)
            hint = ""
        }
    }
    val showName: (() -> Unit)? = if (letter.meaning.isEmpty()) null else ({ reveal(letter.meaning) })
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        WordAudio { speak(word) }
        ArabicWord(word, Modifier.weight(1f), units = units, index = index, select = select, onLetterHold = showName)
        CardAction(Icons.backRtl, "Back to card", tap = close)
    }
    Column(Modifier.fillMaxWidth().weight(1f, fill = false), horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp)) {
        // Keep the hint visible even if a narrow keyboard has to scroll the tiles.
        CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
            BoxWithConstraints(Modifier.fillMaxWidth().weight(1f, fill = false).verticalScroll(rememberScrollState())) {
                val formWidth = with(LocalDensity.current) { 44.sp.toDp().coerceAtLeast(48.dp) }
                val formsWidth = (formWidth + 5.dp) * letter.forms.size
                val stacked = formsWidth + 51.dp * letter.parts.size + 6.dp > maxWidth
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                        for (form in letter.forms) FormTile(form, form.note == letter.note, showName)
                        if (!stacked && letter.parts.isNotEmpty()) MarkButtons(letter.parts, ::reveal, Modifier.padding(start = 6.dp))
                    }
                    if (stacked && letter.parts.isNotEmpty()) MarkButtons(letter.parts, ::reveal, Modifier.align(Alignment.CenterHorizontally))
                }
            }
        }
        if (hint.isNotEmpty()) Text(hint, color = Peach, fontSize = 18.sp,
            modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
    }
}

@Composable
private fun RowScope.FormTile(form: Piece, used: Boolean, showName: (() -> Unit)?) {
    val currentName by rememberUpdatedState(showName)
    val hold = if (showName == null) Modifier else Modifier
        .pointerInput(form.glyph) { detectTapGestures(onLongPress = { currentName?.invoke() }) }
        .semantics { onLongClick("Letter name") { showName(); true } }
    Column(
        Modifier.weight(1f).clip(Tile).background(if (used) Highlight else Well).then(hold)
            .semantics { selected = used }.heightIn(min = 62.dp).padding(vertical = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
    ) {
        Text(form.glyph, color = if (used) Peach else Ink, fontSize = 22.sp)
        Text(form.note, color = if (used) Peach else Secondary, fontSize = 12.sp)
    }
}

@Composable
private fun MarkButtons(marks: List<Piece>, reveal: (String) -> Unit, modifier: Modifier) {
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        for (mark in marks) {
            Box(
                Modifier.size(46.dp, 62.dp).clip(Tile).border(1.dp, Peach.copy(alpha = .4f), Tile)
                    .semantics { contentDescription = mark.meaning }
                    .combinedClickable(role = Role.Button,
                        onClickLabel = "Show sound", onClick = { reveal(mark.reading) },
                        onLongClickLabel = "Mark name", onLongClick = { reveal(mark.meaning) }),
                contentAlignment = Alignment.Center,
            ) {
                Text(mark.glyph, color = Peach, fontSize = 30.sp)
            }
        }
    }
}
