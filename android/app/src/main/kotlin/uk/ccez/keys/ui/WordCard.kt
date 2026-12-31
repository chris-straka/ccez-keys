package uk.ccez.keys.ui

import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlin.math.abs
import uk.ccez.keys.Typist
import uk.ccez.keys.Connect
import uk.ccez.keys.learn.cardCurrent
import uk.ccez.keys.UiState
import uk.ccez.keys.core.WordStatus
import uk.ccez.keys.learn.CardView
import uk.ccez.keys.learn.Speech
import uk.ccez.keys.learn.arabicCardWord
import uk.ccez.keys.learn.inspectWord

internal val Ink = Color(0xFFFAF8F8)
internal val Secondary = Color(0xFFC1BCC4)
internal val Peach = Color(0xFFFFAD93)
internal val OnPeach = Color(0xFF3D201A)
internal val Well = Color(0xFF302E34)
internal val Tile = RoundedCornerShape(12.dp)
private val Edge = Color(0xFF39373E)
private val Accent = Color(0xFFCFC4FB)
internal val Highlight = Color(0xFF452E29)

// A swipe on the word must travel past its edge. Sliding from one letter
// to another, including near either edge of a scrolling word, still selects.
internal fun cardSwipe(start: Offset, end: Offset, density: Float, elapsedMs: Long, wordWidth: Int? = null): Boolean {
    val dx = abs(end.x - start.x) / density
    val dy = abs(end.y - start.y) / density
    // A short flick needs a clear horizontal direction and at least 200 dp/s.
    // Measure from touch-down so a hold or a slow drift can't count as a flick.
    val flick = dx >= 16f && dx >= 1.5f * dy && elapsedMs > 0 && dx * 1000 >= 200f * elapsedMs
    if (!flick && (dx < 48f || dx <= dy)) return false
    val margin = 12f * density
    return wordWidth == null || end.x <= -margin || end.x >= wordWidth + margin
}

// Let the card receive the swipe when the header already fits.
@Composable
internal fun Modifier.scrollWideHeading(): Modifier {
    val scroll = rememberScrollState()
    return horizontalScroll(scroll, enabled = scroll.maxValue > 0)
}

@Composable
internal fun CardAction(
    icon: ImageVector, label: String, background: Color = Well, tint: Color = Ink, tap: () -> Unit,
) {
    Box(
        Modifier.size(44.dp).clip(Tile).background(background).clickable(role = Role.Button, onClick = tap),
        contentAlignment = Alignment.Center,
    ) { Icon(icon, label, tint = tint, modifier = Modifier.size(21.dp)) }
}

@Composable
internal fun WordAudio(selection: (() -> Unit)? = null, play: () -> Unit) {
    Box(
        Modifier.size(44.dp).clip(Tile).background(Peach).combinedClickable(
            role = Role.Button, onClick = play, onLongClickLabel = selection?.let { "Hear selection" }, onLongClick = selection,
        ),
        contentAlignment = Alignment.Center,
    ) { Icon(Icons.sound, "Hear word", tint = OnPeach, modifier = Modifier.size(21.dp)) }
}

