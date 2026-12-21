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
import android.speech.RecognitionListener
import android.speech.RecognitionSupport
import android.speech.RecognitionSupportCallback
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import java.io.ByteArrayOutputStream
import java.util.Locale
import kotlin.coroutines.resume
import kotlinx.coroutines.Dispatchers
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
data class VoiceState(val lang: String, val heard: String, val listening: Boolean, val whisper: Boolean, val problem: String? = null)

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
class Voice(private val ctx: Context, private val onState: (VoiceState?) -> Unit, private val onText: (String) -> Unit) {
    private val app = App.instance
    private var recognizer: SpeechRecognizer? = null
    private var pending: kotlinx.coroutines.Job? = null
    private var stopping = false
    private var state: VoiceState? = null
    private class Capture(val mic: AudioRecord, val automatic: Boolean) {
        val bytes = ByteArrayOutputStream()
        val pause = SpeechPause()
    }
    @Volatile private var recording: Capture? = null

    fun allowed() = ctx.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    private fun set(s: VoiceState?) {
        state = s
        onState(s)
    }

    fun start(lang: String) {
        stop()
        if (!allowed()) { set(VoiceState(lang, "", false, false, problem = "mic")); return }
        val r = runCatching {
            if (Build.VERSION.SDK_INT >= 31 && SpeechRecognizer.isOnDeviceRecognitionAvailable(ctx))
                SpeechRecognizer.createOnDeviceSpeechRecognizer(ctx) else null
        }.getOrNull() ?: return record(lang, automatic = true)
        recognizer = r
        stopping = false
        val request = intent(lang)
        set(VoiceState(lang, "", listening = true, whisper = false))
        r.setRecognitionListener(object : RecognitionListener {
            private var speechStarted = false

            override fun onPartialResults(b: Bundle?) {
                if (recognizer !== r) return
                val t = b?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull().orEmpty()
                if (t.isNotBlank()) speechStarted = true
                state?.let { set(it.copy(heard = t)) }
            }
            override fun onResults(b: Bundle?) {
                if (recognizer !== r) return
                val t = b?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull().orEmpty()
                if (t.isNotBlank()) onText(t)
                finish()
            }
            override fun onError(error: Int) {
                if (recognizer !== r) return
                app.log("warn", "dictation", "error" to error)
                when (error) {
                    SpeechRecognizer.ERROR_LANGUAGE_NOT_SUPPORTED, SpeechRecognizer.ERROR_LANGUAGE_UNAVAILABLE,
                    SpeechRecognizer.ERROR_SERVER_DISCONNECTED, SpeechRecognizer.ERROR_SERVER,
                    SpeechRecognizer.ERROR_NETWORK, SpeechRecognizer.ERROR_NETWORK_TIMEOUT,
                    SpeechRecognizer.ERROR_CLIENT -> {
                        // Android owns its audio. Never reopen the mic after Stop or a lost utterance.
                        if (stopping || speechStarted) problem("error") else record(lang, automatic = true)
                    }
                    SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS -> problem("mic")
                    SpeechRecognizer.ERROR_NO_MATCH, SpeechRecognizer.ERROR_SPEECH_TIMEOUT -> problem("none")
                    else -> problem("error")
                }
            }
            override fun onReadyForSpeech(p: Bundle?) {}
            override fun onBeginningOfSpeech() { speechStarted = true }
            override fun onRmsChanged(rms: Float) {}
            override fun onBufferReceived(b: ByteArray?) {}
            override fun onEndOfSpeech() {}
            override fun onEvent(t: Int, p: Bundle?) {}
        })
        pending = app.scope.launch(Dispatchers.Main) {
            // Some services cannot enumerate their models. Try live speech in that case.
            val installed = if (Build.VERSION.SDK_INT >= 33) installedLanguages(r, request) else null
            if (recognizer !== r) return@launch
            if (installed != null) {
                val tag = installedSpeechTag(lang, installed) ?: return@launch record(lang, automatic = true)
                request.putExtra(RecognizerIntent.EXTRA_LANGUAGE, tag)
            }
            try { r.startListening(request) } catch (_: RuntimeException) { record(lang, automatic = true) }
        }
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

    /** Both Whisper gestures share capture. Only a tap ends automatically. */
    fun record(lang: String, automatic: Boolean = false) {
        stop()
        set(VoiceState(lang, "", listening = true, whisper = true))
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
        val capture = Capture(mic, automatic)
        recording = capture
        val started = runCatching {
            mic.startRecording()
            mic.recordingState == AudioRecord.RECORDSTATE_RECORDING
        }.getOrDefault(false)
        if (!started) return problem("error")
        app.log("info", "whisper-record", "automatic" to automatic, "lang" to lang)
        app.scope.launch {
            val buf = ByteArray(3200)
            while (recording === capture) {
                val n = runCatching { mic.read(buf, 0, buf.size) }.getOrDefault(-1)
                if (recording !== capture) return@launch
                val done = n <= 0 || synchronized(capture) {
                    capture.bytes.write(buf, 0, n)
                    (automatic && capture.pause.ended(buf, n)) || capture.bytes.size() >= rate * 2 * 600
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
        recording?.takeUnless { it.automatic }?.let { submit(it) }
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
            if (capture.automatic && !capture.pause.heard) null else capture.bytes.toByteArray()
        }
        if (sound == null || loudest(sound) < 600) return problem("none")
        val current = state ?: return
        set(current.copy(listening = false, heard = "…"))
        pending = app.scope.launch {
            val text = whisper(sound, current.lang)
            withContext(Dispatchers.Main) {
                if (text == null) problem("whisper")
                else if (text.isBlank()) problem("none")
                else {
                    onText(text)
                    finish()
                }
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

    fun stopListening() {
        recording?.let { submit(it); return }
        // A support check can still be pending when the user taps Stop.
        if (pending?.isActive == true) return finish()
        stopping = true
        recognizer?.stopListening() ?: finish()
    }

    private fun stop() {
        pending?.cancel()
        pending = null
        val r = recognizer
        recognizer = null
        r?.let { runCatching { it.cancel() }; it.destroy() }
        stopMic()
    }

    private fun problem(reason: String) {
        stop()
        state?.let { set(it.copy(listening = false, problem = reason)) }
    }

    private fun finish() {
        stop()
        set(null)
    }

    fun close() = finish()
}
