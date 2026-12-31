package uk.ccez.keys.keyring

import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.ParcelFileDescriptor
import uk.ccez.keys.App
import uk.ccez.keys.core.DeepSeekModels
import uk.ccez.keys.learn.CohereModel
import java.io.File

/** Only IDs and a read-only descriptor for the pinned Nano weights cross
 * this boundary. All calls run off the keyboard and keyring threads. */
internal object DeviceModels {
    private val uri = Uri.parse("content://uk.ccez.whisper.models")

    @Suppress("DEPRECATION")
    fun installed(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < 31) return false
        val owner = context.packageManager.resolveContentProvider(uri.authority!!, 0) ?: return false
        return owner.packageName == MODELS && trustedModels(MODELS, Keyring.digest(context, MODELS))
    }

    /** A cold start may seed an empty Models installation. Only a sync may
     * update an existing pair. Standalone installations use the sync mirror. */
    @Synchronized
    fun refresh(app: App, publish: Boolean) {
        val engine = app.engine
        val shared = runCatching {
            if (!installed(app)) return@runCatching null
            val names = engine.syncedDeepseekModels()
            val input = Bundle().apply {
                putString("flash", names.flash)
                putString("pro", names.pro)
            }
            val output = app.contentResolver.call(uri, "v1.deepseek", if (publish) "publish" else "seed", input)
            val flash = output?.getString("flash") ?: return@runCatching null
            val pro = output.getString("pro") ?: return@runCatching null
            DeepSeekModels(flash, pro)
        }.getOrNull()
        engine.setDeviceModels(shared)
    }

    /** -1 means a signed provider failed. Never start a second download then. */
    fun nano(context: Context, download: Boolean): Int {
        val op = if (download) "download" else "check"
        return context.contentResolver.call(uri, "v1.nano", op, null)?.getInt("state", -1) ?: -1
    }

    fun adopt(context: Context, file: File): Boolean {
        ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY).use { fd ->
            val size = fd.statSize
            val reply = context.contentResolver.call(uri, "v1.nano", "adopt",
                Bundle().apply { putParcelable("weights", fd) })
            return adoptedNano(reply?.getString("adopted"), size)
        }
    }
}

internal fun adoptedNano(hash: String?, size: Long) = size == CohereModel.SIZE && hash == CohereModel.SHA
