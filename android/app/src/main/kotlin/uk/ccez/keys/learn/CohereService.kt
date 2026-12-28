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
internal class CohereSession(private val app: Context) : ServiceConnection, AutoCloseable {
    private val connected = CompletableDeferred<ICohere?>()
    private var bound = false
    private var decoder: ICohere? = null

    override fun onServiceConnected(name: ComponentName, service: IBinder) {
        connected.complete(ICohere.Stub.asInterface(service))
    }
    override fun onServiceDisconnected(name: ComponentName) { connected.complete(null) }
    override fun onNullBinding(name: ComponentName) { connected.complete(null) }
    override fun onBindingDied(name: ComponentName) { connected.complete(null) }

    suspend fun prepare(): Boolean {
        bound = runCatching {
            app.bindService(Intent(app, CohereService::class.java), this, Context.BIND_AUTO_CREATE)
        }.getOrDefault(false)
        if (!bound) return false
        val service = withTimeoutOrNull(5000) { connected.await() } ?: return false
        if (!runCatching { service.prepare() }.getOrDefault(false)) return false
        decoder = service
        return true
    }

    suspend fun hear(pcm: ByteArray, lang: String): String? = coroutineScope {
        val service = decoder ?: return@coroutineScope null
        try {
            val (read, write) = ParcelFileDescriptor.createPipe()
            launch(Dispatchers.IO) {
                runCatching { ParcelFileDescriptor.AutoCloseOutputStream(write).use { it.write(pcm) } }
            }
            read.use { service.hear(it, lang) }
        } catch (_: Exception) {
            null
        }
    }

    override fun close() {
        if (bound) runCatching { app.unbindService(this) }
        bound = false
        decoder = null
    }
}
