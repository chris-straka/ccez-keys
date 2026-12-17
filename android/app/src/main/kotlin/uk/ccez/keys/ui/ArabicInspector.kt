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
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.role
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
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import uk.ccez.keys.learn.Piece
import uk.ccez.keys.learn.Speech
import uk.ccez.keys.learn.SpeechPlayback
import uk.ccez.keys.learn.Strip
import uk.ccez.keys.learn.arabicLetterMs
import uk.ccez.keys.learn.arabicSound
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

/** A slide over the word selects letters. Only swipes starting outside
 * it can go back to the card. Keep the pointer across a late tashkeel update. */
@Composable
private fun Modifier.followLetter(onTap: (Float) -> Unit, onPoint: (Float?) -> Unit): Modifier {
    val point by rememberUpdatedState(onPoint)
    val tap by rememberUpdatedState(onTap)
    return pointerInput(Unit) {
        awaitEachGesture {
            val down = awaitFirstDown(pass = PointerEventPass.Initial)
            down.consume()
            var moved = false
            try {
                point(down.position.x)
                while (true) {
                    val change = awaitPointerEvent(PointerEventPass.Initial).changes.firstOrNull { it.id == down.id } ?: break
                    if (change.isConsumed) break
                    change.consume()
                    if ((change.position - down.position).getDistance() > viewConfiguration.touchSlop) moved = true
                    point(change.position.x)
                    if (!change.pressed) {
                        if (!moved && change.uptimeMillis - down.uptimeMillis < viewConfiguration.longPressTimeoutMillis) {
                            tap(change.position.x)
                        }
                        break
                    }
                }
            } finally {
                point(null)
            }
        }
    }
}

/** A tap gives a brief reading. A held name lasts only for that press. */
internal class ArabicHint(private val scope: CoroutineScope) {
    var text by mutableStateOf("")
        private set
    private var hide: Job? = null

    fun show(value: String, held: Boolean = false) {
        hide?.cancel()
        text = value
        hide = if (held) null else scope.launch {
            delay(1800)
            text = ""
        }
    }

    fun release() {
        if (hide == null) text = ""
    }
}

@Composable
private fun HintBubble(text: String, width: Int) {
    val margin = with(LocalDensity.current) { 12.dp.roundToPx() }
    Popup(
        popupPositionProvider = remember(width, margin) { AboveThumb(width / 2, margin) },
        properties = PopupProperties(focusable = false, clippingEnabled = false, dismissOnClickOutside = false),
    ) {
        Text(text, color = Peach, fontSize = 22.sp, maxLines = 1,
            modifier = Modifier.clip(Tile).background(Well).padding(horizontal = 14.dp, vertical = 3.dp)
                .semantics { liveRegion = LiveRegionMode.Polite })
    }
}

/** A single shaped run. Only the colour changes at the selected letter.
 * Keep the viewport in physical coordinates so glyph bounds and scroll
 * positions use the same origin, even when the card itself is RTL. */
