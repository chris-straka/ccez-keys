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
import java.io.ByteArrayOutputStream
import java.util.Locale
import kotlin.coroutines.resume
import kotlinx.coroutines.Dispatchers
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

data class VoiceState(
    val lang: String,
    val phase: VoicePhase = VoicePhase.STARTING,
    val heard: String = "",
    val whisper: Boolean = false,
    val held: Boolean = false,
    val startedAt: Long = 0,
    val problem: String? = null,
)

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

/** Tap for live, on-device Android dictation or hands-free Whisper. Hold for explicit Whisper. */
class Voice(private val ctx: Context, private val onState: (VoiceState?) -> Unit, private val onText: (String, List<SpokenChoice>) -> Unit) {
    private val app = App.instance
    private var recognizer: SpeechRecognizer? = null
    private var live: SpeechDraft? = null
    private var pending: Job? = null
    private var timeout: Job? = null
    private var state: VoiceState? = null
    private class Capture(val mic: AudioRecord, val held: Boolean) {
        val bytes = ByteArrayOutputStream()
        val meter = SpeechLevel()
        @Volatile var level = 0f
    }
    @Volatile private var recording: Capture? = null
    private var rms = 0f
    private var lastRms = 0L

    /** Some Android services send no level events. Never simulate microphone activity. */
    fun level(): Float = recording?.level ?: if (SystemClock.elapsedRealtime() - lastRms < 180) rms else 0f

    fun allowed() = ctx.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    private fun set(s: VoiceState?) {
        state = s
        onState(s)
    }

    private fun listening() {
        val current = state ?: return
        if (current.phase != VoicePhase.STARTING) return
        val start = current.startedAt.takeIf { it != 0L } ?: SystemClock.elapsedRealtime()
        set(current.copy(phase = VoicePhase.LISTENING, startedAt = start))
    }

