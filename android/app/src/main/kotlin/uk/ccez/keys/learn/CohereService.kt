package uk.ccez.keys.learn

import android.app.Service
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.IBinder
import android.os.ParcelFileDescriptor
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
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
        if (!runCatching { service.state(model) == 0 && service.prepare(model) }.getOrDefault(false)) return false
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
        if (!runCatching { local.prepare() }.getOrDefault(false)) return false
        decode = local::hear
        return true
    }

    suspend fun hear(pcm: ByteArray, lang: String): String? = coroutineScope {
        val recognize = decode ?: return@coroutineScope null
        try {
            val (read, write) = ParcelFileDescriptor.createPipe()
            launch(Dispatchers.IO) {
                runCatching { ParcelFileDescriptor.AutoCloseOutputStream(write).use { it.write(pcm) } }
            }
            read.use { recognize(it, lang) }
        } catch (_: Exception) {
            null
        }
    }

    override fun close() {
        binding?.let { runCatching { app.unbindService(it) } }
        binding = null
        decode = null
    }
}
