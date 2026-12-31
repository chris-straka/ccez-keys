package uk.ccez.keys.learn

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import android.speech.tts.Voice
import com.google.android.gms.tasks.Task
import com.google.mlkit.common.model.DownloadConditions
import com.google.mlkit.common.model.RemoteModelManager
import com.google.mlkit.nl.translate.TranslateLanguage
import com.google.mlkit.nl.translate.TranslateRemoteModel
import com.google.mlkit.nl.translate.Translation
import com.google.mlkit.nl.translate.TranslatorOptions
import java.util.Locale
import java.util.UUID
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import uk.ccez.whisper.ModelsTranslation
import uk.ccez.keys.App
import uk.ccez.keys.Connect

suspend fun <T> Task<T>.await(): T = suspendCancellableCoroutine { cont ->
    addOnSuccessListener { cont.resume(it) }
    addOnFailureListener { cont.resumeWithException(it) }
    addOnCanceledListener { cont.cancel() }
}

/**
 * Google's on-device translator (ML Kit): offline once a language's model
 * (about 30 MB) is on the phone. One translation at a time across the app:
 * two translators starting together abort the process (found in ccez-tube).
 */
object Translator {
    private val ONE = Mutex()
    private val have = java.util.concurrent.ConcurrentHashMap.newKeySet<String>()
    /** One download per language: a second asker waits for the first. */
    private val fetching = java.util.concurrent.ConcurrentHashMap<String, Mutex>()
    private val cache = object : LinkedHashMap<String, String>(128, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, String>?) = size > 256
    }

    fun supports(lang: String) = TranslateLanguage.fromLanguageTag(lang) != null

    /** False when a model is missing and `download` is false. */
    private suspend fun models(download: Boolean, vararg langs: String, wifi: Boolean = true): Boolean {
        val manager = RemoteModelManager.getInstance()
        for (tag in langs) {
            val lang = TranslateLanguage.fromLanguageTag(tag) ?: continue
            if (lang == TranslateLanguage.ENGLISH || lang in have) continue
            val lock = fetching.getOrPut(lang) { Mutex() }
            if (!download && lock.isLocked) return false
            lock.withLock {
                if (lang in have) return@withLock
                val model = TranslateRemoteModel.Builder(lang).build()
                if (!manager.isModelDownloaded(model).await()) {
                    if (!download) return false
                    App.instance.log("info", "model-download", "lang" to tag)
                    manager.download(model, DownloadConditions.Builder().apply { if (wifi) requireWifi() }.build()).await()
                }
                have += lang
            }
        }
        return true
    }

    /** Languages whose model is being fetched in the background. */
    private val warming = java.util.concurrent.ConcurrentHashMap.newKeySet<String>()

    /** Fetches the models for `from` → `to` in the background (once), then `done`. */
    fun warm(from: String, to: String, done: () -> Unit) {
        // One at a time, on Wi-Fi (each is about 30 MB).
        if (warming.isNotEmpty() || !warming.add(to)) return
        App.instance.scope.launch {
            try {
                val ready = ModelsTranslation.use(App.instance, from, to, download = true, wifiOnly = true,
                    localReady = { models(false, from, to) }, shared = { true },
                    local = { models(it, from, to) })
                if (ready == true) done()
            } catch (cancel: kotlinx.coroutines.CancellationException) {
                throw cancel
            } catch (_: Exception) {
                // A future explicit request may retry an unavailable pack.
            } finally {
                warming.remove(to)
            }
        }
    }

    /** `text` from one language into another, or null (no model yet, unsupported, failed). */
    suspend fun translate(text: String, from: String, to: String, download: Boolean = true, useCache: Boolean = true): String? {
        if (from == to) return text
        val source = TranslateLanguage.fromLanguageTag(from) ?: return null
        val target = TranslateLanguage.fromLanguageTag(to) ?: return null
        val key = if (useCache) "$from|$to|$text" else null
        fun cached() = if (key == null) null else synchronized(cache) { cache[key] }
        cached()?.let { return it }
        suspend fun local(allowDownload: Boolean): String? {
            if (!models(allowDownload, from, to)) return null
            // Never cancelled halfway: a cancelled call let the lock go while ML Kit
            // was still at work, and two translators at once abort the process.
            return kotlinx.coroutines.withContext(kotlinx.coroutines.NonCancellable) {
                ONE.withLock {
                    // Done meanwhile by another caller (a prefetch)?
                    cached() ?: run {
                        ModelsTranslation.beforeLocalTranslation()
                        val client = Translation.getClient(TranslatorOptions.Builder().setSourceLanguage(source).setTargetLanguage(target).build())
                        try {
                            uk.ccez.keys.Stats.translations.incrementAndGet()
                            client.translate(text).await()
                        } finally {
                            client.close()
                        }
                    }
                }
            }
        }
        return runCatching {
            // No-learning previews never leave the keyboard process, even
            // for another signed app. They may require a private local pair.
            if (!useCache) local(download)
            else ModelsTranslation.use(App.instance, source, target, download, wifiOnly = true,
                localReady = { models(false, source, target) },
                shared = { api ->
                    uk.ccez.keys.Stats.translations.incrementAndGet()
                    api.translate(text, source, target)
                },
                local = { local(it) })
        }.onFailure { if (it is kotlinx.coroutines.CancellationException) throw it; App.instance.log("warn", "translate-failed", "from" to from, "to" to to, "error" to it.javaClass.simpleName) }
            .getOrNull()
            ?.also { if (key != null) synchronized(cache) { cache[key] = it } }
    }
}

