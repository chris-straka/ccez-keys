package uk.ccez.keys

import android.content.Context
import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.os.UserManager
import android.util.Base64
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.MessageDigest
import java.util.concurrent.Semaphore
import org.json.JSONObject

/** Speech-only permission. These public signing fingerprints grant no keyring access. */
internal object PhoneSpeech {
    private val clients = mapOf(
        "uk.ccez.tube" to "ab1fc83b71bc0740ca41d31f65e35675ee38ff9550b45e8c2ecd1b423e229d57",
        "uk.ccez.translate" to "561d6b27097a3fb9762b7f4c9c4274591b0985c0758742b861fb360f3509daa5",
        "uk.ccez.launcher" to "0874cfb18081c6dd2849bbc847f16af9a6ca256a8562d86897ac2a496dce0864",
        "uk.ccez.calc" to "8e2790fade9d32410832c85ccf2d3a98cbb100af52d57fc47be2638e56d431fb",
        "studio.ccez.app" to "77c11e1b14dfaf3990e7e13af29cba12aa272a5b67beb1f2cb6aa5a17bf29910",
    )

    fun trusted(pkg: String, digest: String?) = digest != null && clients[pkg] == digest

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("phone-voice", Context.MODE_PRIVATE)
    fun enabled(ctx: Context) = Connect.paired(ctx) && prefs(ctx).getBoolean("mac", true)
    fun enable(ctx: Context, on: Boolean) = prefs(ctx).edit().putBoolean("mac", on).apply()

    private val slots = Semaphore(3)
    @Volatile private var retryAt = 0L

    fun call(ctx: Context, pkg: String, args: Bundle): Bundle {
        val result = Bundle()
        if (ctx.getSystemService(UserManager::class.java)?.isUserUnlocked != true || !enabled(ctx)) return result
        val language = args.getString("language")?.replace('_', '-') ?: return result
        val text = args.getString("text")
        val speed = args.getFloat("speed", 1f)
        if (!language.matches(Regex("[a-zA-Z]{2,3}(-[a-zA-Z0-9]{2,8}){0,2}")) ||
            speed !in 0.4f..2f || text != null && (text.isBlank() || text.length > 1200)) return result

        // No private messages on disk. Cache short pronunciations by caller and pairing.
        val cache = Pronunciations.current(ctx.cacheDir)
        val key = if (text != null && text.length <= 48 && pkg != "studio.ccez.app" && pkg != ctx.packageName)
            cache.key(Connect.pairingReceipt(ctx), pkg, language, speed, text) else null
        if (key != null) cache.open(key)?.let {
            result.putParcelable("audio", it)
            return result
        }
        if (SystemClock.elapsedRealtime() < retryAt || !slots.tryAcquire()) return result
        try {
            val request = JSONObject().put("op", "voice").put("language", language).put("speed", speed.toDouble())
            if (text != null) request.put("text", text)
            val response = Connect.voice(ctx, request)
            if (response == null) {
                retryAt = SystemClock.elapsedRealtime() + 15_000
                return result
            }
            if (text == null || response.optString("status") != "ok" || !enabled(ctx)) return result
            val wav = Base64.decode(response.getString("audio"), Base64.NO_WRAP)
            if (cache.valid(wav)) result.putParcelable("audio", cache.store(key, wav))
            return result
        } finally { slots.release() }
    }
}

internal class Pronunciations(private val dir: File) {
    companion object {
        // The first Mac worker could return a partial word or a previous
        // reply. Its files cannot be verified against their cache keys.
        fun current(cacheDir: File) = Pronunciations(File(cacheDir, "voices-v2"))
        fun discardLegacy(cacheDir: File) = File(cacheDir, "voices").deleteRecursively()
    }

    fun key(vararg parts: Any) = MessageDigest.getInstance("SHA-256")
        .digest(parts.joinToString("\u0000").toByteArray()).joinToString("") { "%02x".format(it) }

    fun valid(wav: ByteArray): Boolean {
        if (wav.size !in 46..2_000_044 || wav.size % 2 != 0) return false
        val b = ByteBuffer.wrap(wav).order(ByteOrder.LITTLE_ENDIAN)
        return b.getInt(0) == 0x46464952 && b.getInt(4) == wav.size - 8 &&
            b.getInt(8) == 0x45564157 && b.getInt(12) == 0x20746d66 && b.getInt(16) == 16 &&
            b.getInt(20) == 0x10001 && b.getInt(24) in 8000..48000 && b.getInt(28) == 2 * b.getInt(24) &&
            b.getInt(32) == 0x100002 && b.getInt(36) == 0x61746164 && b.getInt(40) == wav.size - 44
    }

    fun open(key: String): ParcelFileDescriptor? {
        val file = File(dir, key)
        if (!file.isFile) return null
        file.setLastModified(System.currentTimeMillis())
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
    }

    // Send a read-only handle, never a large Binder payload. Remove uncached
    // audio before returning the handle. Readers keep their own descriptor.
    fun store(key: String?, wav: ByteArray): ParcelFileDescriptor {
        dir.mkdirs()
        val tmp = File.createTempFile("voice", ".tmp", dir)
        try {
            tmp.writeBytes(wav)
            val fd = ParcelFileDescriptor.open(tmp, ParcelFileDescriptor.MODE_READ_ONLY)
            if (key != null && tmp.renameTo(File(dir, key))) prune()
            return fd
        } finally { tmp.delete() }
    }

    fun prune(limit: Long = 24L * 1024 * 1024) {
        var used = 0L
        for (file in dir.listFiles().orEmpty().sortedByDescending { it.lastModified() }) {
            if (file.name.endsWith(".tmp")) {
                if (file.lastModified() < System.currentTimeMillis() - 60000) file.delete()
                continue
            }
            used += file.length()
            if (used > limit) file.delete()
        }
    }
}
