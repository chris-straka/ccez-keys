# ccez-keys

**Keys** is the Android keyboard. **Keys Translate** is the [Mac menu bar
app](docs/mac.md) for translation previews and input switching. Both share
the Rust core. The command-line tool is still `keys`.

An Android keyboard for learning languages while you type. As you write,
a strip above the suggestions shows your sentence in a language you're
learning, even when you know every word. Mark words Learning or Known
in the same list ccez-tube,
ccez-lang and ccez-llm use (ccez-words).

When linked to Words, tapping a word in a translation or camera line sends
its spelling, position and displayed sentence to Words. Long sentences
share up to 360 characters around the tap. Words returns one English meaning
and the current status. Private fields, AI-disabled fields and original
typing stay out of these requests. After a temporary service failure, the
Words app can check its cache and dictionaries or try an authorized model.
When you have allowed Words in the Keys keyring, this can send the same tap
and its context to DeepSeek for a meaning. Words never receives the API key.
Local model and dictionary hints are for display only. An offline save keeps
the exact reading you selected. If Words later reports a different meaning,
tap again to decide.

The [review line](docs/layout.html#review-typing) shows due words first.
When you're caught up, it cycles through your other Learning words.
Extra practice skips words graded since local midnight, including reviews
synced from Tube. A word due again today still comes back on time.
Swipe for another word without changing its schedule, or tap a grade
to update it. Swiping the only due word brings up a different Learning
word if you have one. The same word stays as you start typing. A translation
or correction takes over when ready. Clear the field to see the word again.

On Android, Keys opens installed Words dictionaries read-only. Words prepares
a missing dictionary while you keep typing. Existing downloads work offline.
Keys removes a private pack only after a working shared copy matches every
byte. Japanese and Chinese typing indexes stay on this device, along with
Japanese pitch accents and the tokenizer. Without Words, Keys downloads
dictionaries directly.

When the dictionary has no definition, the on-device translator fills it
in and saves it locally for next time. The first lookup may need Wi-Fi
to download a language model.

Tap the left end of the suggestion row to paste the current Android
clipboard. Hold Paste to open [clipboard history](docs/layout.html#history).
Hold it again to close history. Tap the [mic on the right](docs/layout.html#clipboard)
to dictate or hold it for Settings. Tap the gear to close Settings.
When dictation is off or you're entering a password, the gear opens Settings.

[Dictation](docs/layout.html#dictation) follows the language on the space
bar. Tap the mic and wait for **Listening**. The draft starts at keyboard
height. As lines wrap, the panel grows upward until it needs to scroll,
leaving room for the app above it.
The screen stays awake through pauses and edits. Words appear in the
draft while you speak and can change as the phrase finishes. The waveform
moves up as the draft grows. Scroll back to read earlier words, then scroll
to the end to follow along again. Tap **✓** to insert the draft or **×** to
discard it. While the last phrase finishes, a progress ring replaces
**✓** and **×** stays in place. You can still cancel.
Keys adds no punctuation of its own. Leaving the field keeps the draft on
the Clipboard page, except in private fields. Only **×** discards it.

The main mic prefers [Cohere Transcribe 2 Nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano)
on Android 9 and later. When dictation is enabled, Keys requests the
[528 MB model](https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf)
from the signed Models app on an unmetered connection. Models owns the
file and decodes speech offline. On upgrade it imports an existing
download from Keys without network access. Keys keeps the original until
Models confirms the exact size and SHA-256. Interrupted transfers can
retry. Standalone keyboards use the private downloader and decoder.
Audio stays on the device. Check `cohere_ready` in
`keys status` and `keys get dictation.cohere` for the preference (default on).
Use `keys set dictation.cohere false` to prefer Android speech packs.

Cohere supports Arabic, Chinese, Dutch, English, French, German, Greek,
Italian, Japanese, Korean, Polish, Portuguese, Spanish and Vietnamese.
Keys periodically previews the current phrase and finalizes it on a pause
or **✓**. Only completed phrases can trigger auto-send. The text is
word for word, fillers and repetitions included. Nothing rewrites it.
Keys listens for quiet speech above the background level automatically.
With the Models app, speech too soft for that still reaches the draft with the
next phrase or **✓**, such as a quieter second half after a break.
The waveform makes soft syllables visible even before the first words
appear. This changes only the display. The audio stays at its original level.
Whispering can still cause recognition errors. Try speaking close to the mic
in a quiet room. Both recording paths have a ten-minute limit.

While the model downloads, when disabled, or for other languages, Keys tries
Android's installed on-device speech pack. Some packs provide partial results
and briefly pause between phrases. Wait for **Listening** before resuming.

Hold the mic to open [Settings](docs/layout.html#settings) and choose
**Auto-send dictation**. It starts **Off**. Tap **✓** to insert your
words and use the app's own Send button when ready.

- **3 seconds after I pause** starts counting down when the recognizer
  finishes a phrase. Speaking again stops the countdown and a new one
  starts after the next phrase. Tap a word to stop it and edit.
- **As soon as I pause** sends the first completed phrase immediately.

Both options require an empty message field that offers Android's Send
action. Private fields, existing drafts and hold-to-record stay manual.
During a countdown, **✓** inserts without sending and **×** discards.
After you edit, a late result from the same phrase cannot start another
countdown or send the draft. Only a new spoken phrase can do that.

A chat in another `uk.ccez` app can open the keyboard already listening
(`privateImeOptions = "uk.ccez.keys.listen"`, on an empty field with a Send
action). There **✓** sends, and **×** brings the keys.

[Tap a word in the draft](docs/layout.html#dictation-live) while dictating.
You can tap either side of a decimal separator to replace the whole number.
Swipe sideways to see longer suggestions. The mic and keyboard stay
in place. Pick a suggestion, or tap the mic beside the choices. When **Say word**
appears, say the replacement and pause. Keys changes just the highlighted
word and keeps listening. The back arrow cancels the correction. A spoken
correction never triggers auto-send.
To type a replacement, tap the keyboard icon. The top **✓** applies the
edit. The back arrow returns to the choices.
The mic keeps listening while you edit. The corrected word briefly
lights up. Dictation taps and confirmed corrections use the keyboard’s
Vibrate setting. Tap the highlighted word again to dismiss its choices.
If you leave the word unchanged, Keys uses the latest transcription
even if the choices are still open when you tap **✓**.

**✓** uses the spaces and punctuation at the cursor. A comma typed
afterwards goes before the space Keys added.
After inserting the draft, [tap a word](docs/layout.html#dictation-fix) in the field for suggestions.
Keys puts available speech alternatives ahead of spelling fixes. Select a word
to type over it or tap the mic and dictate a replacement. When correcting a
number, you can repeat a percent sign or °C without doubling it.

If neither is available, or Cohere fails to decode a recording, Keys uses
[ccez-whisper](https://github.com/chris-straka/ccez-whisper). To choose
Whisper directly, swipe the suggestions and tap the plain mic. It records
continuously and transcribes each phrase during pauses. You can edit the
words as they arrive. Tap **✓** to finish the last phrase. Whisper stops after
ten minutes. Retry keeps the same mic. Retrying a hold uses a tap and
keeps auto-send off. Hold the plain mic to make a single recording until you
let go. Open Whisper once to download its multilingual model.

With [Connect](docs/connect.md) paired, start typing one of your Gmail or
Outlook addresses from Mail. Tap the address in the suggestion row to
complete it without a trailing space. Keys matches from the first character
in email fields and the third in ordinary text. It skips passwords and
fields that disable personalized learning.

Set up one optional [phone number](docs/layout.html#local-phone) and
[home address](docs/layout.html#local-address) on the device. In ordinary
text, including web forms, type three matching characters. In a dedicated
phone or postal field, type the first matching digit or letter. Start a
phone number with the national digits, country code or + and country code.
Start an address with the house number. Tap the street or **Full address**.
Type the start of your postal code for the code alone. Only a tap inserts
text. Matching ignores case and common phone punctuation.

On an authorized computer with `KEYS_SERIAL` set, run
`scripts/tools local-contact set` to add or replace the details. The prompts
hide input. Use `status` to check for a profile or `clear` to remove it.
The command never reads back the details. Keys encrypts them with Android
Keystore on that device and excludes them from backup, Connect and word
sync. Matching stays local. The receiving app gets what you choose to
insert. The keyboard skips passwords, numeric codes, locked screens and
fields that opt out of learning.

On Android 11 and later, tap a [phone number](docs/layout.html#autofill-phone)
or [postal address](docs/layout.html#autofill-postal) from Android Autofill
between Paste and the mic. Swipe sideways for more choices. The app must
identify the field and your Autofill provider must offer inline suggestions.
The provider draws the choices and fills the form. A matching typed
prefix takes priority in the same row. Keys disables learning and
translation previews in phone and postal fields.

Keys learns separately in each language. After two uses, a word moves
ahead of unfamiliar completions. A pair you use twice takes priority
when you type the first word again. Keys also learns how you start
sentences. It uses the built-in rankings for unfamiliar words and ties.
Accents distinguish words in these pairs. For example, `tu` and `tú`
get separate Spanish predictions. Space can add missing accents and
keeps the marks you typed.

Swipe right on Space for the next language and left to go back. The
active language uses the previous word to help settle close corrections.
For example, German can read `ich hae` as `ich habe` and `sie hae` as
`sie hat`. Repeated word pairs carry more weight than a word you use
often elsewhere. If two endings fit, look for the other one in the bar.
Picking a swipe alternative keeps the sentence capital.

If you undo an autocorrection with Backspace, only the spelling you
restored gets credit, even at the start of a new sentence. Keys keeps
the counts on your device and includes them in Keys backups. It skips
passwords and fields that disable learning. Keys also checks words and
their context for strings that resemble secrets before learning them.
It filters older word histories on load and backup. When a correction
adds a space, Keys learns the two words in order. Accepting a dictionary
capital repeatedly keeps that capital in future corrections.

Tapping a Keys suggestion gives one keyboard tick when **Vibrate** is on.
One or two suggestions use the whole space between the two buttons.
Hold a typo to remove it from suggestions. A [Deleted toast](docs/layout.html#deleted)
confirms the change. Built-in words stay. Tap your spelling to keep it. Type `pizza`
and tap 🍕 to replace the word. After a space, tapping 🍕 keeps the word
and adds the emoji. `:pizza` still works.

Backspace into a word to see spelling fixes. If a key above Space joined
two words and nearby letters were mistyped, the bar can offer both words
together. Tap the suggestion to replace the typo.

In English, typing `Its` at a sentence start puts `It's` in the middle,
even with older counts for `Its`. After a word that suggests possession,
`its` comes first. Both stay one tap away. Space keeps `it` as typed.

Keys offers `your/you're`, `their/there/they're`, `whose/who's` and `I'd/ID`
together. The previous word and repeated choices help pick the middle
suggestion. Shorter words like `you` leave room for a learned completion.
Straight and curly apostrophes count as the same spelling. Keys keeps
the mark you typed. After a suggestion adds a space, finish typing a
contraction and Keys joins the suffix to the word.

With Autocorrect on, Space adds missing apostrophes in `youre` and `dont`.
It also accepts `It's` and `Let's` at a sentence start. In uncertain cases
the middle suggestion takes a tap. Space keeps the spelling you typed,
including the Polish abbreviation `itd.`. Tap the literal spelling to
keep it for this edit. With Autocorrect off, Space always keeps your text.
Backspace immediately after Space or the mark that ended the word undoes
the correction. Words in capitals keep their letters. An English word
in the dictionary keeps its letters even if a similar word or a split
is much more common. You can still tap an alternative.

English favors a close spelling over a guessed hyphen when the
hyphenated word is missing from both the dictionary and your learned
words. If you miss a letter, look for the longer word in the bar,
even when another keyboard recognizes what you typed.

Keys hides ordinary word suggestions in fields that disable them.
Turning off Autocorrect also turns off automatic Japanese conversion
on Space. You can still convert words on the Japanese keyboard.

The face key opens the [emoji picker](docs/layout.html#emoji). Its tabs
take the place of suggestions between Paste and Settings, leaving room for
four rows at the default height. Tap 😀 for faces, 👍 for hands or
`(˶ᵔ ᵕ ᵔ˶)` for your text faces. Pick [text faces](docs/faces.html) in
your phone browser. Try [Hearts](docs/faces.html#hearts) for
`(っ˶˃ ᵕ ˂˶)っ♡`. Tap **Use in Keys**; if your browser asks whether to open
Keys, allow it. Confirm **Save**. Your picks appear in tap order under
`(˶ᵔ ᵕ ᵔ˶)` in the [keyboard](docs/layout.html#kaomoji). Tap a face to type
it. Tap ABC in the smiley key's spot to return to letters. The comma, space,
period and Enter stay in place. Backspace on the typing keyboard immediately
afterwards removes the face and its added spaces.
The translation strip stays in place while you pick an emoji. Tap the text
field or elsewhere in the app to return to typing.
Swipe the face panel away to return to the keys: in any direction from its
top or bottom bars, sideways over the faces, or down when the grid is at the top.

The page remembers picks in that browser. Saving replaces the previous web
selection, keeping faces added separately from the clipboard. No selection
goes to a server. The page hands
the selection directly to Keys on Android. A link alone cannot save or clear it.

The optional [face picker host](scripts/faces/) is a separate Rust service
on the Mac. It waits for requests on loopback port 8819 behind the private
proxy. It has no polling timer. Build it on an idle Mac with
`cargo build --release --locked --manifest-path scripts/faces/Cargo.toml`.
On the serving Mac, run `scripts/faces/install.sh /path/to/keys-faces`
with the signed executable. This also refreshes the picker page and JSON
in the dedicated static directory. Keep only web assets in that directory.

Private browser searches use the phone's translator. The preview is
read-only there, with no saved translations, learning, AI or Mac requests.
Passwords and secret-looking text get no preview. Punctuation is grey.

Ask keeps the word and its reading above the conversation. Questions
appear in blue. The start of each answer stays in view as it arrives.
Scroll up for earlier turns, or use the book to continue in ccez-llm.

Tap a preview or review word to see its meaning. The controls
stay put while the meaning updates. Scroll longer definitions. Hold a preview
word for speech and a Japanese or Chinese reading above your thumb. Keys
speaks the word automatically when the phone is quiet. During playback
or a call, tap the peach speaker to hear it. A short flick or a longer
swipe in either direction closes the card.

On [Japanese cards](docs/layout.html#word-japanese), furigana match the
kanji underneath in alternating pink and blue, just like Launcher.
In 首相, しゅ goes with 首 and しょう with 相. A shared reading like きょう
stays over both characters in 今日. Kana in the word stay white.

On [a word card](docs/layout.html#word-cards), tap 🌱 for Learning or 🧠 for
Known. Tap the selected status again to clear it. Tap the magnifying glass
or hold the heading to inspect the word.
Choose a Chinese character for its reading, meaning, radical and parts.
Tap the large character to replay its strokes where available. Follow
parts down and use the arrow to go back. Korean syllables show their
jamo. In both languages hold the speaker to hear the selection.

In [Hindi Inspect](docs/layout.html#inspect-hindi), slide across the word
to see its parts. In किताब, tap कि to hear it or hold to see *ki*.
Tap क or ◌ि separately to hear each one. Hold ◌ि and lift to compare
**कि**ताब and **की**मत. Tap either example to hear the whole word.
Touch the word above to return to its parts.
On a single letter like ब, hold the letter itself to compare ब and व.
Only parts with a close match open a comparison. A final consonant plays
with the preceding vowel, so tapping ब in किताब plays ताब.
Comparisons use the phone's offline voice when ready so you can switch
quickly between the sounds. During other playback only the speaker plays.
The speaker reads the word once with an approximate left-to-right
highlight. Slide between letters to select them. Swipe past either end
of the word or across the tiles to return to the translation.

The [Arabic word card](docs/layout.html#word-arabic) shows the plain
word. English meanings and [translations of Arabic](docs/layout.html#arabic-preview)
line up on the right and read left to right.
Inspect keeps the word joined and shows tashkeel when available from
the original text or the sentence lookup. Tap a letter to hear its sound
when the phone is quiet. Slide across the word silently to see how each
letter joins. Hamza stays visible on both screens.
Hold a letter, a form or a mark to see its Arabic name above the word
until you lift your finger. Tap a mark for its sound. In سُؤَال, for
example, tap ◌َ for *a* or hold it for فَتْحَة.
For a long word, keep your thumb near an edge to scroll.
Swipe past either end of the word or across the forms to return to the
meaning. Swipe again to close the card, or tap outside to close both at once.
On either screen the speaker reads the whole word. In Inspect the
highlight follows the voice from right to left, then clears. Timing is
approximate. Tap a letter again to bring back its forms.
Copy keeps the original spelling. Letter forms and marks work offline.

In **Settings → Preview**, **One language** is on by default. The first
visible language in your learning order gets the whole line, even for short
sentences and words you already know. Drag sideways to scroll. Swipe up or
down to change languages for this sentence. If you're already typing in
the first language or its translation is missing or repeats the original,
Keys leaves the translation line clear.

Turn off **One language** to let Keys look for a language with unfamiliar
words and show more translations side by side. **Dim known** is separate
and off by default. Learning words stay underlined. English stays available
for typing and meanings and is skipped in previews.

Open **Keys** or go to **Settings → About → Updates** on the keyboard.
Tap [**Check for updates**](docs/layout.html#keys-update) to check GitHub
immediately, even when automatic updates are off. Tap **Install** to get
the new version. Android may ask you to allow installs from Keys. The
keyboard checks the package, version, checksum and signing key before
installing with the keyboard closed. Store builds use their store for updates.

A tap alone never saves a word. Learning and Known send the same selection
and the word and meaning you saw. This lets Words distinguish *je me sens*
from *le sens*. A changed meaning cancels the save. Keys keeps pending
changes until Words accepts or rejects them, retrying on sync. The book opens the local
dictionary separately.

On Mac, select a word or short phrase, right-click and choose **Services →
Add to Learning**. Keys sends just your selection (up to six words) to
Words as one entry. When a saved phrase
has no custom, dictionary or cached meaning, Keys asks DeepSeek Flash
through Command Code via the configured words server. Apple translates
locally if that fails. Keys [keeps the result](docs/mac.md#add-word-to-learning)
for future reviews. If the language is unclear, pick one from the menu.
If the app hides Services, copy the selection and choose **Add Copied
Word to Learning** in Keys Translate.

To type or paste a word or phrase, choose
[**Add Word to Learning…**](docs/layout.html#mac-add-word) in the Keys
Translate menu bar. Keys detects the language on your Mac. Choose another
language to override the suggestion, then press Return to save.

On Android, select one word and choose **Add to Learning** in the selection
menu or Share. Pick a language to save it. On both platforms, only saved
entries enter word sync.

See the [keyboard layout](docs/layout.html#preview) and [project notes](PLAN.md).

- `core/`: Rust (autocorrect, suggestions, layouts, settings, log), to
  Kotlin through UniFFI. `cargo test -p ccez-keys-core --release`.
  From `core/`, run `BENCH_LANGS=en,fr,de,es cargo test --release --test bench -- --ignored --nocapture --test-threads=1`
  to measure ordinary typos, distant taps and pairs of mistakes separately.
- `android/` contains the Kotlin keyboard and a private process for Cohere.
  Gradle builds the pinned [transcribe.cpp](https://github.com/anomalyco/transcribe.cpp)
  CPU backend with NDK 28.2.13676358 and CMake 3.22.1. The first build
  fetches its source. Model weights stay out of the APK and backups.
- `data/` holds word lists, layouts and faces. `keys-words --english` builds
  the [English dictionary](docs/english.md) from spelling lists and uses
  wordfreq for ranking. `keys-words` builds the other languages.
  `keys-joined` adds words written with a hyphen or an apostrophe.
- `cli/`: `keys` (the keyboard from the Mac, over adb), `keys-words`,
  `keys-next` and `keys-joined`.

    NO_INSTALL=1 scripts/build.sh     # signed APK for emulator checks
    scripts/release.sh                # publish the keyboard and start desktop builds
    cargo run -p ccez-keys-cli --bin keys -- status | get [key] | set <key> <value> | schema | log
    keys sync                   # vocabulary and reviews, route and incoming counts
    keys clip put <text|-> | now | ls | get <id> | rm <id> | clear   # the phone's clipboard
    keys key add <name> | ls | rm <name> | test [<name>]   # API keys, once, everywhere (below)
    keys mac status | add <word> [--lang fr] [--dry-run] | log | update | restart   # Keys Translate on this Mac
    keys mac schema | get [key] | set <key> <value>        # its settings

Download the APK from GitHub as soon as the script prints `Android released`.
On a Mac, the script starts signing and uploading Keys Translate in the
background and prints the log path. To retry just that upload, run
`scripts/release-mac.sh <tag>` on the signing Mac. It builds the tagged
source even if you have since changed the checkout. GitHub builds the
Windows and Linux downloads separately.

Paired keyboards use [Connect](docs/connect.md) for word statuses and review
schedules. Clear `words.server` to keep both local.

`keys clip` sets and clears the phone's clipboard through the keyboard with
the keyboard closed (only adb can call it). While the phone is locked
Android takes the write but hides the clipboard from everyone, so `now`
says so and `put` can't read itself back. `ccez-clip`'s `clip --on phone`
uses it.

## Keys, once (owner, 2026-11-16)

ccez-keys keeps the owner's API keys by name ("Keys should store more than
just deepseek key"). Copy a key, then on z run `keys key add <name>`:

    keys key add deepseek   # z's keychain (ccez-words serves it to the Mac and tailnet
                            # apps), the phone, and DEEPSEEK_API_KEY on ccez-keeps,
                            # art-website and ccez-llm's web build
    keys key add gemini     # z's keychain and art-website's GEMINI_API_KEY (the
                            # writing helper)
    keys key add github     # z's keychain and the phone: the token the phone apps
                            # update themselves with (below)
    keys key add commandcode  # z's keychain: ccez-words sends chat to the Command Code
                            # plan first, and to the DeepSeek key when it can't
    keys key add <other>    # z's keychain and the phone, which lends it by name
                            # (docs/keyring.md; Settings → AI lists each key)

It checks the key looks right for its name (DeepSeek's `sk-…`, Gemini's
`AQ.…` or `AIza…`, GitHub's fine-grained `github_pat_…`), stores it in z's login keychain (service `uk.ccez.ai`,
account the name), puts it everywhere that name is used (the table in
`cli/src/keystore.rs`) and redeploys the Pages sites that use it (an empty
commit on main). No key on the clipboard: it asks with a hidden prompt. It
never prints the key or puts it on a command line.

- `keys key ls`: each name, where it's placed, when it was set. Never values.
- `keys key rm <name>`: off every place, after a y/N.
- `keys key test [<name>]`: one tiny real call per key (DeepSeek through
  ccez-words with z's balance, and from the phone; Gemini 4 Hydrogen from z,
  where a 429 means Google's free limit is used up; GitHub's reads each
  app's latest release; Command Code's fails if DeepSeek had to answer), and the Cloudflare secrets checked.
- `keys ai-key [--test]` still works: it's `keys key add|test deepseek`.

Models holds the phone’s DeepSeek Flash and Pro IDs. Keys forwards the
names from the regular vocabulary sync, keeps the active pair in memory
and includes them in [authorized replies](docs/keyring.md). Older and
standalone installations retain their last validated sync snapshot. Custom
endpoints and explicit models keep their settings. The phone's key test
uses the same model as the keyboard. The Mac test sends the stable
Flash alias through Words.

### The apps' updates (owner, 2026-11-18)

The owner's phone apps whose repos are private (ccez-tube, ccez-calc,
ccez-gallery, ccez-home, ccez-recorder, ccez-translate, ccez-radio and ccez-camera) update themselves
from their GitHub releases with one token, kept here as `github` and lent
to each app by the keyring, instead of a copy in each ("I don't have to
store github tokens redundantly"). Make it once on GitHub: a fine-grained
token, Repository access those eight repos, Repository
permissions → Contents: Read-only, nothing else. Copy it, then on z:

    keys key add github     # then `keys key test github` reads each app's release

Each app asks for it when it checks for an update and keeps it in memory
only; the copy an older build kept is removed once ccez-keys answers. An
app not yet allowed shows ccez-keys' Allow screen once when opened.
`keys keyring allow <package>` allows one from z instead. A public repo
(ccez-keys, ccez-launcher, ccez-clock, ccez-keeps, ccez-whisper) needs no
token.

The phone: the one adb sees; the same phone over USB and wireless
debugging is picked by itself, USB first. When adb sees none, `keys` looks
for a paired phone on the Wi-Fi itself (Bonjour) and connects adb to it. `scripts/key-test.sh` runs it
all against stand-ins with fake keys.

## Host tools

Run `scripts/tools --help` for the Rust data generators, device helpers and
offline checks. Their separate Cargo workspace keeps their dependencies out
of the apps and the shipping CLI. Run `cargo test --locked --manifest-path
scripts/Cargo.toml` for offline tests with a simulated adb interface.

- `scripts/tools card-furigana ../ccez-launcher/app/src/main/assets/letter-readings.tsv.gz`
  builds the Japanese reading index. Append an output file to compare a
  new index without replacing the shipped one.
- `scripts/tools inspect-data CACHE_DIR` fetches the pinned Chinese data
  with curl, checks each SHA-256 and builds the character and stroke pages.
  Append an output directory to stage the pages separately.
- `scripts/tools desktop-models OUT_DIR [LANG ...]` downloads complete
  Firefox translation models with matching vocabularies and writes
  `SHA256SUMS`. See [CREDITS.md](CREDITS.md) for source and licence details.
- With `KEYS_SERIAL` set to the test emulator and its test field focused,
  `scripts/tools type "deja "` taps the visible layout. Use ⌫ for Backspace,
  ⏎ for Enter and ‖ for a pause. The performance fixture uses
  `scripts/tools phone-type` with QWERTY coordinates.
