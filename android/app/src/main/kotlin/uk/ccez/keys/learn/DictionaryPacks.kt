package uk.ccez.keys.learn

import android.content.Context
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import java.io.DataInputStream
import java.io.File
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.nio.file.Files
import java.nio.file.LinkOption.NOFOLLOW_LINKS
import java.nio.file.attribute.BasicFileAttributes
import java.security.MessageDigest
import java.util.zip.ZipInputStream
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import uk.ccez.keys.core.Engine
import uk.ccez.words.client.OfflineWords

private const val BASE = "https://github.com/chris-straka/ccez-lang-core/releases/download/dictionaries/"
private const val AUTHORITY = "uk.ccez.words.lookup"
private val language = Regex("[a-z]{2,3}")
private val ipadicFiles = listOf("char_def.bin", "unk.bin", "matrix.mtx", "dict.words", "dict.trie",
    "dict.vals", "dict.wordsidx", "dict.valsidx", "metadata.json")

internal fun analyserReady(dir: File) = ipadicFiles.all { dir.resolve(it).length() > 0 }

internal enum class PackSource { STANDALONE, SHARED, PENDING, DISABLED, UNAVAILABLE }

// A null stamp means an explicit empty v1.pack reply. Binder failures and
// rejected replacements throw, leaving the last good attachment in place.
internal class PackRequest {
    var stamp: String? = null
        private set
    var nextCheck = 0L
    var retryFiles = 0L

    fun request(
        readOnly: Boolean, open: (String?) -> String?, prepare: () -> PackSource, detach: () -> Unit,
    ): PackSource {
        fun read(): Boolean {
            val next = open(stamp)
            if (next == null && stamp != null) detach()
            stamp = next
            return next != null
        }
        if (read()) return PackSource.SHARED
        if (readOnly) return PackSource.DISABLED
        val result = prepare()
        // The install can finish between the first open and prepare.
        return if (result == PackSource.PENDING && read()) PackSource.SHARED else result
    }
}

internal fun dictionaryDownloads(
    lang: String, source: PackSource, local: Boolean, converterMissing: Boolean,
    pitch: Boolean, analyser: Boolean,
): List<String> = buildList {
    if (!language.matches(lang)) return@buildList
    val install = source == PackSource.STANDALONE && !local
    // Small imports can be useful for lookups without covering a typing language.
    // Only fetch converter input if there is no shared install in progress.
    if (install || (converterMissing && source != PackSource.PENDING && source != PackSource.UNAVAILABLE)) {
        add(if (lang == "zh") "cedict.txt.gz" else "$lang.tsv.gz")
    }
    if (lang == "ja") {
        if (!pitch) add("ja-pitch.tsv.gz")
        if (!analyser) add("ipadic.zip")
    }
}

// Only the exact generated file in the engine's dictionary directory is
// eligible. Compare every byte and recheck both identities before unlinking.
internal fun removeDuplicatePack(
    root: File, lang: String, size: Long, shared: InputStream, current: () -> Boolean,
): Boolean {
    if (!language.matches(lang) || size <= 20 || !Files.isDirectory(root.toPath(), NOFOLLOW_LINKS)) return false
    val path = root.resolve("$lang.pack").toPath()
    fun stat() = Files.readAttributes(path, BasicFileAttributes::class.java, NOFOLLOW_LINKS)
    val before = stat()
    if (!before.isRegularFile || before.size() != size || before.fileKey() == null) return false
    val a = ByteArray(65536)
    val b = ByteArray(a.size)
    val other = DataInputStream(shared)
    DataInputStream(Files.newInputStream(path, NOFOLLOW_LINKS)).use { local ->
        var left = size
        while (left > 0) {
            val n = minOf(left, a.size.toLong()).toInt()
            local.readFully(a, 0, n)
            other.readFully(b, 0, n)
            if (!a.contentEquals(b)) return false
            left -= n
        }
        if (local.read() != -1 || other.read() != -1) return false
    }
    if (!current()) return false
    val after = stat()
    return after.isRegularFile && after.size() == size && after.fileKey() == before.fileKey() &&
        after.lastModifiedTime() == before.lastModifiedTime() && Files.deleteIfExists(path)
}

/** Process-wide for one Engine. A notification is read-only and skips both
 * backoffs. Attachments, converter builds and local installs are serialized. */
