package uk.ccez.keys

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Separate from Connect, the shared keyring, preferences and Keys backup.
 * Only the existing shell control can provision it, with no readback API. */
internal object ContactStore {
    private const val ALIAS = "keys.local-contact.v1"
    private const val GCM = "AES/GCM/NoPadding"
    private fun file(ctx: Context) = AtomicFile(File(ctx.noBackupFilesDir, "local-contact.bin"))

    @Volatile var profile: LocalContact? = null
        private set
    @Volatile var ready = false
        private set
    private var receipt = "empty"

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance("AES", "AndroidKeyStore").apply {
            init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
        }.generateKey()
    }

    private fun decode(bytes: ByteArray): Pair<LocalContact, String> {
        val data = JSONObject(bytes.decodeToString())
        val ticket = data.getString("receipt")
        require(ticket.matches(Regex("[0-9a-f]{32}")))
        fun field(name: String) = data.getString(name).trim()
        return LocalContact(field("dial"), field("phone"), field("street"), field("city"),
            field("region"), field("postal"), field("country")) to ticket
    }

    private fun decrypt(ctx: Context): ByteArray {
        val bytes = file(ctx).readFully()
        val cipher = Cipher.getInstance(GCM).apply {
            init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, bytes, 0, 12))
        }
        return cipher.doFinal(bytes, 12, bytes.size - 12)
    }

    @Synchronized fun load(ctx: Context) {
        if (ready) return
        try {
            val (contact, id) = decode(decrypt(ctx))
            profile = contact
            receipt = id
        } catch (_: java.io.FileNotFoundException) {
            receipt = "empty"
        } catch (_: Exception) {
            receipt = "unavailable"
            return
        }
        ready = true
    }

    @Synchronized fun status(ctx: Context): String {
        load(ctx)
        return receipt
    }

    @Synchronized fun replace(ctx: Context, bytes: ByteArray) {
        val (contact, id) = decode(bytes)
        val cipher = Cipher.getInstance(GCM).apply { init(Cipher.ENCRYPT_MODE, key()) }
        val target = file(ctx)
        val stream = target.startWrite()
        try {
            stream.write(cipher.iv)
            stream.write(cipher.doFinal(bytes))
            target.finishWrite(stream)
        } catch (e: Exception) {
            target.failWrite(stream)
            throw e
        }
        check(decrypt(ctx).contentEquals(bytes))
        profile = contact
        receipt = id
        ready = true
    }

    @Synchronized fun clear(ctx: Context): String {
        file(ctx).delete()
        check(!file(ctx).baseFile.exists())
        profile = null
        receipt = "empty"
        ready = true
        return receipt
    }
}
