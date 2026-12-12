package uk.ccez.keys

import android.content.Context
import android.net.Uri
import android.util.Base64
import androidx.core.content.FileProvider
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uk.ccez.keys.learn.Clips

/** Only explicit sends. Never write over the system clipboard on receipt.
 * Old long polls may finish after the field changed, so recheck the job
 * before writing, redrawing, and acknowledging. */
object Incoming {
    private val idPattern = Regex("[0-9]{13}-[a-f0-9-]{36}")
    private fun dir(ctx: Context) = File(ctx.cacheDir, "incoming")
    private fun uri(ctx: Context, f: File) = FileProvider.getUriForFile(ctx, "uk.ccez.keys.files", f)
    private fun files(ctx: Context): List<File> {
        val cutoff = System.currentTimeMillis() - 86_400_000
        val sorted = dir(ctx).listFiles()?.filter { it.extension == "png" }?.sortedByDescending { it.lastModified() }.orEmpty()
        return sorted.filterIndexed { i, f ->
            if (i >= 24 || f.lastModified() < cutoff) { f.delete(); false } else true
        }
    }
    fun recent(ctx: Context): List<Uri> = files(ctx).map { uri(ctx, it) }
    fun latest(ctx: Context, n: Int) = files(ctx).take(n).map { uri(ctx, it) to it.lastModified() }

    fun listen(app: App, arrived: () -> Unit) = app.scope.launch {
        if (!Connect.paired(app)) return@launch
        var wait = false
        var backoff = 1500L
        while (isActive) {
            val reply = Connect.next(app, wait)
            if (!isActive) break
            if (reply?.optString("status") != "ok") {
                delay(backoff)
                backoff = (backoff * 2).coerceAtMost(30_000L)
                continue
            }
            val item = reply.optJSONObject("item")
            wait = item == null
            if (item == null) {
                backoff = 1500L
                continue
            }
            val id = item.optString("id")
            if (!idPattern.matches(id)) break
            val prefs = app.getSharedPreferences("received", Context.MODE_PRIVATE)
            if (prefs.getString("id", null) != id) {
                val stored = try {
                    val bytes = Base64.decode(item.optString("data"), Base64.DEFAULT)
                    when (item.optString("kind")) {
                        "png" -> bytes.size in 1..12*1024*1024 && storeImage(app, id, bytes)
                        "text" -> bytes.size in 1..65536 && Clips.add(app, bytes.decodeToString())
                        else -> false
                    }
                } catch (_: java.io.IOException) {
                    false
                } catch (_: IllegalArgumentException) {
                    false
                }
                if (!stored || !prefs.edit().putString("id", id).commit()) {
                    // Leave the item on the Mac and retry while the field is still eligible.
                    delay(backoff)
                    backoff = (backoff * 2).coerceAtMost(30_000L)
                    continue
                }
            }
            backoff = 1500L
            withContext(Dispatchers.Main) { arrived() }
            if (!Connect.ack(app, id)) delay(1500)
        }
    }

    private fun storeImage(ctx: Context, id: String, bytes: ByteArray): Boolean {
        val folder = dir(ctx).apply { mkdirs() }
        val file = File(folder, "$id.png")
        if (file.isFile && file.length() == bytes.size.toLong()) return true
        val tmp = File.createTempFile("inbox", ".part", folder)
        return try {
            tmp.writeBytes(bytes)
            tmp.renameTo(file)
        } finally { tmp.delete() }
    }
}
