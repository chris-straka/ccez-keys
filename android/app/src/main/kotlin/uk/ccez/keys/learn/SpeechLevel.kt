package uk.ccez.keys.learn

import kotlin.math.sqrt

/** Measure 20 ms frames of 16 kHz mono PCM. A tap alone shouldn't become a transcript. */
internal class SpeechLevel {
    private var samples = 0
    private var energy = 0L
    private var recent = 0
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
            peak = maxOf(peak, energy)
            energy = 0
            samples = 0
            recent = ((recent shl 1) or (if (voiced) 1 else 0)) and 0x7fff
            if (recent.countOneBits() >= 5) heard = true
        }
        return (sqrt(peak / 320f) / 3500f).coerceAtMost(1f)
    }
}
