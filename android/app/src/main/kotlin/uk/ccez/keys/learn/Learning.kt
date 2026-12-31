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
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.Locale
import java.util.UUID
import java.util.zip.ZipInputStream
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
import uk.ccez.words.client.OfflineWords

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

/**
 * Dictionaries, downloaded the first time a language needs one, from the
 * public release of ccez-lang-core, checked against its SHA256SUMS, then
 * packed by the core.
 */
object Dictionaries {
    private const val BASE = "https://github.com/chris-straka/ccez-lang-core/releases/download/dictionaries/"
    private val ONE = Mutex()
    // Prefer the shared pack over an older private copy once per process.
    // Never ask the provider on every keystroke.
    private val checked = java.util.concurrent.ConcurrentHashMap.newKeySet<String>()
    private var sums: Map<String, String>? = null
    /** Languages whose download failed, and when: tried again after a while (the phone may have been offline). */
    private val failed = java.util.concurrent.ConcurrentHashMap<String, Long>()
    private const val RETRY_MS = 15 * 60 * 1000L

    private fun gaveUp(lang: String) = failed[lang]?.let { System.currentTimeMillis() - it < RETRY_MS } == true

    private fun files(lang: String): List<String> = when (lang) {
        "zh" -> listOf("cedict.txt.gz")
        "ja" -> listOf("ja.tsv.gz", "ja-pitch.tsv.gz", "ipadic.zip")
        else -> listOf("$lang.tsv.gz")
    }

    /** Japanese and Chinese also get a converter (typing them), built from the same file. */
    private fun converts(lang: String) = lang == "ja" || lang == "zh"

    private fun complete(lang: String): Boolean {
        val e = App.instance.engine
        return e.dictionaryReady(lang) && (!converts(lang) || e.hasConverter(lang))
    }

    /** Fetches and installs `lang`'s dictionary unless it's there. True when it was installed just now. */
    suspend fun ensure(lang: String): Boolean {
        val engine = App.instance.engine
        if ((lang in checked && complete(lang)) || gaveUp(lang)) return false
        ONE.withLock {
            if ((lang in checked && complete(lang)) || gaveUp(lang)) return false
            val started = System.nanoTime()
            try {
                val shared = OfflineWords.pack(App.instance, lang)?.use {
                    engine.attachDictionary(lang, it.fd)
                } == true
                checked += lang
                if (complete(lang)) return shared
                val sums = sums ?: fetchSums().also { sums = it }
                // Only the main file when just the converter is missing.
                val wanted = files(lang).filter { it in sums }.let { all -> if (engine.dictionaryReady(lang)) all.take(1) else all }
                if (wanted.isEmpty()) { failed[lang] = Long.MAX_VALUE / 2; return false }
                val dir = File(App.instance.cacheDir, "dict").apply { mkdirs() }
                for (name in wanted) {
                    val file = File(dir, name)
                    download(BASE + name, file)
                    val sha = sha256(file)
                    if (sha != sums[name]) {
                        file.delete()
                        this.sums = null // a new release may have replaced the files
                        error("checksum of $name")
                    }
                    when {
                        name == "ipadic.zip" -> unzip(file, File(engine.dictionaryDir(), "ipadic"))
                        name == "ja-pitch.tsv.gz" -> engine.installPitch(file.path)
                        else -> {
                            if (!shared && !engine.dictionaryReady(lang)) engine.installDictionary(lang, file.path)
                            if (converts(lang)) {
                                val freq = App.instance.assets.open("words/$lang.txt").bufferedReader().readText()
                                engine.buildConverter(lang, file.path, freq)
                            }
                        }
                    }
                    file.delete()
                }
                App.instance.log("info", "dictionary", "lang" to lang, "ms" to (System.nanoTime() - started) / 1_000_000)
                return true
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                failed[lang] = System.currentTimeMillis()
                App.instance.log("warn", "dictionary-failed", "lang" to lang, "error" to e.toString())
                return false
            }
        }
    }

    private fun fetchSums(): Map<String, String> {
        val text = (URL(BASE + "SHA256SUMS").openConnection() as HttpURLConnection).run {
            instanceFollowRedirects = true
            connectTimeout = 15_000
            readTimeout = 30_000
            inputStream.bufferedReader().readText()
        }
        return text.lines().mapNotNull { l -> l.trim().split(Regex("\\s+"), 2).takeIf { it.size == 2 }?.let { it[1].trimStart('*') to it[0] } }.toMap()
    }

    private fun download(url: String, to: File) {
        val c = URL(url).openConnection() as HttpURLConnection
        c.instanceFollowRedirects = true
        c.connectTimeout = 15_000
        c.readTimeout = 60_000
        c.inputStream.use { input -> to.outputStream().use { input.copyTo(it) } }
    }

    private fun sha256(f: File): String {
        val md = MessageDigest.getInstance("SHA-256")
        f.inputStream().use { s -> val b = ByteArray(1 shl 16); while (true) { val n = s.read(b); if (n < 0) break; md.update(b, 0, n) } }
        return md.digest().joinToString("") { "%02x".format(it) }
    }

    private fun unzip(zip: File, into: File) {
        into.mkdirs()
        ZipInputStream(zip.inputStream()).use { z ->
            while (true) {
                val e = z.nextEntry ?: break
                val out = File(into, e.name.substringAfterLast('/'))
                if (!e.isDirectory && out.canonicalPath.startsWith(into.canonicalPath)) out.outputStream().use { z.copyTo(it) }
            }
        }
    }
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
        val result = try {
            if (Connect.paired(app)) {
                Connect.syncWords(app, from(app))
            } else {
                val n = app.engine.syncWords(from(app))
                org.json.JSONObject().put("via", "direct").put("words", n.toLong())
            }
        } finally {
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
