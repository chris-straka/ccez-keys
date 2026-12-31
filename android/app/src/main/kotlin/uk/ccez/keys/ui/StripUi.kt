package uk.ccez.keys.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.animation.togetherWith
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import uk.ccez.keys.learn.AskState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.asComposeRenderEffect
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.window.PopupProperties
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import uk.ccez.keys.Colors
import uk.ccez.keys.Typist
import uk.ccez.keys.UiState
import uk.ccez.keys.core.StripWord
import uk.ccez.keys.core.WordStatus
import uk.ccez.keys.learn.StripView
import uk.ccez.keys.learn.reading

private val RTL = setOf("ar", "fa", "he", "ur")
private val STRIP_BG = Color(0xFF181818)

/**
 * The learning strip: the flag on the left (hold: put this translation in
 * instead of what was typed), the words (tap: card; drag sideways: the
 * line scrolls). Swipe up: the next language; down: the one before.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun StripRow(latest: StripView, typist: Typist) {
    val current by rememberUpdatedState(latest)
    var held by remember { mutableStateOf<StripView?>(null) }
    var thumbX by remember { mutableIntStateOf(0) }
    var bubble by remember { mutableStateOf<Reading?>(null) }
    val s = held ?: latest
    Row(
        Modifier.fillMaxSize().background(STRIP_BG)
            .pointerInput(Unit) {
                // Observe without consuming. Keep the hit targets steady through a
                // download or refinement, including until the child's tap runs.
                awaitEachGesture {
                    thumbX = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial).position.x.toInt()
                    held = current
                    try {
                        do {
                            val event = awaitPointerEvent(PointerEventPass.Final)
                        } while (event.changes.any { it.pressed })
                    } finally {
                        bubble = null
                        held = null
                    }
                }
            }
            .pointerInput(s.lang, s.source) {
                // Far enough that a sideways drag along the line doesn't change it by accident.
                val far = 36.dp.toPx()
                var drag = 0f
                detectVerticalDragGestures(
                    // Up: the next language on the owner's list; down: the one before.
                    onDragEnd = {
                        if (drag < -far) typist.strip.step(1, s) else if (drag > far) typist.strip.step(-1, s)
                        drag = 0f
                    },
                    onDragCancel = { drag = 0f },
                ) { change, d -> change.consume(); drag += d }
            }
            .padding(start = 6.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // A new language slides in the way it was swiped; the AI's wording
        // fades in over ML Kit's. Typing updates the line in place.
        androidx.compose.animation.AnimatedContent(
            targetState = s,
            contentKey = { it.lang to it.refined },
            transitionSpec = {
                val ease = androidx.compose.animation.core.FastOutSlowInEasing
                if (initialState.lang != targetState.lang) {
                    val dir = targetState.moved
                    (androidx.compose.animation.slideInVertically(androidx.compose.animation.core.tween(170, easing = ease)) { h -> dir * h / 2 } +
                        androidx.compose.animation.fadeIn(androidx.compose.animation.core.tween(150, delayMillis = 20)))
                        .togetherWith(
                            androidx.compose.animation.slideOutVertically(androidx.compose.animation.core.tween(170, easing = ease)) { h -> -dir * h / 2 } +
                                androidx.compose.animation.fadeOut(androidx.compose.animation.core.tween(110)),
                        )
                } else {
                    androidx.compose.animation.fadeIn(androidx.compose.animation.core.tween(320, easing = ease))
                        .togetherWith(androidx.compose.animation.fadeOut(androidx.compose.animation.core.tween(200)))
                }.using(androidx.compose.animation.SizeTransform(clip = true))
            },
            modifier = Modifier.weight(1f),
            label = "strip",
        ) { v ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                StripLine(v, typist) { lang, word ->
                    typist.strip.hearPreview(lang, word.text)
                    if (held != null && (lang == "ja" || lang == "zh")) {
                        val reading = word.reading(lang)
                        if (reading.isNotBlank()) bubble = Reading(word.text, reading)
                    }
                }
            }
        }
        // The AI at work (a slow violet blink) or its wording in place (✦), in a
        // slot always there: appearing, they pushed the words (owner, 2026-11-08).
        Box(Modifier.size(30.dp).clip(RoundedCornerShape(15.dp)).let { m ->
            // Tap: ask the AI about this wording. Hold: this app's wording polite or casual.
            if (s.refined) m.combinedClickable(onClick = { typist.openAsk("${s.source} → ${s.text}") }, onLongClick = { typist.flipRegister() }) else m
        }, contentAlignment = Alignment.Center) {
            if (s.pending) {
                // Compose suspends the pulse when system animations are disabled.
                val pulse by rememberInfiniteTransition(label = "Refining").animateFloat(
                    initialValue = 0.3f, targetValue = 1f,
                    animationSpec = infiniteRepeatable(tween(550), RepeatMode.Reverse),
                    label = "Opacity",
                )
                Box(Modifier.size(6.dp).graphicsLayer { alpha = pulse }.clip(RoundedCornerShape(3.dp)).background(VIOLET))
            } else if (s.refined) {
                Icon(Icons.spark, "Ask the AI", tint = if (typist.polite()) VIOLET else VIOLET.copy(alpha = 0.6f), modifier = Modifier.size(13.dp))
            }
        }
        // No speaker here: the cards have one (owner, 2026-11-08).
    }
    bubble?.let { ReadingBubble(it, thumbX) }
}

private data class Reading(val word: String, val pronunciation: String)

/** Anchor to the initial touch, including on a scrolled row. The IME starts
 * at the strip, so the bubble must be allowed above the window's top edge. */
