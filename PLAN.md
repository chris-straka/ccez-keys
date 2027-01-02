# English spelling and alternatives, 2027-01-01

- Prefer a confident single word to a guessed hyphen. Keep listed and
  learned compounds eligible.
- When English will correct a word that another language recognizes,
  still compare alternatives. For five or more letters, keep a likely
  missing letter in reach without displacing a prefix or punctuation fix.
- Measure distant taps and pairs of errors separately with sentence
  context. Count how often a wrong change leaves the target in the bar.

# Android spelling, learning and undo, 2027-01-01

- Preserve English dictionary words, possessives and apostrophe styles.
  Keep the sentence-start contraction preference. Offer ambiguous forms
  on a tap and respect repeated choices in context.
- Weigh complete spellings against short prefixes and stray taps. Keep
  competing endings visible. Check other languages before changing case.
- Keep capitalized words distinct from deliberate lowercase overrides.
  Learn a split in sequence and count a resumed pair once.
- Recheck clipped editor text and the caret before correcting. Respect
  suggestion and autocorrect settings, preserve quotes after picks and
  keep the capital and language of the final swipe choice.

# Android corrections on Space, 2027-01-01

- Keep separate costs for matching a prefix and the entire word. Prefer
  a missing letter, swap or doubled tap when it explains the input.
  Consider competing endings and keep uncertain corrections tappable.
- Use the previous word for close repairs in the active language. Preserve
  repeated choices, explicit marks and undo. Require evidence for a split
  even when two single words tie.
- Share key geometry between correction and the typo benchmark. Include
  short words, first-letter slips and extra taps. Count the slots left
  after the literal input and the proposed correction are placed.

# Android suggestions and word history, 2027-01-01

- Preserve accents in next-word context, including personal pairs and
  missing spaces. Keep the same ranking when the source rows change order.
  Treat older counts for ambiguous spellings as weak evidence.
- Preserve explicit marks on Space and remember a spelling restored with
  Backspace across sentence capitals. Keep dictionary capitals tappable.
- Check the cursor and original text before replacing words or applying
  a sentence fix. Keep punctuation in place. Learn the final swipe choice
  and distinguish letters with their own keys.
- Skip sensitive tokens on both sides of learned pairs. Filter older
  histories before indexing or exporting. Include pending learning in
  backups, retry failed saves and protect unreadable histories.

# Android corrections, 2027-01-01

- Backspace right after a mark takes back the correction it made and keeps
  the mark (`LOL? ` goes back to `LTL?`). After Space it works as before.
- Never change the letters of a word in capitals. Accents, hyphens and
  apostrophes still go in (`DONT`, `FRANCAIS`). Other words stay in the bar.

# Android personal suggestions, 2026-12-31

- Rank completions by repeated word pairs, then by personal word counts
  in that language. Use the dictionary rank for unfamiliar words and ties.
  Reuse the saved counts and keep sentence starts separate.
- Use personal choices to break ties between equally close corrections.
  Count a Space correction once the undo window closes. On undo, learn
  only the spelling the typist restored.

# Android English suggestions, 2027-01-01

- Keep ambiguous words on Space. Offer the contraction for a tap.
  Preserve Polish `itd.` even before the dictionary loads.
- Keep learned spellings in predictions. Reserve a side slot for ranked
  completions of short words. Match apostrophes across keyboard styles.
- Keep the literal spelling tappable during the current edit. Refresh
  in-progress suggestions when Autocorrect changes.
- Offer `your/you're`, `their/there/they're` and `whose/who's` together.
  Use context to pick the middle suggestion. Keep the typed word on Space.
- Use context for missing apostrophes in real words, including `ill`,
  `lets`, `were` and `well`. Keep `you`, `they`, `let` and `who` intact.
- Keep learned misspellings like `youre` out of the English suggestions.

# Android English suggestions, 2026-12-31

- Keep `dont` out of English predictions, including old learned counts.
  Keep it in French. Offer `I'd` and `ID` together.
- Favor `it's` at sentence starts even with old counts for `Its`. Use
  the previous word, repeated pairs and the built-in next-word list
  to recognize possessives. Offer both spellings and leave `it` alone.
- Generate the [English dictionary](docs/english.md) from ESDB and
  chat abbreviations. Use wordfreq for ranking only. Keep rare words
  in exact lookup and recognize regular plurals of listed and learned words.

# Android translation preview, 2026-12-31

- Default to **One language**. Show the first visible preview language
  even for a fully known sentence. No automatic switch or second translation.
  A vertical swipe still switches for that sentence. Turning it off restores
  the previous multilingual preview.
- Default **Dim known** to off. Show the tapped word's current status as
  soon as the card loads or a change saves, including while sync is pending.
  Keep distinct occurrences separate. Refresh the line after vocabulary sync.

# Android contact suggestions

- Give one keyboard tick on a suggestion tap when Vibrate is enabled.
  Passive suggestions stay silent. Keep provider-owned taps with Android.
- Keep one optional phone number and mailing address encrypted in the
  app’s no-backup directory. Provision over the existing shell control.
  No contact permission, vault access, personal data in builds or readback.
- Complete a matching prefix in the email suggestion row. Offer the
  street and full address separately and recognize postal codes. Recheck
  the editor and prefix on tap. Keep personal completions out of learning,
  backups, sync, translation and AI tips.
- On explicit phone and postal fields keep Android Autofill available
  before a local match. Skip private and locked inputs.

# Android email suggestions

- In the existing row, complete sender addresses from the paired Mac.
  Match without regard to case across dots, underscores, plus signs and @.
  Keep it local. Skip private fields and leave surrounding text untouched.

# DeepSeek defaults

Forward the two validated direct IDs from the regular Words sync to signed
Models. Only seed an empty cache at startup. Use the returned Flash ID for
direct default keyboard requests and the approved Words selection relay.
Keep the previous sync cache as a standalone fallback. Preserve the
signed receipt, explicit model choices and custom endpoints. Include the
Flash and Pro IDs only in successful DeepSeek key replies.

