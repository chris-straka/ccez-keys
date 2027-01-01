package uk.ccez.keys.ui

import uk.ccez.keys.learn.KeyNames
import uk.ccez.keys.learn.DictationSend
import androidx.compose.foundation.selection.selectable
import androidx.compose.ui.semantics.Role
import android.content.Context
import android.os.Build
import android.view.ViewGroup
import android.view.WindowManager
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.expandVertically
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.mandatorySystemGestures
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.systemGestures
import androidx.compose.foundation.layout.tappableElement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.text.modifiers.TextAutoSizeLayoutScope
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.foundation.layout.heightIn
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import android.speech.tts.TextToSpeech
import org.json.JSONArray
import org.json.JSONObject
import uk.ccez.keys.App
import uk.ccez.keys.Bar
import uk.ccez.keys.Colors
import uk.ccez.keys.KeySize
import uk.ccez.keys.Panel
import uk.ccez.keys.Popup
import uk.ccez.keys.Typist
import uk.ccez.keys.UiState
import uk.ccez.keys.core.KeyKind
import uk.ccez.keys.core.Page as KeyPage
import uk.ccez.keys.core.StripWord
import uk.ccez.keys.core.WordStatus
import uk.ccez.keys.learn.CardView
import uk.ccez.keys.learn.Speaker
import uk.ccez.keys.learn.StripView

private val BAR_H = 46.dp
private val BAR_BUTTON_SIZE = 44.dp
/** The learning strip's band, always this tall. */
val STRIP_H = 44.dp

internal fun dictationHeight(keys: Dp, strip: Boolean) = keys + BAR_H + if (strip) STRIP_H else 0.dp

// Leave the host app room for its input field, even when the draft scrolls.
internal fun dictationLimit(available: Dp, keyboard: Dp) =
    maxOf(keyboard, available * 0.72f).coerceAtMost(available)

@Composable
fun KeyboardUi(ui: UiState, typist: Typist) {
    val version by App.instance.settingsVersion.collectAsState()
    LaunchedEffect(version) {
        if (version > 0) {
            typist.settingsChanged()
            typist.strip.settingsChanged()
        }
    }
    val d = LocalDensity.current
    val nav = WindowInsets.navigationBars.getBottom(d)
    val tap = WindowInsets.tappableElement.getBottom(d)
    val gest = WindowInsets.systemGestures.getBottom(d)
    val mand = WindowInsets.mandatorySystemGestures.getBottom(d)
    LaunchedEffect(nav, tap) { App.instance.log("info", "insets", "nav" to nav, "tappable" to tap, "gestures" to gest, "mandatory" to mand) }
    // The system draws its buttons (close keyboard) in the tappable strip,
    // which on Samsung is taller than the navigation bar it reports.
    val bottom = with(d) { maxOf(nav, tap).toDp() }
    // Android first measures the IME against the display, then fits it below the
    // status bar. The larger pass would clamp the transcript scroll on each tick.
    val stripOn = remember(version) { App.instance.flag("learning.strip") }
    val keyboard = dictationHeight(ui.keysHeightDp.dp, stripOn && !ui.password)
    val bounds = if (ui.panel == Panel.VOICE && ui.voice?.held != true) {
        val ctx = LocalContext.current
        val config = LocalConfiguration.current
        val available = remember(ctx, config, d) {
            if (Build.VERSION.SDK_INT >= 30) {
                val window = ctx.getSystemService(WindowManager::class.java).currentWindowMetrics
                val top = window.windowInsets.getInsets(
                    android.view.WindowInsets.Type.statusBars() or android.view.WindowInsets.Type.displayCutout()
                ).top
                with(d) { (window.bounds.height() - top).toDp() }
            } else config.screenHeightDp.dp
        }
        Modifier.heightIn(max = dictationLimit(available, keyboard + bottom))
    } else Modifier
    Column(bounds.fillMaxWidth().background(Colors.bg).padding(bottom = bottom)) {
        val ask = ui.ask
        if (ask != null) {
            AskPanel(ask, typist)
        }
        // The strip's room is always there (while the strip is on): a band that
        // came and went resized the keyboard window, which Android redraws a
        // beat late, so the keys jumped (owner, 2026-11-08). Only what's in it changes.
        val faces = ui.panel == Panel.FACE
        val panel = if (faces) Panel.KEYS else ui.panel
        if (ask == null && panel == Panel.KEYS && !ui.password && stripOn) StripBand(ui, typist)
    Box(Modifier.fillMaxWidth()) {
        Column(Modifier.fillMaxWidth()) {
            // The tabs and grid share one selection for this opening of the picker.
            val picker = remember(ui.panel) { FacePickerState() }
            // The Tools mic must keep receiving the held finger until release.
            if (ui.ask == null && (panel != Panel.VOICE || ui.voice?.held == true)) BarRow(ui, typist, version, picker)
            // Faces replace only the letter rows. Keep the measured keyboard and its
            // bottom row mounted so neither the app nor the punctuation shifts.
            AnimatedContent(panel, transitionSpec = {
                val fade = fadeIn(tween(120)) togetherWith fadeOut(tween(90))
                // Voice replaces the bar and strip too. Animating just the key rows
                // would briefly shrink the window when the bar leaves.
                if (initialState == Panel.VOICE || targetState == Panel.VOICE) fade.using(null) else fade
            }, label = "panel") { target ->
                when (target) {
                    Panel.KEYS, Panel.FACE -> Box(Modifier.fillMaxWidth()) {
                        AndroidView(
                            factory = { typist.view.also { (it.parent as? ViewGroup)?.removeView(it) } },
                            update = { it.showingFaces = faces },
                            modifier = Modifier.fillMaxWidth(),
                        )
                        if (faces) FacePanel(ui, typist, picker, Modifier.matchParentSize())
                    }
                    Panel.SETTINGS -> SettingsPanel(ui, typist, version)
                    Panel.CLIPS -> ClipsPanel(ui, typist)
                    Panel.VOICE -> VoicePanel(ui, typist, keyboard)
                    Panel.DRAW -> DrawPanel(ui, typist)
                }
            }
        }
        // Android can suppress system toasts from an IME. Keep this one in
        // our own window, clear of the suggestions, with taps passing through.
        ui.suggestionNotice?.let { notice ->
            LaunchedEffect(notice) {
                kotlinx.coroutines.delay(1600)
                ui.suggestionNotice = null
            }
            if (ui.panel == Panel.KEYS && ui.ask == null) {
                Text(
                    notice.message, color = Colors.fg, fontSize = 14.sp,
                    modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 12.dp)
                        .background(Color(0xFF444448), RoundedCornerShape(20.dp))
                        .padding(horizontal = 16.dp, vertical = 6.dp)
                        .semantics { liveRegion = LiveRegionMode.Polite },
                )
            }
        }
        PopupLayer(ui)
        ui.card?.let { c ->
            // The word it's about moved on: the card goes with it, never showing a word gone.
            if (uk.ccez.keys.learn.cardCurrent(c, ui.strip, ui.review)) CardOverlay(c, ui, typist)
            else androidx.compose.runtime.LaunchedEffect(c) { if (ui.card === c) ui.card = null }
        }
        ui.bigPicture?.let { BigPicture(it, ui) }
    }
    }
}

/**
 * The strip's band. Its own composable (as is the bar's), so what changes
 * with every key redraws only itself, not the whole keyboard.
 */
@Composable
private fun StripBand(ui: UiState, typist: Typist) {
    Box(Modifier.fillMaxWidth().height(STRIP_H).background(Color(0xFF181818))) {
        val tip = ui.tip
        val strip = ui.strip
        val slot = ui.activeReview
        if (slot != null) {
            val revision by uk.ccez.keys.learn.WordSync.reviews.collectAsState()
            LaunchedEffect(slot, revision) { typist.loadReview(slot, revision) }
        }
        val review = slot?.face
        Crossfade(if (tip != null) 2 else if (strip != null) 1 else if (review != null) 3 else 0, animationSpec = tween(120), label = "strip") { which ->
            when (which) {
                3 -> review?.let { ReviewRow(it, typist) }
                2 -> tip?.let { TipNote(it, typist) }
                1 -> strip?.let { StripRow(it, typist) }
                else -> Box(Modifier.fillMaxSize())
            }
        }
    }
}

@Composable
private fun PopupLayer(ui: UiState) {
    AnimatedVisibility(ui.popup != null, enter = fadeIn(tween(70)) + scaleIn(tween(90), initialScale = 0.85f), exit = fadeOut(tween(60))) {
        var last by remember { mutableStateOf<Popup?>(null) }
        ui.popup?.let { last = it }
        last?.let { PopupOverlay(it) }
    }
}

// --- the bar ---

internal enum class BarMic { SHARED, TOOLS, HIDDEN }

