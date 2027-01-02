package uk.ccez.keys.learn

import android.Manifest
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.content.pm.PackageManager
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Build
import android.os.Bundle
import android.os.IBinder
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.speech.RecognitionListener
import android.speech.RecognitionSupport
import android.speech.RecognitionSupportCallback
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import java.util.Locale
import kotlin.coroutines.resume
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import uk.ccez.keys.App
import uk.ccez.whisper.IWhisper

/** Recognisers want a region ("fr" alone is refused as unsupported). */
private val REGION = mapOf(
    "en" to "en-US", "fr" to "fr-FR", "de" to "de-DE", "es" to "es-ES", "zh" to "zh-CN", "ja" to "ja-JP", "ko" to "ko-KR",
    "pt" to "pt-PT", "ar" to "ar-SA", "hi" to "hi-IN", "ru" to "ru-RU", "pl" to "pl-PL", "id" to "id-ID", "tr" to "tr-TR",
    "it" to "it-IT", "no" to "nb-NO", "cs" to "cs-CZ", "el" to "el-GR", "fa" to "fa-IR", "th" to "th-TH", "vi" to "vi-VN",
    "ro" to "ro-RO", "bg" to "bg-BG", "hu" to "hu-HU", "hy" to "hy-AM", "nl" to "nl-NL", "sv" to "sv-SE", "uk" to "uk-UA", "he" to "he-IL",
)

/** What the voice panel shows. */
enum class VoicePhase { STARTING, LISTENING, PROCESSING, FINISHING, ERROR }

internal enum class DictationSend(val code: Int, val label: String, val summary: String) {
    MANUAL(0, "Off · Insert text only", "Off"),
    COUNTDOWN(1, "3 seconds after I pause", "After 3s"),
    IMMEDIATE(2, "As soon as I pause", "On pause");

    companion object {
        const val KEY = "dictation.auto_send"
        fun current(): DictationSend = entries.firstOrNull { it.code == App.instance.number(KEY) } ?: MANUAL
    }
}

data class VoiceState(
    val lang: String,
    val phase: VoicePhase = VoicePhase.STARTING,
    val heard: String = "",
    val held: Boolean = false,
    val startedAt: Long = 0,
    val problem: String? = null,
    val selected: SpokenChoice? = null,
    val sendIn: Int = 0,
    val redoing: Boolean = false,
    val changed: IntRange? = null,
    val tools: Boolean = false,
    val manualOnly: Boolean = held,
) {
    /** Retry is a tap, even after a hold. Keep the chosen mic and send policy. */
    internal fun retry() = VoiceState(lang, tools = tools, manualOnly = manualOnly)
}

/** Editing cancels both the visible countdown and any results still in
 * flight. Only speech started after the edit can arm another send. */
internal class PhraseSendGate {
    private var manualThrough = 0
    fun edited(latest: Int) { manualThrough = latest }
    fun allows(phrase: Int, latest: Int) = phrase > manualThrough && phrase == latest
}

private fun VoiceState.applied(draft: SpeechDraft, target: SpokenChoice): VoiceState {
    val end = target.start + target.word.length + draft.text.length - heard.length
    return copy(heard = draft.text, selected = null, redoing = false, changed = target.start until end)
}

/** A cancelled attempt can finish after a new one at the same offset.
 * Compare the actual request, not just the word or its position. */
internal fun VoiceState.corrected(draft: SpeechDraft, target: SpokenChoice, words: String): VoiceState {
    if (!redoing || selected !== target) return this
    return if (draft.replaceSpoken(target, words)) applied(draft, target) else copy(redoing = false)
}

/** Android may list other regions or use cmn-Hans-CN for the Simplified Chinese keyboard. */
internal fun installedSpeechTag(lang: String, installed: List<String>): String? {
    val wanted = REGION[lang] ?: lang
    val tags = installed.map { it.replace('_', '-') }
    if (tags.any { it.equals(wanted, true) || it.equals(wanted.substringBefore('-'), true) }) return wanted
    if (lang == "zh") {
        return tags.firstOrNull {
            it.lowercase() in setOf("cmn-hans-cn", "cmn-hans", "cmn-cn", "zh-hans-cn", "zh-hans", "zh-sg")
        }
    }
    return tags.firstOrNull { it.substringBefore('-').equals(wanted.substringBefore('-'), true) }
}