object Dictionaries {
    internal val changes = kotlinx.coroutines.flow.MutableSharedFlow<String>(extraBufferCapacity = 32)
    private val packs by lazy {
        val app = App.instance
        DictionaryPacks(app, app.scope, app.engine, typing = true,
            changed = { changes.tryEmit(it) },
            failed = { lang, error -> app.log("warn", "dictionary-failed", "lang" to lang, "error" to error.javaClass.simpleName) })
    }

    suspend fun openInstalled(lang: String) = packs.openInstalled(lang)
    suspend fun ensure(lang: String) = packs.ensure(lang)
}

/** Check at the gesture and again when an asynchronous voice becomes ready. */
internal enum class Speech {
    Automatic, Letter, Comparison, Button;

    val part get() = this == Letter || this == Comparison
    inline fun allowed(busy: () -> Boolean) = this == Button || !busy()
}

/** A fresh signal for each request. Null while waiting or stopped.
 * Android's live voice reports start and end without a duration (0). */
internal class SpeechPlayback {
    val durationMs = MutableStateFlow<Int?>(null)
    private var ended = -1000L

    fun update(duration: Int?, now: Long) {
        if (duration == null && durationMs.value != null) ended = now
        durationMs.value = duration
    }

    fun recentlyPlaying(now: Long) = durationMs.value != null || now - ended in 0L..180L
}

private fun Context.playingAudio(): Boolean {
    val audio = getSystemService(AudioManager::class.java) ?: return true
    // Touch feedback can be active on the very tap that opened the card.
    return runCatching {
        audio.mode != AudioManager.MODE_NORMAL || audio.isMusicActive ||
            audio.activePlaybackConfigurations.any {
                it.audioAttributes.usage != AudioAttributes.USAGE_ASSISTANCE_SONIFICATION
            }
    }.getOrDefault(true)
}

