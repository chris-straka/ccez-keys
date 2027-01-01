package uk.ccez.keys.learn

import android.app.Service
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.IBinder
import android.os.ParcelFileDescriptor
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withTimeoutOrNull
import uk.ccez.keys.App
import uk.ccez.keys.keyring.DeviceModels
import uk.ccez.keys.keyring.Keyring
import uk.ccez.keys.keyring.MODELS
import uk.ccez.keys.keyring.trustedModels
import uk.ccez.whisper.ISpeech

/** Kept out of the IME process. A native crash or memory-pressure kill is a failed decode. */
private object CohereNative {
    init { System.loadLibrary("keys_cohere") }
    external fun open(path: String): Boolean
    external fun decode(pcm: ByteArray, lang: String): ByteArray?
    external fun close()
}

class CohereService : Service() {
    private val binder = object : ICohere.Stub() {
        override fun prepare(): Boolean = synchronized(lock) {
            val model = CohereModel.file(this@CohereService)
            // The downloader publishes only a verified file. Check it again before
            // mapping it for the first time in this process.
            if (verifiedAt != model.lastModified() || verifiedAt == 0L) {
                if (!matchesModel(model, CohereModel.SIZE, CohereModel.SHA)) {
                    model.delete()
                    return false
                }
                verifiedAt = model.lastModified()
            }
            CohereNative.open(model.path)
        }

        override fun hear(sound: ParcelFileDescriptor, lang: String): String? {
            val pcm = ParcelFileDescriptor.AutoCloseInputStream(sound).use { it.readBytes() }
            if (!CohereModel.supports(lang)) return null
            return synchronized(lock) {
                if (!prepare()) null else CohereNative.decode(pcm, lang)?.decodeToString()?.trim()
            }
        }
    }

    override fun onBind(intent: Intent): IBinder = binder

    override fun onDestroy() {
        // Never wait for an in-flight decode on the service's main thread.
        App.instance.scope.launch { synchronized(lock) { CohereNative.close() } }
        super.onDestroy()
    }

    private companion object {
        val lock = Any()
        var verifiedAt = 0L
    }
}

/** Hand over a whole recording, or fail: a pipe that breaks halfway must not
 * pass for a shorter recording. A stuck service can't hold up the draft. */
internal suspend fun <T : Any> hearSound(scope: CoroutineScope, pcm: ByteArray, recognize: (ParcelFileDescriptor) -> T?): T? {
    val (read, write) = ParcelFileDescriptor.createReliablePipe()
    // Always started, so both ends always close, even if the user cancels now.
    scope.launch(Dispatchers.IO, CoroutineStart.ATOMIC) {
        try {
            java.io.FileOutputStream(write.fileDescriptor).write(pcm)
            write.close()
        } catch (_: Exception) {
            runCatching { write.closeWithError("sound") }
        }
    }
    val answer = scope.async(Dispatchers.IO, CoroutineStart.ATOMIC) { runCatching { read.use(recognize) } }
    return withTimeout(hearingLimit(pcm.size)) { answer.await() }.getOrThrow()
}

/** Opening a model waits for whatever the service is reading. Not forever. */
private suspend fun opens(model: () -> Boolean): Boolean {
    val answer = App.instance.scope.async(Dispatchers.IO) { runCatching(model).getOrDefault(false) }
    return withTimeoutOrNull(30_000) { answer.await() } == true
}

/** Loading, a queue behind another app, then twice real time. */
internal fun hearingLimit(bytes: Int) = 45_000L + bytes / 32 * 2

/** A session holds the model for all phrases, including while the draft is edited. */
internal class CohereSession(private val app: Context) : AutoCloseable {
    private var binding: ServiceConnection? = null
    private var decode: ((ParcelFileDescriptor, String) -> String?)? = null
    /** Models finds speech with Silero. Every version with its provider does. */
    var detectsSpeech = false
        private set

    private suspend fun connect(intent: Intent): IBinder? {
        val ready = CompletableDeferred<IBinder?>()
        val conn = object : ServiceConnection {
            override fun onServiceConnected(name: ComponentName, binder: IBinder) {
                ready.complete(binder.takeIf { name == intent.component })
            }
            override fun onServiceDisconnected(name: ComponentName) { ready.complete(null) }
            override fun onNullBinding(name: ComponentName) { ready.complete(null) }
            override fun onBindingDied(name: ComponentName) { ready.complete(null) }
        }
        if (!runCatching { app.bindService(intent, conn, Context.BIND_AUTO_CREATE) }.getOrDefault(false))
            return null
        binding = conn
        return withTimeoutOrNull(5000) { ready.await() }
    }

    private suspend fun shared(): Boolean {
        if (!trustedModels(MODELS, Keyring.digest(app, MODELS))) return false
        val intent = Intent("uk.ccez.whisper.SPEECH").setClassName(MODELS, "$MODELS.ModelsService")
        val service = ISpeech.Stub.asInterface(connect(intent) ?: return false) ?: return false
        val model = "cohere-nano"
        if (!opens { service.state(model) == 0 && service.prepare(model) }) return false
        decode = { read, lang -> service.hear(read, lang, model, false)?.trim() }
        detectsSpeech = runCatching { DeviceModels.installed(app) }.getOrDefault(false)
        return true
    }

    suspend fun prepare(): Boolean {
        if (shared()) return true
        // An older or unavailable Models app can still use the verified private file.
        close()
        if (!CohereModel.file(app).isFile) {
            CohereModel.prepare(App.instance)
            return false
        }
        val binder = connect(Intent(app, CohereService::class.java)) ?: return false
        val local = ICohere.Stub.asInterface(binder) ?: return false
        if (!opens { local.prepare() }) return false
        decode = local::hear
        return true
    }

    suspend fun hear(pcm: ByteArray, lang: String): String? {
        repeat(2) { attempt ->
            val recognize = decode ?: return null
            try {
                return hearSound(App.instance.scope, pcm) { recognize(it, lang) }
            } catch (_: TimeoutCancellationException) {
                // Don't wait as long again for every phrase.
                decode = null
                return null
            } catch (_: android.os.RemoteException) {
                // Android may close the service for its memory. Open it again once.
                val found = detectsSpeech
                close()
                if (attempt > 0 || !prepare()) return null
                // The private decoder invents words in the silence this recording sends.
                if (found && !detectsSpeech) { close(); return null }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                return null
            }
        }
        return null
    }

    override fun close() {
        binding?.let { runCatching { app.unbindService(it) } }
        binding = null
        decode = null
        detectsSpeech = false
    }
}
