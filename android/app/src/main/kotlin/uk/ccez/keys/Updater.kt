package uk.ccez.keys

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.os.Build
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import org.json.JSONObject

internal data class KeysRelease(val code: Long, val apk: String) {
    val version get() = "0.1.$code"
}

internal fun keysRelease(tag: String, installed: Long, assets: Set<String>): KeysRelease? {
    val code = Regex("""v0\.1\.(\d+)""").matchEntire(tag)?.groupValues?.get(1)?.toLongOrNull()
        ?: error("Unsupported release")
    if (code <= installed) return null
    val name = "ccez-keys-$tag.apk"
    check(name in assets && "$name.sha256" in assets) { "Incomplete release" }
    return KeysRelease(code, "https://github.com/chris-straka/ccez-keys/releases/download/$tag/$name")
}

internal data class UpdateStatus(val label: String, val enabled: Boolean = true, val release: KeysRelease? = null)

/**
 * Updates from the public GitHub releases (scripts/release.sh): checked
 * when the keyboard closes, at most every six hours; a newer build is
 * downloaded, its SHA-256 and signing key checked against this one, and
 * installed. Android asks once (the first update after an adb install);
 * after that the keyboard updates itself.
 */
object Updater {
    private const val LATEST = "https://api.github.com/repos/chris-straka/ccez-keys/releases/latest"
    private const val EVERY = 6 * 60 * 60 * 1000L
    private val status = MutableStateFlow(UpdateStatus("Check for updates"))
    internal val state = status.asStateFlow()

    fun typing() { hidden = { false } }

