package uk.ccez.keys.learn

import java.io.File
import java.security.MessageDigest

/** Only saved Learning words. The keyboard's sentence translations never enter this cache. */
internal class ReviewMeanings(private val dir: File, private val limit: Int = 512) {
    private fun entry(from: String, to: String, word: String): File {
        val bytes = MessageDigest.getInstance("SHA-256").digest("$from\u0000$to\u0000$word".toByteArray())
        return File(dir, java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(bytes))
    }

    fun read(from: String, to: String, word: String): String? = runCatching {
        val file = entry(from, to, word)
        if (file.length() !in 1L..8192L) return null
        file.setLastModified(System.currentTimeMillis())
        file.readText().takeIf { it.isNotBlank() }
    }.getOrNull()

    @Synchronized
    fun save(from: String, to: String, word: String, meaning: String) {
        if (meaning.isBlank() || meaning.toByteArray().size > 8192) return
        // An interrupted write or a full disk mustn't spoil the word on screen.
        runCatching {
            dir.mkdirs()
            val tmp = File.createTempFile("meaning", ".tmp", dir)
            try {
                tmp.writeText(meaning)
                if (!tmp.renameTo(entry(from, to, word))) return
            } finally { tmp.delete() }
            val files = dir.listFiles().orEmpty()
            if (files.size > limit) {
                files.map { it to it.lastModified() }.sortedBy { it.second }
                    .take(files.size - limit).forEach { it.first.delete() }
            }
        }
    }
}
