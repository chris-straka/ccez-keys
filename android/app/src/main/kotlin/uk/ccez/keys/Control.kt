package uk.ccez.keys

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.net.Uri
import android.os.Binder
import android.os.Bundle
import android.os.Process
import android.os.Build
import android.view.inputmethod.InputMethodInfo
import android.view.inputmethod.InputMethodManager
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import uk.ccez.keys.core.KeysException

/**
 * What `keys` on the Mac calls, through `adb shell content call --uri
 * content://uk.ccez.keys.control --method <status|get|set|schema|log>`.
 * Answers one extra, "out" (or "error"), base64 so any text survives the
 * shell. Only the shell user (adb) and this app may call it.
 */
class Control : ContentProvider() {
    override fun onCreate() = true

    /**
     * `adb exec-out content read --uri content://uk.ccez.keys.control/backup`:
     * the backup (Backup.kt) as a stream, any size. `content write --uri
     * …/restore` takes one back, then the keyboard starts afresh to read it
     * (Android brings the chosen keyboard straight back).
     */
    override fun openFile(uri: Uri, mode: String): android.os.ParcelFileDescriptor {
        val uid = Binder.getCallingUid()
        if (uid != Process.SHELL_UID && uid != Process.ROOT_UID && uid != Process.myUid()) {
            throw SecurityException("only adb may control ccez-keys")
        }
        val app = App.instance
        val (read, write) = android.os.ParcelFileDescriptor.createPipe()
        when (uri.path) {
            "/local-contact" -> {
                Thread {
                    runCatching {
                        android.os.ParcelFileDescriptor.AutoCloseInputStream(read).use { input ->
                            val bytes = ByteArray(4097)
                            var n = 0
                            while (n < bytes.size) {
                                val count = input.read(bytes, n, bytes.size - n)
                                if (count < 0) break
                                n += count
                            }
                            require(n in 1..4096)
                            ContactStore.replace(app, bytes.copyOf(n))
                        }
                    }.onFailure { app.log("error", "contact-write", "error" to it.javaClass.simpleName) }
                }.start()
                return write
            }
            "/connect" -> {
                Thread {
                    runCatching {
                        android.os.ParcelFileDescriptor.AutoCloseInputStream(read).use {
                            Connect.pair(app, it.readBytes())
                        }
                    }.onFailure { app.log("error", "connect-pair", "error" to it.javaClass.simpleName) }
                }.start()
                return write
            }
            "/backup" -> {
                Thread {
                    runCatching { android.os.ParcelFileDescriptor.AutoCloseOutputStream(write).use { it.write(Backup.export(app).toByteArray()) } }
                        .onFailure { app.log("error", "backup", "error" to it.javaClass.simpleName) }
                }.start()
                return read
            }
            "/restore" -> {
                Thread {
                    val text = runCatching { android.os.ParcelFileDescriptor.AutoCloseInputStream(read).use { it.readBytes().decodeToString(throwOnInvalidSequence = true) } }
                    val said = text.mapCatching { Backup.import(app, it) }
                    said.onSuccess { app.log("info", "restore", "result" to it) }
                        .onFailure {
                            // JSON exceptions may include the backup itself. The CLI reads this event.
                            val error = if (it is Backup.WriteFailed) "Restore stopped partway. Check storage" else "Invalid backup"
                            app.log("error", "restore", "error" to error)
                        }
                    // Once anything is written, at once afresh: the old state still in
                    // memory would otherwise be saved back over what was restored.
                    // A backup that didn't check out changed nothing: no restart.
                    if (said.isSuccess || said.exceptionOrNull() is Backup.WriteFailed) Process.killProcess(Process.myPid())
                }.start()
                return write
            }
        }
        read.close(); write.close()
        throw java.io.FileNotFoundException("no ${uri.path}")
    }

