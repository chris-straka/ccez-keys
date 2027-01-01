package uk.ccez.keys.learn

import android.content.Context
import org.json.JSONArray
import java.io.File
import java.nio.file.Files
import java.nio.file.StandardCopyOption

/**
 * The last 30 things copied (text), newest first, kept in the app's own
 * storage, and the ones pinned (kept until unpinned, never pushed out).
 * Nothing an app marked sensitive is ever added (see KeysService).
 */
object Clips {
    private const val MAX = 30
    private var items: MutableList<String>? = null
    private var pins: MutableList<String>? = null

    private fun file(ctx: Context) = File(ctx.filesDir, "clips.json")
    private fun pinFile(ctx: Context) = File(ctx.filesDir, "clips-pinned.json")

    fun pinned(ctx: Context): List<String> {
        pins?.let { return it }
        val l = runCatching { JSONArray(pinFile(ctx).readText()).let { a -> (0 until a.length()).map(a::getString) } }.getOrDefault(emptyList())
        return l.toMutableList().also { pins = it }
    }

    fun pin(ctx: Context, text: String, on: Boolean) {
        val l = pinned(ctx).toMutableList()
        l.remove(text)
        if (on) l.add(0, text)
        pins = l
        runCatching { pinFile(ctx).writeText(JSONArray(l).toString()) }
    }

    @Synchronized fun all(ctx: Context): List<String> {
        items?.let { return it }
        val l = runCatching { JSONArray(file(ctx).readText()).let { a -> (0 until a.length()).map(a::getString) } }.getOrDefault(emptyList())
        return l.toMutableList().also { items = it }
    }

    /** Connect must not acknowledge an item until the history file has been replaced. */
    @Synchronized fun add(ctx: Context, text: String): Boolean {
        val l = all(ctx).toMutableList()
        l.remove(text)
        l.add(0, text)
        return save(ctx, l.take(MAX))
    }

    /** A fuller version of a text just added here. Returns what a later one may
     * replace: nothing the reader already had, or has pinned since. */
    @Synchronized fun renew(ctx: Context, text: String, earlier: String?): String? {
        if (text == earlier) return earlier
        val own = text !in all(ctx) && text !in pinned(ctx)
        if (!add(ctx, text)) return earlier
        if (earlier != null && earlier !in pinned(ctx)) save(ctx, all(ctx) - earlier)
        return text.takeIf { own }
    }

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("clips", Context.MODE_PRIVATE)

    /** A picture copied (its address, while the app that copied it lets it be read). */
    fun pictureCopied(ctx: Context, uri: android.net.Uri) {
        prefs(ctx).edit().putString("picture", uri.toString()).apply()
    }

    fun picture(ctx: Context) = prefs(ctx).getString("picture", null)?.let { android.net.Uri.parse(it) }

    @Synchronized fun remove(ctx: Context, text: String) {
        save(ctx, all(ctx) - text)
        if (text in pinned(ctx)) pin(ctx, text, false)
    }

    private fun save(ctx: Context, l: List<String>): Boolean {
        if (!replaceHistory(file(ctx), JSONArray(l).toString())) return false
        // The old suggestion row kept a second copy of each text for sorting.
        File(ctx.filesDir, "clips-at.json").delete()
        items = l.toMutableList()
        return true
    }
}

// One writer under the Clips lock. On a full disk the previous file survives
// and the same staging file is reused after an interrupted process.
internal fun replaceHistory(file: File, contents: String): Boolean {
    val part = File(file.parentFile, file.name + ".part")
    if (file.isDirectory || part.isDirectory) return false
    return try {
        part.writeText(contents)
        Files.move(part.toPath(), file.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
        true
    } catch (_: java.io.IOException) {
        false
    } finally {
        part.delete()
    }
}
