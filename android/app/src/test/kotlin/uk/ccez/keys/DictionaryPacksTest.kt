package uk.ccez.keys

import java.nio.file.Files
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import uk.ccez.keys.learn.PackRequest
import uk.ccez.keys.learn.PackSource
import uk.ccez.keys.learn.analyserReady
import uk.ccez.keys.learn.dictionaryDownloads
import uk.ccez.keys.learn.dictionaryLanguage
import uk.ccez.keys.learn.removeDuplicatePack

class DictionaryPacksTest {
    @get:Rule val temp = TemporaryFolder()

    @Test fun onlyAnAbsentOrOldProviderNeedsAStandaloneDictionary() {
        fun wanted(s: PackSource, local: Boolean = false) =
            dictionaryDownloads("fr", s, local, false, false, false)
        assertEquals(listOf("fr.tsv.gz"), wanted(PackSource.STANDALONE))
        for (s in PackSource.entries) {
            if (s != PackSource.STANDALONE) assertTrue(wanted(s).isEmpty())
            assertTrue(wanted(s, local = true).isEmpty())
        }
        assertEquals("fr", dictionaryLanguage("fr-CA"))
        assertEquals("no", dictionaryLanguage("nb"))
        assertNull(dictionaryLanguage("../fr"))
        assertNull(dictionaryLanguage("fr/ja"))
    }

    @Test fun missingJapaneseExtrasNeverRedownloadTheDictionary() {
        fun ja(source: PackSource, converterMissing: Boolean = false, pitch: Boolean = true, analyser: Boolean = true) =
            dictionaryDownloads("ja", source, false, converterMissing, pitch, analyser)
        assertEquals(listOf("ipadic.zip"), ja(PackSource.SHARED, analyser = false))
        assertEquals(listOf("ja-pitch.tsv.gz"), ja(PackSource.SHARED, pitch = false))
        assertEquals(listOf("ja-pitch.tsv.gz", "ipadic.zip"), ja(PackSource.PENDING, true, false, false))
        assertEquals(listOf("ja.tsv.gz"), ja(PackSource.STANDALONE))
        assertEquals(listOf("ja.tsv.gz"), ja(PackSource.SHARED, converterMissing = true))
        for (source in listOf(PackSource.PENDING, PackSource.UNAVAILABLE)) {
            assertTrue(dictionaryDownloads("zh", source, false, true, false, false).isEmpty())
        }
        assertEquals(listOf("cedict.txt.gz"), dictionaryDownloads("zh", PackSource.STANDALONE, false, true, false, false))
    }

    @Test fun observesAnInstallFinishingDuringPrepareOrOnALaterNotification() {
        for (immediate in listOf(true, false)) {
            val request = PackRequest()
            var ready = false
            var prepares = 0
            var detached = 0
            fun check(readOnly: Boolean) = request.request(readOnly,
                open = { if (ready) "premier" else null },
                prepare = { prepares++; ready = immediate; PackSource.PENDING },
                detach = { detached++ })
            assertEquals(PackSource.DISABLED, check(true)) // local file, read-only probe
            assertEquals(if (immediate) PackSource.SHARED else PackSource.PENDING, check(false))
            ready = true
            assertEquals(PackSource.SHARED, check(true))
            assertEquals("premier", request.stamp)
            assertEquals(PackSource.SHARED, check(false))
            assertEquals(1, prepares)
            assertThrows(IllegalStateException::class.java) {
                request.request(true, { error("indisponible") }, { error("préparation") }, { detached++ })
            }
            assertEquals("premier", request.stamp)
            request.request(true, { "deuxième" }, { error("préparation") }, { detached++ })
            assertEquals("deuxième", request.stamp)
            assertEquals(0, detached)
            ready = false
            check(true)
            check(true)
            assertEquals(1, detached)
            assertEquals(1, prepares)
            assertNull(request.stamp)
        }
    }

    @Test fun incompleteTokenizerIsNotReadyForCleanup() {
        val dir = temp.newFolder()
        dir.resolve("metadata.json").writeText("{}")
        assertFalse(analyserReady(dir))
        for (name in listOf("char_def.bin", "unk.bin", "matrix.mtx", "dict.words", "dict.trie",
            "dict.vals", "dict.wordsidx", "dict.valsidx")) dir.resolve(name).writeText("辞書")
        assertTrue(analyserReady(dir))
        dir.resolve("dict.trie").writeText("")
        assertFalse(analyserReady(dir))
    }

    @Test fun cleanupRequiresByteEqualityAndCurrentLocalAndProviderFiles() {
        val dir = temp.newFolder()
        val local = dir.resolve("fr.pack")
        val bytes = "CZDPACK1".toByteArray() + ByteArray(131073) { it.toByte() }
        local.writeBytes(bytes)
        val keep = listOf("ja-pitch.pack", "de.pack", "statuses", "convert-zh.v2.tsv", "notes.json").map {
            dir.resolve(it).apply { writeBytes(bytes) }
        }
        fun remove(lang: String = "fr", source: ByteArray = bytes, current: () -> Boolean = { true }) =
            removeDuplicatePack(dir, lang, source.size.toLong(), source.inputStream(), current)
        assertFalse(remove("ja-pitch"))
        assertFalse(remove("../fr"))
        assertFalse(remove(source = bytes.copyOf(bytes.size - 1)))
        assertFalse(remove(source = bytes.clone().apply { this[lastIndex] = 42 }))
        assertFalse(remove { false })
        assertFalse(remove {
            local.renameTo(dir.resolve("old"))
            local.writeBytes(bytes)
            true
        })
        assertTrue(local.exists())
        val link = dir.resolve("es.pack")
        Files.createSymbolicLink(link.toPath(), local.toPath())
        assertFalse(remove("es"))
        assertTrue(Files.isSymbolicLink(link.toPath()))
        assertTrue(remove())
        assertFalse(local.exists())
        keep.forEach { assertArrayEquals(bytes, it.readBytes()) }
    }
}
