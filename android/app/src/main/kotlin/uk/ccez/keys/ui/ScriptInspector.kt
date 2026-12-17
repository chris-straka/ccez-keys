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
import uk.ccez.keys.learn.highlightIntervalMs
import uk.ccez.keys.learn.arabicSound
import uk.ccez.keys.learn.hindiComparisons
import uk.ccez.keys.learn.hindiPartHint
import uk.ccez.keys.learn.hindiSound
import uk.ccez.keys.learn.inspectSpelling

/** One box per base letter, in reading order. A ligature such as لا can
 * share one box, leaving the second letter with zero advance. */
internal fun letterAt(boxes: List<Rect>, x: Float, rtl: Boolean): Int {
    if (!rtl) return boxes.indexOfFirst { x < it.right }.takeIf { it >= 0 } ?: boxes.lastIndex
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

/** Keep tracking the same finger across letter changes and late tashkeel. */
@Composable
private fun Modifier.followLetter(
    onTap: (Float) -> Unit, onHeld: () -> Unit, onBack: (() -> Unit)?, onPoint: (Float?) -> Unit,
): Modifier {
    val point by rememberUpdatedState(onPoint)
    val tap by rememberUpdatedState(onTap)
    val held by rememberUpdatedState(onHeld)
    val back by rememberUpdatedState(onBack)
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
                        val elapsedMs = change.uptimeMillis - down.uptimeMillis
                        if (cardSwipe(down.position, change.position, density, elapsedMs, size.width)) {
                            back?.invoke()
                        } else if (!moved) {
                            if (elapsedMs < viewConfiguration.longPressTimeoutMillis) tap(change.position.x)
                            else held()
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
internal class LetterHint(private val scope: CoroutineScope) {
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

private fun highlightedWord(text: String, range: IntRange?) = buildAnnotatedString {
    append(text)
    if (range != null && !range.isEmpty()) addStyle(SpanStyle(color = Peach), range.first, range.last + 1)
}

/** A single shaped run. Only the colour changes at the selected letter.
 * Keep the viewport in physical coordinates so glyph bounds and scroll
 * positions use the same origin, even when the card itself is RTL. */
@Composable
internal fun JoinedWord(
    text: String, modifier: Modifier, rtl: Boolean, onInspect: (() -> Unit)? = null,
    units: List<Piece> = emptyList(), index: Int = 0, select: (Int) -> Unit = {},
    hint: LetterHint? = null, onBack: (() -> Unit)? = null, hear: (Int) -> Unit = {}, onHeld: () -> Unit = {},
) {
    val range = units.getOrNull(index)?.span
    val annotated = remember(text, range) { highlightedWord(text, range) }
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
        BoxWithConstraints(modifier, contentAlignment = if (rtl) Alignment.CenterEnd else Alignment.CenterStart) {
            val measurer = rememberTextMeasurer()
            val width = constraints.maxWidth
            val base = if (units.isEmpty()) 26f else 56f
            val style = TextStyle(fontSize = base.sp, textDirection = if (rtl) TextDirection.Rtl else TextDirection.Ltr)
            val natural = measurer.measure(text, style, softWrap = false).size.width.coerceAtLeast(1)
            val size = (base * width / natural).coerceIn(if (units.isEmpty()) 22f else 28f, base)
            val scroll = rememberScrollState(if (rtl) Int.MAX_VALUE else 0)
            var layout by remember(text) { mutableStateOf<TextLayoutResult?>(null) }
            val boxes = remember(layout, units) {
                layout?.let { result ->
                    units.map { unit ->
                        // The short i in कि sits to the left of its consonant.
                        // The whole shaped cluster must be one hit target.
                        if (rtl) result.getBoundingBox(unit.span.first)
                        else result.getPathForRange(unit.span.first, unit.span.last + 1).getBounds()
                    }
                }.orEmpty()
            }
            var finger by remember { mutableStateOf<Float?>(null) }
            if (hint != null && hint.text.isNotEmpty()) HintBubble(hint.text, width)
            val name = units.getOrNull(index)?.let { if (rtl) it.meaning else it.reading }.orEmpty()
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
                if (boxes.isNotEmpty()) act(letterAt(boxes, x + scroll.value, rtl))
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
                else -> Modifier.followLetter(onTap = { pick(it, hear) }, onHeld = onHeld, onBack = onBack) { x ->
                    finger = x
                    if (x != null) pick(x)
                }.semantics {
                    if (index >= 0) {
                        stateDescription = "${index + 1} / ${units.size}"
                        onClick("Hear letter") { hear(index); true }
                    }
                    if (hint != null && name.isNotEmpty()) onLongClick(if (rtl) "Letter name" else "Reading") {
                        hint.show(name)
                        onHeld()
                        true
                    }
                    customActions = buildList {
                        if (index < units.lastIndex) add(CustomAccessibilityAction("Next letter") { select(index + 1); true })
                        if (index > 0) add(CustomAccessibilityAction("Previous letter") { select(index - 1); true })
                        if (onBack != null) add(CustomAccessibilityAction("Back to card") { onBack(); true })
                    }
                }
            }
            Text(
                annotated, color = Ink, style = style.copy(fontSize = size.sp), maxLines = 1, softWrap = false,
                modifier = taps.horizontalScroll(scroll, enabled = units.isEmpty() && scroll.maxValue > 0), onTextLayout = { layout = it },
            )
        }
    }
}

@Composable
internal fun ColumnScope.ScriptInspector(
    lang: String, word: String, units: List<Piece>, strip: Strip, close: () -> Unit,
) {
    val rtl = lang == "ar"
    val text = remember(lang, word) { inspectSpelling(lang, word) }
    // Playback has its own highlight. A new selection takes over immediately,
    // even if a previous request is still waiting for the voice.
    var selected by remember { mutableIntStateOf(0) }
    var comparison by remember { mutableStateOf(emptyList<Piece>()) }
    var playback by remember { mutableStateOf<SpeechPlayback?>(null) }
    var spoken by remember(playback) { mutableIntStateOf(-1) }
    LaunchedEffect(playback, units.size) {
        playback?.durationMs?.collectLatest { duration ->
            spoken = -1
            if (duration == null) return@collectLatest
            val interval = highlightIntervalMs(duration, units.size)
            for (i in units.indices) {
                spoken = i
                if (i < units.lastIndex) delay(interval)
            }
        }
    }
    fun select(i: Int) {
        playback = null
        comparison = emptyList()
        selected = i
    }
    fun hear(i: Int) {
        select(i)
        val sound = if (rtl) arabicSound(units, i) else hindiSound(units, i)
        strip.pronounce(sound, lang, Speech.Letter)
    }
    val scope = rememberCoroutineScope()
    val hint = remember(selected) { LetterHint(scope) }
    val play = {
        select(-1)
        val signal = SpeechPlayback()
        playback = signal
        strip.pronounce(word, lang, Speech.Button, signal)
    }
    val letter = units.getOrNull(selected)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        if (rtl) WordAudio(play = play)
        JoinedWord(text, Modifier.weight(1f), rtl, units = units, index = if (selected >= 0) selected else spoken,
            select = ::select, hint = hint, onBack = close, hear = ::hear, onHeld = {
                // Single letters have no separate parts row to hold.
                if (!rtl && letter != null) letter.parts.singleOrNull()?.let { comparison = hindiComparisons(letter, it) }
            })
        if (!rtl) WordAudio(play = play)
    }
    if (letter == null) return
    if (rtl) ArabicForms(letter, hint)
    else HindiParts(letter, hint, comparison, compare = { comparison = it }) {
        strip.pronounce(it, lang, if (comparison.isEmpty()) Speech.Letter else Speech.Comparison)
    }
}

@Composable
private fun ColumnScope.HindiParts(
    unit: Piece, hint: LetterHint, comparison: List<Piece>, compare: (List<Piece>) -> Unit, hear: (String) -> Unit,
) {
    val comparing = comparison.isNotEmpty()
    val parts = comparison.ifEmpty { unit.parts }
    if (parts.size < 2) return
    var chosen by remember(unit, comparison) { mutableIntStateOf(0) }
    BoxWithConstraints(Modifier.fillMaxWidth().weight(1f, fill = false).verticalScroll(rememberScrollState())) {
        val columns = (maxWidth / 76.dp).toInt().coerceAtLeast(1)
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            parts.chunked(columns).forEachIndexed { row, blocks ->
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    blocks.forEachIndexed { col, part ->
                        if (!comparing && col > 0) Text("+", color = Secondary, fontSize = 17.sp)
                        val i = row * columns + col
                        val active = comparing && chosen == i
                        val mark = part.glyph.startsWith("◌")
                        val tiles = when {
                            active -> Modifier.background(Highlight).semantics { selected = true }
                            mark -> Modifier.border(1.dp, Peach.copy(alpha = .4f), Tile)
                            else -> Modifier.background(Well)
                        }
                        val label = if (comparing) part.reading else hindiPartHint(part)
                        val alternatives = remember(unit, part, comparing) {
                            if (comparing) emptyList() else hindiComparisons(unit, part)
                        }
                        Box(
                            Modifier.weight(1f).heightIn(min = 62.dp).clip(Tile).then(tiles)
                                .explain(hint, label, tapLabel = "Hear sound", onTap = {
                                    if (comparing) chosen = i
                                    hear(part.say)
                                }, onCompare = if (alternatives.isEmpty()) null else ({ compare(alternatives) })),
                            contentAlignment = Alignment.Center,
                        ) {
                            val color = if (mark || (active && part.span.isEmpty())) Peach else Ink
                            Text(highlightedWord(part.glyph, part.span), color = color, fontSize = 30.sp)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ColumnScope.ArabicForms(letter: Piece, hint: LetterHint) {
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

private fun Modifier.explain(
    hint: LetterHint, name: String, tapLabel: String? = null,
    onTap: (() -> Unit)? = null, onCompare: (() -> Unit)? = null,
): Modifier {
    if (name.isEmpty()) return this
    return semantics {
        if (onTap != null) {
            contentDescription = name
            role = Role.Button
            onClick(tapLabel) { onTap(); true }
        }
        onLongClick(if (onCompare != null) "Compare" else "Name") { hint.show(name); onCompare?.invoke(); true }
    }.pointerInput(hint, name, onCompare != null) {
        var held = false
        detectTapGestures(
            onPress = {
                held = false
                try { if (tryAwaitRelease() && held) onCompare?.invoke() } finally { hint.release() }
            },
            onLongPress = { held = true; hint.show(name, held = true) },
            onTap = { onTap?.invoke() },
        )
    }
}

@Composable
private fun RowScope.FormTile(form: Piece, used: Boolean, name: String, hint: LetterHint) {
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
private fun MarkButtons(marks: List<Piece>, hint: LetterHint, modifier: Modifier) {
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        for (mark in marks) {
            Box(
                Modifier.size(46.dp, 62.dp).clip(Tile).border(1.dp, Peach.copy(alpha = .4f), Tile)
                    .explain(hint, mark.meaning, "Show sound", onTap = { hint.show(mark.reading) }),
                contentAlignment = Alignment.Center,
            ) {
                Text(mark.glyph, color = Peach, fontSize = 30.sp)
            }
        }
    }
}
