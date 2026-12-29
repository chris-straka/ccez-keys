package uk.ccez.keys.ui

import android.content.Intent
import android.os.SystemClock
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextDecoration
import uk.ccez.keys.learn.speechTokens
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.keepScreenOn
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import uk.ccez.keys.Colors
import uk.ccez.keys.MainActivity
import uk.ccez.keys.Typist
import uk.ccez.keys.UiState
import uk.ccez.keys.learn.SpokenChoice
import uk.ccez.keys.learn.Voice
import uk.ccez.keys.learn.VoicePhase
import uk.ccez.keys.learn.VoiceState

@Composable
internal fun VoicePanel(ui: UiState, typist: Typist, keyboardHeight: Dp) {
    val v = ui.voice ?: return
    // Keep the mic session awake through pauses, recognizer restarts and live edits.
    val modifier = when (v.phase) {
        VoicePhase.STARTING, VoicePhase.LISTENING, VoicePhase.PROCESSING -> Modifier.keepScreenOn()
        VoicePhase.FINISHING, VoicePhase.ERROR -> Modifier
    }
    Box(modifier) { VoiceContent(ui, typist, v, keyboardHeight) }
}

@Composable
private fun VoiceContent(ui: UiState, typist: Typist, v: VoiceState, keyboardHeight: Dp) {
    val ctx = LocalContext.current
    val voice = typist.voice
    val held = v.held && v.phase == VoicePhase.LISTENING
    val listening = v.phase == VoicePhase.LISTENING
    val finishing = v.phase == VoicePhase.FINISHING
    val status = if (v.sendIn > 0) "Sending in ${v.sendIn}…" else when (v.phase) {
        VoicePhase.STARTING -> if (v.startedAt == 0L) "Starting…" else "Resuming…"
        VoicePhase.LISTENING -> if (v.redoing) "Say word" else "Listening"
        VoicePhase.PROCESSING -> "Processing…"
        VoicePhase.FINISHING -> "Finishing…"
        VoicePhase.ERROR -> when (v.problem) {
            "mic" -> "Allow the microphone"
            "none" -> "Didn't catch that"
            "whisper" -> "Whisper isn't ready"
            else -> if (v.heard.isEmpty()) "Couldn't listen" else "Listening stopped"
        }
    }
    val selected = v.selected
    var typing by remember(selected) { mutableStateOf(false) }
    val scroll = rememberScrollState()
    // Zero is the live end. Preserve the distance from the top while reading
    // earlier words or editing, including trips to the replacement keyboard.
    var oldMax by remember { mutableIntStateOf(0) }
    LaunchedEffect(scroll.maxValue) {
        val end = scroll.maxValue
        if (end == Int.MAX_VALUE) return@LaunchedEffect
        if (!scroll.isScrollInProgress && (scroll.value > 0 || selected != null)) {
            scroll.scrollTo(scroll.value + end - oldMax)
        }
        oldMax = end
    }
    if (selected != null && typing) {
        WordReplacement(typist, v.lang, selected, status, listening, onBack = { typing = false })
        return
    }
    // The Tools bar owns the long press. Keep its hit target under the finger.
    val inset = if (v.held) 12.dp else 22.dp
    val gap = if (v.held) 10.dp else 24.dp
    val size = if (v.held) Modifier.height(ui.keysHeightDp.dp) else Modifier
    Column(
        size.fillMaxWidth().padding(horizontal = 22.dp, vertical = inset),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(gap),
    ) {
        // Reserve the footer first. Only use more than the keyboard's original
        // height when the measured text needs it, then scroll at the window cap.
        val minimum = if (v.held) 0.dp else (keyboardHeight - inset * 2 - gap - ActionSize).coerceAtLeast(0.dp)
        Box(Modifier.weight(1f, fill = v.held).heightIn(min = minimum).widthIn(max = 560.dp),
            contentAlignment = Alignment.Center) {
            Column(
                Modifier.fillMaxWidth().animateContentSize(tween(160)),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(if (v.held) 10.dp else 18.dp),
            ) {
                VoiceHeader(v, status, listening)
                if (v.redoing && !finishing) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Box(Modifier.weight(1f)) { Levels(voice, listening) }
                        CorrectionAction(Icons.back, "Cancel replacement") { typist.tick(); voice.cancelRedo() }
                    }
                } else if (selected != null && !finishing) {
                    VoiceChoices(selected, typist) { typing = true }
                } else if (v.problem == null) Levels(voice, listening)
                if (v.heard.isNotEmpty()) {
                    VoiceDraft(v, typist, scroll, Modifier.weight(1f, fill = false))
                }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(72.dp)) {
            VoiceAction(Icons.cancel, "Cancel", primary = false) { voice.close(); typist.tick() }
            when {
                held -> Unit
                // Keep Cancel in place, even for slow final results.
                finishing && !v.held -> Box(
                    Modifier.size(ActionSize).background(Colors.accent, CircleShape)
                        .semantics { contentDescription = "Finishing" },
                    contentAlignment = Alignment.Center,
                ) {
                    CircularProgressIndicator(Modifier.size(25.dp), color = Colors.bg, strokeWidth = 3.dp)
                }
                finishing -> Unit
                v.problem == "mic" && v.heard.isEmpty() -> VoiceAction(Icons.gear, "Open Keys") {
                    voice.close()
                    ctx.startActivity(Intent(ctx, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                }
                v.problem != null && v.heard.isEmpty() -> VoiceAction(Icons.hard, "Try again") { typist.tick(); voice.retry() }
                else -> VoiceAction(Icons.check, "Done") { voice.stopListening(); typist.tick() }
            }
        }
    }
}

@Composable
private fun VoiceHeader(v: VoiceState, status: String, listening: Boolean) {
    val ctx = LocalContext.current
    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        Text(Langs.of(ctx, v.lang)?.flag ?: v.lang, fontSize = 19.sp, modifier = Modifier.align(Alignment.CenterStart))
        Row(
            Modifier.padding(horizontal = 48.dp).semantics { liveRegion = LiveRegionMode.Polite },
            horizontalArrangement = Arrangement.spacedBy(7.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (listening) Box(Modifier.size(8.dp).background(Colors.accent, CircleShape))
            Text(status, color = if (listening || v.sendIn > 0) Colors.accent else Colors.muted,
                fontWeight = FontWeight.SemiBold, fontSize = 15.sp, textAlign = TextAlign.Center)
        }
        if (v.problem == null) VoiceTimer(v, Modifier.align(Alignment.CenterEnd))
    }
}

@Composable
private fun VoiceChoices(selected: SpokenChoice, typist: Typist, onType: () -> Unit) {
    Row(Modifier.fillMaxWidth().height(42.dp), horizontalArrangement = Arrangement.spacedBy(5.dp, Alignment.End)) {
        val options = selected.alternatives
        // Long alternatives often differ only at the end. Scroll the words
        // together without moving the mic or replacement keyboard buttons.
        if (options.isNotEmpty()) key(selected) {
            BoxWithConstraints(Modifier.weight(1f)) {
                val scroll = rememberScrollState()
                val gap = 5.dp
                // Round down in pixels so short words never scroll by a single pixel.
                val minimum = with(LocalDensity.current) {
                    val available = constraints.maxWidth - gap.roundToPx() * (options.size - 1)
                    (available / options.size).toDp().coerceAtLeast(44.dp)
                }
                Row(Modifier.fillMaxWidth().drawWithCache {
                    val edge = 16.dp.toPx()
                    val clear = Colors.bg.copy(alpha = 0f)
                    val left = Brush.horizontalGradient(listOf(Colors.bg, clear), endX = edge)
                    val right = Brush.horizontalGradient(listOf(clear, Colors.bg), startX = size.width - edge)
                    val rtl = layoutDirection == LayoutDirection.Rtl
                    onDrawWithContent {
                        drawContent()
                        if (scroll.canScrollBackward) drawRect(if (rtl) right else left)
                        if (scroll.canScrollForward) drawRect(if (rtl) left else right)
                    }
                }.horizontalScroll(scroll), horizontalArrangement = Arrangement.spacedBy(gap)) {
                    for (option in options) {
                        Box(Modifier.widthIn(min = minimum).height(42.dp).clip(RoundedCornerShape(12.dp))
                            .background(Colors.key).clickable(role = Role.Button) {
                                typist.voice.replaceWord(selected, option)
                            }.padding(horizontal = 9.dp), contentAlignment = Alignment.Center) {
                            Text(option, fontSize = 15.sp, color = Colors.fg, softWrap = false, maxLines = 1)
                        }
                    }
                }
            }
        }
        CorrectionAction(Icons.mic, "Say replacement") { typist.tick(); typist.voice.redoWord(selected) }
        CorrectionAction(Icons.keyboard, "Type replacement") { typist.tick(); onType() }
    }
}

@Composable
private fun CorrectionAction(icon: ImageVector, label: String, action: () -> Unit) {
    Box(Modifier.size(48.dp, 42.dp).clip(RoundedCornerShape(12.dp)).background(Colors.faceOn)
        .clickable(role = Role.Button, onClick = action), contentAlignment = Alignment.Center) {
        Icon(icon, label, tint = Colors.accent)
    }
}

@Composable
private fun VoiceDraft(v: VoiceState, typist: Typist, scroll: ScrollState, modifier: Modifier) {
    val selected = v.selected
    val finishing = v.phase == VoicePhase.FINISHING
    val changed = v.changed
    val highlight = remember(changed) { Animatable(if (changed == null) 0f else 1f) }
    LaunchedEffect(changed) {
        if (changed == null) return@LaunchedEffect
        typist.tick()
        highlight.animateTo(0f, tween(540, delayMillis = 160))
    }
    val message = remember(v.heard, selected, finishing, v.problem, v.redoing) {
        buildAnnotatedString {
            append(v.heard)
            if (finishing || v.problem != null) return@buildAnnotatedString
            // Material's default link colors are hard to read on the keyboard.
            val normal = TextLinkStyles(SpanStyle(color = Colors.fg, textDecoration = TextDecoration.None))
            val active = TextLinkStyles(SpanStyle(color = Colors.accent, background = Colors.faceOn,
                textDecoration = TextDecoration.None))
            for (token in speechTokens(v.heard)) {
                val start = token.range.first
                val end = token.range.last + 1
                val word = token.value
                val style = if (selected?.start == start) active else normal
                addLink(LinkAnnotation.Clickable("word-$start", styles = style) {
                    if (!v.redoing) {
                        typist.tick()
                        typist.voice.selectWord(start, word)
                    }
                }, start, end)
            }
        }
    }
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    Text(message, fontSize = 21.sp, lineHeight = 30.sp, color = Colors.fg, textAlign = TextAlign.Start,
        onTextLayout = { layout = it },
        modifier = modifier.fillMaxWidth().verticalScroll(scroll, reverseScrolling = true).drawWithCache {
            // Fade just the replacement. Do not rebuild a long annotated draft on each frame.
            val result = layout
            val path = if (result != null && changed != null && changed.first >= 0 &&
                changed.last < result.layoutInput.text.length) result.getPathForRange(changed.first, changed.last + 1)
                else null
            onDrawBehind {
                if (path != null && highlight.value > 0f) drawPath(path, Colors.accent, alpha = 0.32f * highlight.value)
            }
        }.drawWithContent {
            drawContent()
            if (!finishing && v.problem == null && selected == null) {
                // Draw at the actual text end, including right-to-left runs. Never insert a caret.
                val result = layout ?: return@drawWithContent
                val caret = result.getCursorRect(result.layoutInput.text.length)
                val inset = 4.dp.toPx()
                drawLine(Colors.accent, Offset(caret.left, caret.top + inset),
                    Offset(caret.left, caret.bottom - inset), strokeWidth = 2.dp.toPx())
            }
        })
}

private val ActionSize = 52.dp

@Composable
private fun VoiceAction(icon: ImageVector, label: String, primary: Boolean = true, action: () -> Unit) {
    Box(
        Modifier.size(ActionSize).clip(CircleShape).background(if (primary) Colors.accent else Colors.key)
            .clickable(role = Role.Button, onClick = action),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, label, tint = if (primary) Colors.bg else Colors.fg, modifier = Modifier.size(26.dp))
    }
}