/** Use the paired voice if allowed, otherwise the phone's best available voice. */
object Speaker {
    private val mac by lazy { uk.ccez.voice.MacVoice(uk.ccez.keys.App.instance) }
    private var tts: TextToSpeech? = null
    @Volatile private var ready = false
    private var pending: (() -> Unit)? = null
    private val main = Handler(Looper.getMainLooper())
    private var localId = 0L
    private var active = SpeechPlayback()
    private val progress = object : UtteranceProgressListener() {
        private fun update(id: String?, duration: Int?) {
            main.post {
                if (id == "strip-$localId") {
                    active.update(duration, SystemClock.uptimeMillis())
                }
            }
        }
        override fun onStart(id: String?) = update(id, 0)
        override fun onDone(id: String?) = update(id, null)
        @Deprecated("Required by UtteranceProgressListener")
        override fun onError(id: String?) = update(id, null)
        override fun onStop(id: String?, interrupted: Boolean) = update(id, null)
    }
    /** The best voice per language, found once (the list is a call to the speech engine). */
    private val voices = java.util.concurrent.ConcurrentHashMap<String, Voice>()
    private var current: String? = null
    /** Languages whose voice was loaded ahead, so the first word sounds at once. */
    private val warmed = java.util.concurrent.ConcurrentHashMap.newKeySet<String>()
    private var waiting: Pair<String, String>? = null

    private fun engine(ctx: Context): TextToSpeech = tts ?: TextToSpeech(ctx.applicationContext) { status ->
        ready = status == TextToSpeech.SUCCESS
        if (!ready) { pending = null; tts?.shutdown(); tts = null; return@TextToSpeech }
        tts?.setOnUtteranceProgressListener(progress)
        pending?.invoke()
        pending = null
        waiting?.let { (l, sample) -> load(l, sample) }
        waiting = null
    }.also { tts = it }

    internal fun say(
        ctx: Context, text: String, lang: String, speech: Speech,
        allowMac: Boolean = true, playback: SpeechPlayback? = null,
    ) {
        val app = ctx.applicationContext
        fun allowed() = speech.allowed { app.playingAudio() }
        if (!speech.part && !allowed()) return
        stop()
        val id = localId
        fun local() {
            engine(app)
            val play = { if (id == localId && allowed()) speak(text, lang) }
            if (ready) play() else pending = play
        }
        fun start() {
            val signal = playback ?: SpeechPlayback()
            active = signal
            // A comparison can switch sides faster than the paired voice
            // round trip. Use the same prewarmed offline voice for both.
            val offline = speech == Speech.Comparison && ready && voices[lang]?.isNetworkConnectionRequired == false
            if (!offline && allowMac && !uk.ccez.keys.core.looksSecret(text)) {
                mac.say(text, lang, 0.9f, canStart = ::allowed, local = ::local,
                    started = { signal.update(it, SystemClock.uptimeMillis()) },
                    done = { signal.update(null, SystemClock.uptimeMillis()) })
            } else local()
        }
        if (allowed()) {
            start()
        } else if (speech.part && active.recentlyPlaying(SystemClock.uptimeMillis())) {
            // The S24 can still report our just-released player as active.
            // Only retry that handoff, and never override a call or other media.
            fun recheck(left: Int) {
                main.postDelayed({
                    if (id != localId) return@postDelayed
                    if (allowed()) start() else if (left > 1) recheck(left - 1)
                }, 60L)
            }
            recheck(7)
        }
    }

    fun stop() {
        mac.stop()
        localId++
        active.update(null, SystemClock.uptimeMillis())
        pending = null
        if (ready) tts?.stop()
    }

    /**
     * Gets `lang`'s voice ready while the strip shows it: the engine started,
     * the voice chosen and a sample made silently (to a file), so a tap
     * speaks without the first-time pause.
     */
    fun warm(ctx: Context, lang: String, sample: String) {
        uk.ccez.voice.MacVoice.warm(ctx, lang)
        if (lang in warmed) return
        engine(ctx)
        if (!ready) { waiting = lang to sample; return }
        load(lang, sample)
    }

    private fun load(lang: String, sample: String) {
        val t = tts ?: return
        if (!warmed.add(lang)) return
        if (!use(t, lang)) { warmed.remove(lang); return }
        val out = java.io.File(uk.ccez.keys.App.instance.cacheDir, "tts-warm.wav")
        runCatching { t.synthesizeToFile(sample.take(12), null, out, "warm-$lang") }
    }