@Composable
fun BoxScope.CardOverlay(c: CardView, ui: UiState, typist: Typist) = key(c.opening) {
    if (c.offline != null && c.start != null && c.context != null) {
        LaunchedEffect(c.opening) {
            Connect.corrections(c.lang, c.word, c.context, c.start, current = {
                !ui.password && !ui.privatePreview && ui.card?.opening === c.opening &&
                    ui.strip?.localOnly == false && cardCurrent(c, ui.strip, null)
            }) { corrected ->
                ui.card = ui.card?.copy(offline = corrected, here = corrected.meaning)
            }
        }
    }
    val units = remember(c.pronunciation) { inspectWord(c.lang, c.pronunciation) }
    var inspecting by remember { mutableStateOf(false) }
    var more by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(18.dp)
    Box(
        Modifier.matchParentSize().background(Color(0xE6111113))
            .pointerInput(Unit) {
                var start = Offset.Zero
                var startMs = 0L
                detectDragGestures(
                    orientationLock = Orientation.Horizontal,
                    onDragStart = { down, _, _ ->
                        start = down.position
                        startMs = down.uptimeMillis
                    },
                    onDrag = { _, _ -> },
                    onDragEnd = { up ->
                        if (ui.card?.opening === c.opening && cardSwipe(start, up.position, density, up.uptimeMillis - startMs)) {
                            if (inspecting && usesJoinedWord(c.lang)) inspecting = false else ui.card = null
                            typist.tick()
                        }
                    },
                )
            }.clickable(indication = null, interactionSource = null) { ui.card = null },
        contentAlignment = Alignment.TopCenter,
    ) {
        Column(
            Modifier.padding(8.dp).fillMaxWidth().clip(shape).background(Color(0xFF1F1E21))
                .border(1.dp, Edge, shape).clickable(indication = null, interactionSource = null) {}
                .padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (inspecting) {
                Inspector(c, units, typist) { inspecting = false }
            } else {
                val card = c.card
                val lemma = c.headword
                val head = if (units.isEmpty()) lemma else c.word
                val heading = if (c.lang == "ar") arabicCardWord(head) else head
                val reading = if (head == lemma) c.headReading else c.reading
                val article = c.article ?: card?.article.orEmpty()
                val inspect: (() -> Unit)? = if (units.isEmpty()) null else ({ inspecting = true })
                CompositionLocalProvider(LocalLayoutDirection provides if (c.lang == "ar") LayoutDirection.Rtl else LayoutDirection.Ltr) {
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                        if (c.lang == "ar") {
                            JoinedWord(heading, Modifier.weight(1f), rtl = true, onInspect = inspect)
                        } else if (c.furigana.isNotEmpty()) {
                            RubyWord(
                                c.furigana, Ink, 26.sp, FontWeight.SemiBold, Peach, 15.sp,
                                Modifier.weight(1f).scrollWideHeading().clearAndSetSemantics {
                                    contentDescription = "$head、$reading"
                                },
                                paired = true,
                            )
                        } else Column(
                            Modifier.weight(1f).then(if (inspect == null) Modifier else Modifier.combinedClickable(
                                onClick = inspect, onLongClick = inspect, onLongClickLabel = "Inspect",
                            )).scrollWideHeading(),
                        ) {
                            if (reading.isNotEmpty() && reading != head) Text(reading, color = Peach, fontSize = 15.sp)
                            Row {
                                if (article.isNotEmpty()) Text(
                                    if (article.endsWith("'")) article else "$article ",
                                    color = Secondary, fontSize = 20.sp, modifier = Modifier.alignByBaseline(),
                                )
                                Text(head, color = Ink, fontSize = 26.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.alignByBaseline())
                            }
                        }
                        WordAudio { typist.strip.pronounce(c.pronunciation, c.lang, Speech.Button) }
                        var copied by remember { mutableStateOf(false) }
                        LaunchedEffect(copied) { if (copied) { delay(1200); copied = false } }
                        CardAction(if (copied) Icons.check else Icons.copy, "Copy", tint = if (copied) Peach else Ink) {
                            if (typist.copyText(head)) copied = true
                        }
                        if (inspect != null) CardAction(Icons.inspect, "Inspect", Highlight, Peach, inspect)
                    }
                }
                val meanings = card?.meanings.orEmpty().ifEmpty { listOfNotNull(c.meaning) }
                val rest = if (c.here != null) meanings else meanings.drop(1)
                val reserveBook = remember { c.asking || c.here != null || rest.isNotEmpty() }
                val base = if (c.lang == "ar") arabicCardWord(lemma) else lemma
                val alternate = reading.substringAfter(", ", "").takeIf { c.furigana.isNotEmpty() && it.isNotBlank() }
                val meta = listOfNotNull(base.takeIf { it != heading }, alternate) + card?.pos.orEmpty().take(2)
                val edge = if (c.lang == "ar") Alignment.End else Alignment.Start
                val align = if (c.lang == "ar") TextAlign.Right else TextAlign.Start
                // A shorter gloss mustn't move a button between touch-down and lift.
                // Weight lets a short keyboard cap the viewport, even at large font sizes.
                Column(
                    Modifier.weight(1f, fill = false).height(84.dp).fillMaxWidth().verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                    horizontalAlignment = edge,
                ) {
                    Crossfade(c.here, animationSpec = tween(200), label = "gloss") { here ->
                        Column(Modifier.fillMaxWidth(), horizontalAlignment = edge, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                if ((here != null && !c.provisional) || c.asking) Icon(
                                    Icons.spark, "AI", tint = if (here != null) Accent else Secondary, modifier = Modifier.size(15.dp),
                                )
                                (here ?: meanings.firstOrNull()?.takeUnless { c.linked })?.let { Text(it, color = if (c.provisional) Secondary else Ink, fontSize = 17.sp, lineHeight = 22.sp, textAlign = align) }
                            }
                            if (here != null) c.note?.let { Text(it, color = Secondary, fontSize = 14.sp, textAlign = align) }
                        }
                    }
                    if (meta.isNotEmpty()) Text(meta.joinToString(" · "), color = Secondary, fontSize = 13.sp, textAlign = align)
                    if (more) rest.forEach { Text(it, color = Secondary, fontSize = 14.sp, lineHeight = 19.sp, textAlign = align) }
                }
                Box(Modifier.fillMaxWidth().height(1.dp).background(Edge))
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    val status = c.selectedStatus ?: card?.status ?: typist.engineStatus(c.lang, c.word)
                    for (choice in listOf(WordStatus.LEARNING, WordStatus.KNOWN)) {
                        val active = choice == status
                        val learning = choice == WordStatus.LEARNING
                        Box(
                            Modifier.weight(1f).height(44.dp).clip(Tile).background(if (active) Peach else Well)
                                .semantics {
                                    selected = active
                                    contentDescription = if (learning) "Learning" else "Known"
                                }.clickable(enabled = c.canMark, role = Role.Button) {
                                    typist.setStatus(c, if (active) WordStatus.NEW else choice)
                                    ui.card = null
                                },
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(if (learning) "🌱" else "🧠", fontSize = 22.sp, modifier = Modifier.clearAndSetSemantics {})
                        }
                    }
                    if (rest.isNotEmpty()) CardAction(Icons.book, "Dictionary", tint = if (more) Peach else Ink) { more = !more }
                    // The first dictionary sense moves here when a contextual gloss arrives.
                    else if (reserveBook) Spacer(Modifier.size(44.dp))
                    CardAction(Icons.spark, "Ask", tint = Accent) {
                        val hint = card?.reading?.takeIf { it.isNotBlank() } ?: c.reading.takeIf { lemma == c.word }
                        typist.openAsk(askAbout(lemma, ui.strip?.text), lemma, hint.orEmpty())
                    }
                }
            }
        }
    }
}
