# ccez-keys

Read `~/AGENTS.md` and `~/SWE/AGENTS.md` first, then `PLAN.md`.

- The layout is the owner's call: change `docs/layout.html` and show it
  (as an Artifact link, with the screens) before building UI that differs.
- Use the Android emulator specified in `~/SWE/AGENTS.md` for keyboard checks.
  Leave the owner's phone alone unless explicitly asked to use it.
  Set `KEYS_SERIAL` to the emulator and always use `adb -s "$KEYS_SERIAL"`.
  Dark only. Tests and examples in the languages the owner learns, not English.
- A keyboard sees everything typed: never log typed text, never send it
  anywhere from a password or no-learning field, and say in the commit when
  a change sends typed text to a new place.
- For Android dictation check the shipped version, `learn/Voice.kt`
  (`start` and `record`), `CohereModel.kt` and `SpeechLevel.kt`. The main
  mic prefers offline Cohere when ready. The Tools mic chooses Whisper.
  A missing label does not identify the decoder. Keep README and PLAN
  current when changing recognition or fallback order.
- Wording: pithy, no helper text, icon names only as hold labels.
- This repo is public: no tailnet hostnames, serials, keys or personal data.
  Server addresses (ccez-words, update mirror) are settings set with `keys`.

## Building and checking

- `NO_INSTALL=1 scripts/build.sh` builds the signed APK without installing
  it (key in `~/.config/ccez-keys`, never regenerate it). Install on the
  emulator by serial. Running the script without this flag can install
  on a connected phone.
- `keys status | get | set | schema | log` (cli/) talks to the keyboard
  over adb; `keys log` holds its events and errors (never typed text).
- `keys backup [dir]` / `keys restore <file>`: settings, words learned,
  per-app languages, kaomoji use and the review schedule (not the clipboard,
  not the AI key). The Mac mini takes one a day into ~/Backups/ccez-keys
  (scripts/backup-nightly.sh, launchd `uk.ccez.keys.backup`, hourly, newest
  30 kept). A restore restarts the keyboard; try restores on the emulator.
- Tests: `cargo test --release` in core/ (`--test bench -- --ignored --nocapture`
  for the autocorrect benchmark); `./gradlew :app:testDebugUnitTest` in
  android/; on the emulator, `KEYS_SERIAL=emulator-5554 scripts/typing-check.sh`
  types real keys in every script and checks the field; `scripts/perf.sh` for
  CPU and dropped frames.
- `scripts/tools type "deja "` taps the selected emulator's keys. Use the
  test field in `uk.ccez.keys/.MainActivity`. Check its bounds and focus
  before typing. The Choose button above opens the keyboard picker.
- An emulator can reach the owner's real word list. Check
  `keys get words.server` first and set it to
  `""` before a check that changes words or grades (2026-11-14: a check
  marked a real word Known).
- Never `am force-stop uk.ccez.keys` while it's the chosen keyboard:
  Android falls back to Samsung Keyboard. ccez-keys is the owner's
  keyboard: if a check switched away, put it back
  (`ime set uk.ccez.keys/.KeysService`).
