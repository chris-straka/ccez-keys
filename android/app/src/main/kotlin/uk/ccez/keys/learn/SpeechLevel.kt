package uk.ccez.keys.learn

import java.io.ByteArrayOutputStream
import kotlin.math.ln1p
import kotlin.math.sqrt

// Only the waveform uses this scale. Give small changes above room noise
// visible height and leave headroom for normal speech and louder peaks.
private val fullScale = ln1p(6000f / 3f)
private fun barHeight(signal: Float) = (ln1p(signal / 3f) / fullScale).coerceAtMost(1f)

/** Android's recognizer reports its own scale and some services send no levels. */
internal fun recognizerBar(rms: Float) = if (rms > 0f) sqrt((rms / 10f).coerceAtMost(1f)) else 0f

/** Measure 20 ms frames of 16 kHz mono PCM. A tap alone shouldn't become a transcript. */
internal class SpeechLevel {
    private var samples = 0
    private var energy = 0L
    private var recent = 0
    private var loud = 0
    private var changes = 0
    private var previous = 0f
    private var floor = -1f
    private var quiet = 0
    val speaking get() = heard && quiet < 10
    val betweenPhrases get() = heard && quiet >= 45
    var heard = false
        private set

    /** Return the strongest frame above the noise floor for display only. */
    fun read(pcm: ByteArray, length: Int): Float {
        var peak = 0f
        for (i in 0 until length - 1 step 2) {
            val sample = (pcm[i].toInt() and 255) or (pcm[i + 1].toInt() shl 8)
            energy += sample * sample
            if (++samples < 320) continue
            val rms = sqrt(energy / 320f)
            // Follow room noise down quickly and up slowly. Keep the original
            // path for normal speech even if the mic opens mid-word.
            if (floor < 0f) floor = rms
            // Ignore small fluctuations at rest. Cap the subtraction in case
            // the first frame was already speech. Keep raw RMS for detection.
            peak = maxOf(peak, rms - (floor * 1.4f).coerceIn(6f, 160f))
            // A softer tail should keep the phrase open once it starts.
            val threshold = if (heard) maxOf(10f, floor * 1.9f) else maxOf(16f, floor * 2.5f)
            val voiced = rms >= minOf(threshold, 320f)
            floor += (rms - floor) * when {
                rms < floor -> 0.2f
                voiced -> 0.004f
                else -> 0.05f
            }
            quiet = if (voiced) 0 else quiet + 1
            energy = 0
            samples = 0
            // Five frames in 300 ms. Require changing levels for the quieter
            // path so a steady hum starting after silence doesn't open it.
            recent = remember(recent, voiced)
            loud = remember(loud, rms >= 320f)
            changes = remember(changes, voiced && (rms > previous * 1.3f || previous > rms * 1.3f))
            previous = rms
            if (loud.countOneBits() >= 5 || (recent.countOneBits() >= 5 && changes.countOneBits() >= 3))
                heard = true
        }
        return barHeight(peak)
    }

    private fun remember(history: Int, yes: Boolean) = ((history shl 1) or (if (yes) 1 else 0)) and 0x7fff
}

/** Hand off complete phrases to the offline decoder without closing or restarting the microphone. */
internal class SpeechAudio(private val held: Boolean) {
    private val bytes = ByteArrayOutputStream()
    private var meter = SpeechLevel()
    private var total = 0
    private var nextPreview = 0
    private var queued = false
    val full get() = total >= 16_000 * 2 * 600
    private var previousLevel = 0f
    @Volatile var level = 0f
        private set
    @Volatile var phrasesStarted = 0
        private set

    fun append(pcm: ByteArray, n: Int): ByteArray? {
        bytes.write(pcm, 0, n)
        total += n
        val wasSpeaking = meter.heard
        // The waveform samples every 80 ms. Cover both 40 ms mic reads so
        // a brief consonant between two display updates is still visible.
        val latest = meter.read(pcm, n)
        level = maxOf(previousLevel, latest)
        previousLevel = latest
        if (!wasSpeaking && meter.heard) {
            phrasesStarted++
            nextPreview = bytes.size() + 24_000
        }
        if (held) return null
        if (meter.betweenPhrases) return drain()
        // Keep a little lead-in while waiting, instead of transcribing minutes of silence.
        if (!meter.heard && bytes.size() >= 64000) {
            val buffer = bytes.toByteArray()
            bytes.reset()
            bytes.write(buffer, buffer.size - 16000, 16000)
        }
        return null
    }

    // Queue a signal, never a backlog of audio copies. The decoder takes
    // the newest snapshot only when all earlier phrases have been finalized.
    fun requestPreview(): Boolean {
        if (held || queued || !meter.speaking || bytes.size() < nextPreview) return false
        queued = true
        return true
    }

    fun takePreview(phrase: Int): ByteArray? {
        queued = false
        if (!meter.speaking || phrasesStarted != phrase || bytes.size() < nextPreview) return null
        // Space re-decodes further apart as an uninterrupted phrase grows.
        nextPreview = bytes.size() + maxOf(32_000, bytes.size() / 3)
        return bytes.toByteArray()
    }

    fun drain(): ByteArray? {
        // A correction starts a new utterance, even if the preceding audio
        // was only a quiet lead-in or an incomplete frame.
        val pcm = if (meter.heard) bytes.toByteArray() else null
        bytes.reset()
        meter = SpeechLevel()
        return pcm
    }
}

/** A live Android recognizer can't replay a captured phrase. Retry the same PCM
 * with offline Whisper on failure only. An empty clean transcript is valid. */
internal class RecordedSpeech(
    private var cohere: (suspend (ByteArray) -> String?)?,
    private val fallback: suspend () -> Unit,
    private val whisper: suspend (ByteArray) -> String?,
) {
    suspend fun preview(pcm: ByteArray): String? = cohere?.invoke(pcm)

    suspend fun hear(pcm: ByteArray): String? {
        cohere?.let { recognize ->
            recognize(pcm)?.let { return it }
            cohere = null
            fallback()
        }
        return whisper(pcm)
    }
}
