package uk.ccez.keys

import android.content.Context
import org.json.JSONObject
import java.io.File

/**
 * The keyboard's own state as one JSON, for `keys backup` / `keys restore`
 * on the Mac (a new phone set up in one step): settings, the language last
 * used, the words learned from typing (per language), the language per app,
 * kaomoji use and the review schedule. Not the clipboard (it stays on the
 * phone, owner's call) and not the AI key (the phone's keystore).
 */
object Backup {
    /** Writing failed partway: some of the backup is in place. */
    class WriteFailed(cause: Throwable) : Exception("Restore stopped partway", cause)

    private val PREFS = listOf("app-languages", "faces", "widget-later")
    /** Files in the core's folder that are the owner's (dictionaries and logs aren't). */
    private val FILE = Regex("""^(settings\.json|screen-words\.json|current-language|user-[a-z]{2,3}(-[A-Za-z]{2,8})?\.json)$""")

    private fun dir(ctx: Context) = File(ctx.filesDir, "keys")

    @Synchronized
    fun export(ctx: App): String {
        // The active field can have edits that have never been saved. The core
        // also filters old histories for languages that aren't in memory.
        val files = JSONObject()
        ctx.engine.backupWords().forEach { (name, data) -> files.put(name, data) }
        val entries = dir(ctx).listFiles() ?: error("Couldn’t read backup files")
        for (file in entries) {
            if (file.name.startsWith("user-") || !FILE.matches(file.name)) continue
            files.put(file.name, ctx.engine.checkedBackupFile(file.name, file.readText()))
        }
        val prefs = JSONObject()
        for (name in PREFS) {
            val p = JSONObject()
            for ((k, v) in ctx.getSharedPreferences(name, Context.MODE_PRIVATE).all) {
                when (v) {
                    is String -> p.put(k, JSONObject().put("s", v))
                    is Boolean -> p.put(k, JSONObject().put("b", v))
                    is Int -> p.put(k, JSONObject().put("i", v))
                    is Long -> p.put(k, JSONObject().put("l", v))
                    is Float -> p.put(k, JSONObject().put("f", v.toDouble()))
                }
            }
            prefs.put(name, p)
        }
        return JSONObject()
            .put("ccez-keys-backup", 1)
            .put("version", BuildConfig.VERSION_NAME)
            .put("made", System.currentTimeMillis())
            .put("files", files)
            .put("prefs", prefs)
            .toString()
    }

    /** Puts a backup back (what it holds replaces what's here); the keyboard then starts afresh to read it. */
    @Synchronized
    fun import(ctx: App, json: String): String {
        // All of it read and checked first: a bad backup changes nothing.
        val o = JSONObject(json)
        require(o.optInt("ccez-keys-backup") == 1) { "not a ccez-keys backup" }
        val files = o.getJSONObject("files")
        val write = files.keys().asSequence().filter { FILE.matches(it) }.associateWith { name ->
            val data = files.get(name) as? String ?: error("Invalid file")
            ctx.engine.checkedBackupFile(name, data)
        }
        require(write.isNotEmpty()) { "nothing to restore" }
        val prefs = if (o.has("prefs")) o.getJSONObject("prefs") else JSONObject()
        val groups = PREFS.mapNotNull { name ->
            if (!prefs.has(name)) return@mapNotNull null
            val p = prefs.getJSONObject(name)
            name to p.keys().asSequence().map { k ->
                val v = p.getJSONObject(k)
                require(v.length() == 1)
                k to when {
                    v.has("s") -> v.get("s") as? String ?: error("Invalid text")
                    v.has("b") -> v.get("b") as? Boolean ?: error("Invalid boolean")
                    v.has("i") -> v.get("i") as? Int ?: error("Invalid integer")
                    v.has("l") -> v.get("l").let { value ->
                        when (value) {
                            is Int -> value.toLong()
                            is Long -> value
                            else -> error("Invalid integer")
                        }
                    }
                    v.has("f") -> (v.get("f") as? Number)?.toFloat() ?: error("Invalid number")
                    else -> error("Invalid preference")
                }
            }.toList()
        }
        // Then written, each file whole (written aside, moved into place).
        ctx.engine.beginRestore()
        try {
            write(ctx, write, groups)
        } catch (e: Exception) {
            throw WriteFailed(e)
        }
        return "restored ${write.size} files and ${groups.size} settings groups"
    }

    private fun write(ctx: Context, write: Map<String, String>, groups: List<Pair<String, List<Pair<String, Any>>>>) {
        val d = dir(ctx).also { it.mkdirs() }
        for ((name, text) in write) {
            val tmp = File(d, "$name.restore")
            tmp.writeText(text)
            if (!tmp.renameTo(File(d, name))) error("couldn't write $name")
        }
        for ((name, entries) in groups) {
            val e = ctx.getSharedPreferences(name, Context.MODE_PRIVATE).edit().clear()
            for ((k, v) in entries) {
                when (v) {
                    is String -> e.putString(k, v)
                    is Boolean -> e.putBoolean(k, v)
                    is Int -> e.putInt(k, v)
                    is Long -> e.putLong(k, v)
                    is Float -> e.putFloat(k, v)
                }
            }
            check(e.commit()) { "Couldn’t restore preferences" }
        }
    }
}