# Learning in context

When linked, wait for an explicit tap to ask Words for a meaning. Send the exact
spelling, enclosing sentence and position of the tap. For long sentences,
keep up to 360 characters around the selection and adjust its position.
Use the Words entry, meaning and status. Save the same occurrence and
displayed pair. Discard conflicts and retry interrupted saves until acknowledged,
separately from ordinary sync. Keep taps out of the save queue.
Raw drafts and private fields stay out. After a retryable service failure,
use the Words Android adapter once per explicit tap. Only the signed Words
provider can request the fixed DeepSeek selection prompt through a keyring
grant. No raw key access. Never use a local model or dictionary hint as a save
guard. Reconcile direct answers with Words before replay, preserving the pair
and time. Drop a conflicting edit and invalidate the rejected reading.
Open Words packs read-only and observe changes before requesting a missing
pack. Keep existing offline files unless an attached, fully usable shared
pack matches byte for byte. Build missing typing indexes from the pack
when it has enough readings. Keep converters, Japanese pitch and IPAdic
local. Preserve standalone installs.
For a selection shared without context, send just the selection.

# Launcher review storage, 2026-12-29

- Home sends edits only against the Words revision they were made on.
  Routine sync sends grades separately. Explicit saves and meaning
  retirements go to /deck/edit with stable IDs and explicit removals.
  Unlinked drafts and conflicting edits stay in local recovery storage.
  Saving the full set checks that the original cards still match.

- Each saved example supplies one answer. An older example without a
  focus uses the first saved label. Multiple senses use a sentence
  prompt when the source language differs from the English answer.

- The shared core maps existing offline sense IDs to Words IDs. Launcher
  exchanges saved cards and newer secondary schedules with Words. The
  keyboard keeps its existing headword review protocol.

# Mac Learning phrases

- Prefer custom and dictionary meanings for the whole saved phrase.
  Reuse permanent translations by phrase and language pair. For misses,
  use DeepSeek Flash through Command Code via ccez-words, with Apple
  on the Mac as fallback. Keep contextual card meanings in memory only.