    /** The keyboard closed: tell the owner's update service (it installs over adb), or update itself if set to. */
    fun closed(ctx: Context, stillHidden: () -> Boolean = { true }) {
        val e = App.instance.engine
        val server = e.setting("updates.server").trim('"').trimEnd('/')
        val prefs = ctx.getSharedPreferences("updates", Context.MODE_PRIVATE)
        if (server.isNotEmpty() && System.currentTimeMillis() - prefs.getLong("pinged", 0) > 30_000) {
            prefs.edit().putLong("pinged", System.currentTimeMillis()).apply()
            App.instance.scope.launch {
                // Android still counts the keyboard as shown while it slides away;
                // ask once it's gone, or the service sees it in use and waits.
                kotlinx.coroutines.delay(1500)
                // Words still being read would be lost with the process.
                while (uk.ccez.keys.learn.Voice.reading) kotlinx.coroutines.delay(1000)
                if (!kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) { stillHidden() }) return@launch
                runCatching { get("$server/idle").apply { requestMethod = "GET" }.responseCode }
                    .onFailure { App.instance.log("info", "update-service-unreachable", "error" to it.javaClass.simpleName) }
            }
        }
        hidden = stillHidden
        // One downloaded while the keyboard was open: in now, it's closed.
        pending?.let { apk ->
            pending = null
            App.instance.scope.launch {
                kotlinx.coroutines.delay(1500)
                while (uk.ccez.keys.learn.Voice.reading) kotlinx.coroutines.delay(1000)
                runCatching { placeWhenHidden(App.instance, apk) }.onFailure { failed(it) }
            }
        }
        if (e.settingBool("updates.self")) maybe(ctx)
    }

    @Volatile private var hidden: () -> Boolean = { true }
    /** A checked update waiting for the keyboard to close. */
    @Volatile private var pending: File? = null

    /** Installs [apk] only with the keyboard hidden: the install restarts it, and keys typed meanwhile were lost. */
    private suspend fun placeWhenHidden(ctx: Context, apk: File) {
        if (kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) { hidden() }) {
            pending = null
            status.value = UpdateStatus("Installing…", enabled = false)
            install(ctx, apk)
        } else {
            pending = apk
            status.value = UpdateStatus("Close keyboard", enabled = false)
        }
    }

    fun maybe(ctx: Context) {
        val prefs = ctx.getSharedPreferences("updates", Context.MODE_PRIVATE)
        if (System.currentTimeMillis() - prefs.getLong("checked", 0) >= EVERY) start(automatic = true)
    }

    /** Manual checks bypass the automatic timer and never install on the first tap. */
    internal fun manual() = start(automatic = false)

    private fun failed(e: Throwable) {
        App.instance.log("warn", "update-failed", "error" to e.javaClass.simpleName)
        status.value = UpdateStatus("Retry update")
    }

    @Synchronized private fun start(automatic: Boolean) {
        val current = status.value
        if (!current.enabled || BuildConfig.STORE || (automatic && current.release != null)) return
        val ctx = App.instance
        val prefs = ctx.getSharedPreferences("updates", Context.MODE_PRIVATE)
        status.value = UpdateStatus(if (current.release == null) "Checking…" else "Downloading…", enabled = false)
        ctx.scope.launch {
            try {
                val release = current.release ?: latest()
                if (current.release == null) prefs.edit().putLong("checked", System.currentTimeMillis()).apply()
                when {
                    release == null -> status.value = UpdateStatus("Up to date")
                    current.release == null && (!automatic || prefs.getLong("declined", 0) >= release.code) ->
                        status.value = UpdateStatus("Install ${release.version}", release = release)
                    else -> {
                        status.value = UpdateStatus("Downloading…", enabled = false)
                        placeWhenHidden(ctx, download(ctx, release))
                    }
                }
            } catch (e: Exception) {
                failed(e)
            }
        }
    }

    private fun get(url: String): HttpURLConnection = (URL(url).openConnection() as HttpURLConnection).apply {
        instanceFollowRedirects = true
        connectTimeout = 15_000
        readTimeout = 60_000
        setRequestProperty("Accept", "application/vnd.github+json")
    }

    private fun latest(): KeysRelease? {
        val release = JSONObject(get(LATEST).inputStream.bufferedReader().use { it.readText() })
        val assets = release.getJSONArray("assets")
        return keysRelease(release.getString("tag_name"), BuildConfig.VERSION_CODE.toLong(),
            (0 until assets.length()).map { assets.getJSONObject(it).getString("name") }.toSet())
    }

    private fun download(ctx: Context, release: KeysRelease): File {
        val code = release.code
        val apkUrl = release.apk
        val sum = get("$apkUrl.sha256").inputStream.bufferedReader().use { it.readText() }.trim().substringBefore(' ')
        val apk = File(ctx.cacheDir, "update.apk")
        get(apkUrl).inputStream.use { i -> apk.outputStream().use { i.copyTo(it) } }
        val md = MessageDigest.getInstance("SHA-256")
        apk.inputStream().use { s -> val b = ByteArray(1 shl 16); while (true) { val n = s.read(b); if (n < 0) break; md.update(b, 0, n) } }
        val got = md.digest().joinToString("") { "%02x".format(it) }
        if (got != sum) { apk.delete(); error("checksum") }
        if (!sameSigner(ctx, apk, code)) { apk.delete(); error("unexpected package, version or signing key") }
        App.instance.log("info", "update", "to" to code)
        ctx.getSharedPreferences("updates", Context.MODE_PRIVATE).edit().putLong("offered", code).apply()
        return apk
    }

    @Suppress("DEPRECATION") // Android 8 only exposes GET_SIGNATURES.
    private fun sameSigner(ctx: Context, apk: File, code: Long): Boolean {
        val pm = ctx.packageManager
        val flag = if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES else PackageManager.GET_SIGNATURES
        fun PackageInfo.signers() = if (Build.VERSION.SDK_INT >= 28) signingInfo?.apkContentsSigners else signatures
        val candidate = pm.getPackageArchiveInfo(apk.path, flag) ?: return false
        if (candidate.packageName != ctx.packageName) return false
        if (androidx.core.content.pm.PackageInfoCompat.getLongVersionCode(candidate) != code) return false
        val ours = pm.getPackageInfo(ctx.packageName, flag).signers()
        return !ours.isNullOrEmpty() && ours.toSet() == candidate.signers()?.toSet()
    }

    private fun install(ctx: Context, apk: File) {
        val installer = ctx.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(ctx.packageName)
            if (Build.VERSION.SDK_INT >= 31) setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
        }
        val id = installer.createSession(params)
        try {
            installer.openSession(id).use { s ->
                s.openWrite("base.apk", 0, apk.length()).use { out -> apk.inputStream().use { it.copyTo(out) }; s.fsync(out) }
                val intent = Intent(ctx, Done::class.java).putExtra("code", BuildConfig.VERSION_CODE.toLong()).putExtra("to", apk.name)
                val pi = PendingIntent.getBroadcast(ctx, id, intent, PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
                s.commit(pi.intentSender)
            }
        } catch (e: Exception) {
            // A session left open holds the APK's space until the next boot.
            runCatching { installer.abandonSession(id) }
            throw e
        }
    }

    /** The installer's answer: Android may want the owner to confirm (the first time). */
    class Done : BroadcastReceiver() {
        override fun onReceive(ctx: Context, intent: Intent) {
            val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
            if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
                @Suppress("DEPRECATION")
                val confirm = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
                if (confirm == null || runCatching { ctx.startActivity(confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.isFailure) {
                    Updater.status.value = UpdateStatus("Retry update")
                }
            } else if (status == PackageInstaller.STATUS_FAILURE_ABORTED || status == PackageInstaller.STATUS_FAILURE_BLOCKED) {
                val latest = ctx.getSharedPreferences("updates", Context.MODE_PRIVATE)
                latest.edit().putLong("declined", latest.getLong("offered", 0)).apply()
                Updater.status.value = UpdateStatus("Check for updates")
                App.instance.log("info", "update-declined", "status" to status)
            } else if (status != PackageInstaller.STATUS_SUCCESS) {
                Updater.status.value = UpdateStatus("Retry update")
                App.instance.log("warn", "update-install", "status" to status, "message" to intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE))
            } else Updater.status.value = UpdateStatus("Up to date")
        }
    }
}
