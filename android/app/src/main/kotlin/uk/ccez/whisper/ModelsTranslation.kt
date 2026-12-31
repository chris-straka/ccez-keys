package uk.ccez.whisper

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.os.Build
import android.os.IBinder
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** Client of the on-device Models app. Never pass private keyboard fields. */
internal object ModelsTranslation {
    private const val PACKAGE = "uk.ccez.whisper"
    private val component by lazy { ComponentName(PACKAGE, "$PACKAGE.TranslationService") }
    private val signer = "ab1fc83b71bc0740ca41d31f65e35675ee38ff9550b45e8c2ecd1b423e229d57"
        .chunked(2).map { it.toInt(16).toByte() }.toByteArray()

    // ML Kit can write complete sentences to the native log on release builds.
    // Use the same protection as Models before opening a standalone translator.
    fun beforeLocalTranslation() {
        if (Build.VERSION.SDK_INT >= 30) System.loadLibrary("translation_privacy")
    }

    @Suppress("DEPRECATION")
    private fun available(app: Context): Boolean {
        if (Build.VERSION.SDK_INT < 28) return false
        val pm = app.packageManager
        if (pm.resolveService(Intent().setComponent(component), 0)?.serviceInfo?.packageName != PACKAGE) return false
        return pm.hasSigningCertificate(PACKAGE, signer, PackageManager.CERT_INPUT_SHA256) ||
            (app.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0 &&
                pm.checkSignatures(app.packageName, PACKAGE) == PackageManager.SIGNATURE_MATCH)
    }

    // Ask for both halves before waiting. If an older local pair exists,
    // use it immediately during migration, including while offline.
    internal suspend fun prepare(
        api: ITranslation, from: String, to: String, download: Boolean, wifiOnly: Boolean,
        localReady: suspend () -> Boolean,
    ): Boolean {
        val languages = setOf(from, to) - "en"
        val states = languages.map { if (download) api.request(it, wifiOnly) else api.state(it) }
        if (states.all { it == 0 }) return true
        if (!download || states.any { it != 0 && it != 2 } || localReady()) return false
        return withTimeoutOrNull(120_000) {
            var pending = languages.filter { api.state(it) == 2 }
            while (pending.isNotEmpty()) {
                delay(500)
                pending = pending.filter { api.state(it) == 2 }
            }
            languages.all { api.state(it) == 0 }
        } == true
    }

    /** A failed bind, unavailable model or interrupted download never causes
     * another copy to download. Standalone installs retain their usual path. */
    suspend fun <T : Any> use(
        context: Context, from: String, to: String, download: Boolean, wifiOnly: Boolean,
        localReady: suspend () -> Boolean,
        shared: suspend (ITranslation) -> T?,
        local: suspend (download: Boolean) -> T?,
    ): T? = withContext(Dispatchers.IO) {
        val app = context.applicationContext
        val installed = try { available(app) } catch (_: Exception) { return@withContext local(false) }
        if (!installed) return@withContext local(download)
        val service = CompletableDeferred<ITranslation?>()
        val connection = object : ServiceConnection {
            override fun onServiceConnected(name: ComponentName, binder: IBinder) {
                service.complete(if (name == component) ITranslation.Stub.asInterface(binder) else null)
            }
            override fun onServiceDisconnected(name: ComponentName) { service.complete(null) }
            override fun onBindingDied(name: ComponentName) { service.complete(null) }
            override fun onNullBinding(name: ComponentName) { service.complete(null) }
        }
        val result = try {
            if (!app.bindService(Intent().setComponent(component), connection, Context.BIND_AUTO_CREATE)) null
            else {
                val api = withTimeoutOrNull(3000) { service.await() }
                if (api != null && prepare(api, from, to, download, wifiOnly, localReady)) {
                    currentCoroutineContext().ensureActive()
                    shared(api)
                } else null
            }
        } catch (cancel: CancellationException) {
            throw cancel
        } catch (_: Exception) {
            null
        } finally {
            runCatching { app.unbindService(connection) }
        }
        result ?: local(false)
    }
}