internal class AboveThumb(private val thumbX: Int, private val margin: Int) : PopupPositionProvider {
    override fun calculatePosition(
        anchorBounds: IntRect,
        windowSize: IntSize,
        layoutDirection: LayoutDirection,
        popupContentSize: IntSize,
    ): IntOffset {
        val left = anchorBounds.left + thumbX - popupContentSize.width / 2
        val rightLimit = anchorBounds.right - popupContentSize.width - margin
        val x = left.coerceIn(anchorBounds.left + margin, maxOf(anchorBounds.left + margin, rightLimit))
        return IntOffset(x, anchorBounds.top - popupContentSize.height - 2 * margin)
    }
}

@Composable
private fun ReadingBubble(reading: Reading, thumbX: Int) {
    val margin = with(LocalDensity.current) { 8.dp.roundToPx() }
    Popup(
        popupPositionProvider = remember(thumbX, margin) { AboveThumb(thumbX, margin) },
        properties = PopupProperties(focusable = false, clippingEnabled = false, dismissOnClickOutside = false),
    ) {
        Column(
            Modifier.clip(RoundedCornerShape(14.dp)).background(Colors.popup).padding(horizontal = 15.dp, vertical = 7.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(reading.pronunciation, fontSize = 15.sp, lineHeight = 20.sp, color = Color(0xFFFFD3CD))
            Text(reading.word, fontSize = 21.sp, lineHeight = 27.sp, color = Colors.fg, fontWeight = FontWeight.Medium)
        }
    }
}

/**
 * A flag, faded and greyed (owner, 2026-11-08: a bright one drew the eye);
 * `lit` 1 shows it in full colour (a moment after a switch).
 */
@Composable
internal fun MutedFlag(flag: String, size: Int, lit: Float = 0f) {
    Text(
        flag,
        fontSize = size.sp,
        modifier = Modifier.graphicsLayer {
            alpha = 0.55f + 0.45f * lit
            if (android.os.Build.VERSION.SDK_INT >= 31 && lit < 1f) {
                renderEffect = android.graphics.RenderEffect.createColorFilterEffect(
                    android.graphics.ColorMatrixColorFilter(android.graphics.ColorMatrix().apply { setSaturation(0.25f + 0.75f * lit) }),
                ).asComposeRenderEffect()
            }
        },
    )
}

/** At the start show whole translations. Measure all of them so a drag can reach the rest. */
@Composable
private fun FitRow(modifier: Modifier, text: String, alignRight: Boolean, content: @Composable () -> Unit) {
    val scroll = androidx.compose.foundation.rememberScrollState()
    androidx.compose.runtime.LaunchedEffect(text) { scroll.scrollTo(0) }
    androidx.compose.ui.layout.Layout(content, modifier.horizontalScroll(scroll)) { items, constraints ->
        val loose = constraints.copy(minWidth = 0)
        val rows = items.map { it.measure(loose) }
        val height = rows.maxOf { it.height }
        val width = rows.sumOf { it.width }
        layout(maxOf(constraints.minWidth, width), height) {
            var x = if (alignRight) (constraints.minWidth - width).coerceAtLeast(0) else 0
            for (row in rows) {
                if (x > 0 && scroll.value == 0 && x + row.width > scroll.viewportSize) break
                row.placeRelative(x, (height - row.height) / 2)
                x += row.width
            }
        }
    }
}

/** The flag and the words: what slides when the language changes. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun androidx.compose.foundation.layout.RowScope.StripLine(
    s: StripView, typist: Typist, onHold: (String, StripWord) -> Unit,
) {
    val more = if (s.lang in RTL) emptyList() else s.more
    // Match the Arabic source edge without reversing the English word sequence.
    val alignRight = s.from == "ar" && s.lang == "en"
    // Every language the same: a small dim flag, then its words (owner, 2026-11-08).
    // Hold the first flag: this translation in place of what was typed. No tap
    // (swipes change language).
    Spacer(Modifier.width(4.dp))
    // Just swiped to: the flag in full colour a moment, then muted again.
    val lit = remember { androidx.compose.animation.core.Animatable(0f) }
    androidx.compose.runtime.LaunchedEffect(s.switchedAt) {
        if (android.os.SystemClock.uptimeMillis() - s.switchedAt < 3000) {
            lit.snapTo(1f)
            kotlinx.coroutines.delay(900)
            lit.animateTo(0f, androidx.compose.animation.core.tween(500))
        }
    }
    val leadFlag: @Composable () -> Unit = {
        Box(
            Modifier.clip(RoundedCornerShape(4.dp)).let { m ->
                if (s.localOnly) m else m.combinedClickable(onClick = {}, onLongClick = { typist.replaceSentence(s.text, of = s.source) })
            },
            contentAlignment = Alignment.Center,
        ) { MutedFlag(s.flag, 12, lit.value) }
        Spacer(Modifier.width(5.dp))
    }
    if (more.isNotEmpty()) {
        FitRow(Modifier.weight(1f), s.text, alignRight) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                leadFlag()
                s.words.forEach { w -> Word(w, s.lang, typist, onHold, s.dimKnown) }
            }
            more.forEach { seg ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Spacer(Modifier.width(12.dp))
                    MutedFlag(seg.flag, 12)
                    Spacer(Modifier.width(5.dp))
                    CompositionLocalProvider(LocalLayoutDirection provides if (seg.lang in RTL) LayoutDirection.Rtl else LayoutDirection.Ltr) {
                        Row { seg.words.forEach { w -> Word(w, seg.lang, typist, onHold, s.dimKnown) } }
                    }
                }
            }
        }
        return
    }
    // One long sentence: keep its flag in place and show the words being typed.
    leadFlag()
    val scroll = androidx.compose.foundation.rememberScrollState()
    androidx.compose.runtime.LaunchedEffect(s.text) { scroll.scrollTo(scroll.maxValue) }
    CompositionLocalProvider(LocalLayoutDirection provides if (s.lang in RTL) LayoutDirection.Rtl else LayoutDirection.Ltr) {
        Row(
            Modifier.weight(1f).horizontalScroll(scroll),
            horizontalArrangement = if (alignRight) Arrangement.End else Arrangement.Start,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            s.words.forEach { w -> Word(w, s.lang, typist, onHold, s.dimKnown, readOnly = s.localOnly) }
        }
    }
}

internal fun StripWord.dimmed(dimKnown: Boolean) = !word || (dimKnown && status == WordStatus.KNOWN)

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Word(w: StripWord, lang: String, typist: Typist, onHold: (String, StripWord) -> Unit, dimKnown: Boolean, readOnly: Boolean = false) {
    if (!w.word && w.text.isBlank()) {
        Spacer(Modifier.width(4.dp))
        return
    }
    val color = if (w.dimmed(dimKnown)) Colors.dim else Colors.fg
    val accent = Colors.accent
    val clickable = if (!w.word || readOnly) Modifier else Modifier.clip(RoundedCornerShape(4.dp)).combinedClickable(
        onClick = { typist.copyWord(w.text); typist.strip.open(lang, w) },
        onLongClick = { onHold(lang, w) },
    )
    Text(
        w.text,
        fontSize = 15.5.sp,
        color = color,
        modifier = if (!w.word || w.status != WordStatus.LEARNING) clickable else clickable.drawBehind {
            val y = size.height - 1.dp.toPx()
            drawLine(accent, Offset(0f, y), Offset(size.width, y), strokeWidth = 1.5.dp.toPx())
        },
    )
}

private val VIOLET = Color(0xFFB9A4FF)
private val VIOLET_BG = Color(0xFF221B38)

/** A correction, as ccez-llm shows one: crossed out what goes, green what comes in; why under it. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun TipNote(t: uk.ccez.keys.learn.Tip, typist: Typist) {
    Row(
        Modifier.fillMaxSize().background(VIOLET_BG).padding(start = 12.dp, end = 8.dp, top = 5.dp, bottom = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Icons.spark, null, tint = VIOLET, modifier = Modifier.size(18.dp).combinedClickable(onClick = { typist.openAsk(t.sentence) }))
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            val text = androidx.compose.ui.text.buildAnnotatedString {
                t.fix.parts.forEach { p ->
                    when (p.kind) {
                        uk.ccez.keys.core.FixKind.SAME -> append(p.text)
                        uk.ccez.keys.core.FixKind.DEL -> withStyle(androidx.compose.ui.text.SpanStyle(color = Color(0xFFE09A9A), textDecoration = androidx.compose.ui.text.style.TextDecoration.LineThrough)) { append(p.text) }
                        uk.ccez.keys.core.FixKind.INS -> withStyle(androidx.compose.ui.text.SpanStyle(color = Color(0xFF9BE7B0), background = Color(0x2463D471))) { append(p.text) }
                    }
                }
            }
            Text(text, color = Color(0xFFEFE9FF), fontSize = 14.sp, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
            if (t.fix.why.isNotEmpty()) Text(t.fix.why, color = Color(0xFFA79FC0), fontSize = 11.sp, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
        }
        Spacer(Modifier.width(8.dp))
        Text(
            "Fix",
            color = Color(0xFF1A1430),
            fontSize = 12.5.sp,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.clip(RoundedCornerShape(14.dp)).background(VIOLET).combinedClickable(onClick = { typist.applyTip() }).padding(horizontal = 12.dp, vertical = 5.dp),
        )
    }
}

/** Heading for Ask from a word card: "word (sentence)" when the strip has a sentence beyond the word, else just the word. */
internal fun askAbout(word: String, context: String?): String {
    val w = word.trim()
    val ctx = context?.trim().orEmpty()
    return if (ctx.isEmpty() || ctx.equals(w, ignoreCase = true)) w else "$w ($ctx)"
}

/** Ask: the chat above the keys; the keys type into it until it's closed. */
@Composable
fun AskPanel(a: AskState, typist: Typist) {
    val ctx = LocalContext.current
    AskConversation(a, typist::closeAsk, typist.ask::send) {
        runCatching {
            ctx.startActivity(
                android.content.Intent(android.content.Intent.ACTION_SEND).setType("text/plain").setPackage("studio.ccez.app")
                    .putExtra(android.content.Intent.EXTRA_TEXT, typist.ask.transcript()).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun AskConversation(a: AskState, onClose: () -> Unit, onSend: () -> Unit, onContinue: () -> Unit) {
    val scroll = androidx.compose.foundation.rememberScrollState()
    // Reveal the new question, then keep the answer's opening in view
    // as it streams. A reader who scrolls takes over until the next turn.
    val turns = a.lines.chunked(2)
    val latest = turns.lastIndex
    var top by remember(latest) { mutableIntStateOf(-1) }
    var follow by remember(latest) { mutableStateOf(true) }
    val dragged by scroll.interactionSource.collectIsDraggedAsState()
    LaunchedEffect(dragged, top, scroll.maxValue) {
        if (dragged) follow = false
        if (follow && top >= 0) scroll.scrollTo(minOf(top, scroll.maxValue))
    }
    Column(Modifier.fillMaxWidth().background(Color(0xFF151519)).padding(start = 12.dp, end = 12.dp, bottom = 8.dp)) {
        Row(Modifier.fillMaxWidth().heightIn(min = 40.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.spark, null, tint = VIOLET, modifier = Modifier.size(18.dp))
            Spacer(Modifier.width(8.dp))
            Text(
                buildAnnotatedString {
                    append(a.title)
                    if (a.reading.isNotBlank() && a.reading != a.title) {
                        withStyle(SpanStyle(color = Color(0xFFBFB7D8), fontWeight = FontWeight.Normal, fontSize = 13.sp)) {
                            append(" · ")
                            append(a.reading)
                        }
                    }
                },
                color = Color(0xFFF1EFF5), fontSize = 15.sp, fontWeight = FontWeight.SemiBold,
                maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f),
            )
            Box(Modifier.size(38.dp).clip(RoundedCornerShape(19.dp)).combinedClickable(onClick = onContinue),
                contentAlignment = Alignment.Center) {
                Icon(Icons.book, "Continue in LLM", tint = Colors.muted, modifier = Modifier.size(18.dp))
            }
            Box(Modifier.size(38.dp).clip(RoundedCornerShape(19.dp)).combinedClickable(onClickLabel = "Close", onClick = onClose),
                contentAlignment = Alignment.Center) {
                Text("✕", color = Colors.muted, fontSize = 16.sp)
            }
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(Color(0xFF2E2E35)))
        Column(
            Modifier.fillMaxWidth().heightIn(max = 190.dp).verticalScroll(scroll).padding(vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            // Each send adds a pair, including the reply placeholder. Give a
            // follow-up the viewport so the previous reply clears the header.
            turns.forEachIndexed { i, turn ->
                val anchor = if (i != latest) Modifier else Modifier
                    .heightIn(min = if (i > 0) 170.dp else 0.dp)
                    .onPlaced { top = it.positionInParent().y.toInt() }
                Column(Modifier.fillMaxWidth().then(anchor), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Box(Modifier.fillMaxWidth(.86f).align(Alignment.End), contentAlignment = Alignment.CenterEnd) {
                        Text(
                            turn.first().text, color = Color.White, fontSize = 13.sp, lineHeight = 18.sp,
                            modifier = Modifier.clip(RoundedCornerShape(15.dp, 15.dp, 4.dp, 15.dp))
                                .background(Color(0xFF344A76)).padding(horizontal = 11.dp, vertical = 6.dp),
                        )
                    }
                    turn.getOrNull(1)?.let { reply ->
                        Column(Modifier.fillMaxWidth()) {
                            Text(reply.text.ifEmpty { "…" }, color = Color(0xFFF0EFF4), fontSize = 14.sp, lineHeight = 20.sp)
                            reply.looking?.let { Text(it, color = Colors.muted, fontSize = 11.5.sp, maxLines = 1, modifier = Modifier.padding(top = 4.dp)) }
                            if (reply.sources.isNotEmpty() || reply.searches.isNotEmpty()) Sources(reply)
                        }
                    }
                }
            }
        }
        val canSend = a.input.isNotBlank() && !a.busy
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(21.dp)).background(Color(0xFF24242B)).padding(start = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(Modifier.weight(1f).padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(a.input, color = Colors.fg, fontSize = 14.sp, maxLines = 3, modifier = Modifier.weight(1f, fill = false))
                Box(Modifier.width(1.5.dp).height(16.dp).background(Colors.accent))
            }
            Box(
                Modifier.size(42.dp).clip(RoundedCornerShape(21.dp)).combinedClickable(enabled = canSend, onClick = onSend)
                    .padding(5.dp).background(if (canSend) Color(0xFFC5B5FF) else Color(0xFF35353D), RoundedCornerShape(16.dp)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.sendUp, "Send", tint = if (canSend) Color(0xFF231742) else Colors.muted, modifier = Modifier.size(20.dp))
            }
        }
    }
}

/**
 * What an Ask answer looked up (owner, 2026-11-16: "show me all the things
 * it looked up"): a row of overlapping site letters and "N sources"; a tap
 * opens each search it ran, then each page (title, site), a tap on a page
 * opening it in the browser. Only what DeepSeek sent back.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Sources(l: uk.ccez.keys.learn.Line) {
    val ctx = LocalContext.current
    var open by remember(l.sources, l.searches) { mutableStateOf(false) }
    val tints = listOf(Color(0xFF6C5BB5), Color(0xFF3B6E8F), Color(0xFF8F5B3B), Color(0xFF4F7F52))
    Row(
        Modifier.padding(top = 6.dp).clip(RoundedCornerShape(10.dp)).combinedClickable(onClick = { open = !open }).padding(vertical = 2.dp, horizontal = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        l.sources.take(3).forEachIndexed { i, src ->
            Box(
                Modifier.offset(x = (-5 * i).dp).size(16.dp).clip(RoundedCornerShape(8.dp)).background(tints[i % tints.size]),
                contentAlignment = Alignment.Center,
            ) { Text(src.site.firstOrNull()?.uppercase() ?: "•", color = Color.White, fontSize = 9.sp, fontWeight = FontWeight.SemiBold) }
        }
        val n = l.sources.size
        val label = if (n > 0) "$n source${if (n == 1) "" else "s"}" else "${l.searches.size} search${if (l.searches.size == 1) "" else "es"}"
        Text(label + if (open) " ▴" else " ▾", color = Colors.muted, fontSize = 11.5.sp, modifier = Modifier.offset(x = (if (n > 0) 4 - 5 * (minOf(n, 3) - 1) else 0).dp))
    }
    if (!open) return
    Column(Modifier.padding(top = 4.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
        l.searches.forEach { q -> Text("Searched: $q", color = Colors.muted, fontSize = 11.5.sp, maxLines = 2) }
        l.sources.forEach { src ->
            Column(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).combinedClickable(onClick = {
                    runCatching {
                        ctx.startActivity(
                            android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(src.url)).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
                        )
                    }
                }).padding(vertical = 2.dp),
            ) {
                Text(src.title, color = Color(0xFFCFC8E6), fontSize = 12.sp, maxLines = 2)
                Text(src.site, color = Colors.dim, fontSize = 10.5.sp, maxLines = 1)
            }
        }
    }
}

/**
 * One of the owner's Learning words, on an empty field (the keyboard just
 * opened): flag, the word with its article, its meaning, then easy, medium and
 * hard as faces (hold easy: Known). Tap the word: its card, with the furigana
 * or pinyin; hold it: copied. Swipe: another word.
 */
@Composable
fun ReviewRow(f: uk.ccez.keys.learn.Review.Face, typist: Typist) {
    var drag by remember { mutableFloatStateOf(0f) }
    Row(
        Modifier.fillMaxSize().background(STRIP_BG)
            .pointerInput(f.word) {
                detectHorizontalDragGestures(
                    onDragEnd = { if (kotlin.math.abs(drag) > 60f) typist.reviewNext(); drag = 0f },
                    onDragCancel = { drag = 0f },
                ) { _, d -> drag += d }
            }
            .padding(start = 8.dp, end = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            // Tap: its card. Hold: copied.
            Modifier.weight(1f).clipToBounds().combinedClickable(onClick = { typist.reviewOpen() }, onLongClick = { typist.copyText(f.word) }),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            MutedFlag(f.flag, 15)
            Spacer(Modifier.width(8.dp))
            // A row of its own: aligned by their baselines, they still centre as one in the strip.
            Row(Modifier.weight(1f)) {
                if (f.article.isNotEmpty()) {
                    Text(if (f.article.endsWith("'")) f.article else "${f.article} ", color = Colors.dim, fontSize = 15.sp, modifier = Modifier.alignBy(androidx.compose.ui.layout.LastBaseline))
                }
                Text(f.word, color = Colors.fg, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.alignBy(androidx.compose.ui.layout.LastBaseline))
                Spacer(Modifier.width(8.dp))
                Text(
                    f.meaning.ifEmpty { f.form },
                    color = Colors.muted,
                    fontSize = 13.sp,
                    maxLines = 1,
                    overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                    modifier = Modifier.alignBy(androidx.compose.ui.layout.LastBaseline),
                )
            }
        }
        ReviewButton(Icons.easy, "Easy", Color(0xFF8FD3A8), onLongClick = { typist.reviewKnown() }) { typist.reviewGrade(uk.ccez.keys.core.Grade.EASY) }
        Spacer(Modifier.width(4.dp))
        ReviewButton(Icons.medium, "Medium", Color(0xFFE6C979)) { typist.reviewGrade(uk.ccez.keys.core.Grade.GOOD) }
        Spacer(Modifier.width(4.dp))
        ReviewButton(Icons.hard, "Hard", Color(0xFFFF8A80)) { typist.reviewGrade(uk.ccez.keys.core.Grade.AGAIN) }
    }
}

@Composable
private fun ReviewButton(icon: androidx.compose.ui.graphics.vector.ImageVector, name: String, tint: Color, onLongClick: (() -> Unit)? = null, onClick: () -> Unit) {
    Box(
        Modifier.size(34.dp).clip(RoundedCornerShape(50)).background(Color(0xFF2A2A2C)).combinedClickable(onClick = onClick, onLongClick = onLongClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, name, tint = tint, modifier = Modifier.size(20.dp))
    }
}
