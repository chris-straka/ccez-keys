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

/** The meter reads loudness alone, so it can miss someone resuming more quietly
 * after a pause. Keep that audio for a decoder with its own speech detector.
 * [from] is where the meter's phrase begins, or null when it heard nothing. */
internal class SpeechClip(val pcm: ByteArray, private val from: Int?) {
    val heard get() = from != null

    /** For decoders that invent words in silence. */
    fun heardOnly(): ByteArray? = from?.let { if (it == 0) pcm else pcm.copyOfRange(it, pcm.size) }
}

/** Hand off complete phrases to the offline decoder without closing or restarting the microphone.
 * Every recorded byte belongs to exactly one clip. */
internal class SpeechAudio(private val held: Boolean) {
    private val bytes = ByteArrayOutputStream()
    private var meter = SpeechLevel()
    private var total = 0
    private var from = 0
    private var nextPreview = 0
    private var queued = false
    val full get() = total >= 16_000 * 2 * 600
    private var previousLevel = 0f
    @Volatile var level = 0f
        private set
    @Volatile var phrasesStarted = 0
        private set

    fun append(pcm: ByteArray, n: Int): SpeechClip? {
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
        if (meter.betweenPhrases) return split(28_800).also { meter = SpeechLevel() }
        if (!meter.heard) {
            // Keep a little lead-in while waiting, instead of transcribing minutes of silence.
            if (bytes.size() - from >= 64_000) from = bytes.size() - 16_000
            if (bytes.size() >= 640_000) return split(96_000)
        }
        return null
    }

    /** Someone may already be speaking softly. Cut at the quietest 200 ms near
     * the end, not through a word, and keep the rest for the next clip. */
    private fun split(window: Int): SpeechClip {
        val all = bytes.toByteArray()
        val frames = (minOf(window, all.size) / 640)
        val start = all.size - frames * 640
        val energy = LongArray(frames) { frame ->
            var sum = 0L
            for (i in start + frame * 640 until start + (frame + 1) * 640 step 2) {
                val sample = (all[i].toInt() and 255) or (all[i + 1].toInt() shl 8)
                sum += sample * sample
            }
            sum
        }
        // The latest of equally quiet places.
        val quietest = (0..frames - 10).minWith(compareBy<Int> { f -> (f until f + 10).sumOf { energy[it] } }.thenByDescending { it })
        val cut = start + (quietest + 5) * 640
        val clip = SpeechClip(all.copyOf(cut), from.takeIf { meter.heard })
        bytes.reset()
        bytes.write(all, cut, all.size - cut)
        from = maxOf(0, from - cut)
        return clip
    }

    // Queue a signal, never a backlog of audio copies. The decoder takes
    // the newest snapshot only when all earlier phrases have been finalized.
    fun requestPreview(): Boolean {
        if (held || queued || !meter.speaking || bytes.size() < nextPreview) return false
        queued = true
        return true
    }

    fun takePreview(phrase: Int): SpeechClip? {
        queued = false
        if (!meter.speaking || phrasesStarted != phrase || bytes.size() < nextPreview) return null
        // Space re-decodes further apart as an uninterrupted phrase grows.
        nextPreview = bytes.size() + maxOf(32_000, (bytes.size() - from) / 3)
        return SpeechClip(bytes.toByteArray(), from)
    }

    fun drain(): SpeechClip? {
        // A correction starts a new utterance, even if the preceding audio
        // was only a quiet lead-in or an incomplete frame.
        val clip = if (bytes.size() > 0) SpeechClip(bytes.toByteArray(), from.takeIf { meter.heard }) else null
        bytes.reset()
        from = 0
        meter = SpeechLevel()
        return clip
    }
}

/** Words for everything said since [group] opened, including any earlier
 * phrases in it. [added] is false when the newest clip held no new words. */
internal class Heard(val words: String, val group: Int, val added: Boolean = words.isNotBlank())

