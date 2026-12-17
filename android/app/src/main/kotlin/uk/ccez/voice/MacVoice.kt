// Shared client maintained in ccez-keys. Keep standalone app builds self-contained.
package uk.ccez.voice

import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import java.util.concurrent.Executors

/** One speaker per playback queue. All state transitions happen on the main thread. */
class MacVoice(context: Context) {
    private val app = context.applicationContext
    private val main = Handler(Looper.getMainLooper())
    private var player: MediaPlayer? = null
    private var cancelled: (() -> Unit)? = null
    private var timeout: Runnable? = null
    @Volatile private var generation = 0L

    fun stop() {
        generation++
        clear()
        val notify = cancelled
        cancelled = null
        notify?.invoke()
    }

    private fun clear() {
        timeout?.let { main.removeCallbacks(it) }
        timeout = null
        player?.release()
        player = null
    }

    /** Once either voice starts, a late answer must never start a second voice. */
    fun say(
        text: String, language: String, speed: Float = 1f,
        done: ((Boolean) -> Unit)? = null, canStart: () -> Boolean = { true },
        started: ((Int) -> Unit)? = null, local: () -> Unit,
    ) {
        stop()
        if (text.isBlank() || text.length > 1200 || Build.VERSION.SDK_INT < 28) return local()
        val id = generation
        cancelled = { done?.invoke(false) }
        val fallback = Runnable {
            if (id == generation) {
                generation++
                clear()
                cancelled = null
                local()
            }
        }
        timeout = fallback
        main.postDelayed(fallback, if (text.length <= 48) 450L else 1400L)
        workers.execute {
            if (id != generation) return@execute
            val audio = request(app, language, text, speed)
            main.post {
                audio.use {
                    if (id != generation) return@post
                    if (it == null) return@post fallback.run()
                    try {
                        val p = MediaPlayer()
                        player = p
                        p.setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA)
                            .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build())
                        p.setDataSource(it.fileDescriptor)
                        p.setOnPreparedListener {
                            if (id == generation) {
                                if (!canStart()) return@setOnPreparedListener stop()
                                try {
                                    val duration = if (started != null) p.duration else 0
                                    p.start()
                                    main.removeCallbacks(fallback)
                                    timeout = null
                                    started?.invoke(duration)
                                } catch (_: Exception) { fallback.run() }
                            }
                        }
                        p.setOnErrorListener { _, _, _ ->
                            if (id == generation) {
                                if (timeout != null) fallback.run() else stop()
                            }
                            true
                        }
                        p.setOnCompletionListener {
                            if (id == generation) {
                                generation++
                                clear()
                                cancelled = null
                                done?.invoke(true)
                            }
                        }
                        p.prepareAsync()
                    } catch (_: Exception) { fallback.run() }
                }
            }
        }
    }

    companion object {
        private val workers = Executors.newFixedThreadPool(3)
        private val uri = Uri.parse("content://uk.ccez.keys.keyring")
        private val signer = "449b9e3e085e083fdcf904e0f7ae84f9236665e888f0ca4a38dc2a5dbd372c3a"
            .chunked(2).map { it.toInt(16).toByte() }.toByteArray()
        private val warmed = mutableMapOf<String, Long>()

        /** Warm with a language tag only. No displayed or typed text. */
        fun warm(context: Context, language: String) {
            val app = context.applicationContext
            synchronized(warmed) {
                val now = SystemClock.elapsedRealtime()
                if (now < (warmed[language] ?: -60000L) + 60000L) return
                warmed[language] = now
            }
            workers.execute { request(app, language, null, 1f)?.close() }
        }

        @Suppress("DEPRECATION")
        private fun request(app: Context, language: String, text: String?, speed: Float): ParcelFileDescriptor? {
            if (Build.VERSION.SDK_INT < 28) return null
            return runCatching {
                val pm = app.packageManager
                val pkg = pm.resolveContentProvider(uri.authority!!, 0)?.packageName
                if (pkg != "uk.ccez.keys" || !pm.hasSigningCertificate(pkg, signer, PackageManager.CERT_INPUT_SHA256)) return null
                val args = Bundle().apply {
                    putString("language", language)
                    putString("text", text)
                    putFloat("speed", speed)
                }
                app.contentResolver.call(uri, "voice", null, args)?.getParcelable<ParcelFileDescriptor>("audio")
            }.getOrNull()
        }
    }
}
