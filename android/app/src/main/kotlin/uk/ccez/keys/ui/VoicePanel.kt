package uk.ccez.keys.ui

import android.content.Intent
import android.os.SystemClock
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import uk.ccez.keys.learn.speechTokens
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.keepScreenOn
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import uk.ccez.keys.Colors
import uk.ccez.keys.MainActivity
import uk.ccez.keys.Typist
import uk.ccez.keys.UiState
import uk.ccez.keys.learn.Voice
import uk.ccez.keys.learn.VoicePhase
import uk.ccez.keys.learn.VoiceState

@Composable
internal fun VoicePanel(ui: UiState, typist: Typist) {
    val v = ui.voice ?: return
    // Keep the mic session awake through pauses, recognizer restarts and live edits.
    val modifier = when (v.phase) {
        VoicePhase.STARTING, VoicePhase.LISTENING, VoicePhase.PROCESSING -> Modifier.keepScreenOn()
        VoicePhase.FINISHING, VoicePhase.ERROR -> Modifier
    }
    Box(modifier) { VoiceContent(ui, typist, v) }
}

@Composable
private fun VoiceContent(ui: UiState, typist: Typist, v: VoiceState) {
    val ctx = LocalContext.current
    val voice = typist.voice
    val held = v.held && v.phase == VoicePhase.LISTENING
    val listening = v.phase == VoicePhase.LISTENING
    val finishing = v.phase == VoicePhase.FINISHING
    val status = when (v.phase) {
        VoicePhase.STARTING -> if (v.startedAt == 0L) "Starting…" else "Resuming…"
        VoicePhase.LISTENING -> "Listening"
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
    if (selected != null && typing) {
        WordReplacement(typist, v.lang, selected, status, listening, onBack = { typing = false })
        return
    }
    Column(
        Modifier.fillMaxWidth().height(ui.keysHeightDp.dp + if (v.held) 0.dp else 46.dp)
            .padding(horizontal = 20.dp, vertical = 14.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
            Text(Langs.of(ctx, v.lang)?.flag ?: v.lang, fontSize = 19.sp, modifier = Modifier.align(Alignment.CenterStart))
            Row(
                Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                horizontalArrangement = Arrangement.spacedBy(7.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (listening) Box(Modifier.size(8.dp).background(Colors.accent, CircleShape))
                Text(status, color = if (listening) Colors.accent else Colors.fg, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            }
            if (v.sendIn > 0) {
                Text("Sending in ${v.sendIn}…", color = Colors.accent, fontSize = 14.sp,
                    modifier = Modifier.align(Alignment.CenterEnd).semantics { liveRegion = LiveRegionMode.Polite })
            } else if (v.problem == null) VoiceTimer(v, Modifier.align(Alignment.CenterEnd))
        }
        if (selected != null) {
            Row(Modifier.fillMaxWidth().height(42.dp), horizontalArrangement = Arrangement.spacedBy(5.dp, Alignment.End)) {
                for (option in selected.alternatives) {
                    Box(Modifier.weight(1f).height(42.dp).clip(RoundedCornerShape(12.dp)).background(Colors.key)
                        .clickable(role = Role.Button) { voice.replaceWord(selected, option) },
                        contentAlignment = Alignment.Center) {
                        Text(option, fontSize = 15.sp, color = Colors.fg, maxLines = 2,
                            overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
                    }
                }
                Box(Modifier.size(48.dp, 42.dp).clip(RoundedCornerShape(12.dp)).background(Colors.faceOn)
                    .clickable(role = Role.Button) { typing = true }, contentAlignment = Alignment.Center) {
                    Icon(Icons.keyboard, "Type replacement", tint = Colors.accent)
                }
            }
        } else if (v.problem == null && !finishing) Levels(voice, listening)
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            var oldMax by remember { mutableIntStateOf(0) }
            LaunchedEffect(scroll.maxValue, selected) {
                if (selected == null && !scroll.isScrollInProgress && scroll.value >= oldMax) scroll.scrollTo(scroll.maxValue)
                oldMax = scroll.maxValue
            }
            if (v.heard.isNotEmpty()) {
                val message = remember(v.heard, selected, finishing, v.problem) {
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
                                voice.selectWord(start, word)
                            }, start, end)
                        }
                    }
                }
                Text(message, fontSize = 18.sp, lineHeight = 24.sp, color = Colors.fg, textAlign = TextAlign.Center,
                    modifier = Modifier.verticalScroll(scroll))
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(72.dp)) {
            VoiceAction(Icons.cancel, "Cancel", primary = false) { voice.close() }
            when {
                finishing || held -> Unit
                v.problem == "mic" && v.heard.isEmpty() -> VoiceAction(Icons.gear, "Open Keys") {
                    voice.close()
                    ctx.startActivity(Intent(ctx, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                }
                v.problem != null && v.heard.isEmpty() -> VoiceAction(Icons.hard, "Try again") { voice.start(v.lang) }
                else -> VoiceAction(Icons.check, "Done") { voice.stopListening() }
            }
        }
    }
}

@Composable
private fun VoiceAction(icon: ImageVector, label: String, primary: Boolean = true, action: () -> Unit) {
    Box(
        Modifier.size(52.dp).clip(CircleShape).background(if (primary) Colors.accent else Colors.key)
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
    Canvas(Modifier.widthIn(max = 280.dp).fillMaxWidth().height(42.dp)) {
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