    /** Sets `lang`'s best voice (unless it's the one set). False when the phone has none. */
    private fun use(t: TextToSpeech, lang: String): Boolean {
        if (current == lang) return true
        val want = Locale.forLanguageTag(lang).language
        val voice = voices[lang] ?: runCatching { t.voices }.getOrNull().orEmpty()
            .filter { it.locale.language == want && TextToSpeech.Engine.KEY_FEATURE_NOT_INSTALLED !in it.features.orEmpty() }
            .maxWithOrNull(compareBy<Voice>({ it.quality }, { !it.isNetworkConnectionRequired }))
            ?.also { voices[lang] = it }
            ?: return false
        t.voice = voice
        t.setSpeechRate(0.9f)
        current = lang
        return true
    }

    private fun speak(text: String, lang: String) {
        val t = tts ?: return
        if (!use(t, lang)) return
        t.speak(text, TextToSpeech.QUEUE_FLUSH, null, "strip-$localId")
    }
}

/** Word statuses to and from ccez-words: at start, every five minutes, and soon after a change. */
object WordSync {
    private val rounds = Mutex()
    private val synced = kotlinx.coroutines.flow.MutableStateFlow(0L)
    val reviews: kotlinx.coroutines.flow.StateFlow<Long> get() = synced
    @Volatile private var last = 0L
    private var job: kotlinx.coroutines.Job? = null

    private fun from(ctx: Context): String {
        val p = ctx.getSharedPreferences("sync", Context.MODE_PRIVATE)
        val id = p.getString("id", null) ?: UUID.randomUUID().toString().take(8).also { p.edit().putString("id", it).apply() }
        return "ccez-keys:$id"
    }

    private fun enabled(app: App) = app.engine.setting("words.server").trim('"').isNotBlank()

    // Only one round can touch the shared cursor at a time. The old HTTP
    // path remains available to unpaired installations. An empty setting
    // still means local-only, including for a delayed retry.
    suspend fun syncNow() = rounds.withLock {
        val app = App.instance
        if (!enabled(app)) return@withLock org.json.JSONObject().put("via", "disabled")
        Connect.syncProofs(app)
        val previous = app.engine.syncedDeepseekModels()
        var completed = false
        val result = try {
            if (Connect.paired(app)) {
                Connect.syncWords(app, from(app))
            } else {
                val n = app.engine.syncWords(from(app))
                org.json.JSONObject().put("via", "direct").put("words", n.toLong())
            }.also { completed = true }
        } finally {
            // A pull can commit even when a later upload or review fails.
            if (completed || previous != app.engine.syncedDeepseekModels())
                uk.ccez.keys.keyring.DeviceModels.refresh(app, publish = true)
            Connect.invalidateConflicts(app)
        }
        check(app.engine.pendingProofs().isEmpty()) { "Selection pending" }
        last = System.currentTimeMillis()
        synced.value++
        app.log("info", "words-sync", "via" to result.getString("via"), "came" to result.getLong("words"))
        result
    }

    @Synchronized fun soon(delayMs: Long = 4_000) {
        val app = App.instance
        job?.cancel()
        if (!enabled(app)) return
        job = app.scope.launch {
            delay(delayMs)
            // A network handoff can outlast the first call. Back off twice,
            // then wait for the next keyboard session or edit.
            // Let the LAN route’s 20-second backoff expire first.
            for (wait in listOf(0L, 25_000L, 60_000L)) {
                if (wait > 0) delay(wait)
                try {
                    syncNow()
                    return@launch
                } catch (e: kotlinx.coroutines.CancellationException) {
                    throw e
                } catch (e: Exception) {
                    app.log("warn", "words-sync-failed", "error" to e.javaClass.simpleName)
                }
            }
        }
    }

    @Synchronized fun maybe() {
        if (job?.isActive != true && System.currentTimeMillis() - last > 5 * 60_000) soon(0)
    }
}
