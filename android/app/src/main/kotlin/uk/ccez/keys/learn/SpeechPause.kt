package uk.ccez.keys.learn

/**
 * A tap ends after a pause. Count 20 ms frames of 16 kHz mono PCM so that
 * scheduling delays never count as silence. Require several voiced frames
 * in a short window to ignore a tap, and give quiet syllables time to finish.
 */
internal class SpeechPause {
    private companion object {
        const val SAMPLES_PER_FRAME = 320
        const val MIN_RMS = 320L
        const val PAUSE_FRAMES = 1100 / 20
        const val TIMEOUT_FRAMES = 7000 / 20
    }

    private var samples = 0
    private var energy = 0L
    private var frames = 0
    private var recent = 0
    private var quiet = 0
    var heard = false
        private set

    fun ended(pcm: ByteArray, length: Int): Boolean {
        for (i in 0 until length - 1 step 2) {
            val sample = (pcm[i].toInt() and 255) or (pcm[i + 1].toInt() shl 8)
            energy += sample * sample
            if (++samples < SAMPLES_PER_FRAME) continue
            // RMS above roughly -40 dBFS. Five frames within 300 ms to start.
            val voiced = energy >= MIN_RMS * MIN_RMS * SAMPLES_PER_FRAME
            energy = 0
            samples = 0
            frames++
            recent = ((recent shl 1) or (if (voiced) 1 else 0)) and 0x7fff
            if (recent.countOneBits() >= 5) heard = true
            quiet = if (voiced) 0 else quiet + 1
            if (heard && quiet >= PAUSE_FRAMES) return true
            if (!heard && frames >= TIMEOUT_FRAMES) return true
        }
        return false
    }
}