    override fun call(method: String, arg: String?, extras: Bundle?): Bundle {
        val uid = Binder.getCallingUid()
        if (uid != Process.SHELL_UID && uid != Process.ROOT_UID && uid != Process.myUid()) {
            throw SecurityException("only adb may control ccez-keys")
        }
        val app = App.instance
        val engine = app.engine
        val out = Bundle()
        try {
            val result = when (method) {
                "status" -> status(app)
                "local-contact" -> when (arg) {
                    "clear" -> ContactStore.clear(app)
                    else -> ContactStore.status(app)
                }
                "sync" -> kotlinx.coroutines.runBlocking(kotlinx.coroutines.Dispatchers.IO) {
                    uk.ccez.keys.learn.WordSync.syncNow().toString()
                }
                "connect" -> when (arg) {
                    "receipt" -> Connect.pairingReceipt(app)
                    "test" -> {
                        val r = Connect.translate(app, "fr", "de", "Bonjour, comment allez-vous ?")
                        r.getString("via") ?: r.getString("status").orEmpty()
                    }
                    else -> if (Connect.paired(app)) "paired" else "unpaired"
                }
                // Where each key is on screen (tests tap any layout with it).
                "keymap" -> {
                    val f = app.keymap ?: error("keyboard not up")
                    val q = java.util.concurrent.ArrayBlockingQueue<String>(1)
                    android.os.Handler(android.os.Looper.getMainLooper()).post { q.put(runCatching { f() }.getOrDefault("[]")) }
                    q.poll(2, java.util.concurrent.TimeUnit.SECONDS) ?: error("keyboard busy")
                }
                "get" -> if (arg == null) engine.settingsJson() else engine.setting(arg)
                "set" -> {
                    val key = arg ?: error("set needs a setting name")
                    val value = extras?.getString("value")?.let { String(Base64.decode(it, Base64.DEFAULT)) } ?: error("set needs a value")
                    engine.setSetting(key, value).also { app.settingsChanged() }
                }
                "schema" -> engine.settingsSchema()
                // A word's status: `keys word fr libre` reads it, `keys word fr libre new|learning|known` sets it (and syncs).
                "word" -> {
                    // "fr parvenir à learning": the word may be a phrase; the
                    // last part is a status only when it's one.
                    val parts = (arg ?: error("word needs: lang word [status]")).split(' ').filter { it.isNotEmpty() }
                    if (parts.size < 2) error("word needs: lang word [status]")
                    val st = when (parts.last().takeIf { parts.size > 2 }) {
                        "new" -> uk.ccez.keys.core.WordStatus.NEW
                        "learning" -> uk.ccez.keys.core.WordStatus.LEARNING
                        "known" -> uk.ccez.keys.core.WordStatus.KNOWN
                        else -> null
                    }
                    val lang = parts[0]
                    val w = parts.subList(1, if (st != null) parts.size - 1 else parts.size).joinToString(" ")
                    if (st != null) {
                        check(engine.setWordStatus(lang, w, st)) { "Couldn’t save word" }
                        uk.ccez.keys.learn.WordSync.soon(500)
                    }
                    engine.wordStatus(lang, w).name.lowercase()
                }
                // `keys forget en konnichiha`: a word typing taught the keyboard, forgotten.
                "forget" -> {
                    val parts = (arg ?: error("forget needs: lang word")).split(' ').filter { it.isNotEmpty() }
                    if (parts.size < 2) error("forget needs: lang word")
                    val had = engine.forgetChecked(parts[0], parts.drop(1).joinToString(" "))
                    app.ensureWords(parts[0])
                    if (had) "forgot" else "not learned"
                }
                // Look for an update now.
                "update" -> {
                    app.getSharedPreferences("updates", android.content.Context.MODE_PRIVATE).edit().putLong("checked", 0).putLong("pinged", 0).apply()
                    if (engine.setting("updates.server").trim('"').isNotEmpty()) { Updater.closed(app); "asked the update service" } else { Updater.maybe(app); "checking" }
                }
                // Corrections the owner took, as JSON lines (their own writing: for ccez-learn).
                "mistakes" -> engine.mistakes()
                // The language typed in, as if picked from the space bar.
                "use" -> {
                    val lang = arg ?: error("use needs a language code")
                    if (lang !in engine.typingLanguages()) error("$lang isn't one of the languages typed in: ${engine.typingLanguages().joinToString(" ")}")
                    engine.setCurrentLanguage(lang)
                    app.settingsChanged()
                    lang
                }
                // A key by name (`keys key add|rm <name>`, stdin on the Mac, read on the phone's
                // shell); no name is DeepSeek's. A blank value removes it.
                "key" -> {
                    val name = arg?.trim()?.ifEmpty { null } ?: uk.ccez.keys.learn.KeyNames.DEEPSEEK
                    if (!uk.ccez.keys.learn.KeyNames.valid(name)) error("$name can't be a key's name")
                    val value = extras?.getString("value")?.let { String(Base64.decode(it, Base64.DEFAULT)) } ?: error("key needs a value")
                    uk.ccez.keys.learn.Secrets.set(app, name, value.trim().ifEmpty { null })
                    app.log("info", "ai-key", "name" to name, "set" to value.isNotBlank())
                    if (value.isBlank()) "removed" else "saved"
                }
                // One tiny real call with the phone's DeepSeek key (`keys key test deepseek`): the answer, or why not.
                "ai-test" -> {
                    val name = arg?.trim()?.ifEmpty { null } ?: uk.ccez.keys.learn.KeyNames.DEEPSEEK
                    if (name != uk.ccez.keys.learn.KeyNames.DEEPSEEK) error("no test call for $name on the phone")
                    val key = uk.ccez.keys.learn.Secrets.get(app) ?: error("no DeepSeek key on the phone: run keys key add deepseek on the Mac")
                    engine.aiTest(key).trim().ifEmpty { "(an empty answer)" }
                }
                // Apps given the AI key: `keys keyring` lists them, `keys keyring allow|deny|drop <package>`.
                "keyring" -> {
                    val parts = (arg ?: "list").split(' ').filter { it.isNotEmpty() }
                    val k = uk.ccez.keys.keyring.Keyring
                    when (parts.getOrNull(0)) {
                        "list" -> JSONArray(k.decided(app).map { (p, ok) -> JSONObject().put("app", p).put("allowed", ok).put("signed_as_allowed", if (ok) k.allowed(app, p) else null) }).toString(2)
                        "allow", "deny" -> {
                            val p = parts.getOrNull(1) ?: error("keyring ${parts[0]} needs a package")
                            if (!k.decide(app, p, parts[0] == "allow")) error("$p isn't installed")
                            (if (parts[0] == "allow") "allowed " else "denied ") + p
                        }
                        "drop" -> parts.getOrNull(1)?.let { k.forget(app, it); "dropped $it" } ?: error("keyring drop needs a package")
                        else -> error("keyring list | allow <package> | deny <package> | drop <package>")
                    }
                }
                // The phone's clipboard: `keys clip put|now|ls|get <id>|rm <id>|clear` (learn/ClipBoard.kt).
                "clip" -> {
                    val value = extras?.getString("value")?.let { String(Base64.decode(it, Base64.DEFAULT)) }
                    uk.ccez.keys.learn.ClipBoard.run(app, arg ?: "now", value)
                        .also { app.log("info", "clip", "command" to (arg ?: "now").substringBefore(' ')) }
                }
                "log" -> engine.logTail((arg?.toIntOrNull() ?: 50).coerceIn(1, 5000).toUInt())
                else -> error("no command called $method")
            }
            out.putString("out", b64(result))
        } catch (e: KeysException.Bad) {
            out.putString("error", b64(e.v1))
        } catch (e: Exception) {
            app.log("error", "control", "method" to method, "error" to e.javaClass.simpleName)
            out.putString("error", b64(e.message ?: e.toString()))
        }
        return out
    }