@Composable
internal fun ArabicWord(
    word: String, modifier: Modifier, onInspect: (() -> Unit)? = null,
    units: List<Piece> = emptyList(), index: Int = 0, select: (Int) -> Unit = {},
    hint: ArabicHint? = null, onBack: (() -> Unit)? = null, hear: (Int) -> Unit = {},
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
            if (hint != null && hint.text.isNotEmpty()) HintBubble(hint.text, width)
            val name = units.getOrNull(index)?.meaning.orEmpty()
            val timeout = LocalViewConfiguration.current.longPressTimeoutMillis
            // A slide can settle into a hold. Restart the timer on each new
            // letter, including when a wide word pans beneath the thumb.
            LaunchedEffect(hint, finger != null) {
                if (finger == null || hint == null || name.isEmpty()) return@LaunchedEffect
                delay(timeout)
                hint.show(name, held = true)
                try { awaitCancellation() } finally { hint.release() }
            }
            fun pick(x: Float, act: (Int) -> Unit = select) {
                if (boxes.isNotEmpty()) act(arabicLetterAt(boxes, x + scroll.value))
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
            val pickNow by rememberUpdatedState { x: Float -> pick(x) }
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
                units.isEmpty() -> Modifier
                else -> Modifier.followLetter(onTap = { pick(it, hear) }) { x ->
                    finger = x
                    if (x != null) pick(x)
                }.semantics {
                    if (index >= 0) {
                        stateDescription = "${index + 1} / ${units.size}"
                        onClick("Hear letter") { hear(index); true }
                    }
                    if (hint != null && name.isNotEmpty()) onLongClick("Letter name") { hint.show(name); true }
                    customActions = buildList {
                        if (index < units.lastIndex) add(CustomAccessibilityAction("Next letter") { select(index + 1); true })
                        if (index > 0) add(CustomAccessibilityAction("Previous letter") { select(index - 1); true })
                        if (onBack != null) add(CustomAccessibilityAction("Back to card") { onBack(); true })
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
    word: String, units: List<Piece>, strip: Strip, close: () -> Unit,
) {
    // Playback has its own highlight. A new selection takes over immediately,
    // even if a previous request is still waiting for the voice.
    var selected by remember { mutableIntStateOf(0) }
    var playback by remember { mutableStateOf<SpeechPlayback?>(null) }
    var spoken by remember(playback) { mutableIntStateOf(-1) }
    LaunchedEffect(playback, units.size) {
        playback?.durationMs?.collectLatest { duration ->
            spoken = -1
            if (duration == null) return@collectLatest
            val interval = arabicLetterMs(duration, units.size)
            for (i in units.indices) {
                spoken = i
                if (i < units.lastIndex) delay(interval)
            }
        }
    }
    fun select(i: Int) {
        playback = null
        selected = i
    }
    fun hear(i: Int) {
        select(i)
        strip.pronounce(arabicSound(units, i), "ar", Speech.Letter)
    }
    val scope = rememberCoroutineScope()
    val hint = remember(selected) { ArabicHint(scope) }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        WordAudio {
            selected = -1
            val signal = SpeechPlayback()
            playback = signal
            strip.pronounce(word, "ar", Speech.Button, signal)
        }
        ArabicWord(word, Modifier.weight(1f), units = units, index = if (selected >= 0) selected else spoken,
            select = ::select, hint = hint, onBack = close, hear = ::hear)
    }
    val letter = units.getOrNull(selected) ?: return
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
        BoxWithConstraints(Modifier.fillMaxWidth().weight(1f, fill = false).verticalScroll(rememberScrollState())) {
            val formWidth = with(LocalDensity.current) { 44.sp.toDp().coerceAtLeast(48.dp) }
            val formsWidth = (formWidth + 5.dp) * letter.forms.size
            val stacked = formsWidth + 51.dp * letter.parts.size + 6.dp > maxWidth
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                    for (form in letter.forms) FormTile(form, form.note == letter.note, letter.meaning, hint)
                    if (!stacked && letter.parts.isNotEmpty()) MarkButtons(letter.parts, hint, Modifier.padding(start = 6.dp))
                }
                if (stacked && letter.parts.isNotEmpty()) MarkButtons(letter.parts, hint, Modifier.align(Alignment.CenterHorizontally))
            }
        }
    }
}

private fun Modifier.explain(hint: ArabicHint, name: String, sound: String? = null): Modifier {
    if (name.isEmpty()) return this
    return semantics {
        if (sound != null) {
            contentDescription = name
            role = Role.Button
            onClick("Show sound") { hint.show(sound); true }
        }
        onLongClick(if (sound == null) "Letter name" else "Mark name") { hint.show(name); true }
    }.pointerInput(hint, name, sound) {
        detectTapGestures(
            onPress = { try { tryAwaitRelease() } finally { hint.release() } },
            onLongPress = { hint.show(name, held = true) },
            onTap = { if (sound != null) hint.show(sound) },
        )
    }
}

@Composable
private fun RowScope.FormTile(form: Piece, used: Boolean, name: String, hint: ArabicHint) {
    Column(
        Modifier.weight(1f).clip(Tile).background(if (used) Highlight else Well).explain(hint, name)
            .semantics { selected = used }.heightIn(min = 62.dp).padding(vertical = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
    ) {
        Text(form.glyph, color = if (used) Peach else Ink, fontSize = 22.sp)
        Text(form.note, color = if (used) Peach else Secondary, fontSize = 12.sp)
    }
}

@Composable
private fun MarkButtons(marks: List<Piece>, hint: ArabicHint, modifier: Modifier) {
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        for (mark in marks) {
            Box(
                Modifier.size(46.dp, 62.dp).clip(Tile).border(1.dp, Peach.copy(alpha = .4f), Tile)
                    .explain(hint, mark.meaning, mark.reading),
                contentAlignment = Alignment.Center,
            ) {
                Text(mark.glyph, color = Peach, fontSize = 30.sp)
            }
        }
    }
}
