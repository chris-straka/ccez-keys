package uk.ccez.keys

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uk.ccez.keys.learn.WordSync

/** A language tap is required. An intent alone can never change the word list. */
class LearnWordActivity : Activity() {
    private var dialog: AlertDialog? = null

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        // Never replace a selection in an editable field.
        setResult(RESULT_CANCELED)
        val extra = when (intent.action) {
            Intent.ACTION_PROCESS_TEXT -> Intent.EXTRA_PROCESS_TEXT
            Intent.ACTION_SEND -> Intent.EXTRA_TEXT
            else -> return finish()
        }
        val text = runCatching {
            intent.getCharSequenceExtra(extra)?.takeIf { it.length in 1..512 }?.toString()
        }.getOrNull() ?: return done("Select one word")
        val app = App.instance
        app.scope.launch {
            val selected = app.engine.selectedWord(text)
            withContext(Dispatchers.Main) {
                if (isFinishing || isDestroyed) return@withContext
                if (selected == null) return@withContext done("Select one word")
                if (selected.matches.isEmpty()) choose(selected.word, selected.unchecked)
                else choose(selected.word, selected.matches, selected.unchecked)
            }
        }
    }

    private fun choose(word: String, langs: List<String>, others: List<String> = emptyList()) {
        if (langs.isEmpty()) return done("No match")
        val names = langs.map { Locale.forLanguageTag(it).getDisplayLanguage(Locale.ENGLISH) }.toMutableList()
        if (others.isNotEmpty()) names.add("Other languages…")
        dialog = AlertDialog.Builder(this, android.R.style.Theme_Material_Dialog_Alert)
            .setTitle(word)
            .setItems(names.toTypedArray()) { _, i ->
                if (i == langs.size) choose(word, others) else save(langs[i], word)
            }
            .setOnCancelListener { finish() }
            .show()
    }

    private fun save(lang: String, word: String) {
        val app = App.instance
        app.scope.launch {
            val saved = app.engine.learnSelection(lang, word)
            if (saved) WordSync.soon(0)
            withContext(Dispatchers.Main) {
                if (!isDestroyed) done(if (saved) "Learning" else "Couldn't save")
            }
        }
    }

    private fun done(message: String) {
        Toast.makeText(this, message, Toast.LENGTH_SHORT).show()
        finish()
    }

    override fun onDestroy() {
        dialog?.dismiss()
        super.onDestroy()
    }
}