internal class DictionaryPacks(
    private val app: Context,
    private val scope: CoroutineScope,
    private val engine: Engine,
    private val typing: Boolean,
    private val changed: (String) -> Unit,
    private val failed: (String, Exception) -> Unit,
) {
    private val lock = Mutex()
    private val requests = mutableMapOf<String, PackRequest>()
    private val root = File(engine.dictionaryDir())
    private val uri = Uri.parse("content://$AUTHORITY")
    private var observing = false
    private var sums: Map<String, String>? = null

    private fun observe() {
        if (observing) return
        app.contentResolver.registerContentObserver(Uri.withAppendedPath(uri, "pack"), true,
            object : ContentObserver(null) {
                override fun onChange(selfChange: Boolean, uri: Uri?) {
                    val lang = uri?.lastPathSegment ?: return
                    scope.launch(Dispatchers.IO) {
                        lock.withLock {
                            val request = requests[lang] ?: return@withLock
                            refresh(lang, request, notification = true)
                        }
                    }
                }
            })
        observing = true
    }

    private fun needsConverter(lang: String) =
        typing && (lang == "ja" || lang == "zh") && !engine.hasConverter(lang)

    private fun frequency(lang: String) = app.assets.open("words/$lang.txt").bufferedReader().use { it.readText() }

    @Suppress("DEPRECATION")
    private fun shared(lang: String, request: PackRequest, readOnly: Boolean, buildConverter: Boolean): PackSource {
        if (Build.VERSION.SDK_INT < 28) return PackSource.STANDALONE
        val provider = app.packageManager.resolveContentProvider(AUTHORITY, PackageManager.MATCH_DISABLED_COMPONENTS)
        if (provider == null) return if (observing) PackSource.UNAVAILABLE else PackSource.STANDALONE
        if (!OfflineWords.available(app)) return PackSource.UNAVAILABLE
        // Words 0.3.25 only lends to its linked companion. Asking it to prepare
        // here would fetch a dictionary this client cannot open.
        if (app.packageManager.getPackageInfo(provider.packageName, 0).longVersionCode == 34L) {
            return PackSource.STANDALONE
        }
        observe()
        val client = app.contentResolver.acquireContentProviderClient(uri) ?: return PackSource.UNAVAILABLE
        client.use {
            return request.request(readOnly, open = { previous ->
                val reply = checkNotNull(client.call("v1.pack", lang, Bundle.EMPTY))
                val file = reply.getParcelable<ParcelFileDescriptor>("pack")
                if (file == null) {
                    check(reply.isEmpty)
                    null
                } else file.use {
                    val stamp = checkNotNull(reply.getString("stamp")?.takeIf(String::isNotBlank))
                    if (stamp != previous) check(engine.attachDictionary(lang, file.fd))
                    if (buildConverter && needsConverter(lang)) engine.converterFromPack(lang, file.fd, frequency(lang))
                    stamp
                }
            }, prepare = {
                val reply = checkNotNull(client.call("v1.prepare", lang, Bundle.EMPTY))
                when {
                    reply.getBoolean("sharedPack") ->
                        if (reply.getBoolean("accepted")) PackSource.PENDING else PackSource.DISABLED
                    reply.getBoolean("accepted") -> PackSource.STANDALONE // older hint-only Words
                    else -> PackSource.UNAVAILABLE
                }
            }, detach = { engine.detachDictionary(lang) })
        }
    }

    @Suppress("DEPRECATION")
    private fun cleanup(lang: String, stamp: String) {
        if (!OfflineWords.available(app)) return
        app.contentResolver.acquireContentProviderClient(uri)?.use { client ->
            fun samePack(): ParcelFileDescriptor? {
                val reply = client.call("v1.pack", lang, Bundle.EMPTY) ?: return null
                val file = reply.getParcelable<ParcelFileDescriptor>("pack") ?: return null
                if (reply.getString("stamp") == stamp) return file
                file.close()
                return null
            }
            val file = samePack() ?: return
            ParcelFileDescriptor.AutoCloseInputStream(file).use { stream ->
                removeDuplicatePack(root, lang, file.statSize, stream) { samePack()?.use { true } == true }
            }
        }
    }

    /** A review may be the first lookup after restarting without the private
     * duplicate. Never start preparation or wait behind a file download. */
    suspend fun openInstalled(tag: String) {
        val lang = dictionaryLanguage(tag) ?: return
        withContext(Dispatchers.IO) {
            if (engine.dictionaryReady(lang) || !lock.tryLock()) return@withContext
            try {
                val request = requests.getOrPut(lang) { PackRequest() }
                if (request.stamp != null || SystemClock.elapsedRealtime() < request.nextCheck) return@withContext
                if (shared(lang, request, readOnly = true, buildConverter = false) == PackSource.SHARED) changed(lang)
            } catch (e: Exception) {
                if (e is CancellationException) throw e
                failed(lang, e)
            } finally { lock.unlock() }
        }
    }

    suspend fun ensure(tag: String, retry: Boolean = false): Boolean {
        val lang = dictionaryLanguage(tag) ?: return false
        return withContext(Dispatchers.IO) {
            lock.withLock {
                val request = requests.getOrPut(lang) { PackRequest() }
                if (retry) request.retryFiles = 0L
                if (!retry && SystemClock.elapsedRealtime() < request.nextCheck) return@withLock false
                refresh(lang, request, notification = false)
            }
        }
    }

    private fun refresh(lang: String, request: PackRequest, notification: Boolean): Boolean {
        val local = root.resolve("$lang.pack").isFile
        val previous = request.stamp
        val missing = needsConverter(lang)
        val filesAllowed = SystemClock.elapsedRealtime() >= request.retryFiles
        var installed = false
        val source = try {
            shared(lang, request, notification || local, filesAllowed || notification)
        } catch (e: Exception) {
            if (e is CancellationException) throw e
            failed(lang, e)
            PackSource.UNAVAILABLE
        }
        if (local && filesAllowed && needsConverter(lang)) {
            try {
                ParcelFileDescriptor.open(root.resolve("$lang.pack"), ParcelFileDescriptor.MODE_READ_ONLY).use {
                    engine.converterFromPack(lang, it.fd, frequency(lang))
                }
            } catch (e: Exception) {
                if (e is CancellationException) throw e
                failed(lang, e)
            }
        }
        val wanted = dictionaryDownloads(lang, source, local, needsConverter(lang),
            lang != "ja" || root.resolve("ja-pitch.pack").length() > 20,
            lang != "ja" || analyserReady(root.resolve("ipadic")))
        if (!notification && filesAllowed && wanted.isNotEmpty()) {
            try {
                val index = sums ?: fetchSums().also { sums = it }
                for (name in wanted) {
                    val sha = index[name] ?: error("missing dictionary source")
                    install(lang, name, sha, source == PackSource.STANDALONE && !local)
                    installed = true
                }
            } catch (e: Exception) {
                if (e is CancellationException) throw e
                request.retryFiles = SystemClock.elapsedRealtime() + 15 * 60_000L
                failed(lang, e)
            }
        }
        val ready = engine.dictionaryReady(lang) && !needsConverter(lang) &&
            (lang != "ja" || (analyserReady(root.resolve("ipadic")) && root.resolve("ja-pitch.pack").length() > 20))
        request.nextCheck = SystemClock.elapsedRealtime() + when {
            source == PackSource.UNAVAILABLE -> 5_000L
            !ready -> 15_000L
            else -> 5 * 60_000L
        }
        if (source == PackSource.SHARED && ready && local) {
            try { cleanup(lang, checkNotNull(request.stamp)) } catch (e: Exception) {
                if (e is CancellationException) throw e
                failed(lang, e)
            }
        }
        val updated = installed || previous != request.stamp || (missing && !needsConverter(lang))
        if (updated) changed(lang)
        return updated
    }

    private fun install(lang: String, name: String, sha: String, primary: Boolean) {
        val dir = File(app.cacheDir, "dict").apply { mkdirs() }
        val file = File.createTempFile("dictionary-", ".part", dir)
        try {
            download(BASE + name, file)
            if (sha256(file) != sha) {
                sums = null
                error("dictionary checksum")
            }
            when (name) {
                "ipadic.zip" -> unzip(file, root.resolve("ipadic"))
                "ja-pitch.tsv.gz" -> engine.installPitch(file.path)
                else -> {
                    if (primary) engine.installDictionary(lang, file.path)
                    if (needsConverter(lang)) engine.buildConverter(lang, file.path, frequency(lang))
                }
            }
        } finally { file.delete() }
    }

    private fun fetchSums(): Map<String, String> {
        val text = (URL(BASE + "SHA256SUMS").openConnection() as HttpURLConnection).run {
            instanceFollowRedirects = true
            connectTimeout = 15_000
            readTimeout = 30_000
            try { inputStream.bufferedReader().use { it.readText() } } finally { disconnect() }
        }
        return text.lines().mapNotNull { l -> l.trim().split(Regex("\\s+"), 2).takeIf { it.size == 2 }?.let { it[1].trimStart('*') to it[0] } }.toMap()
    }

    private fun download(url: String, to: File) {
        val c = URL(url).openConnection() as HttpURLConnection
        c.instanceFollowRedirects = true
        c.connectTimeout = 15_000
        c.readTimeout = 60_000
        try { c.inputStream.use { input -> to.outputStream().use { input.copyTo(it) } } }
        finally { c.disconnect() }
    }

    private fun sha256(f: File): String {
        val md = MessageDigest.getInstance("SHA-256")
        f.inputStream().use { s -> val b = ByteArray(1 shl 16); while (true) { val n = s.read(b); if (n < 0) break; md.update(b, 0, n) } }
        return md.digest().joinToString("") { "%02x".format(it) }
    }

    private fun unzip(zip: File, into: File) {
        // An interrupted extraction must not make a partial tokenizer look ready.
        val stage = Files.createTempDirectory(zip.parentFile!!.toPath(), "ipadic").toFile()
        try {
            ZipInputStream(zip.inputStream().buffered()).use { z ->
                while (true) {
                    val entry = z.nextEntry ?: break
                    val name = entry.name.substringAfterLast('/')
                    if (!entry.isDirectory && (name in ipadicFiles || name == "NOTICE.txt")) {
                        stage.resolve(name).outputStream().use { z.copyTo(it) }
                    }
                }
            }
            check(analyserReady(stage))
            into.mkdirs()
            for (name in listOf("NOTICE.txt") + ipadicFiles) {
                val part = stage.resolve(name)
                if (part.isFile) check(part.renameTo(into.resolve(name)))
            }
        } finally { stage.deleteRecursively() }
    }
}

internal fun dictionaryLanguage(tag: String): String? {
    val base = tag.substringBefore('-').substringBefore('_').lowercase()
    return when (base) {
        "iw" -> "he"
        "nb", "nn" -> "no"
        "in" -> "id"
        "ji" -> "yi"
        else -> base.takeIf(language::matches)
    }
}