@Composable
private fun VoiceTimer(v: VoiceState, modifier: Modifier) {
    var seconds by remember(v.startedAt) { mutableIntStateOf(0) }
    LaunchedEffect(v.startedAt, v.phase == VoicePhase.FINISHING) {
        if (v.startedAt == 0L || v.phase == VoicePhase.FINISHING) return@LaunchedEffect
        while (true) {
            val elapsed = SystemClock.elapsedRealtime() - v.startedAt
            seconds = (elapsed / 1000).toInt()
            delay(1000 - elapsed % 1000)
        }
    }
    Text("${seconds / 60}:${(seconds % 60).toString().padStart(2, '0')}", color = Colors.muted, fontSize = 14.sp, modifier = modifier)
}

/** Recent mic levels, sampled on the drawing side so only the meter redraws. */
@Composable
private fun Levels(voice: Voice, listening: Boolean) {
    val bars = remember { FloatArray(35) }
    var cursor by remember { mutableIntStateOf(0) }
    LaunchedEffect(listening) {
        if (!listening) {
            bars.fill(0f)
            cursor = 0
            return@LaunchedEffect
        }
        while (true) {
            bars[cursor] = voice.level()
            cursor = (cursor + 1) % bars.size
            delay(80)
        }
    }
    Canvas(Modifier.fillMaxWidth().height(42.dp)) {
        val step = size.width / bars.size
        val width = step * 0.5f
        for (i in bars.indices) {
            val h = bars[(cursor + i) % bars.size] * (size.height - width) / 2
            val x = (i + 0.5f) * step
            drawLine(if (listening) Colors.accent else Colors.dim, Offset(x, center.y - h),
                Offset(x, center.y + h), width, StrokeCap.Round)
        }
    }
}
