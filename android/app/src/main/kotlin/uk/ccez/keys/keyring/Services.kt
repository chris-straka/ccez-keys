package uk.ccez.keys.keyring

import android.content.Context
import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.os.ResultReceiver
import java.util.concurrent.Semaphore
import kotlinx.coroutines.launch
import uk.ccez.keys.App
import uk.ccez.keys.core.DeepSeekModels
import uk.ccez.keys.core.looksSecret
import uk.ccez.keys.learn.CohereModel
import uk.ccez.keys.learn.Secrets
import uk.ccez.words.client.Selection
import uk.ccez.words.client.SelectionPrompt

internal const val MODELS = "uk.ccez.whisper"
internal const val WORDS = "uk.ccez.words"
private const val MODELS_CERT = "ab1fc83b71bc0740ca41d31f65e35675ee38ff9550b45e8c2ecd1b423e229d57"
private const val WORDS_CERT = "68197af00801574d4f0aba3eaa8e9649c2ad3bc5f6070e718b096e80acfa9c08"

internal fun trustedModels(pkg: String, digest: String?) = pkg == MODELS && digest == MODELS_CERT
internal fun verifiedWords(pkg: String, digest: String?) = pkg == WORDS && digest == WORDS_CERT
internal fun trustedWords(pkg: String, digest: String?, allowed: Boolean) =
    allowed && verifiedWords(pkg, digest)

internal fun approvalMessage(pkg: String, digest: String?): String? = when {
    digest == null -> null
    verifiedWords(pkg, digest) ->
        "Allow Keys to send selected words and their context to DeepSeek? Words won’t receive your API key."
    pkg == WORDS -> null
    else -> "wants your keys"
}

/** No names, paths, network requests or model verification on the Binder thread.
 * The downloader publishes only a verified final file. Models verifies its own descriptor. */
internal fun nanoWeights(ctx: Context): Bundle {
    val model = CohereModel.file(ctx)
    if (!model.isFile || model.length() != CohereModel.SIZE) return Bundle().apply {
        // Models may offer a fresh download unless an earlier Keys transfer still needs to finish.
        putBoolean("managed", !CohereModel.partial(ctx).exists())
    }
    val fd = ParcelFileDescriptor.open(model, ParcelFileDescriptor.MODE_READ_ONLY)
    if (fd.statSize != CohereModel.SIZE) {
        fd.close()
        return Bundle.EMPTY
    }
    return Bundle().apply { putParcelable("weights", fd) }
}

private val pending = Semaphore(2)

// The signed receipt still identifies SelectionPrompt.MODEL. Only the
// outbound request uses the current Flash ID from Models.
internal fun directSelectionBody(selection: Selection, models: DeepSeekModels): String =
    SelectionPrompt(selection).request().put("model", models.flash).toString()

/** Called exclusively by the authorized Words provider. Never relay a client-supplied
 * prompt, key name or destination. The signed provider validates and owns the reading. */
@Suppress("DEPRECATION")
internal fun relaySelection(ctx: Context, lang: String, extras: Bundle): Bundle {
    val reply = extras.getParcelable<ResultReceiver>("reply") ?: return Bundle.EMPTY
    val selection = Selection(lang, extras.getString("term") ?: return Bundle.EMPTY,
        extras.getString("sentence") ?: return Bundle.EMPTY, extras.getInt("start", -1),
        extras.getString("translation"))
    if (looksSecret(selection.sentence) || selection.translation?.let(::looksSecret) == true) return Bundle.EMPTY
    if (!pending.tryAcquire()) return Bundle.EMPTY
    App.instance.scope.launch {
        val content = try {
            if (!Keyring.allowed(ctx, WORDS)) null else Secrets.get(ctx)?.let { key ->
                val engine = App.instance.engine
                engine.relaySelection(directSelectionBody(selection, engine.deepseekModels()), key)
            }
        } catch (_: Exception) { null }
        finally { pending.release() }
        if (content == null) reply.send(1, Bundle.EMPTY)
        else reply.send(0, Bundle().apply { putString("content", content) })
    }
    return Bundle().apply { putBoolean("accepted", true) }
}
