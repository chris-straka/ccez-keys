package uk.ccez.keys

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Bundle
import android.os.SystemClock
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.AtomicFile
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.conflate
import org.json.JSONObject
import uk.ccez.keys.core.OccurrencePreview
import uk.ccez.words.client.OfflineAnswer
import uk.ccez.words.client.OfflineWords
import uk.ccez.words.client.Reading
import uk.ccez.words.client.Selection
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.File
import java.io.InputStream
import java.net.URL
import java.security.KeyStore
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.util.concurrent.Semaphore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec
import javax.net.ssl.HttpsURLConnection
import javax.net.ssl.SSLContext
import javax.net.ssl.TrustManagerFactory

/** The keyboard owns the pairing. Other apps can request a translation,
 * never the credentials or the inbox. All network work is off the UI thread. */
object Connect {
    private const val ALIAS = "ccez-connect-1"
    private const val GCM = "AES/GCM/NoPadding"
    private val slots = Semaphore(2)
    private fun file(ctx: Context) = AtomicFile(File(ctx.noBackupFilesDir, "connect.bin"))
    private fun secret(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance("AES", "AndroidKeyStore").apply {
            init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes("GCM").setEncryptionPaddings("NoPadding").build())
        }.generateKey()
    }

    @Volatile private var cached: Link? = null
    @Synchronized fun pair(ctx: Context, bytes: ByteArray) {
        require(bytes.size in 1..16384)
        val link = Link(JSONObject(bytes.decodeToString()))
        val c = Cipher.getInstance(GCM).apply { init(Cipher.ENCRYPT_MODE, secret()) }
        val blob = c.iv + c.doFinal(bytes)
        val f = file(ctx)
        val stream = f.startWrite()
        try { stream.write(blob); f.finishWrite(stream) }
        catch (ex: Exception) { f.failWrite(stream); throw ex }
        // AtomicFile can report a failed rename only through its log.
        // Never acknowledge a pairing that would vanish on restart.
        check(f.readFully().contentEquals(blob))
        senderPrefs(ctx).edit().clear().apply()
        cached = link
    }

    @Synchronized private fun link(ctx: Context): Link? {
        cached?.let { return it }
        return runCatching {
            val bytes = file(ctx).readFully()
            val c = Cipher.getInstance(GCM).apply { init(Cipher.DECRYPT_MODE, secret(), GCMParameterSpec(128, bytes, 0, 12)) }
            Link(JSONObject(c.doFinal(bytes, 12, bytes.size - 12).decodeToString())).also { cached = it }
        }.getOrNull()
    }

    fun paired(ctx: Context) = file(ctx).baseFile.exists()
    fun pairingReceipt(ctx: Context) = "v1:" + link(ctx)?.receipt.orEmpty()

    private class Link(config: JSONObject) {
        val receipt = config.optString("receipt").also { require(it.isEmpty() || it.matches(Regex("[0-9a-f]{32}"))) }
        private fun parse(bytes: String) = Base64.decode(bytes, Base64.DEFAULT)
        private val send = SecretKeySpec(parse(config.getString("send")).also { require(it.size == 32) }, "AES")
        private val receive = SecretKeySpec(parse(config.getString("receive")).also { require(it.size == 32) }, "AES")
        private val lan = config.getJSONArray("lan").let { a -> List(a.length()) { a.getString(it) } }
        private val remote = config.optString("remote")
        private val access = config.optString("client_id")
        private val token = config.optString("client_secret")
        // Android pools HTTPS connections by socket factory. Keep one per pairing
        // so a warmed LAN connection is still usable on the next pronunciation.
        private val lanSocketFactory = SSLContext.getInstance("TLS").apply {
            val cert = CertificateFactory.getInstance("X.509").generateCertificate(
                config.getString("certificate").byteInputStream()) as X509Certificate
            cert.checkValidity()
            val ks = KeyStore.getInstance(KeyStore.getDefaultType()).apply { load(null); setCertificateEntry("mac", cert) }
            val tm = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm()).apply { init(ks) }
            init(null, tm.trustManagers, null)
        }.socketFactory
        @Volatile private var lastLan = ""
        @Volatile private var tryAfter = 0L

        @Volatile var senders: List<String> = emptyList()
        var nextSenderCheck = 0L

        fun request(ctx: Context, q: JSONObject): JSONObject? {
            val cm = ctx.getSystemService(ConnectivityManager::class.java)
            val wifi = cm?.getNetworkCapabilities(cm.activeNetwork)?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true
            if (wifi && SystemClock.elapsedRealtime() >= tryAfter) {
                for (addr in (listOf(lastLan) + lan).filter { it.isNotBlank() }.distinct()) {
                    val r = runCatching { exchange(addr, q, false) }.getOrNull()
                    if (r != null) {
                        lastLan = addr
                        return r.put("via", "lan")
                    }
                }
                tryAfter = SystemClock.elapsedRealtime() + 20_000
            }
            if (remote.isBlank()) return null
            return runCatching { exchange(remote, q, true).put("via", "remote") }.getOrNull()
        }

        private fun exchange(addr: String, q: JSONObject, away: Boolean): JSONObject {
            val conn = URL("https://$addr/v1/exchange").openConnection() as HttpsURLConnection
            try {
                conn.instanceFollowRedirects = false
                conn.useCaches = false
                val transfer = q.optString("op") in setOf("gallery", "song", "camera")
                val sync = q.optString("op") == "sync"
                conn.connectTimeout = when {
                    (transfer || sync) && away -> 5000
                    transfer || sync -> 1500
                    away -> 1000
                    else -> 350
                }
                conn.readTimeout = when {
                    q.optString("op") == "voice" -> 6000
                    transfer -> 45000
                    q.optString("op") == "apple" -> if (q.optString("action") == "ready") 3500 else 22000
                    sync && q.optString("action").endsWith("-selection") -> 40000
                    sync -> 15000
                    q.optBoolean("wait") -> 21000
                    q.optString("op") == "next" -> 8000
                    else -> 2800
                }
                if (away) {
                    conn.setRequestProperty("CF-Access-Client-Id", access)
                    conn.setRequestProperty("CF-Access-Client-Secret", token)
                } else conn.sslSocketFactory = lanSocketFactory
                conn.requestMethod = "POST"
                conn.doOutput = true
                conn.setRequestProperty("Content-Type", "application/octet-stream")
                val c = Cipher.getInstance(GCM).apply { init(Cipher.ENCRYPT_MODE, send); updateAAD("connect/1".toByteArray()) }
                val wire = c.iv + c.doFinal(q.put("time", System.currentTimeMillis()).toString().toByteArray())
                conn.setFixedLengthStreamingMode(wire.size)
                conn.outputStream.use { it.write(wire) }
                val status = conn.responseCode
                if (q.optString("action") == "preview-selection" && status != 200 &&
                    status !in 500..599 && status != 408 && status != 429)
                    return JSONObject().put("status", "rejected")
                require(status == 200)
                val limit = when (q.getString("op")) {
                    "next" -> 17*1024*1024
                    "voice" -> 3*1024*1024
                    "song" -> 2*1024*1024
                    "sync" -> 8*1024*1024
                    else -> 128*1024
                }
                val bytes = conn.inputStream.use { readEnvelope(it, conn.contentLength, limit) }
                val nonce = c.iv.joinToString("") { "%02x".format(it) }
                val d = Cipher.getInstance(GCM).apply {
                    init(Cipher.DECRYPT_MODE, receive, GCMParameterSpec(128, bytes, 0, 12))
                    updateAAD("connect/1/$nonce".toByteArray())
                }
                return JSONObject(d.doFinal(bytes, 12, bytes.size - 12).decodeToString())
            } finally { conn.disconnect() }
        }
    }
    // Separate from learned words, settings, app backups and the keyring.
    private fun senderPrefs(ctx: Context) = ctx.getSharedPreferences("senders", Context.MODE_PRIVATE)
    internal val senders get() = cached?.senders.orEmpty()

    /** Called off the main thread on field entry. No editor data goes into the request. */
    internal fun refreshSenders(ctx: Context) {
        val mac = link(ctx) ?: return
        val prefs = senderPrefs(ctx)
        synchronized(this) {
            val now = SystemClock.elapsedRealtime()
            if (cached !== mac || now < mac.nextSenderCheck) return
            if (mac.nextSenderCheck == 0L && prefs.getString("receipt", null) == mac.receipt) {
                mac.senders = prefs.getString("addresses", null)?.lines().orEmpty()
            }
            mac.nextSenderCheck = now + 60_000
        }
        val reply = mac.request(ctx, JSONObject().put("op", "sender-addresses")) ?: return
        if (reply.optString("status") != "ok") return
        val array = reply.optJSONArray("addresses") ?: return
        val addresses = List(minOf(array.length(), 64)) { array.optString(it) }
            .filter { it.length in 3..254 && it.count { c -> c == '@' } == 1 && it.none(Char::isWhitespace) }
            .distinctBy { it.lowercase() }
        synchronized(this) {
            if (cached !== mac) return
            mac.senders = addresses
            mac.nextSenderCheck = SystemClock.elapsedRealtime() + 6 * 3600_000L
            prefs.edit().putString("receipt", mac.receipt)
                .putString("addresses", addresses.joinToString("\n")).apply()
        }
    }

    /** Use the same transport for a tap as for its save. Never fall through a failed pairing. */
    fun previewOccurrence(app: App, lang: String, term: String, line: String, start: UInt): OccurrencePreview {
        if (!paired(app)) return app.engine.previewOutcome(lang, term, line, start)
        val body = app.engine.previewBody(lang, term, line, start) ?: return OccurrencePreview(null, false)
        val request = JSONObject().put("op", "sync").put("action", "preview-selection").put("body", body)
        val paired = link(app) ?: return OccurrencePreview(null, false)
        val reply = paired.request(app, request) ?: return OccurrencePreview(null, true)
        return when (reply.optString("status")) {
            "ok" -> OccurrencePreview(app.engine.previewReply(body, reply.optString("body")), false)
            "unavailable" -> OccurrencePreview(null, true)
            else -> OccurrencePreview(null, false)
        }
    }

    /** Only for an explicit tap after a temporary failure. Reuse the exact bounded selection. */
    suspend fun offlineHint(app: App, lang: String, term: String, line: String, start: UInt): OfflineAnswer? {
        val cue = JSONObject(app.engine.previewBody(lang, term, line, start) ?: return null)
        return OfflineWords.resolve(app, Selection.parse(cue))
    }

    /** Bound to the open card. A correction can only reread an on-device cache. */
    internal suspend fun corrections(
        lang: String, term: String, line: String, start: UInt,
        current: () -> Boolean, show: (OfflineAnswer) -> Unit,
    ) {
        val app = App.instance
        if (!current()) return
        val body = app.engine.previewBody(lang, term, line, start) ?: return
        val tap = Selection.parse(JSONObject(body))
        callbackFlow {
            val listener = OfflineWords.observe(app) { trySend(Unit) }
            awaitClose { listener.close() }
        }.conflate().collectLatest {
            if (!current() || !app.engine.wordsLinked()) return@collectLatest
            val reading = OfflineWords.local(app, tap) ?: return@collectLatest
            if (reading.source == "cache" && current() && app.engine.wordsLinked()) show(reading)
        }
    }

    /** Retry only a signed receipt. Never run inference during a sync. */
    suspend fun syncProofs(app: App) {
        for (body in app.engine.pendingProofs()) {
            if (!app.engine.wordsLinked()) return
            val queued = JSONObject(body)
            val expected = Reading.expected(queued) ?: break
            val result = OfflineWords.sync(app, Selection.parse(queued))?.takeIf { it.source == "cache" && it.word != null }
            // Without a confirmed correction, retain the original guard. The
            // server must still approve this exact pair or return a conflict.
            if (!app.engine.reconcileProof(body, result?.word ?: expected.word, result?.meaning ?: expected.meaning)) break
        }
    }

    suspend fun invalidateConflicts(app: App) {
        for (body in app.engine.takeSelectionConflicts()) {
            val edit = JSONObject(body)
            val reading = Reading.expected(edit) ?: continue
            OfflineWords.invalidate(app, Selection.parse(edit), reading)
        }
    }

    // Internal to Keys. Neither the keyring nor a peer Mac exposes this operation.
    // Capture one link for the round, even if the user pairs again mid-sync.
    fun syncWords(app: App, from: String): JSONObject {
        val mac = link(app)
        val routes = linkedSetOf<String>()
        val transport = object : uk.ccez.keys.core.WordTransport {
            private fun exchange(action: String, since: Long? = null, body: String? = null): JSONObject? = runCatching {
                val request = JSONObject().put("op", "sync").put("action", action)
                if (since != null) request.put("since", since)
                if (body != null) request.put("body", body)
                val r = mac?.request(app, request) ?: return null
                if (action == "save-selection" && r.optString("status") in setOf("conflict", "rejected")) return r
                if (r.optString("status") != "ok") return null
                routes.add(r.getString("via"))
                r
            }.getOrNull()

            fun save(body: String): Boolean {
                val result = exchange("save-selection", body = body) ?: return false
                if (result.optString("status") == "conflict") return app.engine.conflictSelection(body)
                if (result.optString("status") != "ok") return app.engine.rejectSelection(body)
                val reply = result.opt("body") as? String ?: return false
                return app.engine.confirmSelection(body, reply)
            }

            override fun pullWords(since: Long) = exchange("pull-words", since)?.opt("body") as? String
            override fun pushWords(body: String) = exchange("push-words", body = body) != null
            override fun pullReview() = exchange("pull-review")?.opt("body") as? String
            override fun pushReview(body: String) = exchange("push-review", body = body) != null
        }
        val pending = app.engine.pendingSelections()
        val done = pending.map { transport.save(it) }.all { it }
        val counts = app.engine.syncWordsVia(from, transport)
        check(done) { "Selection pending" }
        return JSONObject().put("via", routes.joinToString("+")).put("words", counts.words.toLong())
            .put("cards", counts.cards.toLong())
    }

    // The approved player can send chat messages to the paired Mac's
    // fixed on-device model. Keep its slots independent of the keyboard.
    internal fun voice(ctx: Context, request: JSONObject): JSONObject? =
        link(ctx)?.request(ctx, request)

    private val appleSlots = Semaphore(2)

    fun apple(ctx: Context, messages: String?): Bundle {
        val out = Bundle().apply { putString("status", "unavailable") }
        if (!appleSlots.tryAcquire()) return out.apply { putString("status", "busy") }
        try {
            val mac = link(ctx) ?: return out.apply { putString("status", "unpaired") }
            val q = JSONObject().put("op", "apple")
            if (messages == null) q.put("action", "ready")
            else {
                if (messages.toByteArray().size > 32000) return out
                q.put("action", "ask").put("messages", org.json.JSONArray(messages))
            }
            val reply = mac.request(ctx, q) ?: return out
            val status = reply.optString("status")
            if (messages != null && status == "ok") {
                val text = reply.getString("text")
                if (text.isBlank() || text.length > 16000) return out
                out.putString("text", text)
            }
            out.putString("status", status)
            return out
        } finally { appleSlots.release() }
    }

    fun translate(ctx: Context, from: String, to: String, text: String): Bundle {
        val out = Bundle()
        out.putString("status", "unavailable")
        if (from == to || text.isBlank() || text.length > 5000 || !slots.tryAcquire()) return out
        try {
            val mac = link(ctx) ?: return out.apply { putString("status", "unpaired") }
            val r = mac.request(ctx, JSONObject().put("op", "translate").put("from", from).put("to", to).put("text", text))
            if (r?.optString("status") == "ok" && r.optString("text").isNotBlank()) {
                out.putString("text", r.getString("text"))
                out.putString("via", r.getString("via"))
                out.putString("status", "ok")
            }
            return out
        } finally { slots.release() }
    }

    // Credentials never leave this process. A single shared buffer keeps file
    // bytes out of Binder transactions, including on large videos.
    private val transfers = Semaphore(2)

    @androidx.annotation.RequiresApi(27)
    @Suppress("DEPRECATION")
    fun transfer(ctx: Context, op: String, extras: Bundle): Bundle {
        val result = Bundle()
        if (!transfers.tryAcquire()) return result
        try {
            val payload = extras.getString("request") ?: return result
            require(payload.length <= 16384)
            val request = JSONObject(payload).apply { put("op", op); remove("data") }
            val count = extras.getInt("count")
            val memory = extras.getParcelable<android.os.SharedMemory>("memory")
            memory.use {
                require(count in 0..1048576)
                if (count > 0) {
                    require(memory != null && memory.size == 1048576)
                    val buffer = memory.mapReadOnly()
                    val bytes = ByteArray(count)
                    try { buffer.get(bytes) } finally { android.os.SharedMemory.unmap(buffer) }
                    request.put("data", Base64.encodeToString(bytes, Base64.NO_WRAP))
                }
                val reply = link(ctx)?.request(ctx, request) ?: return result
                if (reply.has("data")) {
                    require(op == "song" && memory != null && memory.size == 1048576)
                    val bytes = Base64.decode(reply.getString("data"), Base64.NO_WRAP)
                    reply.remove("data")
                    require(bytes.size in 1..memory.size)
                    val buffer = memory.mapReadWrite()
                    try { buffer.put(bytes) } finally { android.os.SharedMemory.unmap(buffer) }
                    reply.put("count", bytes.size)
                }
                result.putString("reply", reply.toString())
            }
            return result
        } finally { transfers.release() }
    }

    fun next(ctx: Context, wait: Boolean) = link(ctx)?.request(ctx, JSONObject().put("op", "next").put("wait", wait))
    fun ack(ctx: Context, id: String) = link(ctx)?.request(ctx, JSONObject().put("op", "ack").put("id", id))?.optString("status") == "ok"
}

// A proxy may stream the reply without Content-Length. Bound both forms before decrypting.
internal fun readEnvelope(input: InputStream, length: Int, limit: Int): ByteArray {
    if (length != -1) {
        require(length in 28..limit)
        return ByteArray(length).also { DataInputStream(input).readFully(it) }
    }
    val out = ByteArrayOutputStream()
    val chunk = ByteArray(8192)
    while (true) {
        val count = input.read(chunk)
        if (count < 0) break
        require(count <= limit - out.size())
        out.write(chunk, 0, count)
    }
    require(out.size() >= 28)
    return out.toByteArray()
}