/** A pause for thought is not the end of a sentence. Read alone, "if my" and
 * "voice is being" come back as "if my..." and "Voices being". So Cohere hears
 * a phrase together with the ones before it, while that is short and quick.
 * Reading again may improve earlier words, never lose them. Two languages in
 * one pass can cost a whole sentence, so a final is also read alone, and the
 * joint words count only when they hold everything.
 *
 * A live Android recognizer can't replay a captured phrase. Retry the same PCM
 * with offline Whisper on failure only. An empty clean transcript is valid.
 * Only a decoder that detects speech itself gets audio the meter missed. */
internal class RecordedSpeech(
    private var cohere: (suspend (ByteArray) -> String?)?,
    private val detectsSpeech: Boolean,
    private val fallback: suspend () -> Unit,
    private val whisper: suspend (ByteArray) -> String?,
    private val clock: () -> Long = System::nanoTime,
) {
    private var group = 0
    private var before = ByteArray(0)
    private var said = ""
    /** Settled by a phrase's first decode. Changing it halfway would leave
     * the words already shown in one group and write them again in the next. */
    private var decided = false
    /** Nanoseconds per byte of the last long decodes. One slow pass is no trend. */
    private val speeds = ArrayDeque<Double>()

    private fun audio(clip: SpeechClip) = if (detectsSpeech) clip.pcm else clip.heardOnly()

    /** The next phrase starts afresh. */
    fun close() {
        if (before.isEmpty()) return
        group++
        before = ByteArray(0)
        said = ""
    }

    private fun withEarlier(pcm: ByteArray): ByteArray {
        if (!decided) {
            val size = before.size + pcm.size
            if (size > LONGEST || size * (speeds.minOrNull() ?: 0.0) > BUDGET) close()
            decided = true
        }
        return if (before.isEmpty()) pcm else before + pcm
    }

    private suspend fun timed(recognize: suspend (ByteArray) -> String?, pcm: ByteArray): String? {
        val from = clock()
        val words = recognize(pcm) ?: return null
        // A short clip is mostly fixed cost and says little about a long one.
        if (pcm.size >= TELLING) {
            speeds.addLast((clock() - from).toDouble() / pcm.size)
            if (speeds.size > 3) speeds.removeFirst()
        }
        return words
    }

    suspend fun preview(clip: SpeechClip): Heard? {
        val recognize = cohere ?: return null
        val words = timed(recognize, withEarlier(audio(clip) ?: return null)) ?: return null
        return Heard(words, group)
    }

    suspend fun hear(clip: SpeechClip): Heard? = try {
        final(clip)
    } finally {
        decided = false
    }

    private suspend fun final(clip: SpeechClip): Heard? {
        cohere?.let { recognize ->
            val pcm = audio(clip) ?: return Heard(said, group, added = false)
            val alone = timed(recognize, pcm)
            // Silence or noise. What was said stands.
            if (alone?.isBlank() == true)
                return Heard(said, group, added = false).also { if (!clip.heard) close() }
            if (alone != null) {
                val all = withEarlier(pcm)
                if (before.isNotEmpty()) {
                    val joint = timed(recognize, all)
                    if (joint != null && holds(joint, said, alone)) return keep(all, joint)
                    close()
                }
                return keep(pcm, alone)
            }
            close()
            cohere = null
            fallback()
        }
        return whisper(clip.heardOnly() ?: return Heard("", group))?.let { Heard(it, group++) }
    }

    private fun keep(pcm: ByteArray, words: String): Heard {
        before = pcm
        said = words
        return Heard(words, group)
    }

    /** A word spoken again on its own, not part of the sentence around it. */
    suspend fun correct(clip: SpeechClip): String? {
        close()
        return hear(clip)?.words.also { close() }
    }

    /** A few letters may go as "Voices" becomes "voice is". More may go only
     * where "a hundred and" and "fifty" became "150". */
    private fun holds(joint: String, said: String, alone: String): Boolean {
        fun letters(text: String) = text.count(Char::isLetterOrDigit)
        fun digits(text: String) = text.count(Char::isDigit)
        val numbers = (digits(joint) - digits(said) - digits(alone)).coerceAtLeast(0)
        return letters(joint) + 8 + 4 * numbers >= letters(said) + letters(alone)
    }

    private companion object {
        const val SECOND = 16_000 * 2
        const val LONGEST = 30 * SECOND
        const val TELLING = 4 * SECOND
        const val BUDGET = 2e9
    }
}
