package uk.ccez.keys.learn

import kotlin.math.sqrt
import java.io.ByteArrayOutputStream

/** Measure 20 ms frames of 16 kHz mono PCM. A tap alone shouldn't become a transcript. */
internal class SpeechLevel {
    private var samples = 0
    private var energy = 0L
    private var recent = 0
    private var quiet = 0
    val betweenPhrases get() = heard && quiet >= 45
    var heard = false
        private set

    /** Peak frame RMS for the meter. Silence never signals the end of a recording. */
    fun read(pcm: ByteArray, length: Int): Float {
        var peak = 0L
        for (i in 0 until length - 1 step 2) {
            val sample = (pcm[i].toInt() and 255) or (pcm[i + 1].toInt() shl 8)
            energy += sample * sample
            if (++samples < 320) continue
            // Five voiced frames within 300 ms, at roughly -40 dBFS.
            val voiced = energy >= 320L * 320 * 320
            quiet = if (voiced) 0 else quiet + 1
            peak = maxOf(peak, energy)
            energy = 0
            samples = 0
            recent = ((recent shl 1) or (if (voiced) 1 else 0)) and 0x7fff
            if (recent.countOneBits() >= 5) heard = true
        }
        return (sqrt(peak / 320f) / 3500f).coerceAtMost(1f)
    }
}

/** Hand off complete phrases to the offline decoder without closing or restarting the microphone. */
internal class SpeechAudio(private val held: Boolean) {
    private val bytes = ByteArrayOutputStream()
    private var meter = SpeechLevel()
    private var total = 0
    val full get() = total >= 16_000 * 2 * 600
    @Volatile var level = 0f
        private set
    @Volatile var phrasesStarted = 0
        private set

    fun append(pcm: ByteArray, n: Int): ByteArray? {
        bytes.write(pcm, 0, n)
        total += n
        val wasSpeaking = meter.heard
        level = meter.read(pcm, n)
        if (!wasSpeaking && meter.heard) phrasesStarted++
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

    fun drain(): ByteArray? {
        if (!held && !meter.heard) return null
        val pcm = bytes.toByteArray()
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
    suspend fun hear(pcm: ByteArray): String? {
        cohere?.let { recognize ->
            recognize(pcm)?.let { return it }
            cohere = null
            fallback()
        }
        return whisper(pcm)
    }
}