/** The shared mic prefers Cohere. The Tools mic always selects Whisper. */
class Voice(
    private val ctx: Context,
    private val onState: (VoiceState?) -> Unit,
    private val canAutoSend: () -> Boolean,
    private val doneSends: () -> Boolean,
    private val onText: (String, List<SpokenChoice>, Boolean) -> Unit,
) {
    companion object {
        /** Recordings whose field is gone but whose last words aren't read yet. */
        private val waiting = java.util.concurrent.atomic.AtomicInteger()
        val reading get() = waiting.get() > 0
    }

    private val app = App.instance
    private var recognizer: SpeechRecognizer? = null
    private var live: SpeechDraft? = null
    private var pending: Job? = null
    private var timeout: Job? = null
    private var countdown: Job? = null
    private var sendGate = PhraseSendGate()
    private var androidPhrase = 0
    private val latestPhrase get() = recording?.sound?.phrasesStarted ?: androidPhrase
    private var state: VoiceState? = null
    private class Phrase(val clip: SpeechClip, val replacement: SpokenChoice?)
    private class Capture(val mic: AudioRecord, val held: Boolean, var replacement: SpokenChoice?) {
        val sound = SpeechAudio(held)
        // Bounded by the session's ten minutes of PCM. One consumer keeps phrases in order.
        // A null requests a preview of the current phrase. Only one can be queued.
        val phrases = Channel<Phrase?>(Channel.UNLIMITED)
        @Volatile var previews = false
        @Volatile var send = false
        /** Done was tapped. The reader takes what the microphone still holds, then ends the recording. */
        @Volatile var submitted = false
        /** The field went away. Its speech is still read to the end, then saved here. */
        @Volatile var leave: ((String) -> Unit)? = null
        /** A phrase could not be read. Show the draft instead of inserting it. */
        var failed = false
        private var ended = false

        /** The reader, or a watchdog if the microphone stalls. Call under the lock. */
        fun endMic(release: Boolean) {
            if (ended) return
            runCatching { mic.stop() }
            if (release) { mic.release(); ended = true }
        }

        // Under the capture lock. Tag the audio here so decoder latency
        // cannot move a correction into the sentence or vice versa.
        fun enqueue(clip: SpeechClip) {
            phrases.trySend(Phrase(clip, replacement))
            // Silence while waiting for a correction must not use it up.
            if (clip.heard) replacement = null
        }

        fun boundary(next: SpokenChoice?) {
            sound.drain()?.let(::enqueue)
            replacement = next
        }
    }
    @Volatile private var recording: Capture? = null
    /** Also while its last words are being read, after the microphone closed. */
    private var capture: Capture? = null
    /** Hands Android's recognizer over to finish its phrase without us. */
    private var detach: ((SpokenChoice?, (String) -> Unit) -> Unit)? = null
    private var leaving: (() -> Unit)? = null
    /** The field was reset after Done. It may be another one now, so ask again. */
    private var confirm = false
    /** Done was tapped, not a pause, a released hold or the time limit. */
    private var done = false
    private var rms = 0f
    private var lastRms = 0L

    /** Some Android services send no level events. Never simulate microphone activity. */
    fun level(): Float = recording?.sound?.level ?: if (SystemClock.elapsedRealtime() - lastRms < 180) rms else 0f

    fun allowed() = ctx.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    private fun set(s: VoiceState?) {
        state = s
        onState(s)
    }

    private fun cancelSend() {
        countdown?.cancel()
        countdown = null
        state?.takeIf { it.sendIn != 0 }?.let { set(it.copy(sendIn = 0)) }
    }

    /** Only a newly completed phrase can arm this. Empty retries never extend
     * the countdown. A tap or fresh speech returns the draft to the user. */
    private fun offerAutoSend(draft: SpeechDraft, phrase: Int) {
        fun quiet() = sendGate.allows(phrase, latestPhrase)
        val current = state ?: return
        if (current.manualOnly || current.selected != null || current.phase == VoicePhase.FINISHING ||
            draft.text.isBlank() || !quiet() || !canAutoSend()) return
        cancelSend()
        if (DictationSend.current() == DictationSend.IMMEDIATE) {
            autoSend()
            return
        }
        countdown = app.scope.launch(Dispatchers.Main) {
            for (seconds in 3 downTo 1) {
                val shown = state ?: return@launch
                set(shown.copy(sendIn = seconds))
                repeat(10) {
                    delay(100)
                    if (!quiet()) return@launch cancelSend()
                }
            }
            if (live !== draft || state?.phase != VoicePhase.LISTENING ||
                DictationSend.current() != DictationSend.COUNTDOWN || !canAutoSend() || !quiet())
                return@launch cancelSend()
            autoSend()
        }
    }

    /** Check the audio since the last phrase before sending. The meter may
     * have missed a quiet continuation. */
    private fun autoSend() {
        val capture = recording ?: return deliver(send = true)
        capture.send = true
        submit(capture)
    }

    fun selectWord(start: Int, word: String) {
        cancelSend()
        sendGate.edited(latestPhrase)
        val current = state ?: return
        val draft = live ?: return
        if (current.phase == VoicePhase.FINISHING || current.redoing) return
        if (current.selected?.start == start) {
            draft.dismissSelection()
            return set(current.copy(heard = draft.text, selected = null))
        }
        val choice = draft.select(start, word) ?: return
        val before = draft.text.take(choice.start + word.length).takeLast(320)
        val fixes = if (word.length in 2..39) app.engine.correctionsAt(current.lang, before, word, "") else emptyList()
        val options = (choice.alternatives + fixes).filterNot { it.equals(word, true) }
            .map { if (word.first().isUpperCase()) it.replaceFirstChar(Char::uppercase) else it }
            .distinctBy { it.lowercase() }.take(3)
        set(current.copy(heard = draft.text, selected = choice.copy(alternatives = options), changed = null))
    }

    fun replaceWord(target: SpokenChoice, value: String) {
        val current = state ?: return
        val draft = live ?: return
        if (current.selected !== target || current.redoing || current.phase == VoicePhase.FINISHING) return
        sendGate.edited(latestPhrase)
        if (draft.replace(target, value)) set(current.applied(draft, target))
    }

    fun redoWord(target: SpokenChoice) {
        val current = state ?: return
        if (current.selected !== target || current.redoing) return
        changeRedo(current.copy(selected = target.copy(), redoing = true))
    }

    fun cancelRedo() {
        val current = state?.takeIf { it.redoing } ?: return
        changeRedo(current.copy(redoing = false))
    }

    private fun changeRedo(next: VoiceState) {
        val draft = live ?: return
        if (next.phase == VoicePhase.FINISHING || next.held) return
        cancelSend()
        sendGate.edited(latestPhrase)
        val capture = recording
        if (capture != null) {
            synchronized(capture) { capture.boundary(next.selected.takeIf { next.redoing }) }
            set(next.copy(sendIn = 0))
        } else {
            // Android owns its microphone. Finish the displayed partial and
            // use a new listener so late callbacks cannot edit this request.
            draft.endPhrase()
            start(next.copy(phase = VoicePhase.STARTING, sendIn = 0), draft)
        }
    }

    private fun listening() {
        val current = state ?: return
        if (current.phase != VoicePhase.STARTING) return
        val start = current.startedAt.takeIf { it != 0L } ?: SystemClock.elapsedRealtime()
        set(current.copy(phase = VoicePhase.LISTENING, startedAt = start))
    }

    fun start(lang: String) = start(VoiceState(lang), SpeechDraft(lang))

    fun retry() {
        val failed = state?.takeIf { it.phase == VoicePhase.ERROR && it.heard.isEmpty() } ?: return
        val initial = failed.retry()
        if (initial.tools) record(initial, SpeechDraft(initial.lang), cohere = false)
        else start(initial.lang)
    }

    private fun start(initial: VoiceState, draft: SpeechDraft) {
        stop()
        // Android listens to one at a time.
        leaving?.invoke()
        val lang = initial.lang
        set(initial)
        if (!allowed()) return problem("mic")
        if (Build.VERSION.SDK_INT >= 28 && app.flag(CohereModel.KEY) && CohereModel.supports(lang)) {
            if (CohereModel.ready(app)) return record(initial, draft, cohere = true)
            app.scope.launch { CohereModel.prepare(app) }
        }
        val r = runCatching {
            if (Build.VERSION.SDK_INT >= 31 && SpeechRecognizer.isOnDeviceRecognitionAvailable(ctx))
                SpeechRecognizer.createOnDeviceSpeechRecognizer(ctx) else null
        }.getOrNull() ?: return record(initial, draft, cohere = false)
        recognizer = r
        val request = intent(lang)
        live = draft
        // The field may have been reset since.
        fun whisperInstead() =
            record(initial.copy(manualOnly = state?.manualOnly ?: initial.manualOnly), draft, cohere = false)
        var left: ((String) -> Unit)? = null
        var asked: SpokenChoice? = null
        fun endLeft(words: String) {
            val save = left ?: return
            left = null
            leaving = null
            waiting.decrementAndGet()
            val target = asked
            if (target == null) draft.endPhrase(words) else {
                draft.endPhrase()
                draft.replaceSpoken(target, words)
            }
            runCatching { r.cancel() }
            r.destroy()
            save(draft.text)
        }
        detach = { target, save ->
            left = save
            asked = target
            leaving = { endLeft("") }
            waiting.incrementAndGet()
            app.scope.launch(Dispatchers.Main) {
                delay(2500)
                endLeft("")
            }
            try { r.stopListening() } catch (_: RuntimeException) { endLeft("") }
        }
        r.setRecognitionListener(object : RecognitionListener {
            private var speechStarted = false
            private var fastFailures = 0
            private var began = SystemClock.elapsedRealtime()

            private fun result(b: Bundle?) =
                b?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull().orEmpty()

            // Some recognizers start with partials or a final result alone.
            private fun speech() {
                cancelSend()
                if (!speechStarted) androidPhrase++
                speechStarted = true
            }

            override fun onPartialResults(b: Bundle?) {
                if (left != null && asked == null) draft.preview(result(b))
                if (recognizer !== r) return
                val words = result(b)
                if (words.isNotBlank()) speech()
                if (state?.redoing != true) draft.preview(words)
                listening()
                state?.let { set(it.copy(heard = draft.text)) }
            }

            private fun alternatives(b: Bundle?, words: String): List<SpokenChoice> {
                val others = b?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.drop(1).orEmpty()
                val spans = if (b != null && Build.VERSION.SDK_INT >= 34) spans(b, words) else emptyList()
                return speechChoices(words, others, spans)
            }

            override fun onResults(b: Bundle?) {
                endLeft(result(b))
                if (recognizer !== r) return
                val words = result(b)
                nextPhrase(words, alternatives(b, words))
            }

            private fun nextPhrase(words: String, alternatives: List<SpokenChoice> = emptyList()) {
                if (recognizer !== r) return
                if (words.isNotBlank()) speech()
                val current = state ?: return
                val target = current.selected.takeIf { current.redoing }
                val next = if (target != null) current.corrected(draft, target, words)
                    else current.also { draft.endPhrase(words, alternatives) }
                if (current.phase == VoicePhase.FINISHING) return deliver()
                if (target == null && words.isNotBlank()) offerAutoSend(draft, androidPhrase)
                if (recognizer !== r) return
                // Wait for a terminal callback before starting another request. A broken
                // service returning immediately must not repeatedly open the microphone.
                val now = SystemClock.elapsedRealtime()
                fastFailures = if (words.isBlank() && now - began < 400) fastFailures + 1 else 0
                set(next.copy(heard = draft.text, phase = VoicePhase.STARTING))
                if (fastFailures >= 3) return problem("error")
                speechStarted = false
                // A late level callback can change the displayed status. It must
                // never prevent the next start or leave an idle mic marked live.
                fun resumeListening() {
                    if (recognizer !== r || state?.phase == VoicePhase.FINISHING) return
                    began = SystemClock.elapsedRealtime()
                    try { r.startListening(request) } catch (_: RuntimeException) { problem("error") }
                }
                if (fastFailures == 0) resumeListening()
                else pending = app.scope.launch(Dispatchers.Main) {
                    delay(200)
                    resumeListening()
                }
            }

            override fun onError(error: Int) {
                endLeft("")
                if (recognizer !== r) return
                if (state?.phase == VoicePhase.FINISHING) return deliver()
                if (error == SpeechRecognizer.ERROR_NO_MATCH || error == SpeechRecognizer.ERROR_SPEECH_TIMEOUT) {
                    return nextPhrase("")
                }
                app.log("warn", "dictation", "error" to error)
                when (error) {
                    SpeechRecognizer.ERROR_LANGUAGE_NOT_SUPPORTED, SpeechRecognizer.ERROR_LANGUAGE_UNAVAILABLE,
                    SpeechRecognizer.ERROR_SERVER_DISCONNECTED, SpeechRecognizer.ERROR_SERVER,
                    SpeechRecognizer.ERROR_NETWORK, SpeechRecognizer.ERROR_NETWORK_TIMEOUT,
                    SpeechRecognizer.ERROR_CLIENT -> {
                        if (speechStarted || draft.text.isNotEmpty()) problem("error") else whisperInstead()
                    }
                    SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS -> problem("mic")
                    else -> problem("error")
                }
            }
            override fun onReadyForSpeech(p: Bundle?) { if (recognizer === r) listening() }
            override fun onBeginningOfSpeech() {
                if (recognizer !== r) return
                speech()
                listening()
            }
            override fun onRmsChanged(rms: Float) {
                if (recognizer !== r) return
                this@Voice.rms = recognizerBar(rms)
                lastRms = SystemClock.elapsedRealtime()
            }
            override fun onBufferReceived(b: ByteArray?) {}
            override fun onEndOfSpeech() {
                if (recognizer !== r) return
                state?.takeIf { it.phase == VoicePhase.LISTENING }?.let { set(it.copy(phase = VoicePhase.PROCESSING)) }
            }
            override fun onEvent(t: Int, p: Bundle?) {}
        })
        pending = app.scope.launch(Dispatchers.Main) {
            val installed = if (Build.VERSION.SDK_INT >= 33) installedLanguages(r, request) else null
            if (recognizer !== r) return@launch
            if (installed != null) {
                val tag = installedSpeechTag(lang, installed) ?: return@launch whisperInstead()
                request.putExtra(RecognizerIntent.EXTRA_LANGUAGE, tag)
            }
            try { r.startListening(request) } catch (_: RuntimeException) { whisperInstead() }
        }
    }

    @androidx.annotation.RequiresApi(34)
    private fun spans(b: Bundle, words: String): List<SpokenChoice> =
        b.getParcelableArrayList(SpeechRecognizer.RESULTS_ALTERNATIVES, android.speech.AlternativeSpans::class.java)
            ?.firstOrNull()?.spans.orEmpty().mapNotNull {
                val start = it.startPosition
                val end = it.endPosition
                if (start < 0 || end <= start || end > words.length) null
                else SpokenChoice(start, words.substring(start, end), it.alternatives)
            }

    @androidx.annotation.RequiresApi(33)
    private suspend fun installedLanguages(r: SpeechRecognizer, request: Intent): List<String>? =
        kotlinx.coroutines.withTimeoutOrNull(1200) {
            kotlinx.coroutines.suspendCancellableCoroutine { cont ->
                try {
                    r.checkRecognitionSupport(request, ctx.mainExecutor, object : RecognitionSupportCallback {
                        override fun onSupportResult(support: RecognitionSupport) {
                            if (cont.isActive) cont.resume(support.installedOnDeviceLanguages)
                        }
                        override fun onError(error: Int) {
                            if (cont.isActive) cont.resume(null)
                        }
                    })
                } catch (_: RuntimeException) { if (cont.isActive) cont.resume(null) }
            }
        }

    private fun intent(lang: String) = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
        .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
        .putExtra(RecognizerIntent.EXTRA_LANGUAGE, REGION[lang] ?: Locale.forLanguageTag(lang).toLanguageTag())
        .putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
        .putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true)

    /** A tap waits for Done. Only the Tools long press submits on release. */
    fun record(lang: String, held: Boolean = true) =
        record(VoiceState(lang, held = held, tools = true), SpeechDraft(lang), cohere = false)

    private fun record(initial: VoiceState, draft: SpeechDraft, cohere: Boolean) {
        stop()
        val lang = initial.lang
        val held = initial.held
        set(initial)
        if (!allowed()) return problem("mic")
        val rate = 16000
        val mic = try {
            val size = AudioRecord.getMinBufferSize(rate, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT).coerceAtLeast(rate)
            AudioRecord(MediaRecorder.AudioSource.VOICE_RECOGNITION, rate, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, size)
        } catch (_: SecurityException) {
            return problem("mic")
        } catch (_: IllegalArgumentException) {
            return problem("error")
        }
        val capture = Capture(mic, held, initial.selected.takeIf { initial.redoing })
        recording = capture
        this.capture = capture
        val started = runCatching {
            mic.startRecording()
            mic.recordingState == AudioRecord.RECORDSTATE_RECORDING
        }.getOrDefault(false)
        if (!started) return problem("error")
        listening()
        app.log("info", if (cohere) "cohere-record" else "whisper-record", "held" to held, "lang" to lang)
        live = draft
        pending = app.scope.launch {
            val session = if (cohere) CohereSession(app) else null
            // Whatever goes wrong, the draft stays on screen.
            try { session.use {
                // Start loading while the microphone is already capturing the first phrase.
                capture.previews = session?.prepare() == true
                val decoder = RecordedSpeech(
                    cohere = session?.let { local -> { pcm -> local.hear(pcm, lang) } },
                    detectsSpeech = session?.detectsSpeech == true,
                    fallback = {
                        capture.previews = false
                        session?.close()
                        app.log("warn", "cohere-fallback")
                    },
                    whisper = { whisper(it, lang) },
                )
                var transcribed = 0
                // Lengths only, never words: shows whether a later pass cut the draft.
                var shown = 0
                var group = 0
                fun track(words: String, next: Int, final: Boolean) {
                    if (next != group) shown = 0
                    group = next
                    if (shown - words.length > 12)
                        app.log("info", "dictation-shrank", "from" to shown, "to" to words.length, "final" to final)
                    shown = words.length
                }
                for (item in capture.phrases) {
                    if (item == null) {
                        val phrase = transcribed + 1
                        val snapshot = synchronized(capture) {
                            if (recording === capture && capture.previews) capture.sound.takePreview(phrase) else null
                        } ?: continue
                        val partial = decoder.preview(snapshot) ?: continue
                        track(partial.words, partial.group, final = false)
                        withContext(Dispatchers.Main) {
                            if (live !== draft || recording !== capture || capture.sound.phrasesStarted != phrase)
                                return@withContext
                            draft.preview(partial.words, partial.group)
                            state?.let { set(it.copy(heard = draft.text)) }
                        }
                        continue
                    }
                    val heard = item.clip.heard
                    val phrase = if (heard) ++transcribed else transcribed
                    val target = item.replacement
                    val began = SystemClock.elapsedRealtime()
                    val result = if (target != null) decoder.correct(item.clip)?.let { Heard(it, 0) } else decoder.hear(item.clip)
                    // Usually the quiet between phrases.
                    if (!heard && result?.added == false) continue
                    val words = result?.words
                    if (target == null) {
                        track(words.orEmpty(), result?.group ?: -1, final = true)
                        app.log("info", "dictation-phrase", "audio_ms" to item.clip.pcm.size / 32,
                            "ms" to SystemClock.elapsedRealtime() - began, "chars" to words.orEmpty().length,
                            "group" to (result?.group ?: -1), "heard" to heard)
                    }
                    withContext(Dispatchers.Main) {
                        val left = capture.leave
                        if (left != null) {
                            if (target != null) {
                                draft.commit()
                                draft.replaceSpoken(target, words.orEmpty())
                            } else if (result != null) draft.settle(result.words, result.group)
                            else draft.commit()
                            return@withContext
                        }
                        if (live !== draft) return@withContext
                        if (target != null) {
                            draft.commit()
                            synchronized(capture) { if (capture.replacement === target) capture.replacement = null }
                            state?.let { set(it.corrected(draft, target, words.orEmpty())) }
                            return@withContext
                        }
                        if (result == null) {
                            // Keep its preview, and still read whatever was said since.
                            draft.commit()
                            capture.failed = true
                            if (recording === capture) submit(capture)
                            return@withContext
                        }
                        draft.settle(result.words, result.group)
                        state?.let { set(it.copy(heard = draft.text)) }
                        // More words turned up while sending. Leave the draft to the user.
                        if (result.added) capture.send = false
                        // Never arm auto-send from a preview or from an older phrase.
                        if (heard && result.added) offerAutoSend(draft, phrase)
                    }
                }
                withContext(Dispatchers.Main) {
                    capture.leave?.let { return@withContext it(draft.text) }
                    if (live === draft && capture.failed) problem("whisper")
                    else if (live === draft) deliver(capture.send && state?.manualOnly != true && canAutoSend())
                }
            } } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                app.log("error", "dictation-failed", "error" to e.javaClass.simpleName)
                withContext(Dispatchers.Main) {
                    capture.leave?.let { return@withContext it(draft.text) }
                    if (live === draft) problem("error")
                }
            }
        }
        app.scope.launch {
            val buf = ByteArray(1280)
            while (recording === capture || capture.submitted) {
                // The last word often ends as Done is tapped.
                val mode = if (capture.submitted) AudioRecord.READ_NON_BLOCKING else AudioRecord.READ_BLOCKING
                val n = runCatching { mic.read(buf, 0, buf.size, mode) }.getOrDefault(-1)
                if (capture.submitted) {
                    synchronized(capture) {
                        if (n > 0 && !capture.sound.full) {
                            capture.sound.append(buf, n)?.let(capture::enqueue)
                            return@synchronized
                        }
                        capture.endMic(release = true)
                        capture.boundary(null)
                        capture.phrases.close()
                        return@launch
                    }
                    continue
                }
                // Done may land right here. These bytes still belong to the draft.
                val done = n <= 0 || synchronized(capture) {
                    if (recording !== capture && !capture.submitted) return@launch
                    capture.sound.append(buf, n)?.let(capture::enqueue)
                    if (capture.previews && capture.replacement == null && capture.sound.requestPreview()) capture.phrases.trySend(null)
                    capture.sound.full
                }
                if (done) {
                    withContext(Dispatchers.Main) {
                        if (recording === capture) {
                            if (n <= 0) {
                                if (capture.sound.phrasesStarted == 0) return@withContext problem("error")
                                // The microphone broke. What it heard is still read, then shown.
                                confirm = true
                            }
                            submit(capture)
                        }
                    }
                    if (!capture.submitted) return@launch
                }
            }
        }
    }

    /** The tools mic also receives a finger-up event after a tap. */
    fun release(released: Boolean) {
        val held = recording?.takeIf { it.held } ?: return
        if (released) submit(held) else finish()
    }

    private fun stopMic() {
        val capture = recording ?: return
        recording = null
        runCatching { capture.mic.stop() }
        capture.mic.release()
    }

    private fun submit(capture: Capture) {
        cancelSend()
        end(capture)
        val current = state ?: return
        set(current.copy(phase = VoicePhase.FINISHING, selected = current.selected.takeIf { current.redoing }))
    }

    private fun end(capture: Capture) {
        synchronized(capture) {
            capture.submitted = true
            recording = null
        }
        app.scope.launch {
            delay(500)
            synchronized(capture) { capture.endMic(release = false) }
        }
    }

    private suspend fun whisper(pcm: ByteArray, lang: String): String? {
        val (service, conn) = kotlinx.coroutines.withTimeoutOrNull(10_000) { bind() } ?: return null
        if (service == null) { conn?.let { runCatching { app.unbindService(it) } }; return null }
        return try {
            val json = hearSound(app.scope, pcm) { service.hear(it, lang) } ?: return null
            val segs = JSONObject(json).getJSONArray("segments")
            (0 until segs.length()).joinToString(if (unspaced(lang)) "" else " ") {
                segs.getJSONObject(it).getString("text").trim()
            }.trim()
        } catch (e: Exception) {
            app.log("warn", "whisper", "error" to e.javaClass.simpleName)
            null
        } finally {
            conn?.let { runCatching { app.unbindService(it) } }
        }
    }

    /** The service and its connection (to unbind); a null service when it isn't installed. */
    private suspend fun bind(): Pair<IWhisper?, ServiceConnection?> = kotlinx.coroutines.suspendCancellableCoroutine { cont ->
        val conn = object : ServiceConnection {
            override fun onServiceConnected(name: ComponentName?, binder: IBinder?) {
                if (cont.isActive) cont.resumeWith(Result.success(IWhisper.Stub.asInterface(binder) to this))
            }
            override fun onServiceDisconnected(name: ComponentName?) {}
        }
        val ok = runCatching {
            app.bindService(Intent("uk.ccez.whisper.HEAR").setPackage("uk.ccez.whisper"), conn, Context.BIND_AUTO_CREATE)
        }.getOrDefault(false)
        if (!ok) {
            runCatching { app.unbindService(conn) }
            if (cont.isActive) cont.resumeWith(Result.success(null to null))
        }
        cont.invokeOnCancellation { runCatching { app.unbindService(conn) } }
    }

    private fun deliver(send: Boolean = false) {
        // Done can arrive with suggestions still open or a redo in flight.
        // Only a replacement that actually landed owns the selected text.
        live?.dismissSelection()
        val text = live?.text ?: state?.heard.orEmpty()
        if (text.isBlank()) return problem("none")
        if (confirm) return problem("error")
        val choices = live?.choices.orEmpty()
        val sends = send || done && doneSends()
        finish()
        onText(text, choices, sends)
    }

    fun stopListening() {
        cancelSend()
        val current = state ?: return
        if (current.phase == VoicePhase.FINISHING) return
        done = true
        recording?.let { submit(it); return }
        val r = recognizer
        // Done between two phrases, during a model check or after a recognizer error.
        if (r == null || pending?.isActive == true) {
            if (current.heard.isEmpty()) finish() else deliver()
            return
        }
        set(current.copy(phase = VoicePhase.FINISHING, selected = current.selected.takeIf { current.redoing }))
        // A few services never send a terminal callback after stopListening.
        timeout = app.scope.launch(Dispatchers.Main) {
            delay(2500)
            if (recognizer === r) deliver()
        }
        try { r.stopListening() } catch (_: RuntimeException) { deliver() }
    }

    private fun stop() {
        cancelSend()
        sendGate = PhraseSendGate()
        androidPhrase = 0
        pending?.cancel()
        pending = null
        recording?.phrases?.cancel()
        timeout?.cancel()
        timeout = null
        rms = 0f
        live = null
        capture = null
        confirm = false
        done = false
        detach = null
        val r = recognizer
        recognizer = null
        r?.let { runCatching { it.cancel() }; it.destroy() }
        stopMic()
    }

    private fun problem(reason: String) {
        live?.dismissSelection()
        val heard = live?.text ?: state?.heard.orEmpty()
        stop()
        state?.let { set(it.copy(phase = VoicePhase.ERROR, heard = heard, problem = reason, selected = null, redoing = false)) }
    }

    private fun finish() {
        stop()
        set(null)
    }

    fun close() = finish()

    /** The field is gone. Finish reading what was said, then [save] it. */
    fun leave(save: (String) -> Unit) {
        if (state == null) return
        live?.dismissSelection()
        val draft = live
        // At once, in case the process ends first. Then again with the last words.
        save(draft?.text ?: state?.heard.orEmpty())
        val capture = capture
        if (capture == null || pending?.isActive != true) {
            val asked = state?.takeIf { it.redoing }?.selected
            detach?.takeIf { recognizer != null }?.let {
                recognizer = null
                it(asked, save)
            }
            return finish()
        }
        capture.leave = save
        waiting.incrementAndGet()
        pending?.invokeOnCompletion { waiting.decrementAndGet() }
        pending = null
        if (recording === capture) end(capture)
        finish()
    }

    /** The app reset the field the draft is for. Keep listening, but leave
     * sending to the user: a web page may have moved the cursor elsewhere. */
    fun fieldReset() {
        cancelSend()
        val current = state ?: return
        confirm = current.phase == VoicePhase.FINISHING
        set(current.copy(manualOnly = true))
    }
}
