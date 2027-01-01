#!/usr/bin/env bash
# Typing checks on a device (the emulator by default): types real key
# sequences with scripts/tools type into the app's test field and compares
# what the field holds. Language and statuses are put back after.
#   KEYS_SERIAL=emulator-5554 scripts/typing-check.sh
set -uo pipefail
cd "$(dirname "$0")/.."
S="${KEYS_SERIAL:?set KEYS_SERIAL}"
export KEYS_SERIAL="$S"
a() { adb -s "$S" shell "$@"; }
keys() { cargo run -q --release -p ccez-keys-cli --bin keys -- "$@"; }
was=$(keys status | scripts/tools current) || exit 1
a settings put secure show_ime_with_hard_keyboard 1
# The app asks for these on start; a dialog over the field would take the taps.
a pm grant uk.ccez.keys android.permission.RECORD_AUDIO 2>/dev/null || true
a pm grant uk.ccez.keys android.permission.CAMERA 2>/dev/null || true
a am start -n uk.ccez.keys/.MainActivity >/dev/null 2>&1; sleep 2
field() {
  a uiautomator dump /sdcard/ck.xml >/dev/null 2>&1
  a cat /sdcard/ck.xml | scripts/tools field
}
# Both ways: a field's text can sit after the cursor (seen with Gboard too).
clear_field() { a input tap 540 570; sleep 0.5; a "input keyevent 123; for i in \$(seq 1 40); do input keyevent 67; done; input keyevent 122; for i in \$(seq 1 40); do input keyevent 112; done"; }
pass=0; fail=0
check() { # lang, typed, expected, name
  clear_field; keys use "$1" >/dev/null; a input tap 540 570; sleep 1.2
  scripts/tools type "$2" || { echo "FAIL $4: could not type"; fail=$((fail+1)); return; }
  sleep "${WAIT:-1.5}"
  got=$(field)
  if [ "$got" = "$3" ]; then echo "ok   $4"; pass=$((pass+1)); else echo "FAIL $4"; fail=$((fail+1)); fi
}
# An undo teaches the keyboard. Use a fresh spelling for each case and
# check that the mark actually corrected it before trying Backspace.
check_mark() {
  check fr "$1," "$2, " "$5 (before undo)"
  if scripts/tools type "$3" && sleep "${WAIT:-1.5}" && [ "$(field)" = "$4" ]; then
    echo "ok   $5"; pass=$((pass+1))
  else
    echo "FAIL $5"; fail=$((fail+1))
  fi
}
# The test field is a field for writing: its first letter takes a capital.
check en "teh dog " "The dog " "autocorrect"
check en "teh ⌫" "Teh" "backspace undoes a correction"
check_mark "bonjuor" "Bonjour" "⌫" "Bonjuor," "backspace undoes a correction made by a mark"
check_mark "maisom" "Maison" " ⌫" "Maisom," "and after a space typed anyway"
check_mark "bonjoru" "Bonjour" "⌫⌫" "Bonjoru" "a second backspace takes the mark"
check en "hello a" "Hello a" "fast typing keeps words whole"
check en "hi  " "Hi. " "double space"
check en "swim ⌫ming " "Swimming " "letters after a word go on with it"
check en "guessin " "Guessing " "missed last letter"
check de "einerr " "Einer " "German capitals aren't rivals"
check ja "konnichiha" "こんにちは" "Japanese nn before a vowel"
check ja "minna" "みんな" "Japanese minna"
check hi "नमस्ते " "नमस्ते " "Hindi vowel signs stay in the word"
check ko "ㅎㅏㄴ" "한" "Korean syllable"
check ru "привет " "Привет " "Russian"
check th "สวัสดี " "สวัสดี " "Thai marks stay in the word"
# Capitals after a full stop and on a new line; a space after a full stop or comma.
check fr "oui.merci" "Oui. Merci" "a space and a capital after a full stop"
check fr "oui. merci" "Oui. Merci" "no second space after a full stop"
check fr "oui,merci" "Oui, merci" "a space after a comma"
check de "hallo⏎danke" $'Hallo\nDanke' "a new line starts with a capital"
# English's usual fixes, with German (where "im" is a word) typed in too.
check en "im here " "I'm here " "im is I'm"
check en "so i dont " "So I don't " "i and dont"
keys set typing.numbers true >/dev/null
check fr "pi 3.14" "Pi 3.14" "a full stop between digits takes no space"
keys set typing.numbers false >/dev/null
# Two words typed as one (owner, 2026-12-10: "Donnezmoi" got nothing).
check fr "donnezmoi " "Donnez-moi " "a hyphen put back"
check fr "jesuis " "Je suis " "a space put back"
# One clearly French word switches to French.
check en "chez " "Chez " "chez typed on English"
now=$(keys status | scripts/tools current)
if [ "$now" = fr ]; then echo "ok   chez switches to French"; pass=$((pass+1)); else echo "FAIL chez switches to French: on $now"; fail=$((fail+1)); fi
clear_field; keys use "$was" >/dev/null; a input keyevent 3
echo "$pass passed, $fail failed"
[ "$fail" = 0 ]