- Send only saved Learning phrases, never a surrounding sentence or
  unsaved selection. See [Mac Learning](docs/mac.md#add-word-to-learning).

# Android preview line and word cards, 2026-12-28

- No furigana or pinyin in the line, review words included. The word is
  plain and centered. Tap it: the card has the reading.
- Japanese review and preview cards match Launcher's pink and blue
  furigana to the kanji below. Skip plain kana when alternating colors.
  Split adjacent kanji only on an exact offline spelling and reading
  match. Otherwise keep the core's groups.

# Android updates and reviews, 2026-12-22

- In the GitHub build, open Updates from keyboard Settings or check
  directly in Keys. Show the new version before a manual install.
- Keep English out of Android's automatic translation previews, including
  swipes and fallback languages. Preserve the typing layout and glosses.
- Extra practice skips words graded since local midnight. FSRS due steps
  take priority, including repeats. On Android 14 and later, Tube can
  signal a completed review upload. Keys verifies the sender, syncs through
  its own connection and replaces a stale review in place.

# Android dictation, 2026-12-29

- Open the chats of our own apps on the microphone (owner, 2027-01-01: "I
  think it should open up the microphone thing for it"). The field asks with
  `uk.ccez.keys.listen`, only from a `uk.ccez.` package, and ✓ sends there.
- Use icons for actions throughout dictation and word editing. Give
  each icon an accessible name. Keep the mic state and suggestions readable.
- Start tapped dictation at keyboard height, including the suggestion
  row and any learning strip. Grow upward as the text wraps. Stop at
  72% of the available height or the original keyboard height if taller,
  then scroll the draft. Keep
  Cancel and Done at the bottom. Follow the latest words unless the
  reader scrolls back or selects a word. Keep the Tools mic in place
  during a long press so releasing it still ends the recording.
- Add no punctuation. The recognizer's marks are the only ones: a guessed
  period landed mid-sentence before a name (owner, 2027-01-01).
- Never lose a draft. An app resetting its field keeps the recording open
  but turns auto-send off. A field that goes away leaves the whole draft on
  the Clipboard page: what's on screen at once, then again with the last
  words. Updates wait for them. A reset after Done asks
  for another Done: the field may be a different one. Done takes the last sound still in the microphone. Hand
  recordings over on a reliable pipe, with a time limit, and reopen a
  speech service that Android closed.
- Auto-send is opt-in for empty, non-private text fields with an explicit
  Send action. Offer immediate sending or a three-second countdown
  after a complete phrase. Default to manual insertion.
  Cancel it on new speech, a word tap, a field change, an error or a
  manual action. A delayed final for speech already started at edit time
  must not arm either mode. A checkmark inserts without sending, except in a chat
  of our own that opened on the microphone. Never fall
  back to an Enter keystroke.
- Use the space bar's language and keep speech offline. The main mic
  prefers Cohere Transcribe 2 Nano word for word when enabled, supported
  and downloaded. Show provisional words while recording. Decode the
  full phrase at a pause or Done. Discard unconfirmed previews on an empty
  final result. Only completed phrases can arm auto-send. Never
  remove stumbles, rewrite or shorten (owner, 2027-01-01). `keys log` notes
  `dictation-shrank` with lengths when a later pass returns less text.
  Keep model names off the panel.
- Models owns Nano. Offer the existing read-only file on upgrade and wait
  for a verified receipt before retiring it. Resume an existing partial
  transfer before migrating. An enabled keyboard can request an unmetered
  download through Models. Keep the private downloader and decoder
  available to standalone installations and older apps. Never race them.
- When Cohere is unavailable at startup, try Android's on-device recognizer,
  then ccez-whisper. A failed Cohere decode retries the same recording
  with ccez-whisper. The Tools mic chooses ccez-whisper directly.
- Detect soft speech relative to ambient sound. Preserve the signal for
  the decoder. A whisper is a way of speaking and works independently
  of the Whisper app. Check both quiet speech and actual whispers.
- The level meter times phrases. It never decides what was said: someone
  resuming more quietly after a pause can stay under it. Hand every recorded
  byte to Models, whose Silero detector drops the silence. Check what followed
  the last phrase before an auto-send. If it holds words, insert without sending.
  Whisper and the private decoder invent words in silence, so they
  still get only phrases the meter heard.
- A pause never ends a sentence (2027-01-01). Read alone, "if my" and
  "voice is being" came back as "if my..." and "Voices being". Cohere now
  hears each phrase together with the ones before it and may revise them.
  Start afresh after 30 seconds of audio, a 20-second silence or a spoken
  correction, or when the phone would need over two seconds. Decide once per
  phrase: changing halfway repeated the words on screen (0.1.483). Edits stay.
  Read each finished phrase alone too, and use the joint words only when they
  hold everything: two languages in one pass can lose a whole sentence.
  `keys log` has `dictation-phrase` with lengths and timing, never words.
- Make whispers visible on the waveform before transcription starts.
  Use measured levels only, with a logarithmic display scale above room
  noise. Cover both 40 ms reads in each 80 ms bar. Keep silence flat
  and leave the audio and speech detection thresholds unchanged.
- Version history matters. 0.1.423 preferred Cohere. 0.1.425 and 0.1.427
  removed the decoder and deleted cached weights. Restoring it requires
  a fresh unmetered download on those installations.
- Tap for a draft. Keep listening through pauses until Done, with
  a visible mic state, elapsed time, input levels and Cancel. Keep
  the screen awake during dictation, including restarts and live edits.
  Restore the usual timeout when the mic stops or the panel closes. Keep
  the last nonempty Android partial when recognition times out or finds no match.
  Limit recording to ten minutes. A hold on the plain mic
  in Tools records until release. Holding the shared mic opens Settings.
- Offer a mic and keyboard beside word suggestions, even with no matches.
  Scroll long alternatives horizontally on one line. Keep both buttons fixed.
  Isolate the next utterance for the highlighted word. Preserve surrounding
  punctuation, discard cancelled and stale results, and resume listening.
  Keep signs and units in spoken amounts once, including when only the
  number was selected. Preserve decimal separators.
  Never append or auto-send the correction.
- Keep word edits anchored if a revised transcript drops a filler or
  adds words before the edit. Preserve following words and punctuation.
  Briefly highlight a replacement and tick once when it lands. Use the
  keyboard vibration preference and keep passive updates silent.
- Keep Cancel stationary while a progress ring takes the place of Done.
  Discard interrupted holds. Retry the chosen mic, keeping a held
  recording manual even on a tap retry.
- Tap a draft word to correct it before Done. Keep listening, protect
  edits from recognition revisions, and keep typed replacements out of
  the editor until Done. Selecting a provisional word holds it for editing.
  Dismissing the choices or finishing without a change restores the latest
  recognition result. Treat a decimal number as one target.
  Keep the original Android partial-result
  request and use available alternatives without requesting extra guesses.
  A tap on the Tools mic uses Whisper, transcribing at pauses
  without interrupting recording.
- On a cursor tap in the inserted phrase, prefer speech alternatives
  for that word when available. Dictating over a selection replaces it
  in place. Keep recognition alternatives in memory only for this field.
  Respect adjacent spaces and punctuation on insertion. Move punctuation
  typed next ahead of a space Keys added.
- Ignore silence and discard pending speech when the field changes.

# Android review while typing, 2026-12-21

- Show due words first. When none are due, cycle through the other
  Learning words in shuffled rounds. A new review takes priority on the
  next pick. Showing or swiping a word leaves its schedule alone.
- Swiping the only due word gives another Learning word one turn.
  Opening a new field still gives due words priority.
- Show the review immediately. Prefer dictionary meanings, then saved
  translations. Fill missing meanings in place and keep up to 512
  translated definitions in the app cache, separate from typed text.
- Keep the review word in the preview line until a translation or correction
  is ready. Partial input and backspacing keep the same word. Clearing
  the field reveals it again. A swipe or grade advances the review.
- Keep reviews out of password, no-learning, numeric and raw input fields
  and suppress them for secret-looking text. A hidden word is never graded
  or skipped just because a translation arrived.

# Android emoji picker, 2026-12-21

- Keep the keyboard window, learning strip and bottom row fixed while
  switching between letters and emoji. The same canvas draws the bottom
  keys in both modes.
- A tap back in the app closes the picker, even if the cursor stays put.
  Picking an emoji or changing tabs keeps it open.

# Android suggestion row, 2026-12-20

- Tap Paste on the left for the current copy. Hold it to open or close
  clipboard history. On the right, tap the mic with a small gear for
  dictation or hold it for Settings. Keep the same 44 dp target in the
  emoji picker. A plain gear closes Settings or opens them when the mic
  is off or the field is a password.
- While the emoji picker is open, space the three equal-width tabs evenly
  between the two buttons, with Hands centered on the keyboard.
  A held face and Remove use the same space. The grid fits
  four full rows at the default keyboard height. Keep the tabs inside
  the panel when Ask takes the suggestion row.
- Keep the typing keyboard's bottom row in the emoji picker. ABC replaces
  the smiley. Keep ?123, punctuation, Space and Enter in their usual places
  and omit Backspace.
- Backspacing into committed text asks for whole-word fixes. When a key
  above Space separates two mistyped words, offer a likely pair from the
  local next-word list. Leave uncertain replacements for a tap.
- A hold can remove a learned spelling or a typo. Protect words in loaded
  dictionaries and the current language’s built-in predictions, including
  restoring blocked entries when their lists load. Confirm a deletion with
  “Deleted” inside the keyboard so Android can't suppress the toast.

# Android suggestions and faces, 2026-12-18

- Hold a typo once to remove it. Tapping the spelling as typed keeps
  it. Collapse empty cells, use equal halves for two choices, and fit long
  spellings on up to two lines.
- Offer 🍕 for `pizza` directly. Tapping it replaces the composing word;
  after a space it adds the emoji instead. The phone matches whole words
  locally. A colon still searches by prefix.
- The two emoji tabs are faces and hands. Put celebrations with faces.
  No Recent tab or automatic rearrangement. Display complete rows and skip
  emoji that the phone would render as separate pieces.
- Choose text faces on the web only (`docs/faces.html`). No gallery,
  sparkle or checkmark in the keyboard. Only picked faces and the owner's
  own additions appear in its text tab. Keep the tab visible even when empty.
  Hand off with a plain `ccezkeys://` link so Firefox as well as Chrome opens
  Keys. Swiping cancels the face panel: any direction from its bars, sideways
  on the grid, or downward on the grid at its top. Up and down on a scrolled
  grid stay for scrolling.
- Pair `ﾉ*:･ﾟ✧` with eight of the soft-cheek expressions. The Hearts tab
  has twelve faces sending `♡`. Keep the flower face, simpler stars, wings
  and classics available. Preserve spaces and punctuation.
  The browser remembers the picks and sends the selection to
  Android for confirmation. Only a tap on Save or Clear changes the list.
- During ordinary composition, read the two sides of the cursor in one
  call when supported. A selection report that already confirms the end
  of the composing word needs no extra call. `typing-taps` counts
  overlapping presses, cancellations and presses delivered at least
  32 ms late. `dx_pct_by_side` separates horizontal offsets for the left
  and right halves (0 and 1, positive to the right, at least five taps
  per half). Only field totals for at least 20 taps, with no key names.
  These counts cover events that reach Keys. They can't see a tap the
  touchscreen never registered.

# Android keyboard, 2026-12-17

- Paste reads the system clipboard on tap. Keep copied text and screenshots inside history.
  Sentence starts have their own next-word counts in each language.
- The definition scrolls inside the card. Its actions keep their positions
  when an answer arrives, including when it adds a dictionary button.
  The magnifying glass opens Inspect. 🌱 and 🧠 mark Learning and Known,
  as on the Mac. Arabic cards and English previews of Arabic align right.
  Punctuation uses the same grey as known words.
- Ordinary Android previews prefer the signed Models app on this device.
  It shares language downloads. A standalone keyboard can still translate
  locally. Private previews always stay inside Keys and may need a local model.
- Browser fields marked for no learning can show a read-only translation
  on the phone. Skip translation caches, voice warmup, AI, Mac translation,
  review and learning. Passwords and secret-looking text still get no line.

# Android corrections, 2026-12-17

- Tap a word for close spellings in the active dictionary. Edits near the
  cursor rank higher, even when both spellings are valid. For example, tap
  inside « poison » to pick « poisson ». Only that word changes, and the
  lookup stays on the device.

# Android word cards, 2026-12-17

- The word card and Inspect share the keyboard space. Tap Inspect or hold
  the heading for Chinese, Korean, Arabic and Hindi. Inspect follows the
  spelling on the line. Vocabulary status still follows the dictionary form.
- Preview taps, holds and review cards speak once on a quiet phone. Check
  for playback again when the paired or Android voice is ready. Only a
  speaker button overrides playback. Skipped words never queue.
- Hanzi tables are built by `scripts/tools inspect-data`. Other scripts split
  on the device. No lookup sends typed text to another service.
- Hindi keeps each consonant group and its signs together on the word.
  Tap for audio, slide silently, hold for a reading. Tap the parts below
  separately. Hold a part and lift to compare similar sounds in that row.
  For कि and की, show and speak किताब and कीमत with the first syllable
  highlighted. Keep the current sound first.
  Touching the word returns to its parts. Use the same gestures as Arabic
  for playback and swiping back, with Hindi highlights moving left to right.
- Arabic shows the plain word on the card and keeps the marks on the
  joined word in Inspect. Tashkeel comes back with the meaning for that
  sentence. Check the letters and existing marks before using it in
  Inspect and speech. Keep the original for copying and vocabulary.
  The speaker reads the whole word. Hold a letter or one of its forms
  for its Arabic name. Each mark has its own button. Tap for the sound
  or hold for the name. Names appear above the word only while held.
  Keep the bottom of Inspect free of instructions and transliterations.
- Tap a letter to hear it with its marks when the phone is quiet.
  Holds and slides stay silent. The speaker clears the selection and
  reads the word once. Follow the right-to-left spelling with an
  approximate highlight from playback start to finish. A new touch
  takes over immediately. Keep hamza and vowel marks with their letter.
- In Arabic and Hindi Inspect, finish a slide on the word to select a
  letter. Swipe past either end or across the tiles to return to the card.
  Accept a short, quick horizontal flick as well as a longer swipe in either
  direction. The same gesture closes the card. Tapping outside closes both.

# Android preview, 2026-12-15

- Ask answers the question directly. The selected word and sentence give
  context and the reading stays on the device. The latest question stays
  above the answer until the reader scrolls. Reopening the same word
  starts a fresh conversation even if the previous one was still streaming.
- A vertical swipe tries each other language once in the chosen direction.
  Only a usable translation replaces the line and pins its language. If they
  all fail or repeat the input, the current line stays. Leaving the field or
  clearing the input still clears the preview.
- Hold a word to hear it. During a hold, Japanese and Chinese show the
  word and reading just above the thumb. The preview stays centered in
  its 44 dp row, even when languages with readings are offscreen.
- Tap for speech and the dictionary card, with the existing copy preference.
  A sideways drag reaches the other translations. Incoming results wait
  for the finger to lift.
- Japanese and Chinese fetch their dictionaries even as secondary languages.
  A katakana word such as クール also gets a hiragana reading, くーる.

# Owner note, 2026-12-11: "I typed better on my SwiftKey keyboard"

"Maybe the auto complete needs better work too." Measured first: the typo
benchmark (thumb slips) was already 85% fixed, so the gap was looked for
in what it doesn't make: 3,932 one-word pairs from Wikipedia's list of
common misspellings (fetched for the measurement, not kept in the repo),
typed on English with French and German loaded: 73.8% fixed, 344 changed
into another word. Now 79.3% fixed, 324 wrong; the typo benchmark and
`broke` (a right word changed) are where they were. What changed:

- A double letter typed once costs half an edit ("admited", "dificile",
  "komen", "partialy"): it lost to a neighbour slip before ("admired").
- A long word (8 letters and up) may be two whole slips away
  ("enviorment", "accomadation", "gouvernment"), only when no other word
  comes near (`FAR_CLEAR`).
- A letter over the space bar typed for the space (c v b n on QWERTY: the
  bottom row less its two left keys and its right one): "thisbis" → this
  is, "ivwas" → I was, "nousbavons" → nous avons. Put in when the second
  word is known to follow the first, else offered first in the bar; never
  in the languages that don't get a left-out space back.
- A rare word of the lists that is two very common words run together
  ("inthe", "tothe": the web writes them, so wordfreq counts them) is put
  right when the two are far likelier; "wherein", "thereby" stay.
- Tried and dropped: one vowel for another at 0.75 ("calculater"): +19
  misspellings, but 0.5-1 point off the thumb typos in each language.

Keys uses the position where the finger went down. `keys log` has a
`typing-taps` line per field (sums only, never which keys): taps, their
mean offset from the key's centre across and per row down (% of the key),
the share landing in a key's outer part, deletes, fixes, fixes taken back,
bar picks. A week of those says whether the keys should lean (thumbs
usually land low and toward the middle) and how often a fix is undone.
In the December 11 test, handling a key took 14-17 ms in apps that
answered slowly (two or three text reads per key) and 5 ms in the test field.

# Owner notes, 2026-12-10 (from ccez-keeps): done

- "No auto correct in other languages for ccez keys." (Français,
  "Donnezmoi" got nothing.) Done. Every list lacked the words written with
  a hyphen (wordfreq splits them): no donnez-moi, peut-être, après-midi,
  что-то, anak-anak in any language. `keys-joined` now counts them from
  Tatoeba into `data/joined/<lang>.txt` (calibrated to the lists' ranks),
  with the pieces each language joins to any word ("-moi", "l'", "dell'",
  "-нибудь"; not one it also writes unmarked, like Russian "по"). Two words
  typed as one are put right: donnezmoi → donnez-moi, dellacqua →
  dell'acqua, chamase → chama-se; a left-out space comes back where the
  second word is known to follow the first (jesuis → je suis), never in
  German, Dutch, the Nordic languages, Hungarian or Turkish; otherwise the
  two words are only offered (quilfait: "qu'il fait" first in the bar).
  `joined_bench`: with the marks left out, 0% fixed before, 75-98% now
  (fr 79%); with the space left out, 0% before, about 70% now. The typo
  benchmark barely moves (within 1 point; Ukrainian half-typed words 2
  points lower, joined words now among the completions); real words the lists lack
  (800 a language from Tatoeba) are split 0-2 times in 800.
- "No way to copy the words, and you can move onto the next word while
  still showing the old one." Done. The card has a copy button (a tick a
  moment after); hold the word to review to copy it; a strip word is
  still copied on tap. A card closes once its word leaves (a grade brings
  the next word to review, the line changes); one still loading doesn't
  open over a word gone. Checked on the emulator: "le faucon"'s card,
  copied, then a grade: "le marteau" with no card left over.
- "I think my keyboard might be sending too many DeepSeek requests."
  Measured on the emulator against a stand-in for DeepSeek (same delay),
  six messages typed with pauses, French and English: 27 requests before,
  13 after (strip wordings 18 → 8, corrections 9 → 5). What went: a rare
  word's line asked once per language (5 requests, now 1 for all), asks
  over a last word still being typed ("dem", "restau", "din"), asks while
  deleting, and a request asked again while the same was on its way (a
  redraw, a cursor move) or for the same sentence with a full stop added.
  A last word with no space after it waits 2.5 s instead of 1.2-1.5 s. A
  request sent is never thrown away now: its answer is kept for when the
  sentence comes back. Corrections, the strip's wordings, card glosses and
  Ask all stay.

# Owner note, 2026-12-01 (from ccez-keeps): emoji (superseded December 18)

"Not enough emojis on keyboard like no thumbs up. Idk what that plus
button does in the emoji menu." This reverses 2026-11-15's "just faces":
the panel has the faces tab, then 👍 hands, ❤️ hearts and symbols,
🐱 nature, 🍕 food, ⚽ things to do, 💡 objects (`data/faces.json`; kaomoji
still first in chat apps). The bare "+" is gone: while a face is copied
(one short line with a symbol in it, not a link, a word or a key) the tab
starts with "+ (ツ)", and a tap adds that face there. Checked on the
emulator (Android 16): the tabs render, 👍 types, a copied kaomoji shows
"+ …" and joins the tab, a copied "salut !" shows no "+".

# Owner notes, 2026-11-15 (from ccez-keeps)

- Kaomoji: ⌫ right after one deletes all of it; a tap on one buzzes; it
  gets a space on each side. Add your own and remove any.
- Faces panel: just faces (no 👍 ❤️ 🐱 🍕 ⚽ tabs; back since 2026-12-01), more of them (😵‍💫);
  `:pizza` in a field shows 🍕 in the suggestions; the clipboard row stays
  as it was when the panel opens; the ⏎ icon there is too small.
- Settings: First/Earlier/Later/Remove show under the language tapped
  (they were below the last row, off screen); buzz on every button there;
  long labels ("Telex (Tiếng Việt)") readable, not cut off.
- Dictation (and the other buttons) switched on in settings show in the bar
  at once.
- "dictation" typed in full offered "citation" as the correction: a known
  word is never corrected.
- Typing in front of a word ("dictatio|n") suggests from the whole word
  ("dictation"), and taking it lands after it with a space.
- The preview line's grade buttons: icons other than smiley faces.
- ccez-translate (the owner's own app, not Google's): ⏎ closes the
  keyboard, and its camera tab gets a lens: both fixed in that app (v0.1.37).
- AI key list in the keyboard: it is the keyring (ccez-keys holds the key
  for the owner's apps); the rows are the apps allowed to use it.

# Bug review, 2026-11-13: left for later

Nothing left (2026-12-04): the ⌥⏎ key tap has its own thread and run
loop, reading the switch, pause and front app from atomics; a screenshot
key still waits for the main thread to hide the screen words.

# Strip: which language leads (2026-11-13)

Owner, 2026-11-13: the line showed Hindi, then Chinese, for English typed
("Idk how it works", "Really iron out a good solution"). The strip kept a
position that walked on by itself (an all-known line moved to the next
language after 1.5 s; since 0.1.196 a translator echo moved it at once),
kept it for the rest of the sentence, and a new message starting with the
same letter counted as the same sentence. Now: worked out afresh on every
refresh, the first of the owner's languages whose line has a word not yet
known among the first four, else the first; a swipe pins a language for
that sentence only (sameSentenceAs, tested); the swipe needs 36 dp, not
16. `keys log` has a `strip-step` line per language tried (codes and
counts, never text). Checked on the emulator with the owner's settings
and statuses: both sentences stay on French.

# Review, 2026-11-12 (the code against what the owner has asked for)

Read-only, cut short; nothing here is checked on screen. Delete each as it ships.

Fixed (v0.1.192): what the phone sends to the AI (see Privacy below).

To fix:
- No per-app no-AI / no-learning setting (asked below, "No-AI /
  no-learning is a setting (per app)").
- Camera text: a tap shows "word · meaning", a hold sets Learning with no
  sync; no Known, no readings (`CameraActivity.kt:167-182`).
- `updates.self` is off and `updates.server` empty by default
  (`core/src/settings.rs:88-93`): a fresh or restored phone never updates.
- The language grid is fixed rows of five with "+" last
  (`ui/KeyboardUi.kt:889-915`): twenty languages leave "+" alone.
- Asked and unbuilt: hover reads a preview word aloud, pinyin tone
  numbers, searching the Add list, Arabic digits.

The owner's call:
- The Mac now keeps contextual meanings in memory only. Its old
  `meanings.json` cache is retired on launch.
- The Mac's ⌥⏎ swap puts a tap on every key-down, even switched off
  (`desktop/src/chatswap.rs:122`); docs/mac.md says "never a key tap".
- Phone and Mac cards differ (which form is bold, reading over or under,
  senses unasked on the Mac, underline against tint for Learning).
- Hold a strip word for Learning and glosses under suggestions were
  removed (1d9c117, 57d44ae) with no note from him.

# Phone: learning words on screen — removed (2026-11-11)

The phone overlay (one window per word over other apps, through an
accessibility service) was built and then removed at the owner's word
("remove the overlay thing on my android phone"): ccez-launcher shows the
words on the home screen instead. Its core half stays, because the
launcher uses it: `core/src/review.rs` (FSRS, synced through ccez-words'
`/review`), `core/src/gloss.rs`, `Engine::screen_words` and the
`learning.screen*` counts. The overlay code is in git history before
this note if it's ever wanted back.

# Owner notes, 2026-11-11 (desktop preview)

Work these off and delete each when it ships.

- Checked 2026-11-11: the preview's languages can't translate in parallel.
  Apple's translator does one at a time whatever asks: six languages took
  1.9 s sent at once to one helper, 1.9 s one by one, 3.6 s from six
  helpers. What helps is asking early and the session cache (both in).

# Owner notes, 2026-11-10 (from ccez-keeps)

Work these off and delete each when it ships.

Keyboard (phone):
- SwiftKey's key placement and spacing may be better: compare. Left for
  the owner (a layout change goes through docs/layout.html first).
  Ours, measured: keys 44 dp tall, 8 dp between rows, 5 dp between keys,
  3 dp at the sides, so a letter on a 360 dp wide screen is a 30 x 44 dp
  face in a 35 dp cell; bottom row ?123, ☺, comma, space (3.8 keys),
  period, enter; shift and delete look narrower than they touch.
  SwiftKey, as I know its default (not checked side by side: it can't
  run on the emulator): about the same row height but much thinner gaps
  (2-3 dp), so each key's face is bigger for the same keyboard; no face
  key in the bottom row (emoji on its own key or held on enter), so the
  space bar is wider; and it learns where each thumb lands, shifting the
  keys' touch areas. Worth trying, if the owner wants: gaps 5 → 3 dp
  and rows 8 → 4 dp with keys 48 dp tall (about the same height). A
  SwiftKey screenshot from the S24 would settle the rest.


# Plan

Owner's ask (2026-11-08): a language-learning keyboard for Android, mostly
Rust, with its own autocorrect, clipboard (ccez-clip), emoji and kaomoji
(tap to paste, smarter in TextNow / Google Messages), dictation, an AI
provider (Muse key), settings to hide buttons, every setting controllable
by agents, many languages switched with the space bar or detected, more
layouts later, no GIFs. The core of it: while typing, preview the text in
the languages being learned, with TTS, furigana and pinyin; glosses under
suggestions in languages where the word isn't known yet (ccez-words);
add words to Learning by holding; Muse teaching on screen while typing.

## Layout

`docs/layout.html` shows one screen at a time. Link directly to the
screen being reviewed, e.g. `docs/layout.html#inspect-arabic`.

## Architecture

- Android: Kotlin `InputMethodService`. Keys on one custom canvas view
  (a tap must draw in the same frame); panels (kaomoji, clipboard,
  settings, cards) in Compose. No Tauri or web view.
- `core/` Rust crate through UniFFI (same setup as ccez-tube's core:
  cargo-ndk, uniffi-bindgen from the .so, JNA): autocorrect (SymSpell-style
  edits weighted by key distance, word frequencies per language, the
  owner's own words), next-word, language detection (ccez-llm's
  `langid.rs` approach, ML Kit language-id as a second opinion), kaomoji
  ranking by app and message, settings store and schema, logs.
- Shared crate, extracted from ccez-tube `core/` (words.rs, dict.rs,
  vocab.rs, ask.rs, sense.rs + ccez-lexicon): dictionaries, Japanese and
  Chinese segmentation, furigana/pinyin/pitch, word statuses and
  ccez-words sync, one chat-completions client (DeepSeek
  `deepseek-flash` since 2026-11-16; address and model are settings). Own error type,
  UniFFI behind a feature. ccez-tube moves onto it too. Romaja and word
  parts get ported from Kotlin into it.
- Kotlin side for Android services: ML Kit Translate (live strip, offline,
  one translator at a time: two starting at once crash, see ccez-tube),
  TTS, Cohere Transcribe 2 Nano (private process), on-device SpeechRecognizer,
  ccez-whisper over AIDL (`uk.ccez.whisper.HEAR`), Gemini Nano through
  ML Kit GenAI (ccez-llm has it) as
  the private on-device AI.
- Clipboard: ccez-clip's `core/` through UniFFI (its PLAN already lists
  Android), history on the phone only (owner: no sync between machines).
- Agents: `keys` CLI on the Mac, like `clip`, with `--json`: settings,
  languages, buttons, words, logs, status. Reaches the phone over adb
  (USB or tailnet) through a provider only the shell user can call.
- Privacy: no strip, AI, learning or clipboard controls in password fields.
  Typed text never in logs. No-learning fields keep AI and learning off.
  Only searches and web text or address fields can show the local preview
  in this mode (2026-12-17). Nothing typed in an
  address, number, phone, date or no-suggestions line goes to the AI
  (the core's `ai_allowed`); text that looks like a key or a password
  gets no strip, no translation and no AI, as on the Mac (`looks_secret`);
  Ask opens only from a field the AI may hear.

## Stage 1 status (2026-11-08)

Done, checked on the S24: QWERTY with accents (hold a key) for en/fr/de/es,
autocorrect and suggestions (accents back: deja → déjà; j'ai; German
capitals and ß), backspace undoes a correction and trusts the word,
next words from own typing, double-space period, capitals, space-bar
swipe between languages, face panel (emoji and saved kaomoji),
settings panel (buttons, typing, size, languages, licences), clipboard
chip, `keys` CLI, log, haptics (keys, held-key choices, language switch,
undo) and short fades (bar, panels, held-key choices). Tests: core, 13.

Owner's first try (2026-11-08), fixed: hold delete takes whole words after
about a second; haptics through the vibrator (performHapticFeedback is
skipped when the phone's touch feedback is off); smaller shift/delete
icons and narrower faces (letters stay put); settings: whole cells tap,
switches redraw (they didn't, so taps re-sent the same value), Languages
as ccez-tube's numbered flag grid (tap: First/Earlier/Later/Remove; + to
add, names only in the Add list, 🔊 where the phone has an offline voice),
"Default language" as ccez-tube calls it, Licences as its own page. The
owner's ccez-tube order is the default learning order.

Not yet: the clipboard chip is untested on the phone; hold space for the
language list; self-update (like ccez-tube's); swipe typing (setting, off
by default); number row; searching the Add list (needs typing into the
keyboard's own field, which Ask Muse needs too).

## Stage 2 status (2026-11-08)

Checked on the S24: the strip shows the sentence in the first learning
language (ML Kit on the phone), furigana/pinyin from ccez-lang-core
(dictionaries download on first use from its public "dictionaries"
release, checked against SHA256SUMS), known words grey, learning words
underlined, tap a word for its card (Learning / Known), hold a word for
Learning, tap the flag for the next language, swipe the strip, hold the
flag to put the translation in, 🔊 reads it. Glosses under the bold
suggestion in two learning languages, skipping ones where it's known;
hold the suggestion to mark them Learning. Statuses and review progress sync through Connect on paired Android
keyboards. `keys sync` runs a round and reports the route and counts. A blank
`words.server` keeps them local. Unpaired clients use the direct server.

Known gaps: ML Kit's wording is literal ("free" → 無料); Muse should refine
the strip once typing pauses. ccez-tube's implicit "known" (heard in two
videos) stays in ccez-tube, so few words are grey yet.

## Built since (2026-11-08, checked on the S24)

- Muse: corrections while typing a learning language (ccez-llm's diff, Fix,
  kept in `keys mistakes` for ccez-learn), Ask typed on the keyboard
  itself (carry on in ccez-llm), the strip reworded by the AI on a pause,
  casual or polite per app (hold 🔊). Key: Settings → AI → Paste, or
  `keys key add deepseek`.
- Noticing the language typed (two words), language per app.
- Kaomoji offered in chat apps by the message's mood; clipboard history.
- Tap the mic for offline dictation. Swipe the suggestions and tap or hold
  the plain mic for ccez-whisper. Silence is never sent.
- Camera text (OCR, latest screenshot), Into message.
- Layouts: 16 Latin languages, Cyrillic (ru uk bg), Greek, Arabic,
  Persian, Hebrew, Armenian, Hindi, Thai, Korean (syllables), Japanese
  (romaji → kana → words), Chinese (pinyin → characters); draw a Japanese
  or Chinese character (hold ?123); swipe typing (off by default).
- Updates: `scripts/release.sh` → GitHub release → the keyboard installs it.

Not yet / ideas: searching the Add list; Arabic digits.
Declined (owner, 2026-11-08): weekly stats. Telex and Thai/Armenian lists: done.
Donate: only in a Play Store build (CCEZ_KEYS_STORE=1, CCEZ_KEYS_DONATE_URL).

## Order

1. Daily-usable keyboard: QWERTY, autocorrect + suggestions (en, fr),
   space-bar switching, button row, settings, `keys`, logs, release +
   update path like ccez-tube.
2. Learning strip: translation, readings, TTS, cards, ccez-words
   statuses, glosses under suggestions, hold to save.
3. Emoji, app-aware kaomoji, clipboard.
4. Dictation, Muse tips, automatic language switching.
5. More layouts (AZERTY, QWERTZ, Arabic, Hangul, Hindi; Japanese and
   Chinese input if the owner types them).
6. Later: send selected text to ccez-llm to annotate. Done 2026-11-09: a
   word to review in the strip when the keyboard opens on an empty field
   (learn/Review.kt, shared with the widget). Dropped (owner, 2026-11-09):
   ccez-tube's words of the week (Learning words are already tinted).

## Owner decisions (2026-11-08)

- Layout v2 approved in direction ("nice job"); the word card in the
  mockup is preferred over ccez-tube's current one.
- Swipe typing: a setting, off by default.
- Types in every language they learn. Today's SwiftKey (6-language limit):
  de, en, es, fr-CA on QWERTY; ja on Japanese QWERTY (romaji to
  kana/kanji); zh-Hans on full-key pinyin. Arabic is learned too.
- Muse reads what's typed everywhere except password fields.
- Ask Muse: start a chat about something just typed.
- Kaomoji first in chat apps: Messages, TextNow, Discord, Telegram,
  WeChat, WhatsApp, Messenger, Instagram, Facebook, Threads (a list
  editable with `keys`).
- Clipboard: Paste and history share the left end of the bar.
- Repo public.

- Corrections work like ccez-llm's correction mode (`src/lib/correction.ts`):
  a word diff of the sentence, dropped words crossed out, added ones green.
  Reuse its prompt.
- Language per app: yes (LINE opens in Japanese, WeChat in Chinese).
- Draw a character: Japanese and Chinese only, tucked away, no button.
- Typing without accents: yes (deja → déjà, uber → über, pinyin tone numbers).
- No-AI / no-learning is a setting (per app), not a one-tap toggle.
- Drills don't belong in ccez-llm: a separate app later (ccez-learn).
  The keyboard keeps a mistake log (accepted corrections) for it.
- The shared language crate can be public. ccez-tube's card stays as is.

- Formality: the strip's translation is casual or polite (tu/vous,
  du/Sie, だ/です); each app remembers its own, chat apps start casual,
  hold the flag to flip.
- Camera text (OCR) button: yes, on by default, removable. Reads the
  camera or the latest screenshot; words coloured by status. Owner uses
  Circle to Search today; this ties into their word lists.
- Kaomoji: the face key swaps the keys for a kaomoji panel of the same
  height (owner: don't crowd the message); ABC in the same spot swaps back.
- The owner may sell it (2026-11-08). See Selling.

## Selling (owner may monetize)

- Licence: MIT was picked when the repo went public; MIT lets anyone
  resell it. Owner to decide before outside contributions arrive.
- Owner-only parts must be optional: ccez-words on the tailnet, the
  update mirror, the owner's Muse key. A buyer needs word lists stored
  on the phone (and maybe a sync service), their own AI key or a paid
  proxy.
- Data licences allow selling with attribution: JMdict, CC-CEDICT,
  Wiktionary (kaikki), wordfreq, Kanjium are CC-BY-SA; ML Kit is free.
- Play Store: a keyboard that sends typed text to a server needs a clear
  privacy policy and an in-app disclosure; Android itself warns about
  keyboards collecting what you type.
- Anki: send saved words to AnkiDroid (its content-provider API, with
  the sentence you typed, reading, meaning, audio; ccez-lang's
  `src/core/anki.ts` has the card format), and read Anki's mature cards
  back as Known so the strip skips them (to verify: what AnkiDroid's API
  lets an app read).

## Owner notes (keeps, 2026-11-08), what came of them

- Star pushed the words left: it has a fixed place now.
- A full stop re-asked Muse: its answers are kept without end marks.
- Autocorrect sometimes left an obvious fix: the benchmark pass (core/tests/bench.rs)
  raised fixes from ~70% to 81-90%; watch for more.
- Clipboard layout: clips two to a row, screenshots on top. "A way to lay out
  words": asked the owner what they meant.
- Editing a word's end (swim → swimm): letters after a word go on with it.
- The four-square button was jarring: swipe the bar for the buttons.
- A long strip line couldn't be moved: dragging it sideways scrolls it
  (up and down change language, since 2026-11-12).
- Screenshots weren't in the clipboard: the panel shows the day's screenshots.
- Hungarian on an empty line: a new line is empty; a new sentence starts at
  the first language.

## Still open


## Future-proofing

- One settings schema in Rust: the settings screen, `keys` and Muse's
  tools are generated from it, so Muse in Ask can change settings too.
- Layouts, kaomoji packs and the chat-app list are data files: a new
  language is a new file, not code.
- Language packs (dictionaries, ML Kit models, word lists) download on
  first use; the APK stays small.
- AI provider per feature (Muse, DeepSeek, Gemini Nano on the phone).
- Core has no Android code, so a Mac input method could reuse it.
- Replay tests: typed strings per language through autocorrect and
  conversion, so a change can't quietly make typing worse.
- Settings and the personal dictionary back up to the Mac mini, so a new
  phone is set up in one step (done 2026-11-09: `keys backup` / `keys
  restore`, daily on the Mac mini).

## Bug review, 2026-11-13

Findings in docs/review-2026-11-13.md. Fixed that day: see the commits of 2026-11-13; everything else there is still open.

## Connect, 2026-12-12

See [Connect](docs/connect.md) for phone pairing, clipboard delivery and
the approved Android clients. ML Kit shows first, then Apple Translation
for ordinary sentences on a paired phone. The existing AI remains for
polite rewrites and unusual words. Unpaired installs keep the old path.
Only deliberate clipboard sends enter the phone. No clipboard mirroring.
