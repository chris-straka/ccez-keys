package uk.ccez.keys

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.os.Bundle
import uk.ccez.keys.ui.Faces

/** The chooser lives in docs/faces.html. Any app can send a link; require a tap here. */
class SaveFacesActivity : Activity() {
    private var dialog: AlertDialog? = null

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val uri = intent.data ?: return finish()
        if (intent.action != Intent.ACTION_VIEW || uri.scheme != "ccezkeys" || uri.encodedAuthority != "faces" ||
            uri.toString().length > 32_768 || uri.encodedQuery != null || uri.encodedFragment != null) return finish()
        val path = uri.encodedPath ?: return finish()
        if (!path.startsWith("/v1/") || '/' in path.drop(4)) return finish()
        Faces.load(this)
        val picks = FaceSelection.parse(uri.path?.drop(4).orEmpty(), Faces.kaomoji) ?: return finish()
        val title = when {
            picks.isEmpty() -> "Clear saved text faces?"
            Faces.saved(this).isEmpty() -> "Save text faces?"
            else -> "Replace saved text faces?"
        }
        val prompt = AlertDialog.Builder(this, android.R.style.Theme_Material_Dialog_Alert).setTitle(title)
        if (picks.isNotEmpty()) prompt.setMessage(picks.joinToString("\n"))
        dialog = prompt
            .setPositiveButton(if (picks.isEmpty()) "Clear" else "Save") { _, _ ->
                Faces.replaceSaved(this, picks)
                finish()
            }
            .setNegativeButton(android.R.string.cancel) { _, _ -> finish() }
            .setOnCancelListener { finish() }
            .show()
    }

    override fun onDestroy() {
        dialog?.dismiss()
        super.onDestroy()
    }
}

internal object FaceSelection {
    // Only the symbols used by the page's designs, or an exact classic from faces.json.
    private const val SYMBOLS = "٩(◕‿✿)۶っ˶˃ ᵕ˂☆ﾉ*:･ﾟ✧ᵔ-◎꩜ᴗ˘³,><ヾ๑❛ノ⋆づ@_و̑⊹₊⁺‧˚♡ପ•ଓ｡̀◍◉ᵒ"

    fun parse(text: String, groups: List<List<String>>): List<String>? {
        if (text == "clear") return emptyList()
        val faces = text.split('\n', limit = 301)
        if (faces.size > 300) return null
        val classics = groups.flatMap { it.drop(1) }.toSet()
        return faces.takeIf { list ->
            list.all { f ->
                f in classics || (f.length in 3..40 && f == f.trim() && '(' in f && ')' in f && f.all { it in SYMBOLS })
            }
        }?.distinct()
    }
}