    fun start(lang: String) {
        stop()
        set(VoiceState(lang))
        if (!allowed()) return problem("mic")
        val r = runCatching {
            if (Build.VERSION.SDK_INT >= 31 && SpeechRecognizer.isOnDeviceRecognitionAvailable(ctx))
                SpeechRecognizer.createOnDeviceSpeechRecognizer(ctx) else null
        }.getOrNull() ?: return record(lang, held = false)
        recognizer = r
        val request = intent(lang)
        val draft = SpeechDraft(lang).also { live = it }
        r.setRecognitionListener(object : RecognitionListener {
            private var speechStarted = false
            private var fastFailures = 0
            private var began = SystemClock.elapsedRealtime()

            private fun result(b: Bundle?) =
                b?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull().orEmpty()

            override fun onPartialResults(b: Bundle?) {
                if (recognizer !== r) return
                draft.preview(result(b))
                listening()
                state?.let { set(it.copy(heard = draft.text)) }
            }

            override fun onResults(b: Bundle?) {
                if (recognizer !== r) return
                val words = result(b)
                val others = b?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.drop(1).orEmpty()
                val spans = if (b != null && Build.VERSION.SDK_INT >= 34) spans(b, words) else emptyList()
                nextPhrase(words, speechChoices(words, others, spans))
            }

            private fun nextPhrase(words: String, alternatives: List<SpokenChoice> = emptyList()) {
                if (recognizer !== r) return
                val current = state ?: return
                draft.endPhrase(words, alternatives)
                if (current.phase == VoicePhase.FINISHING) return deliver(draft.text)
                // Wait for a terminal callback before starting another request. A broken
                // service returning immediately must not repeatedly open the microphone.
                val now = SystemClock.elapsedRealtime()
                fastFailures = if (words.isBlank() && now - began < 400) fastFailures + 1 else 0
                set(current.copy(heard = draft.text, phase = VoicePhase.STARTING))
                if (fastFailures >= 3) return problem("error")
                speechStarted = false
                pending = app.scope.launch(Dispatchers.Main) {
                    if (fastFailures > 0) delay(200)
                    if (recognizer !== r || state?.phase != VoicePhase.STARTING) return@launch
                    began = SystemClock.elapsedRealtime()
                    try { r.startListening(request) } catch (_: RuntimeException) { problem("error") }
                }
            }

            override fun onError(error: Int) {
                if (recognizer !== r) return
                if (state?.phase == VoicePhase.FINISHING) return deliver(draft.text)
                if (error == SpeechRecognizer.ERROR_NO_MATCH || error == SpeechRecognizer.ERROR_SPEECH_TIMEOUT) {
                    return nextPhrase("")
                }
                app.log("warn", "dictation", "error" to error)
                when (error) {
                    SpeechRecognizer.ERROR_LANGUAGE_NOT_SUPPORTED, SpeechRecognizer.ERROR_LANGUAGE_UNAVAILABLE,
                    SpeechRecognizer.ERROR_SERVER_DISCONNECTED, SpeechRecognizer.ERROR_SERVER,
                    SpeechRecognizer.ERROR_NETWORK, SpeechRecognizer.ERROR_NETWORK_TIMEOUT,
                    SpeechRecognizer.ERROR_CLIENT -> {
                        if (speechStarted || draft.text.isNotEmpty()) problem("error") else record(lang, held = false)
                    }
                    SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS -> problem("mic")
                    else -> problem("error")
                }
            }
            override fun onReadyForSpeech(p: Bundle?) { if (recognizer === r) listening() }
            override fun onBeginningOfSpeech() {
                if (recognizer !== r) return
                speechStarted = true
                listening()
            }
            override fun onRmsChanged(rms: Float) {
                if (recognizer !== r) return
                listening()
                this@Voice.rms = (rms / 10f).coerceIn(0f, 1f)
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
                val tag = installedSpeechTag(lang, installed) ?: return@launch record(lang, held = false)
                request.putExtra(RecognizerIntent.EXTRA_LANGUAGE, tag)
            }
            try { r.startListening(request) } catch (_: RuntimeException) { record(lang, held = false) }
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
        .putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 4)
        .putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true)

    /** A tap waits for Done. Only the Tools long press submits on release. */
    fun record(lang: String, held: Boolean = true) {
        stop()
        set(VoiceState(lang, whisper = true, held = held))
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
        val capture = Capture(mic, held)
        recording = capture
        val started = runCatching {
            mic.startRecording()
            mic.recordingState == AudioRecord.RECORDSTATE_RECORDING
        }.getOrDefault(false)
        if (!started) return problem("error")
        listening()
        app.log("info", "whisper-record", "held" to held, "lang" to lang)
        app.scope.launch {
            val buf = ByteArray(3200)
            while (recording === capture) {
                val n = runCatching { mic.read(buf, 0, buf.size) }.getOrDefault(-1)
                if (recording !== capture) return@launch
                val done = n <= 0 || synchronized(capture) {
                    capture.bytes.write(buf, 0, n)
                    capture.level = capture.meter.read(buf, n)
                    capture.bytes.size() >= rate * 2 * 600
                }
                if (done) {
                    withContext(Dispatchers.Main) {
                        if (recording === capture) {
                            if (n <= 0) problem("error") else submit(capture)
                        }
                    }
                    return@launch
                }
            }
        }
    }

    /** The tools mic also receives a finger-up event after a tap. */
    fun release() {
        recording?.takeIf { it.held }?.let { submit(it) }
    }

    private fun stopMic() {
        val capture = recording ?: return
        recording = null
        runCatching { capture.mic.stop() }
        capture.mic.release()
    }

    private fun submit(capture: Capture) {
        stopMic()
        val sound = synchronized(capture) {
            if (!capture.held && !capture.meter.heard) null else capture.bytes.toByteArray()
        }
        if (sound == null || loudest(sound) < 600) return problem("none")
        val current = state ?: return
        set(current.copy(phase = VoicePhase.FINISHING))
        pending = app.scope.launch {
            val text = whisper(sound, current.lang)
            withContext(Dispatchers.Main) {
                if (text == null) problem("whisper")
                else deliver(text)
            }
        }
    }

    /** The loudest 16-bit sample. */
    private fun loudest(pcm: ByteArray): Int {
        var max = 0
        var i = 0
        while (i + 1 < pcm.size) {
            val v = kotlin.math.abs(((pcm[i + 1].toInt() shl 8) or (pcm[i].toInt() and 0xff)).toShort().toInt())
            if (v > max) max = v
            i += 2
        }
        return max
    }

    private suspend fun whisper(pcm: ByteArray, lang: String): String? {
        val (service, conn) = kotlinx.coroutines.withTimeoutOrNull(10_000) { bind() } ?: return null
        if (service == null) { conn?.let { runCatching { ctx.unbindService(it) } }; return null }
        val pipe = ParcelFileDescriptor.createPipe()
        return try {
            app.scope.launch(Dispatchers.IO) {
                // Whisper may close its end early (an error): never a crash here.
                runCatching { ParcelFileDescriptor.AutoCloseOutputStream(pipe[1]).use { it.write(pcm) } }
            }
            val json = service.hear(pipe[0], lang) ?: return null
            val segs = JSONObject(json).getJSONArray("segments")
            (0 until segs.length()).joinToString(" ") { segs.getJSONObject(it).getString("text").trim() }.trim()
        } catch (e: Exception) {
            app.log("warn", "whisper", "error" to e.javaClass.simpleName)
            null
        } finally {
            runCatching { pipe[0].close() }
            conn?.let { runCatching { ctx.unbindService(it) } }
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
            ctx.bindService(Intent("uk.ccez.whisper.HEAR").setPackage("uk.ccez.whisper"), conn, Context.BIND_AUTO_CREATE)
        }.getOrDefault(false)
        if (!ok) {
            runCatching { ctx.unbindService(conn) }
            if (cont.isActive) cont.resumeWith(Result.success(null to null))
        }
        cont.invokeOnCancellation { runCatching { ctx.unbindService(conn) } }
    }

    private fun deliver(text: String) {
        if (text.isBlank()) return problem("none")
        val choices = live?.choices.orEmpty()
        finish()
        onText(text, choices)
    }

    fun stopListening() {
        val current = state ?: return
        if (current.phase == VoicePhase.FINISHING) return
        recording?.let { submit(it); return }
        val r = recognizer
        // Done between two phrases, during a model check or after a recognizer error.
        if (r == null || pending?.isActive == true) {
            if (current.heard.isEmpty()) finish() else deliver(current.heard)
            return
        }
        set(current.copy(phase = VoicePhase.FINISHING))
        // A few services never send a terminal callback after stopListening.
        timeout = app.scope.launch(Dispatchers.Main) {
            delay(2500)
            if (recognizer === r) deliver(state?.heard.orEmpty())
        }
        if (current.phase != VoicePhase.PROCESSING) {
            try { r.stopListening() } catch (_: RuntimeException) { deliver(current.heard) }
        }
    }

    private fun stop() {
        pending?.cancel()
        pending = null
        timeout?.cancel()
        timeout = null
        rms = 0f
        live = null
        val r = recognizer
        recognizer = null
        r?.let { runCatching { it.cancel() }; it.destroy() }
        stopMic()
    }

    private fun problem(reason: String) {
        stop()
        state?.let { set(it.copy(phase = VoicePhase.ERROR, problem = reason)) }
    }

    private fun finish() {
        stop()
        set(null)
    }

    fun close() = finish()
}
