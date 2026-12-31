package uk.ccez.keys

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.view.inputmethod.InputMethodManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.Alignment
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Turn the keyboard on, choose it, try it. */
class MainActivity : ComponentActivity() {
    private val allowInstall = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        if (packageManager.canRequestPackageInstalls() && Updater.state.value.release != null) Updater.manual()
    }

    private val wordChanges = uk.ccez.words.client.WordChanges({
        App.instance.engine.setting("words.server").trim('"')
    }) { uk.ccez.keys.learn.WordSync.soon(0) }

    override fun onStart() {
        super.onStart()
        wordChanges.start()
    }

    override fun onStop() {
        wordChanges.stop()
        super.onStop()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        val bars = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
        super.onCreate(savedInstanceState)
        // Dictation needs the microphone; a keyboard can't ask, so the app does, once.
        if (checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(android.Manifest.permission.RECORD_AUDIO), 1)
        }
        setContent {
            var text by remember { mutableStateOf("") }
            val buttons = ButtonDefaults.buttonColors(containerColor = Colors.key, contentColor = Colors.fg)
            Column(
                Modifier.fillMaxSize().background(Colors.bg).safeDrawingPadding().imePadding().padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                FlowRow(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Row(Modifier.align(Alignment.CenterVertically), verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(stringResource(R.string.app_name), color = Colors.fg, fontSize = 22.sp)
                        Text(BuildConfig.VERSION_NAME, color = Colors.muted, fontSize = 14.sp)
                    }
                    if (!BuildConfig.STORE) {
                        val update by Updater.state.collectAsState()
                        val focus = LocalFocusManager.current
                        val keyboard = LocalSoftwareKeyboardController.current
                        Button(
                            onClick = {
                                focus.clearFocus(force = true)
                                keyboard?.hide()
                                if (update.release != null && !packageManager.canRequestPackageInstalls()) {
                                    val settings = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:$packageName"))
                                    try { allowInstall.launch(settings) }
                                    catch (_: android.content.ActivityNotFoundException) { Updater.manual() }
                                } else Updater.manual()
                            },
                            enabled = update.enabled,
                            colors = ButtonDefaults.buttonColors(
                                containerColor = Colors.key, contentColor = Colors.accent,
                                disabledContainerColor = Colors.key, disabledContentColor = Colors.muted,
                            ),
                            contentPadding = PaddingValues(horizontal = 14.dp, vertical = 8.dp),
                        ) { Text(update.label) }
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Button(onClick = { startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)) }, colors = buttons) { Text("Turn on") }
                    Button(onClick = { getSystemService(InputMethodManager::class.java)?.showInputMethodPicker() }, colors = buttons) { Text("Choose") }
                }
                OutlinedTextField(
                    value = text,
                    onValueChange = { text = it },
                    modifier = Modifier.fillMaxWidth().testTag("try"),
                    minLines = 3,
                    colors = OutlinedTextFieldDefaults.colors(
                        focusedTextColor = Colors.fg,
                        unfocusedTextColor = Colors.fg,
                        focusedBorderColor = Colors.muted,
                        unfocusedBorderColor = Colors.line,
                        cursorColor = Colors.accent,
                    ),
                )
            }
        }
    }
}