    private fun status(app: App): String {
        val imm = app.getSystemService(InputMethodManager::class.java)
        val ours = { info: InputMethodInfo -> info.packageName == app.packageName }
        val e = app.engine
        val o = JSONObject()
            .put("version", BuildConfig.VERSION_NAME)
            .put("core", e.version())
            .put("enabled", imm?.enabledInputMethodList?.any(ours) == true)
        if (Build.VERSION.SDK_INT >= 34) o.put("chosen", imm?.currentInputMethodInfo?.let(ours) == true)
        return o
            .put("typing", JSONArray(e.typingLanguages()))
            .put("current", e.currentLanguage())
            .put("cohere_ready", uk.ccez.keys.learn.CohereModel.ready(app))
            .put("ai_key", uk.ccez.keys.learn.Secrets.get(app) != null)
            // The key names held (never the keys): `keys key ls`.
            .put("keys", JSONArray(uk.ccez.keys.learn.Secrets.names(app)))
            .put("words_loaded", JSONArray(e.typingLanguages().filter { e.loaded(it) }))
            .toString(2)
    }

    private fun b64(s: String) = Base64.encodeToString(s.toByteArray(), Base64.NO_WRAP)

    override fun query(uri: Uri, p: Array<out String>?, s: String?, a: Array<out String>?, o: String?): Cursor? = null
    override fun getType(uri: Uri): String? = null
    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun delete(uri: Uri, s: String?, a: Array<out String>?) = 0
    override fun update(uri: Uri, v: ContentValues?, s: String?, a: Array<out String>?) = 0
}
