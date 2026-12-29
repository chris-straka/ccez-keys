package uk.ccez.keys.learn

import android.content.Context
import androidx.work.Constraints
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import uk.ccez.keys.App

/** The pinned Nano Q8_0 weights are the only download. No audio, text or language in the request. */
internal object CohereModel {
    const val KEY = "dictation.cohere"
    const val SIZE = 527_797_280L
    const val SHA = "2afb16bce03e75f2c25aefc3dbc0eaba8734a98a6ddb3bba50147d6b6fcbcd89"
    const val URL = "https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf/" +
        "resolve/e964315c3683c5c767418452ccce0819f455ac11/cohere-transcribe-2.0-nano-Q8_0.gguf"
    private val languages = setOf("en", "fr", "de", "it", "es", "pt", "el", "nl", "pl", "zh", "ja", "ko", "vi", "ar")
    fun supports(lang: String) = lang in languages
    fun file(ctx: Context) = File(ctx.noBackupFilesDir, "cohere-nano-2-q8.gguf")
    fun ready(ctx: Context) = file(ctx).length() == SIZE

    fun prepare(app: App) {
        if (android.os.Build.VERSION.SDK_INT < 28 || !app.flag(KEY) || !app.flag("buttons.mic") || ready(app)) return
        val constraints = Constraints.Builder().setRequiredNetworkType(NetworkType.UNMETERED)
            .setRequiresStorageNotLow(true).build()
        WorkManager.getInstance(app).enqueueUniqueWork("cohere-nano-2-q8", ExistingWorkPolicy.KEEP,
            OneTimeWorkRequestBuilder<CohereDownload>().setConstraints(constraints).build())
    }
}

internal fun matchesModel(file: File, size: Long, sha: String): Boolean {
    if (file.length() != size) return false
    val digest = MessageDigest.getInstance("SHA-256")
    file.inputStream().use { input ->
        val buf = ByteArray(256 * 1024)
        while (true) {
            val n = input.read(buf)
            if (n < 0) break
            digest.update(buf, 0, n)
        }
    }
    return digest.digest().joinToString("") { "%02x".format(it) } == sha
}

/** Resume after a network change or process death. Never overwrite an mmap'ed model. */
class CohereDownload(ctx: Context, params: WorkerParameters) : Worker(ctx, params) {
    override fun doWork(): Result {
        val app = applicationContext as App
        if (!app.flag(CohereModel.KEY) || !app.flag("buttons.mic") || CohereModel.ready(app)) return Result.success()
        val model = CohereModel.file(app)
        val part = File(model.path + ".part")
        try {
            if (part.length() > CohereModel.SIZE) part.delete()
            if (part.length() < CohereModel.SIZE) download(part)
            if (!matchesModel(part, CohereModel.SIZE, CohereModel.SHA)) {
                part.delete()
                throw IOException("checksum")
            }
            if (!part.renameTo(model)) throw IOException("rename")
            app.log("info", "cohere-ready")
            return Result.success()
        } catch (e: IOException) {
            app.log("warn", "cohere-download", "error" to e.javaClass.simpleName)
            return if (runAttemptCount < 5) Result.retry() else Result.failure()
        }
    }

    private fun download(part: File) {
        val offset = part.length()
        if (part.parentFile!!.usableSpace < CohereModel.SIZE - offset + (64L shl 20)) throw IOException("storage")
        val http = URL(CohereModel.URL).openConnection() as HttpURLConnection
        try {
            http.connectTimeout = 15_000
            http.readTimeout = 30_000
            http.setRequestProperty("Accept-Encoding", "identity")
            if (offset > 0) http.setRequestProperty("Range", "bytes=$offset-")
            val append = when (http.responseCode) {
                200 -> false
                206 -> {
                    if (http.getHeaderField("Content-Range")?.startsWith("bytes $offset-") != true)
                        throw IOException("range")
                    true
                }
                else -> throw IOException("download")
            }
            var count = if (append) offset else 0L
            http.inputStream.use { input ->
                java.io.FileOutputStream(part, append).use { out ->
                    val buf = ByteArray(256 * 1024)
                    while (true) {
                        if (isStopped) throw IOException("stopped")
                        val n = input.read(buf)
                        if (n < 0) break
                        count += n
                        if (count > CohereModel.SIZE) throw IOException("size")
                        out.write(buf, 0, n)
                    }
                }
            }
            if (count != CohereModel.SIZE) throw IOException("incomplete")
        } finally {
            http.disconnect()
        }
    }
}