internal fun barMic(enabled: Boolean, password: Boolean, panel: Panel, tools: Boolean): BarMic = when {
    !enabled || password || panel == Panel.SETTINGS -> BarMic.HIDDEN
    // Keep the held Whisper button mounted until the user lifts their finger.
    tools && (panel == Panel.KEYS || panel == Panel.VOICE) -> BarMic.TOOLS
    panel == Panel.VOICE -> BarMic.HIDDEN
    else -> BarMic.SHARED
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun BarRow(ui: UiState, typist: Typist, version: Int, picker: FacePickerState) {
    val bar = ui.bar
    val fills = ui.autofill
    // The buttons switched on or off in settings show at once (owner, 2026-11-15:
    // Dictation on, no mic): the flags come from the core, which Compose can't watch.
    val clipOn = remember(version) { App.instance.flag("buttons.clipboard") }
    val camOn = remember(version) { App.instance.flag("buttons.camera") }
    val micOn = remember(version) { App.instance.flag("buttons.mic") }
    val clipboard = clipOn && !ui.password
    val mic = barMic(micOn, ui.password, ui.panel, ui.tools)
    val hasTools = !ui.password && (camOn || micOn)
    val notice = ui.pictureNotice
    LaunchedEffect(notice) {
        if (notice != null) {
            kotlinx.coroutines.delay(2000)
            ui.pictureNotice = null
        }
    }
    var drag by remember { mutableFloatStateOf(0f) }
    Row(
        Modifier.fillMaxWidth().height(BAR_H).pointerInput(hasTools, ui.panel, fills.isNotEmpty()) {
            if (!hasTools || ui.panel != Panel.KEYS || fills.isNotEmpty()) return@pointerInput
            // A swipe either way: the buttons in place of the words, or back.
            detectHorizontalDragGestures(
                onDragEnd = {
                    if (kotlin.math.abs(drag) > 60f && ui.bar !is Bar.Convert) ui.tools = !ui.tools
                    drag = 0f
                },
                onDragCancel = { drag = 0f },
            ) { _, d -> drag += d }
        },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (bar is Bar.Convert && ui.panel == Panel.KEYS) {
            Row(Modifier.fillMaxSize().horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
                bar.words.forEachIndexed { i, c ->
                    if (i > 0) Divider()
                    Column(
                        Modifier.fillMaxHeight().widthIn(min = 64.dp).combinedClickable(onClick = {
                            // Space also picks a conversion and already gives key feedback.
                            typist.tick()
                            typist.pickConversion(c)
                        }).padding(horizontal = 12.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.Center,
                    ) {
                        Text(c.reading, color = Colors.muted, fontSize = 9.5.sp, lineHeight = 11.sp, maxLines = 1)
                        Text(c.text, color = Colors.fg, fontSize = 17.sp, fontWeight = if (i == 0) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1)
                    }
                }
            }
            return@Row
        }
        // Same targets with a word in progress, between words and on a blank line.
        if (clipboard) {
            val open = ui.panel == Panel.CLIPS
            BarButton(
                Icons.paste, "Paste", active = open, tint = Colors.accent,
                holdLabel = if (open) "Close clipboard" else "Clipboard history",
                onHold = {
                    typist.holdBuzz()
                    if (open) typist.showKeys() else ui.panel = Panel.CLIPS
                },
            ) { typist.pasteCurrent() }
        }
        val tools = ui.panel != Panel.KEYS || bar !is Bar.Words || (hasTools && ui.tools)
        if (notice != null && clipboard) {
            Text(notice, color = Colors.fg, fontSize = 13.sp, textAlign = TextAlign.Center, modifier = Modifier.weight(1f))
        } else if (ui.panel == Panel.FACE) {
            FaceTabs(picker, Modifier.weight(1f).fillMaxHeight().faceSwipes(typist))
        } else if (ui.panel == Panel.KEYS && !ui.password && fills.isNotEmpty() && (bar as? Bar.Words)?.contactPrefix == null) {
            // Android owns these views and their taps. Keep the two end
            // buttons fixed while more choices scroll between them.
            val scroll = rememberScrollState()
            LaunchedEffect(fills.first()) { scroll.scrollTo(0) }
            Row(
                Modifier.weight(1f).fillMaxHeight().horizontalScroll(scroll),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                for (chip in fills) key(chip) {
                    AndroidView(factory = {
                        (chip.parent as? ViewGroup)?.removeView(chip)
                        chip
                    })
                }
            }
        } else if (bar is Bar.Words && !tools) {
            val face = ui.face
            val choices = bar.visible(face)
            choices.forEachIndexed { i, text ->
                if (i != 0) Divider()
                if (text == face) FaceCell(text, typist)
                else Cell(text, bar, typist, if (choices.size == 3 && text == bar.mid) 1.25f else 1f)
            }
        } else {
            Spacer(Modifier.weight(1f))
            if (ui.panel == Panel.KEYS) ui.face?.let { FaceCell(it, typist) }
            if (!ui.password && camOn) BarButton(Icons.cam, "Camera text") { typist.openCamera() }
            if (mic == BarMic.TOOLS) MicButton(typist)
        }
        if (mic == BarMic.SHARED) {
            BarButton(
                Icons.micSettings, "Dictation", iconSize = 24.dp, holdLabel = "Settings",
                onHold = {
                    typist.holdBuzz()
                    ui.panel = Panel.SETTINGS
                },
            ) { typist.tick(); typist.voice.start(typist.currentLanguage()) }
        } else {
            val settingsOpen = ui.panel == Panel.SETTINGS
            BarButton(Icons.gear, "Settings", settingsOpen) {
                typist.tick()
                if (ui.panel == Panel.VOICE) typist.voice.close()
                if (settingsOpen) typist.showKeys() else ui.panel = Panel.SETTINGS
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun BarButton(
    icon: ImageVector, label: String, active: Boolean = false, tint: Color = Colors.muted,
    iconSize: Dp = 20.dp, holdLabel: String? = null, onHold: (() -> Unit)? = null, action: () -> Unit,
) {
    Box(
        Modifier.size(BAR_BUTTON_SIZE).clip(RoundedCornerShape(8.dp)).background(if (active) Colors.line else Color.Transparent)
            .combinedClickable(onClick = action, onLongClick = onHold, onLongClickLabel = holdLabel),
        contentAlignment = Alignment.Center,
    ) { Icon(icon, label, tint = if (active) Colors.fg else tint, modifier = Modifier.size(iconSize)) }
}

/** A picture held: large over the keyboard; a tap closes it. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun androidx.compose.foundation.layout.BoxScope.BigPicture(uri: android.net.Uri, ui: UiState) {
    val ctx = LocalContext.current
    var bmp by remember(uri) { mutableStateOf<androidx.compose.ui.graphics.ImageBitmap?>(null) }
    LaunchedEffect(uri) {
        bmp = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { uk.ccez.keys.learn.Shots.large(ctx, uri)?.asImageBitmap() }
        if (bmp == null) ui.bigPicture = null
    }
    Box(Modifier.matchParentSize().background(Color(0xF00B0B0C)).combinedClickable(onClick = { ui.bigPicture = null }), contentAlignment = Alignment.Center) {
        bmp?.let { androidx.compose.foundation.Image(it, "Picture", contentScale = androidx.compose.ui.layout.ContentScale.Fit, modifier = Modifier.fillMaxSize().padding(6.dp)) }
    }
}

/** Prefer one line. Use the second line for long words before shrinking further. */
private data object SuggestionSize : TextAutoSize {
    override fun TextAutoSizeLayoutScope.getFontSize(constraints: Constraints, text: AnnotatedString): TextUnit {
        var wrapped: TextUnit? = null
        for (size in 15 downTo 10) {
            val layout = performLayout(constraints, text, size.sp)
            if (!layout.hasVisualOverflow) {
                if (layout.lineCount == 1) return size.sp
                if (wrapped == null) wrapped = size.sp
            }
            if (size <= 12 && wrapped != null) return wrapped
        }
        return 10.sp
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun RowScope.Cell(text: String, bar: Bar.Words, typist: Typist, weight: Float) {
    val emoji = bar.byName || text == bar.emoji
    val completion = bar.contactPrefix != null || (bar.emailPrefix != null && text != bar.typed)
    val removable = !emoji && bar.emailPrefix == null && bar.contactPrefix == null
    Box(
        Modifier.weight(weight).fillMaxHeight().combinedClickable(
            onClick = {
                when {
                    completion -> typist.pickCompletion(bar, text)
                    text == bar.emoji -> typist.pickEmoji(bar)
                    else -> typist.pick(text, text == bar.typed)
                }
            },
            onLongClick = if (removable) ({ typist.holdWord(text) }) else null,
            onLongClickLabel = if (removable) "Remove suggestion" else null,
        ).padding(horizontal = 3.dp),
        contentAlignment = Alignment.Center,
    ) {
        if (emoji) Text(text, fontSize = 24.sp, maxLines = 1)
        else BasicText(
            text, maxLines = 2, autoSize = SuggestionSize,
            style = TextStyle(
                color = Colors.fg, textAlign = TextAlign.Center, lineHeight = 1.2.em,
                fontWeight = if (text == bar.mid) FontWeight.SemiBold else FontWeight.Normal,
            ),
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun RowScope.FaceCell(face: String, typist: Typist) {
    Box(Modifier.weight(1f).fillMaxHeight().combinedClickable(onClick = { typist.insertFace(face) }), contentAlignment = Alignment.Center) {
        BasicText(face, style = TextStyle(color = Colors.fg), maxLines = 1, autoSize = FaceSize)
    }
}

@Composable
private fun Divider() = Box(Modifier.width(1.dp).height(22.dp).background(Colors.line))

// --- a held key's choices ---

@Composable
private fun PopupOverlay(p: Popup) {
    val d = LocalDensity.current
    val rows = (p.choices.size + p.cols - 1) / p.cols
    with(d) {
        Column(
            Modifier.offset(x = p.box.left.toDp(), y = BAR_H + p.box.top.toDp())
                .width(p.box.width().toDp()).height(p.box.height().toDp())
                .clip(RoundedCornerShape(8.dp)).background(Colors.popup),
        ) {
            // The first row sits nearest the key, at the bottom.
            for (r in rows - 1 downTo 0) {
                Row(Modifier.weight(1f).fillMaxWidth()) {
                    for (c in 0 until p.cols) {
                        val i = r * p.cols + c
                        Box(
                            Modifier.weight(1f).fillMaxHeight().background(if (i == p.selected) Colors.popupSel else Color.Transparent),
                            contentAlignment = Alignment.Center,
                        ) { if (i < p.choices.size) Text(p.choices[i], color = Colors.fg, fontSize = 20.sp) }
                    }
                }
            }
        }
    }
}

// --- emoji and kaomoji ---

internal object Faces {
    var kaomoji: List<List<String>> = emptyList()
    var emoji: List<List<String>> = emptyList()

    fun load(ctx: Context) {
        if (kaomoji.isNotEmpty()) return
        val o = JSONObject(ctx.assets.open("faces.json").bufferedReader().readText())
        fun lists(name: String) = o.getJSONArray(name).let { a -> (0 until a.length()).map { i -> a.getJSONArray(i).let { l -> (0 until l.length()).map(l::getString) } } }
        kaomoji = lists("kaomoji")
        // Don't show a missing glyph or the separate pieces of a joined emoji
        // on Android versions whose system font predates it.
        val paint = android.graphics.Paint()
        emoji = lists("emoji").map { list -> list.take(1) + list.drop(1).filter(paint::hasGlyph) }
    }

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("faces", Context.MODE_PRIVATE)
    private fun list(ctx: Context, key: String) = prefs(ctx).getString(key, "").orEmpty().split('\n').filter { it.isNotEmpty() }
    private fun put(ctx: Context, key: String, l: List<String>) = prefs(ctx).edit().putString(key, l.joinToString("\n")).apply()

    // Chat suggestions check these on each key. Split only after a change.
    private var lastSaved = ""
    private var picks = emptyList<String>()
    fun saved(ctx: Context): List<String> {
        val raw = prefs(ctx).getString("saved", "").orEmpty()
        if (lastSaved != raw) {
            picks = raw.split('\n').filter { it.isNotEmpty() }
            lastSaved = raw
        }
        return picks
    }

    fun replaceSaved(ctx: Context, picks: List<String>) {
        prefs(ctx).edit()
            .putString("saved", picks.joinToString("\n"))
            .putString("hidden", (hidden(ctx) - picks.toSet()).joinToString("\n"))
            .apply()
    }

    /** Keep the owner's explicit clipboard additions across web updates. */
    fun textFaces(ctx: Context) = (saved(ctx) + kaomoji.flatMap { added(ctx, it.first()) }).distinct()

    /** Faces taken out of the panel (held, Remove). */
    fun hidden(ctx: Context): List<String> = list(ctx, "hidden")

    /** Faces the owner added to a tab (by its label), newest first. */
    fun added(ctx: Context, tab: String): List<String> = list(ctx, "added.$tab")

    /** A tab's faces: the owner's own first, then its own, less those taken out. */
    fun of(ctx: Context, tab: List<String>): List<String> {
        val gone = hidden(ctx).toSet()
        return (added(ctx, tab.first()) + tab.drop(1)).distinct().filter { it !in gone }
    }

    fun add(ctx: Context, tab: String, face: String) {
        put(ctx, "hidden", hidden(ctx) - face)
        put(ctx, "added.$tab", listOf(face) + added(ctx, tab).filter { it != face })
    }

    fun remove(ctx: Context, face: String) {
        if (face in saved(ctx)) put(ctx, "saved", saved(ctx) - face)
        for (group in emoji + kaomoji) {
            val tab = group.first()
            if (face in added(ctx, tab)) put(ctx, "added.$tab", added(ctx, tab) - face)
        }
        put(ctx, "hidden", (hidden(ctx) + face).distinct())
    }

    /** The face on the clipboard, if what's copied could be one (never a sensitive copy or a key). */
    fun copied(ctx: Context): String? {
        val clip = runCatching { ctx.getSystemService(android.content.ClipboardManager::class.java)?.primaryClip }.getOrNull() ?: return null
        if (android.os.Build.VERSION.SDK_INT >= 33 &&
            clip.description.extras?.getBoolean(android.content.ClipDescription.EXTRA_IS_SENSITIVE) == true) return null
        val t = clip.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(ctx)?.toString()?.trim().orEmpty()
        return t.takeIf { looksLikeFace(it) && !uk.ccez.keys.core.looksSecret(it) }
    }

    /**
     * One short line with a symbol in it, not a link: 👍, (ツ), :-) and <3
     * are faces; "salut !", "c.-à-d." and a sentence aren't.
     */
    fun looksLikeFace(t: String): Boolean =
        t.isNotEmpty() && t.length <= 40 && '\n' !in t && "://" !in t &&
            t.any { !it.isLetterOrDigit() && !it.isWhitespace() && it !in ".,!?'\"-:;" }
}

private val FaceSize = TextAutoSize.StepBased(9.sp, 15.sp, 1.sp)
private val FlowerSize = TextAutoSize.StepBased(10.sp, 17.sp, 1.sp)
private enum class FaceTab(val label: String, val title: String) {
    SMILES("😀", "Faces"), HANDS("👍", "Hands"), TEXT("(˶ᵔ ᵕ ᵔ˶)", "Text faces"),
}

/** Swipe away the face panel: any direction from its bars, sideways on the grid, down at its top. */
internal fun faceSwipeCancels(dx: Float, dy: Float, threshold: Float, gridAtTop: Boolean, startedInGrid: Boolean): Boolean {
    val ax = kotlin.math.abs(dx)
    val ay = kotlin.math.abs(dy)
    if (maxOf(ax, ay) <= threshold) return false
    if (!startedInGrid) return true
    if (ax > ay * 1.5f) return true
    return gridAtTop && dy > 0f && dy > ax * 1.5f
}

private class FacePickerState {
    var tab by mutableStateOf(FaceTab.SMILES)
    var holding by mutableStateOf<String?>(null)
    var revision by mutableStateOf(0)
}

@Composable
private fun FaceTabs(picker: FacePickerState, modifier: Modifier) {
    val ctx = LocalContext.current
    val held = picker.holding
    if (held != null) {
        Row(
            modifier.combinedClickableCompat { picker.holding = null }.padding(horizontal = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(held, color = Colors.fg, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            Action("Remove") {
                Faces.remove(ctx, held)
                picker.holding = null
                picker.revision++
            }
        }
        return
    }
    BoxWithConstraints(modifier, contentAlignment = Alignment.Center) {
        // Divide the distance between the centers of Paste and Settings into equal steps.
        val tabs = FaceTab.entries
        val step = (maxWidth + BAR_BUTTON_SIZE) / (tabs.size + 1)
        Row(Modifier.width(step * tabs.size)) {
            for (target in tabs) {
                val active = target == picker.tab
                Box(
                    Modifier.weight(1f).padding(horizontal = 4.dp).height(34.dp)
                        .clip(RoundedCornerShape(12.dp)).background(if (active) Colors.key else Color.Transparent)
                        .semantics { contentDescription = target.title; selected = active }
                        .combinedClickableCompat { picker.tab = target },
                    contentAlignment = Alignment.Center,
                ) {
                    when (target) {
                        FaceTab.TEXT -> BasicText(target.label, style = TextStyle(color = Colors.fg), autoSize = FaceSize, maxLines = 1)
                        else -> Text(target.label, fontSize = 19.sp, maxLines = 1)
                    }
                }
            }
        }
    }
}

private fun Modifier.faceSwipes(typist: Typist, grid: LazyGridState? = null) = pointerInput(grid) {
    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        val atTop = grid == null || !grid.canScrollBackward
        var last = down.position
        while (true) {
            val change = awaitPointerEvent(PointerEventPass.Initial).changes.firstOrNull { it.id == down.id } ?: break
            last = change.position
            if (!change.pressed) break
        }
        if (faceSwipeCancels(last.x - down.position.x, last.y - down.position.y, 48.dp.toPx(), atTop, startedInGrid = grid != null)) {
            typist.tick()
            typist.showKeys()
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun FacePanel(ui: UiState, typist: Typist, picker: FacePickerState, modifier: Modifier) {
    val ctx = LocalContext.current
    Faces.load(ctx)
    val change = picker.revision
    val tab = picker.tab
    val text = tab == FaceTab.TEXT
    val items = remember(change, tab) {
        when (tab) {
            FaceTab.SMILES -> Faces.of(ctx, Faces.emoji[0])
            FaceTab.HANDS -> Faces.of(ctx, Faces.emoji[1])
            FaceTab.TEXT -> Faces.textFaces(ctx)
        }
    }
    val copied = remember(change, tab, ui.inboxVersion) {
        if (tab == FaceTab.TEXT) Faces.copied(ctx)?.takeIf { it !in items } else null
    }
    val smiles = rememberLazyGridState()
    val hands = rememberLazyGridState()
    val textFaces = rememberLazyGridState()
    val state = when (tab) {
        FaceTab.SMILES -> smiles
        FaceTab.HANDS -> hands
        FaceTab.TEXT -> textFaces
    }
    LaunchedEffect(tab) { state.scrollToItem(0) }
    Column(modifier) {
        // Ask uses the suggestion row for its conversation.
        if (ui.ask != null) FaceTabs(picker, Modifier.fillMaxWidth().height(40.dp).faceSwipes(typist))
        // Fit a whole number of rows and settle at row boundaries. Each tab starts at the top.
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().faceSwipes(typist, state).padding(horizontal = 5.dp, vertical = 4.dp)) {
            val rows = (maxHeight / 38.dp).toInt().coerceAtLeast(1)
            val columns = if (text) 2 else (maxWidth / 41.dp).toInt().coerceIn(1, 10)
            val rowHeight = maxHeight / rows
            LazyVerticalGrid(
                columns = GridCells.Fixed(columns), state = state,
                flingBehavior = rememberSnapFlingBehavior(state, SnapPosition.Start),
                modifier = Modifier.fillMaxSize(),
            ) {
                if (items.isEmpty() && copied == null) item(span = { GridItemSpan(maxLineSpan) }) {
                    Box(Modifier.height(rowHeight).fillMaxWidth(), contentAlignment = Alignment.Center) {
                        BasicText("No picks", style = TextStyle(color = Colors.muted, fontSize = 14.sp), maxLines = 1)
                    }
                }
                if (copied != null) item(span = { GridItemSpan(maxLineSpan) }) {
                    Box(
                        Modifier.height(rowHeight).padding(3.dp).clip(RoundedCornerShape(8.dp)).background(Colors.key)
                            .combinedClickableCompat {
                                typist.tick()
                                Faces.add(ctx, Faces.kaomoji.first().first(), copied)
                                picker.revision++
                            }, contentAlignment = Alignment.Center,
                    ) { BasicText("+ $copied", style = TextStyle(color = Colors.accent), autoSize = FaceSize, maxLines = 1) }
                }
                items(items.size, span = { i -> GridItemSpan(if (text && items[i].length > 22) maxLineSpan else 1) }) { i ->
                    val f = items[i]
                    val bg = when {
                        f == picker.holding -> Colors.popupSel
                        text -> Colors.key
                        else -> Color.Transparent
                    }
                    Box(
                        Modifier.height(rowHeight).padding(if (text) 3.dp else 0.dp)
                            .clip(RoundedCornerShape(8.dp)).background(bg)
                            .combinedClickable(
                                onClick = { picker.holding = null; typist.insertFace(f) },
                                onLongClick = { typist.holdBuzz(); picker.holding = f },
                            ).padding(horizontal = 2.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        if (text) {
                            val flower = "◕‿◕" in f
                            // Display spacing only. Use the original face for saving and typing.
                            BasicText(
                                if (flower) f.replace("◕‿◕", "◕\u2009‿\u2009◕") else f,
                                style = TextStyle(color = Colors.fg, letterSpacing = if (flower) 1.sp else 0.sp),
                                autoSize = if (flower) FlowerSize else FaceSize, maxLines = 1,
                            )
                        }
                        else Text(f, fontSize = 25.sp, maxLines = 1)
                    }
                }
            }
        }
        // KeyboardView draws the row. Only the picker's taps and swipe gestures change.
        Row(
            Modifier.fillMaxWidth().faceSwipes(typist).padding(horizontal = KeySize.SIDE.dp)
                .height((KeySize.HEIGHT * typist.view.scale + KeySize.BOTTOM).dp),
        ) {
            for (key in typist.view.layout?.rows?.lastOrNull()?.keys.orEmpty()) {
                val label = when (key.kind) {
                    KeyKind.LETTERS -> "?123"
                    KeyKind.FACE -> "ABC"
                    KeyKind.SPACE -> "Space"
                    KeyKind.ENTER -> "Enter"
                    else -> key.label
                }
                Spacer(Modifier.weight(key.width).fillMaxHeight().semantics { contentDescription = label }
                    .combinedClickableCompat {
                        when (key.kind) {
                            KeyKind.SYMBOLS, KeyKind.LETTERS -> typist.showKeys(KeyPage.SYMBOLS)
                            KeyKind.FACE -> typist.showKeys(KeyPage.LETTERS)
                            KeyKind.CHAR -> typist.type(key.text)
                            else -> typist.press(key.kind)
                        }
                    })
            }
        }
    }
}

@Composable
private fun PanelKey(
    label: String, modifier: Modifier, bg: Color = Colors.mod, fg: Color = Colors.muted,
    fontSize: TextUnit = 15.sp, onTap: () -> Unit,
) {
    Box(
        modifier.fillMaxHeight().clip(RoundedCornerShape(6.dp)).background(bg).combinedClickableCompat(onTap),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, color = fg, fontSize = fontSize)
    }
}

/** A panel's or settings' button: a tick, as keys give (owner, 2026-11-15: haptics in more places). */
@OptIn(ExperimentalFoundationApi::class)
private fun Modifier.combinedClickableCompat(onClick: () -> Unit) = this.combinedClickable(onClick = { App.instance.tick?.invoke(); onClick() })

// --- dictation ---

/** The plain mic uses Whisper. Hold for a single recording until release. */
@Composable
private fun MicButton(typist: Typist) {
    Box(
        Modifier.padding(end = 4.dp).size(36.dp).clip(RoundedCornerShape(8.dp))
            .pointerInput(Unit) {
                detectTapGestures(
                    onTap = { typist.tick(); typist.voice.record(typist.currentLanguage(), held = false) },
                    onLongPress = { typist.voice.record(typist.currentLanguage()) },
                    onPress = {
                        var released = false
                        try { released = tryAwaitRelease() } finally { typist.voice.release(released) }
                    },
                )
            },
        contentAlignment = Alignment.Center,
    ) { Icon(Icons.mic, "Whisper", tint = Colors.muted, modifier = Modifier.size(20.dp)) }
}

// --- drawing a character ---

@Composable
private fun DrawPanel(ui: UiState, typist: Typist) {
    val strokes = remember { androidx.compose.runtime.mutableStateListOf<List<Triple<Float, Float, Long>>>() }
    var current by remember { mutableStateOf<List<Triple<Float, Float, Long>>>(emptyList()) }
    var read by remember { mutableStateOf<List<String>>(emptyList()) }
    val lang = typist.currentLanguage()
    LaunchedEffect(strokes.size) {
        if (strokes.isEmpty()) { read = emptyList(); return@LaunchedEffect }
        kotlinx.coroutines.delay(250)
        read = uk.ccez.keys.learn.InkReader.read(lang, strokes.toList())
    }
    Column(Modifier.fillMaxWidth().height(ui.keysHeightDp.dp).padding(horizontal = 6.dp, vertical = 6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(Modifier.fillMaxWidth().height(40.dp).horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
            read.forEach { c ->
                Text(
                    c,
                    color = Colors.fg,
                    fontSize = 22.sp,
                    modifier = Modifier.clip(RoundedCornerShape(8.dp)).combinedClickableCompat { typist.putDrawn(c); strokes.clear() }.padding(horizontal = 12.dp, vertical = 2.dp),
                )
            }
        }
        androidx.compose.foundation.Canvas(
            Modifier.fillMaxWidth().weight(1f).clip(RoundedCornerShape(10.dp)).background(Colors.key)
                .pointerInput(Unit) {
                    detectDragGestures(
                        onDragStart = { o -> current = listOf(Triple(o.x, o.y, System.currentTimeMillis())) },
                        onDragEnd = { if (current.size > 1) strokes.add(current); current = emptyList() },
                    ) { change, _ -> current = current + Triple(change.position.x, change.position.y, System.currentTimeMillis()) }
                },
        ) {
            val ink = Color(Colors.FG)
            (strokes + listOf(current)).forEach { s ->
                s.zipWithNext().forEach { (a, b) ->
                    drawLine(ink, androidx.compose.ui.geometry.Offset(a.first, a.second), androidx.compose.ui.geometry.Offset(b.first, b.second), strokeWidth = 6.dp.toPx(), cap = StrokeCap.Round)
                }
            }
        }
        Row(Modifier.fillMaxWidth().height(40.dp), horizontalArrangement = Arrangement.spacedBy(5.dp)) {
            PanelKey("ABC", Modifier.weight(1.3f), Colors.faceOn, Colors.accent) { typist.showKeys() }
            PanelKey("✕", Modifier.weight(1f)) { strokes.clear() }
            PanelKey("⌫", Modifier.weight(1.3f), fontSize = 22.sp) { typist.press(KeyKind.BACKSPACE) }
            PanelKey("↵", Modifier.weight(1.3f), Color(Colors.ENTER), Color(Colors.ENTER_FG)) { typist.press(KeyKind.ENTER) }
        }
    }
}

// --- clipboard history ---

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ClipsPanel(ui: UiState, typist: Typist) {
    val ctx = LocalContext.current
    var items by remember { mutableStateOf(uk.ccez.keys.learn.Clips.all(ctx)) }
    // The day's screenshots first (Android leaves them off the clipboard), then copies, two to a row.
    var shots by remember { mutableStateOf<List<Pair<android.net.Uri, androidx.compose.ui.graphics.ImageBitmap>>>(emptyList()) }
    androidx.compose.runtime.LaunchedEffect(ui.inboxVersion) {
        items = uk.ccez.keys.learn.Clips.all(ctx)
        shots = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
            uk.ccez.keys.learn.Shots.recent(ctx).mapNotNull { u -> uk.ccez.keys.learn.Shots.thumb(ctx, u)?.let { u to it.asImageBitmap() } }
        }
    }
    Column(
        Modifier.fillMaxWidth().height(ui.keysHeightDp.dp).verticalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 6.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (shots.isNotEmpty()) {
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                shots.forEach { (uri, bmp) ->
                    androidx.compose.foundation.Image(
                        bmp,
                        "Screenshot",
                        contentScale = androidx.compose.ui.layout.ContentScale.Crop,
                        modifier = Modifier.height(96.dp).width(54.dp).clip(RoundedCornerShape(8.dp))
                            .background(Colors.chip)
                            .combinedClickable(
                                onClick = {
                                    if (typist.sendShot(uri)) typist.showKeys()
                                },
                                onLongClick = { typist.holdBuzz(); ui.bigPicture = uri },
                            ),
                    )
                }
            }
        }
        // Pinned first, then the rest: short copies as chips filling each row, long
        // ones as two-line cards. Hold one: pin or delete it.
        var pins by remember { mutableStateOf(uk.ccez.keys.learn.Clips.pinned(ctx)) }
        var held by remember { mutableStateOf<String?>(null) }
        fun refresh() { items = uk.ccez.keys.learn.Clips.all(ctx); pins = uk.ccez.keys.learn.Clips.pinned(ctx) }
        @Composable
        fun Clip(t: String, pinned: Boolean, wide: Boolean) {
            val m = if (wide) Modifier.fillMaxWidth() else Modifier
            Row(
                m.clip(RoundedCornerShape(10.dp)).background(if (held == t) Color(0xFF3A3A3C) else Colors.chip)
                    .combinedClickable(
                        onClick = { if (held == t) held = null else { typist.paste(t); typist.showKeys() } },
                        onLongClick = { typist.holdBuzz(); held = t },
                    )
                    .padding(start = 12.dp, end = if (held == t) 4.dp else 12.dp, top = 9.dp, bottom = 9.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (pinned && held != t) { Icon(Icons.pin, null, tint = Colors.accent, modifier = Modifier.size(12.dp)); Spacer(Modifier.width(6.dp)) }
                Text(
                    t.replace('\n', ' '),
                    color = Colors.fg,
                    fontSize = 13.5.sp,
                    maxLines = if (wide) 2 else 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = if (wide) Modifier.weight(1f) else Modifier.widthIn(max = 220.dp),
                )
                if (held == t) {
                    Box(Modifier.width(34.dp).height(16.dp).clip(RoundedCornerShape(6.dp)).combinedClickable(onClick = {
                        uk.ccez.keys.learn.Clips.pin(ctx, t, !pinned); held = null; refresh()
                    }), contentAlignment = Alignment.Center) { Icon(Icons.pin, if (pinned) "Unpin" else "Pin", tint = if (pinned) Colors.accent else Colors.muted, modifier = Modifier.size(16.dp)) }
                    Box(Modifier.width(34.dp).height(16.dp).clip(RoundedCornerShape(6.dp)).combinedClickable(onClick = {
                        uk.ccez.keys.learn.Clips.remove(ctx, t); held = null; refresh()
                    }), contentAlignment = Alignment.Center) { Icon(Icons.trash, "Delete", tint = Colors.muted, modifier = Modifier.size(16.dp)) }
                }
            }
        }
        @Composable
        fun Group(list: List<String>, pinned: Boolean) {
            val (short, long) = list.partition { it.length <= 28 && '\n' !in it }
            if (short.isNotEmpty()) FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                short.forEach { Clip(it, pinned, wide = false) }
            }
            long.forEach { Clip(it, pinned, wide = true) }
        }
        if (pins.isNotEmpty()) {
            Group(pins, pinned = true)
            Box(Modifier.fillMaxWidth().padding(vertical = 2.dp).height(1.dp).background(Color(0xFF2A2A2C)))
        }
        Group(items.filter { it !in pins }, pinned = false)
    }
}

// --- settings ---

/** Every language the keyboard knows (data/languages.json): code → English name, own name, flag. */
object Langs {
    data class L(val code: String, val name: String, val own: String, val flag: String)
    private var all: List<L> = emptyList()

    fun all(ctx: Context): List<L> {
        if (all.isEmpty()) {
            val a = JSONObject(ctx.assets.open("languages.json").bufferedReader().readText()).getJSONArray("languages")
            all = (0 until a.length()).map { i -> a.getJSONArray(i).let { L(it.getString(0), it.getString(1), it.getString(2), it.getString(3)) } }
        }
        return all
    }

    fun of(ctx: Context, code: String) = all(ctx).firstOrNull { it.code == code }
}

/** Languages with a speech voice on the phone (installed, works offline). */
private object Voices {
    var ready by mutableStateOf<Set<String>?>(null)
    private var tts: TextToSpeech? = null

    fun load(ctx: Context) {
        if (ready != null || tts != null) return
        tts = TextToSpeech(ctx.applicationContext) { status ->
            val t = tts
            ready = if (status == TextToSpeech.SUCCESS && t != null) {
                runCatching {
                    t.voices.orEmpty()
                        .filter { !it.isNetworkConnectionRequired && TextToSpeech.Engine.KEY_FEATURE_NOT_INSTALLED !in it.features }
                        .map { v -> v.locale.language.let { OLD[it] ?: it } }
                        .toSet()
                }.getOrDefault(emptySet())
            } else {
                emptySet()
            }
            t?.shutdown()
            tts = null
        }
    }

    private val OLD = mapOf("iw" to "he", "in" to "id", "nb" to "no", "nn" to "no")
}

private enum class Page { MAIN, ADD, DEFAULT, DICTATION_SEND, LICENCES }

@Composable
private fun SettingsPanel(ui: UiState, typist: Typist, version: Int) {
    var page by remember { mutableStateOf(Page.MAIN) }
    val scroll = rememberScrollState()
    LaunchedEffect(page) { scroll.scrollTo(0) }
    Column(
        Modifier.fillMaxWidth().height(ui.keysHeightDp.dp).verticalScroll(scroll).padding(horizontal = 12.dp, vertical = 4.dp),
    ) {
        when (page) {
            Page.MAIN -> SettingsMain(version) { page = it }
            Page.DICTATION_SEND -> DictationSendMenu(version) { page = Page.MAIN }
            Page.ADD -> LanguageList("Add", version, { page = Page.MAIN }) { code ->
                set("languages.learning", JSONArray(learning() + code).toString())
                page = Page.MAIN
            }
            Page.DEFAULT -> LanguageList("Default language", version, { page = Page.MAIN }, includeAll = true) { code ->
                set("languages.default", "\"$code\"")
                page = Page.MAIN
            }
            Page.LICENCES -> Licences { page = Page.MAIN }
        }
        Spacer(Modifier.height(8.dp))
    }
}

private fun learning() = App.instance.engine.settingStrings("languages.learning")

private fun set(key: String, json: String) {
    App.instance.engine.setSetting(key, json)
    App.instance.settingsChanged()
}

@Composable
private fun SettingsMain(version: Int, go: (Page) -> Unit) {
    val ctx = LocalContext.current
    val e = App.instance.engine
    Heading("Buttons")
    TwoColumns(
        listOf(
            Triple(Icons.clip, "Clipboard", "buttons.clipboard"),
            Triple(Icons.face, "Face key", "buttons.face"),
            Triple(Icons.mic, "Dictation", "buttons.mic"),
            Triple(Icons.cam, "Camera text", "buttons.camera"),
        ),
        version,
    )
    val mode = remember(version) { DictationSend.current() }
    Row(
        Modifier.fillMaxWidth().height(44.dp).clip(RoundedCornerShape(10.dp))
            .combinedClickableCompat { go(Page.DICTATION_SEND) }.padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Icons.sendUp, null, tint = Colors.muted, modifier = Modifier.size(18.dp))
        Spacer(Modifier.width(10.dp))
        Text("Auto-send dictation", color = Colors.fg, fontSize = 13.5.sp, modifier = Modifier.weight(1f))
        Text("${mode.summary}   ›", color = Colors.muted, fontSize = 13.5.sp)
    }
    TwoColumns(
        listOf(
            Triple(Icons.tr, "Translate", "learning.strip"),
            // A word tapped in the strip, copied (owner, 2026-11-12).
            Triple(Icons.copy, "Copy words", "learning.copy_click"),
            Triple(Icons.vibrate, "Vibrate", "typing.vibrate"),
        ),
        version,
    )
    Heading("Typing")
    TwoColumns(
        listOf(
            Triple(Icons.check, "Autocorrect", "typing.autocorrect"),
            Triple(Icons.capital, "Capitals", "typing.capitals"),
            Triple(Icons.dot, "Double space .", "typing.double_space_period"),
            Triple(Icons.sound, "Sound", "typing.sound"),
            Triple(Icons.number, "Numbers", "typing.numbers"),
            Triple(Icons.swipe, "Swipe", "typing.swipe"),
            Triple(Icons.capital, "Telex (Tiếng Việt)", "typing.telex"),
            Triple(Icons.size, "Size", ""),
        ),
        version,
    )
    Heading("Learning")
    ComeBackRow(version)
    if (uk.ccez.keys.Connect.paired(ctx)) {
        var mac by remember { mutableStateOf(uk.ccez.keys.PhoneSpeech.enabled(ctx)) }
        Row(
            Modifier.fillMaxWidth().height(44.dp).combinedClickableCompat {
                mac = !mac
                uk.ccez.keys.PhoneSpeech.enable(ctx, mac)
            },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Use Mac voices", color = Colors.fg, fontSize = 13.5.sp, modifier = Modifier.weight(1f))
            Switch(mac)
        }
    }
    Heading("Languages")
    FlagGrid(learning(), version, go)
    Heading("Preview")
    TwoColumns(
        listOf(
            Triple(Icons.tr, "One language", "learning.strip_focus"),
            Triple(Icons.check, "Dim known", "learning.dim_known"),
        ),
        version,
    )
    PreviewFlags(version)
    Heading("Default language")
    val def = remember(version) { App.instance.text("languages.default") }
    val d = Langs.of(ctx, def)
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).combinedClickableCompat { go(Page.DEFAULT) }.padding(vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(d?.flag ?: def, fontSize = 22.sp)
        Spacer(Modifier.weight(1f))
        Text("›", color = Colors.muted, fontSize = 20.sp)
    }
    Heading("AI")
    AiSettings(version)
    Heading("About")
    if (!uk.ccez.keys.BuildConfig.STORE) {
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).combinedClickableCompat {
                ctx.startActivity(android.content.Intent(ctx, uk.ccez.keys.MainActivity::class.java)
                    .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK or android.content.Intent.FLAG_ACTIVITY_CLEAR_TOP))
            }.padding(vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Updates", color = Colors.fg, fontSize = 14.sp, modifier = Modifier.weight(1f))
            Text(uk.ccez.keys.BuildConfig.VERSION_NAME, color = Colors.muted, fontSize = 14.sp)
            Text("  ›", color = Colors.muted, fontSize = 20.sp)
        }
    }
    if (uk.ccez.keys.BuildConfig.STORE && uk.ccez.keys.BuildConfig.DONATE_URL.isNotEmpty()) {
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).combinedClickableCompat {
                ctx.startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(uk.ccez.keys.BuildConfig.DONATE_URL)).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
            }.padding(vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Donate", color = Colors.fg, fontSize = 14.sp, modifier = Modifier.weight(1f))
            Text("›", color = Colors.muted, fontSize = 20.sp)
        }
    }
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).combinedClickableCompat { go(Page.LICENCES) }.padding(vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("Licences", color = Colors.fg, fontSize = 14.sp, modifier = Modifier.weight(1f))
        Text("›", color = Colors.muted, fontSize = 20.sp)
    }
}

@Composable
private fun AiSettings(version: Int) {
    val ctx = LocalContext.current
    val e = App.instance.engine
    // The keyboard's own AI: DeepSeek (its address and model are settings: `keys set ai.model …`).
    val model = remember(version) { e.setting("ai.model").trim('"') }
    // Each key held, by name (`keys key add <name>` on the Mac); DeepSeek's always, so it can be pasted.
    fun held() = listOf(KeyNames.DEEPSEEK) + uk.ccez.keys.learn.Secrets.names(ctx).filter { it != KeyNames.DEEPSEEK }
    var names by remember(version) { mutableStateOf(held()) }
    // One key or app picked at a time; its actions show under it, as a
    // flag's do (owner, 2026-11-18: a Remove on every row read as a
    // column of buttons).
    var picked by remember { mutableStateOf<String?>(null) }
    names.forEach { name ->
        val title = if (name == KeyNames.DEEPSEEK) "DeepSeek · $model" else KeyNames.label(name)
        val id = "key:$name"
        KeyRow(name, title, version, open = picked == id, toggle = { picked = if (picked == id) null else id }) {
            names = held()
            picked = null
        }
    }
    // Apps given the keys (keyring/), or refused them: Remove makes one ask again.
    var apps by remember(version) { mutableStateOf(uk.ccez.keys.keyring.Keyring.decided(ctx)) }
    if (apps.isNotEmpty()) {
        Text("Apps", color = Colors.dim, fontSize = 11.sp, modifier = Modifier.padding(top = 12.dp, bottom = 6.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            apps.forEach { (pkg, ok) ->
                val id = "app:$pkg"
                Text(
                    uk.ccez.keys.keyring.Keyring.label(ctx, pkg),
                    color = if (ok) Colors.fg else Colors.dim,
                    fontSize = 13.sp,
                    textDecoration = if (ok) null else androidx.compose.ui.text.style.TextDecoration.LineThrough,
                    modifier = Modifier.clip(RoundedCornerShape(14.dp))
                        .background(if (picked == id) Colors.popupSel else Colors.key)
                        .combinedClickableCompat { picked = if (picked == id) null else id }
                        .padding(horizontal = 12.dp, vertical = 7.dp),
                )
            }
        }
        val app = picked?.takeIf { it.startsWith("app:") }?.removePrefix("app:")?.takeIf { p -> apps.any { it.first == p } }
        if (app != null) {
            Row(Modifier.fillMaxWidth().padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val ok = apps.firstOrNull { it.first == app }?.second == true
                Text(if (ok) "Allowed" else "Refused", color = Colors.dim, fontSize = 12.5.sp, modifier = Modifier.weight(1f))
                Action("Remove") {
                    uk.ccez.keys.keyring.Keyring.forget(ctx, app)
                    apps = uk.ccez.keys.keyring.Keyring.decided(ctx)
                    picked = null
                }
            }
        }
    }
    TwoColumns(listOf(Triple(Icons.spark, "Corrections", "ai.tips")), version)
}

/** One key: its name and "••••abcd" (or "None"); tapped, Paste and Remove under it. */
@Composable
private fun KeyRow(name: String, title: String, version: Int, open: Boolean, toggle: () -> Unit, changed: () -> Unit) {
    val ctx = LocalContext.current
    var hint by remember(version, name) { mutableStateOf(uk.ccez.keys.learn.Secrets.hint(ctx, name)) }
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp))
            .background(if (open) Colors.popupSel else Color.Transparent)
            .combinedClickableCompat(toggle)
            .padding(horizontal = 6.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(title, color = Colors.fg, fontSize = 13.5.sp, modifier = Modifier.weight(1f))
        Text(hint ?: "None", color = Colors.dim, fontSize = 13.sp)
    }
    if (open) {
        Row(Modifier.fillMaxWidth().padding(top = 6.dp, bottom = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
            // The key from the clipboard: copied wherever it lives, pasted here.
            Action("Paste") {
                val clip = ctx.getSystemService(android.content.ClipboardManager::class.java)?.primaryClip
                val text = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(ctx)?.toString()?.trim()
                if (!text.isNullOrEmpty() && !text.contains(' ')) {
                    uk.ccez.keys.learn.Secrets.set(ctx, name, text)
                    hint = uk.ccez.keys.learn.Secrets.hint(ctx, name)
                    // A key never stays in the clipboard history.
                    uk.ccez.keys.learn.Clips.remove(ctx, text)
                    toggle()
                }
            }
            if (hint != null) Action("Remove") { uk.ccez.keys.learn.Secrets.set(ctx, name, null); hint = null; changed() }
        }
    }
}

/** The learning order as numbered flags, five a row, + last; tap a flag to move or remove it. */
@Composable
private fun FlagGrid(order: List<String>, @Suppress("UNUSED_PARAMETER") version: Int, go: (Page) -> Unit) {
    val ctx = LocalContext.current
    var picked by remember { mutableStateOf<String?>(null) }
    val tiles = order.map { it as String? } + listOf(null)
    Column(Modifier.fillMaxWidth().padding(vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        tiles.chunked(5).forEach { row ->
            FlagRow(row, order, picked, ctx, go) { picked = it }
            // Its buttons right under the flag tapped (owner, 2026-11-15: under the last row, they were off screen).
            val p = picked
            if (p != null && p in row) FlagActions(p, order, ctx) { picked = null }
        }
    }
}

@Composable
private fun FlagRow(row: List<String?>, order: List<String>, picked: String?, ctx: Context, go: (Page) -> Unit, pick: (String?) -> Unit) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        row.forEach { code ->
            val i = if (code == null) -1 else order.indexOf(code)
            Box(
                Modifier.weight(1f).height(52.dp).clip(RoundedCornerShape(12.dp))
                    .background(if (code != null && code == picked) Colors.popupSel else Colors.key)
                    .combinedClickableCompat { if (code == null) go(Page.ADD) else pick(if (picked == code) null else code) },
                contentAlignment = Alignment.Center,
            ) {
                if (code == null) {
                    Text("+", color = Colors.accent, fontSize = 22.sp)
                } else {
                    Text(Langs.of(ctx, code)?.flag ?: code, fontSize = 26.sp)
                    Text(
                        "${i + 1}",
                        color = Colors.muted,
                        fontSize = 10.sp,
                        fontWeight = FontWeight.Bold,
                        modifier = Modifier.align(Alignment.BottomEnd).padding(end = 5.dp, bottom = 2.dp),
                    )
                }
            }
        }
        repeat(5 - row.size) { Spacer(Modifier.weight(1f)) }
    }
}

@Composable
private fun FlagActions(p: String, order: List<String>, ctx: Context, removed: () -> Unit) {
    val i = order.indexOf(p)
    fun move(to: Int) {
        val l = order.toMutableList()
        l.add(to.coerceIn(0, l.lastIndex), l.removeAt(i))
        set("languages.learning", JSONArray(l).toString())
    }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(Langs.of(ctx, p)?.name ?: p, color = Colors.fg, fontSize = 13.sp, modifier = Modifier.weight(1f))
        if (i > 0) Action("First") { move(0) }
        if (i > 0) Action("Earlier") { move(i - 1) }
        if (i < order.lastIndex) Action("Later") { move(i + 1) }
        Action("Remove") {
            set("languages.learning", JSONArray(order - p).toString())
            val hidden = App.instance.engine.settingStrings("learning.strip_hidden")
            if (p in hidden) set("learning.strip_hidden", JSONArray(hidden.filter { it != p }).toString())
            removed()
        }
    }
}

/** Learning languages to preview in the strip: tapped to show or hide. */
@Composable
private fun PreviewFlags(version: Int) {
    val ctx = LocalContext.current
    val order = remember(version) { learning().filterNot { uk.ccez.keys.learn.englishPreview(it) } }
    val hidden = remember(version) { App.instance.engine.settingStrings("learning.strip_hidden") }
    val hiddenSet = remember(hidden) { hidden.toSet() }
    val shape = RoundedCornerShape(10.dp)
    FlowRow(
        Modifier.fillMaxWidth().padding(vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        order.forEach { code ->
            val shown = code !in hiddenSet
            Box(
                Modifier.width(44.dp).height(36.dp).clip(shape)
                    .let { m -> if (shown) m.background(Colors.key) else m.border(1.dp, Colors.line, shape) }
                    .combinedClickableCompat {
                        val next = if (shown) hidden + code else hidden.filter { it != code }
                        set("learning.strip_hidden", JSONArray(next).toString())
                    },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    Langs.of(ctx, code)?.flag ?: code,
                    fontSize = 20.sp,
                    modifier = if (shown) Modifier else Modifier.graphicsLayer { alpha = 0.3f },
                )
            }
        }
    }
}

@Composable
private fun Action(label: String, onTap: () -> Unit) = Text(
    label,
    color = Colors.fg,
    fontSize = 12.5.sp,
    modifier = Modifier.clip(RoundedCornerShape(14.dp)).background(Colors.chip).combinedClickableCompat(onTap).padding(horizontal = 10.dp, vertical = 6.dp),
)

/** Languages to choose from, by name, with 🔊 where the phone has a voice for it. */
@Composable
private fun LanguageList(title: String, @Suppress("UNUSED_PARAMETER") version: Int, back: () -> Unit, includeAll: Boolean = false, pick: (String) -> Unit) {
    val ctx = LocalContext.current
    LaunchedEffect(Unit) { Voices.load(ctx) }
    val voices = Voices.ready
    BackRow(title, back)
    val skip = if (includeAll) emptySet() else learning().toSet()
    Langs.all(ctx).filter { it.code !in skip }.forEach { l ->
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).combinedClickableCompat { pick(l.code) }.padding(vertical = 9.dp, horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(l.flag, fontSize = 20.sp)
            Spacer(Modifier.width(12.dp))
            Text(l.name, color = Colors.fg, fontSize = 14.sp)
            if (l.own != l.name) {
                Spacer(Modifier.width(8.dp))
                Text(l.own, color = Colors.dim, fontSize = 13.sp, maxLines = 1)
            }
            Spacer(Modifier.weight(1f))
            if (voices != null && l.code in voices) Icon(Icons.sound, "Voice", tint = Colors.muted, modifier = Modifier.size(18.dp))
        }
    }
}

@Composable
private fun DictationSendMenu(version: Int, back: () -> Unit) {
    val current = remember(version) { DictationSend.current() }
    BackRow("Auto-send dictation", back)
    for (mode in DictationSend.entries) {
        val active = current == mode
        Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).clip(RoundedCornerShape(10.dp))
            .selectable(active, role = Role.RadioButton) {
                set(DictationSend.KEY, mode.code.toString())
                back()
            }.padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(mode.label, color = if (active) Colors.accent else Colors.fg,
                fontSize = 14.sp, modifier = Modifier.weight(1f))
            if (active) Icon(Icons.check, null, tint = Colors.accent, modifier = Modifier.size(20.dp))
        }
    }
}

@Composable
private fun BackRow(title: String, back: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).combinedClickableCompat(back).padding(vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("‹", color = Colors.fg, fontSize = 22.sp, modifier = Modifier.padding(end = 12.dp))
        Text(title, color = Colors.fg, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun Licences(back: () -> Unit) {
    BackRow("Licences", back)
    listOf(
        Triple("Keys", "The keyboard", "MIT"),
        Triple("wordfreq", "Word lists · Robyn Speer", "CC BY-SA 4.0"),
        Triple("Wiktionary", "German capitals · via kaikki.org", "CC BY-SA 4.0"),
        Triple("Tatoeba", "Next words, joined words · tatoeba.org", "CC BY 2.0 FR"),
        Triple("Unihan", "Hanzi readings · Unicode", "Unicode v3"),
        Triple("JmdictFurigana", "Doublevil · JMdict (EDRDG)", "CC BY-SA 4.0"),
        Triple("Make Me a Hanzi", "Components and strokes", "LGPL 3+ · Arphic"),
        Triple("UniFFI", "Rust ↔ Kotlin · Mozilla", "MPL 2.0"),
        Triple("Cohere Transcribe 2 Nano", "Dictation · Cohere", "Apache 2.0"),
        Triple("transcribe.cpp · ggml", "Speech recognition", "MIT"),
        Triple("JNA", "Native calls", "Apache 2.0"),
        Triple("Jetpack Compose", "Panels · Google", "Apache 2.0"),
    ).forEach { (name, what, licence) ->
        Row(Modifier.fillMaxWidth().padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(name, color = Colors.fg, fontSize = 14.sp)
                Text(what, color = Colors.dim, fontSize = 12.sp)
            }
            Text(licence, color = Colors.muted, fontSize = 12.sp)
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(Colors.line))
    }
}

@Composable
private fun Heading(t: String) = Text(
    t.uppercase(),
    color = Colors.dim,
    fontSize = 11.sp,
    letterSpacing = 0.8.sp,
    modifier = Modifier.padding(top = 14.dp, bottom = 4.dp),
)

/**
 * Two settings a row; the whole cell is the switch. `version` makes it
 * redraw when a setting changes (the values come from the core, which
 * Compose can't watch).
 */
@Composable
private fun TwoColumns(rows: List<Triple<ImageVector, String, String>>, version: Int) {
    val app = App.instance
    Column {
        rows.chunked(2).forEach { pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                pair.forEach { (icon, label, key) ->
                    val on = remember(version, key) { key.isNotEmpty() && app.flag(key) }
                    Row(
                        Modifier.weight(1f).height(44.dp).clip(RoundedCornerShape(10.dp))
                            .let { m -> if (key.isEmpty()) m else m.combinedClickableCompat { set(key, (!on).toString()) } }
                            .padding(horizontal = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(icon, null, tint = Colors.muted, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(10.dp))
                        // Two lines when long ("Telex (Tiếng Việt)" was cut off).
                        Text(label, color = Colors.fg, fontSize = 13.5.sp, lineHeight = 15.sp, modifier = Modifier.weight(1f), maxLines = 2)
                        if (key.isEmpty()) SizeStepper(version) else Switch(on)
                    }
                }
                if (pair.size == 1) Spacer(Modifier.weight(1f))
            }
        }
    }
}

@Composable
private fun Switch(on: Boolean) {
    val x by androidx.compose.animation.core.animateDpAsState(if (on) 14.dp else 0.dp, tween(120), label = "switch")
    Box(Modifier.width(32.dp).height(18.dp).clip(RoundedCornerShape(10.dp)).background(if (on) Colors.switchOn else Colors.switchOff)) {
        Box(Modifier.padding(2.dp).offset(x = x).size(14.dp).clip(RoundedCornerShape(7.dp)).background(if (on) Colors.accent else Color(0xFF8A8A8A)))
    }
}

/** How soon a review word comes back after Again (a new word's first Good stays 10 min, and the core's FSRS takes it from there). */
@Composable
private fun ComeBackRow(version: Int) {
    val now = remember(version) { App.instance.engine.setting("learning.comeback").toIntOrNull() ?: 2 }
    Row(Modifier.fillMaxWidth().height(44.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Text("Come back", color = Colors.fg, fontSize = 13.5.sp, modifier = Modifier.weight(1f))
        (1..5).forEach { n ->
            Text(
                "$n min",
                color = if (n == now) Colors.accent else Colors.fg,
                fontSize = 12.5.sp,
                modifier = Modifier.clip(RoundedCornerShape(14.dp)).background(if (n == now) Colors.faceOn else Colors.chip)
                    .combinedClickableCompat { set("learning.comeback", n.toString()) }.padding(horizontal = 10.dp, vertical = 6.dp),
            )
        }
    }
}

@Composable
private fun SizeStepper(version: Int) {
    val now = remember(version) { App.instance.engine.setting("keyboard.height").toIntOrNull() ?: 100 }
    fun to(v: Int) = set("keyboard.height", v.coerceIn(80, 130).toString())
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("−", color = Colors.fg, fontSize = 18.sp, modifier = Modifier.clip(RoundedCornerShape(8.dp)).combinedClickableCompat { to(now - 5) }.padding(horizontal = 10.dp, vertical = 4.dp))
        Text("$now", color = Colors.muted, fontSize = 12.sp)
        Text("+", color = Colors.fg, fontSize = 18.sp, modifier = Modifier.clip(RoundedCornerShape(8.dp)).combinedClickableCompat { to(now + 5) }.padding(horizontal = 10.dp, vertical = 4.dp))
    }
}

// --- icons (stroked, 24-unit paths) ---

internal object Icons {
    private fun stroke(vararg paths: String) = ImageVector.Builder(defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f).apply {
        paths.forEach {
            addPath(
                addPathNodes(it),
                stroke = SolidColor(Color.White),
                strokeLineWidth = 1.7f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            )
        }
    }.build()

    val tools = stroke("M4 4h6v6H4z", "M14 4h6v6h-6z", "M4 14h6v6H4z", "M14 14h6v6h-6z")
    val pin = stroke("M9 4h6l-1 5 3 3H7l3-3z", "M12 12v8")
    val trash = stroke("M5 7h14", "M10 7V5h4v2", "M7 7l1 12h8l1-12")
    val clip = stroke("M7 4h10a2 2 0 0 1 2 2v13a2 2 0 0 1 -2 2h-10a2 2 0 0 1 -2 -2v-13a2 2 0 0 1 2 -2z", "M9 4V3h6v1", "M9 10h6M9 14h6")
    val paste = stroke("M8 5H5a1 1 0 0 0-1 1v14a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1V6a1 1 0 0 0-1-1h-3", "M8 3h8v4H8z", "M12 10v7m-3-3 3 3 3-3")
    val gear = stroke(
        "M15 12a3 3 0 1 1 -6 0a3 3 0 1 1 6 0z",
        "M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z",
    )
    val face = stroke("M21 12a9 9 0 1 1 -18 0a9 9 0 1 1 18 0z", "M8.5 14.5a4.5 4.5 0 0 0 7 0", "M9 9.5h.01M15 9.5h.01")
    val check = stroke("M4 12l5 5L20 6")
    val cancel = stroke("M6 6l12 12M18 6L6 18")
    val keyboard = stroke(
        "M4 5h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z",
        "M6 9h.1M10 9h.1M14 9h.1M18 9h.1M6 12h.1M10 12h.1M14 12h.1M18 12h.1M8 15h8",
    )
    // The review line's answers (owner, 2026-11-15: not smiley faces): two ticks, one tick, again.
    val easy = stroke("M2.5 12.5l4 4L15 8", "M10.5 15.5l1 1L21.5 7")
    val medium = stroke("M5 12.5l4.5 4.5L19 7.5")
    val hard = stroke("M4 12a8 8 0 1 0 2.3 -5.6", "M4 4v4h4")
    val capital = stroke("M5 19l6-14 6 14", "M7.5 13.5h7", "M19 9V5M17 7l2-2 2 2")
    val dot = stroke("M4 17h3M10 17h3", "M18 17h.01")
    val vibrate = stroke("M10 4h4a1.5 1.5 0 0 1 1.5 1.5v13a1.5 1.5 0 0 1 -1.5 1.5h-4a1.5 1.5 0 0 1 -1.5 -1.5v-13a1.5 1.5 0 0 1 1.5 -1.5z", "M4 9v6M20 9v6")
    val inspect = stroke("M16.5 10a6.5 6.5 0 1 1 -13 0a6.5 6.5 0 1 1 13 0", "M15 15l6 6")
    val back = stroke("M20 12H4l7-7M4 12l7 7")
    val sound = stroke("M4 9h4l5-4v14l-5-4H4z", "M16.5 8.5a5 5 0 0 1 0 7")
    val cam = stroke("M4 8h3l1.5-2h7L17 8h3v11H4z", "M15.5 13a3.5 3.5 0 1 1 -7 0a3.5 3.5 0 1 1 7 0z")
    val mic = stroke("M9 6a3 3 0 0 1 6 0v5a3 3 0 0 1 -6 0z", "M5 11a7 7 0 0 0 14 0M12 18v3")
    val micSettings = stroke(
        "M5 5.7a3 3 0 0 1 6 0v5.5a3 3 0 0 1-6 0z",
        "M1.5 11.3a6.5 6.5 0 0 0 13 0M8 17.8v3.5M5.5 21.3h5",
        "M21.15 5.8a2.95 2.95 0 1 1-5.9 0 2.95 2.95 0 1 1 5.9 0z",
        "M18.2 1.45v1.4m0 5.9v1.4M13.85 5.8h1.4m5.9 0h1.4M15.12 2.72l1 1m4.16 4.16 1 1M15.12 8.88l1-1m4.16-4.16 1-1",
    )
    val tr = stroke("M3 5h9M7.5 3v2M5 5c.5 3 2.5 5.5 5.5 7M10 5c-.7 3.5-3 6-6 7.5", "M13 20l4-10 4 10M14.5 16.5h5")
    val spark = stroke("M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z", "M19 16l.7 1.8 1.8.7-1.8.7L19 21l-.7-1.8-1.8-.7 1.8-.7z")
    val book = stroke("M4 5.5A2.5 2.5 0 0 1 6.5 3H20v15H6.5A2.5 2.5 0 0 0 4 20.5z", "M4 20.5A2.5 2.5 0 0 0 6.5 23H20v-5")
    val swipe = stroke("M3 15c3-6 5-8 7-5s3 4 5-1 4-3 6 0")
    val number = stroke("M5 9l2-1.5V16", "M10.5 9.5a2 2 0 0 1 4 .5c0 2-4 3.5-4 6h4", "M17.5 8h3l-2 3a2.5 2.5 0 1 1-1.5 4.5")
    val copy = stroke("M9 9h10a1 1 0 0 1 1 1v10a1 1 0 0 1 -1 1h-10a1 1 0 0 1 -1 -1v-10a1 1 0 0 1 1 -1z", "M5 15a1 1 0 0 1 -1 -1v-10a1 1 0 0 1 1 -1h10a1 1 0 0 1 1 1v1")
    val size = stroke("M4 9h16M4 15h16", "M12 3v4M12 17v4")
    val sendUp = stroke("M12 20V4", "M5 11l7-7 7 7")
}
