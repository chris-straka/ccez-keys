package uk.ccez.keys.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathMeasure
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uk.ccez.keys.Typist
import uk.ccez.keys.learn.CardView
import uk.ccez.keys.learn.HanBook
import uk.ccez.keys.learn.Piece
import uk.ccez.keys.learn.Speech

@Composable
internal fun ColumnScope.Inspector(c: CardView, units: List<Piece>, typist: Typist, close: () -> Unit) {
    var index by remember { mutableIntStateOf(0) }
    var path by remember { mutableStateOf(emptyList<Piece>()) }
    val direction = if (c.lang == "ar") LayoutDirection.Rtl else LayoutDirection.Ltr
    val assets = LocalContext.current.assets
    val book = remember { HanBook { assets.open(it) } }
    fun say(text: String) = typist.strip.pronounce(text, c.lang, Speech.Button)

    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
        CardAction(Icons.back, if (path.isEmpty()) "Back to card" else "Back to character") {
            if (path.isEmpty()) close() else path = path.dropLast(1)
        }
        CompositionLocalProvider(LocalLayoutDirection provides direction) {
            Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                units.forEachIndexed { i, unit ->
                    val on = index == i
                    Box(
                        Modifier.height(44.dp).widthIn(min = 44.dp).clip(Tile).background(if (on) Peach else Well)
                            .semantics { selected = on }.clickable(role = Role.Button) { index = i; path = emptyList() }
                            .padding(horizontal = 6.dp),
                        contentAlignment = Alignment.Center,
                    ) { Text(unit.glyph, color = if (on) OnPeach else Ink, fontSize = 22.sp) }
                }
            }
        }
        WordAudio { say(c.word) }
    }
    // A different selection always starts at the top, with no previous glyph
    // or recording left over while the next dictionary page is being read.
    key(index, path) {
        val current = path.lastOrNull() ?: units[index]
        val piece by produceState(current) {
            if (c.lang == "zh") {
                val data = withContext(Dispatchers.IO) { book.lookup(current.glyph.single()) }
                val syllables = c.reading.trim().split(Regex("\\s+"))
                val syllable = syllables.takeIf { path.isEmpty() && it.size == units.size }?.get(index)
                value = if (syllable.isNullOrBlank()) data else data.copy(reading = syllable)
            }
        }
        Column(
            Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Glyph(piece)
                Column(Modifier.weight(1f)) {
                    if (piece.reading.isNotEmpty()) Text(piece.reading, color = Peach, fontSize = 17.sp, fontWeight = FontWeight.Medium)
                    if (piece.meaning.isNotEmpty()) Text(piece.meaning, color = Ink, fontSize = 16.sp, lineHeight = 20.sp)
                    if (piece.note.isNotEmpty()) Text(piece.note, color = Secondary, fontSize = 13.sp)
                }
                CardAction(Icons.sound, "Hear selection") { say(piece.say) }
            }
            CompositionLocalProvider(LocalLayoutDirection provides direction) {
                if (piece.forms.isNotEmpty()) {
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        for (form in piece.forms) {
                            val used = form.note == piece.note
                            Column(
                                Modifier.weight(1f).clip(Tile).background(if (used) Highlight else Well)
                                    .semantics { selected = used }.clickable(role = Role.Button) { path = path + form }
                                    .heightIn(min = 62.dp).padding(vertical = 4.dp),
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.Center,
                            ) {
                                Text(form.glyph, color = if (used) Peach else Ink, fontSize = 22.sp)
                                Text(form.note, color = if (used) Peach else Secondary, fontSize = 12.sp)
                            }
                        }
                    }
                }
                piece.parts.chunked(if (piece.parts.size == 4) 2 else 3).forEach { row ->
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        for (part in row) Part(part) {
                            if (part.glyph != piece.glyph || c.lang != "zh") path = path + part
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun RowScope.Part(part: Piece, tap: () -> Unit) {
    Row(
        Modifier.weight(1f).clip(Tile).background(Well).clickable(role = Role.Button, onClick = tap)
            .heightIn(min = 54.dp).padding(horizontal = 8.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(7.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(part.glyph, fontSize = 23.sp, color = Ink)
        Column(Modifier.weight(1f, fill = false)) {
            if (part.reading.isNotBlank()) Text(part.reading, color = Ink, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            val caption = part.note.ifEmpty { part.meaning.substringBefore(',') }
            if (caption.isNotBlank()) Text(caption, color = Secondary, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** Tap a hanzi to trace its actual strokes in order, with the rest faintly visible. */
@Composable
private fun Glyph(piece: Piece) {
    val paths = remember(piece.strokes) {
        piece.strokes.map { line ->
            Path().apply {
                line.split(" ").forEachIndexed { i, pair ->
                    val x = pair.substringBefore(',').toFloat()
                    val y = pair.substringAfter(',').toFloat()
                    if (i == 0) moveTo(x, y) else lineTo(x, y)
                }
            }
        }
    }
    var replay by remember { mutableIntStateOf(0) }
    val drawn = remember { Animatable(0f) }
    var drawing by remember { mutableStateOf(false) }
    LaunchedEffect(replay) {
        if (replay == 0) return@LaunchedEffect
        drawn.snapTo(0f)
        drawing = true
        drawn.animateTo(paths.size.toFloat(), tween(paths.size * 330, easing = LinearEasing))
        kotlinx.coroutines.delay(450)
        drawing = false
    }
    val button = if (paths.isEmpty()) Modifier else Modifier.clip(Tile).background(Well)
        .semantics { contentDescription = piece.glyph }.clickable(onClickLabel = "Stroke order", role = Role.Button) { replay++ }
    Box(button.sizeIn(minWidth = 72.dp, minHeight = 72.dp), contentAlignment = Alignment.Center) {
        if (!drawing) {
            Text(piece.glyph, fontSize = 50.sp, lineHeight = 62.sp, color = Ink)
        } else {
            val measure = remember { PathMeasure() }
            val partial = remember { Path() }
            Canvas(Modifier.size(64.dp)) {
                scale(size.width / 1024f, pivot = androidx.compose.ui.geometry.Offset.Zero) {
                    val brush = Stroke(width = 53f, cap = StrokeCap.Round, join = StrokeJoin.Round)
                    paths.forEachIndexed { i, path ->
                        val fraction = drawn.value - i
                        drawPath(path, if (fraction >= 1f) Ink else Secondary.copy(alpha = .22f), style = brush)
                        if (fraction > 0f && fraction < 1f) {
                            measure.setPath(path, false)
                            partial.reset()
                            measure.getSegment(0f, measure.length * fraction, partial, true)
                            drawPath(partial, Peach, style = brush)
                        }
                    }
                }
            }
        }
    }
}
