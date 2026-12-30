# Keys Translate for Mac

A menu bar app, on at login: while the owner types English anywhere on the
Mac, a small preview shows the sentence in the languages they're learning,
like the phone's strip. Design page with mockups:
https://claude.ai/artifact/BMPuXSqMHX8s5msaQwv6NV

## Decided by the owner

1. Align the preview with the start of the text, just above the field in
   any app. Use the space below if needed. In a tall document, use the
   line being edited.
2. Use the selected number of languages in learning order.
3. Start previews automatically. Double-tap ⌘ to pause or resume them.
   Hold ⌘ and tap Shift to cycle forward. Hold ⌘ and Control and tap Shift
   to cycle backward. Both include languages where every word is familiar.
4. Skip password fields and the apps excluded in the menu.
5. Left-click a translated word to open its card and hear it. Right-click
   or Control-click for the same card in silence. Double-click to replace
   the source sentence or selection with the full translation.
   Choose Copy on the card to copy the word as it appears in the translation.
   The button briefly says “Copied” on success. Learning and Known only
   change its vocabulary status.

- Preview the sentence up to the cursor. A new sentence or line starts
  fresh. Show the beginning first and wrap to a second line when space
  allows. Only a clipped ending gets “…” (Shift-scroll to read on).
  Sentence playback and double-click replacement use the full translation.
- Never the AI (and no preview) for password fields or anything that looks
  like a password, API key or token (long mixed letter/digit runs, sk-…,
  ghp_…). Security, privacy and performance first.

## How it's built (agent's call)

- Rust with AppKit via objc2 for previews, sharing ccez-keys' core and
  ccez-lang-core (dictionaries, cards, statuses, the AI client).
- Reads the focused field off the main thread through Accessibility
  (`AXUIElement`: `AXStringForRange` near the cursor with `AXValue` fallback,
  selected range, bounds for the caret; label attributes cached per element),
  every 150 ms while active (input within 2 s, ⌥ held, or translation in
  flight). Polling slows to 1.5 s when idle and stops while asleep, locked,
  paused or in quiet apps. A click or the first keystroke after a pause
  wakes the idle reader. While a preview is visible or translating, a
  keystroke also triggers a check and up to three follow-ups 25 ms apart
  to catch editors that apply a change after the key press. The shortcut
  listener can also dismiss the draft directly. Text comes from the focused field.
- The Swift menu in `desktop/mac/KeyboardMenu.swift` follows the active macOS
  input source. Carbon Text Input Sources supplies the enabled keyboards,
  switches them and opens Emoji & Symbols. The badge follows external
  switches too. The separate translation list comes from `languages.learning`.
  Cargo builds the menu with the system Swift compiler. To test menu actions
  offscreen, run `swiftc -parse-as-library desktop/mac/*.swift -o dist/menu-check && dist/menu-check`
  from the project root after creating `dist`. The app bundle keeps its
  existing filename and identifier for updates and permissions.
- Keyboard Viewer uses the system Input menu's private viewer controller
  when present. If it disappears, the command opens Keyboard Settings.
  To bring back Apple's menu, use Keyboard → Text Input → Edit → Show Input
  menu in menu bar. The system's input sources stay installed either way.
- A small Swift helper calls Apple's on-device translator (macOS 15+).
  The worker caches answers by language and the text sent to the helper.
  The helper supplies native token boundaries, transcriptions and model responses.
  The Rust worker aligns Japanese readings with the same splitter as the keyboard.
  Ambiguous readings stay over the entire word. Incomplete annotations fall back
  to the dictionary. The keys-presentation library holds the keyboard language
  rules, menu tree and definition checks. Its tests run without Apple frameworks
  using `cargo test --locked -p keys-presentation`.
- Previews and ⌥⏎ send the source text directly to Apple’s translator.
  Short fragments can have awkward translations. The on-device language
  model helps with word cards and leaves the sentence translation alone.
- In a chat composer that expands above the field, Accessibility bounds
  place the preview beside the attachments, 6 pt above the text field.
  If the row is full or its items have no usable bounds, prefer the space
  above the composer. The ordinary 20 pt top inset still applies in chats
  without attachments.

## Built so far

- Languages appear in order (1/2/4/6/8/All, default 1), with furigana and
  per-character pinyin. Automatic previews skip fully known translations
  and translations identical to the original. Manual cycling allows both.
- Keyboard abbreviations such as “cmd” carried over from the source are
  dimmed and left out of vocabulary study. They stay in the translation.
- Word cards open above the clicked word when space permits. The heading
  widens for long words and wraps at the card's maximum width. With
  readings enabled, furigana sits above the kanji and pinyin above each
  hanzi. A shared or uncertain reading stays together over the word.
  Inflected verbs keep their dictionary form on a line below (gegangen → gehen).
- Up to two grammar icons appear at the upper right, with number last.
  Hover over either for its meaning and the remaining grammar, including
  alternatives. Hovering over the word or verb line also shows the analysis.
  A single chevron marks the preterite (ging), two a past participle (gegangen).
  A check followed by a bar marks the perfect (ich habe gegessen).
  A check followed by a past chevron marks the pluperfect (ich hatte gegessen).
  The 153 entries in the icon set cover 17 groups. One additional icon
  indicates a shared singular/plural form. Coverage varies by dictionary.
  Preloading and clicking a word use the same grammar checks. These use
  the local dictionary and nearby tokens, with no additional model request.
  - French checks agreement after an adjacent form of être for a small
    set of common participles. In “elles sont allées”, the card uses aller.
    In “les allées”, it keeps the dictionary's noun allée.
  - Japanese checks a verb stem and the endings た, だ, て, で, ました,
    なかった and ませんでした against the installed analyzer and dictionary.
    食べた and 食べて already show the ending. The mark appears for the
    voiced endings in 読んだ and 読んで. Clicking any part of 食べました
    opens the same card. Copy and speech use the whole inflected form,
    while vocabulary actions use 食べる.
  - Russian marks the paucal construction after a separate two, three
    or four when the dictionary also reports genitive singular (два часа).
  - Other forms and missing dictionary evidence keep the normal lookup.
- A single row of four icons sits below
  the meaning. 🌱 Learning and 🧠 Known set the word’s status. A short coral
  line marks the current status. 📖 opens Dictionary, which includes the
  base form for other inflected words, and ↩️ restores the meaning.
  If a definition would exceed five lines the card widens up to 248 pt.
  Hover over a shortened definition for the full text.
  📋 copies the word and briefly shows ✅ on success or ⚠️ on failure.
  Hover over any button for its name. Clicking outside the card or pressing
  Escape closes it immediately. Escape goes through to
  the editor when no card is open. Clicking another word opens its card.
  During a Shot selection (⇧⌘4 or ⇧⌘5), the preview and card stay in place.
  Escape cancels selection first. Drag an area for the card in context or
  press Space and click the card for just that window.
  In the upper right, one blue figure marks singular and two mint figures mark plural.
  A lavender badge with an outlined second figure says “Singular or plural”
  when the dictionary allows both. Forms without a number tag have no badge.
- Definitions follow the primary language of the active Mac keyboard.
  If you switch languages, the open card gets the first lookup in the new
  language. The sentence preview, pronunciation, Copy and vocabulary
  status stay the same.
- Once the completed translation appears, Keys asks Apple’s on-device
  language model for one meaning per distinct word in that sentence.
  Two background workers start with new and learning words, then known
  words. No hover is needed. Clicking a word puts it first in line or
  joins a lookup already running. If the keyboard language matches the
  word, Keys asks for a short paraphrase. The card shows “…” while waiting.
  For a noun, the model includes the target article where applicable.
  The worker checks a single translated noun against local article data
  in German, French, Spanish, Italian, Portuguese and Dutch. For example,
  “le vol” in a sentence about a flight shows “der Flug” on a German
  keyboard and “the flight” on a U.S. one. Copy still copies “vol”.
  Dictionary shows up to three entries from the local English dictionary
  even if the model is unavailable. Back restores the contextual meaning.
  Neither a model reply nor a keyboard change interrupts Dictionary.
- Closing a card keeps lookups running for the visible translation.
  Editing, leaving the field or switching languages cancels obsolete
  work. Each lookup has a ten-second timeout. Model or connection
  failures stop the remaining queue for that preview. Only a clicked
  card shows an error. The next click retries. Warnings record only
  the failure category. Cancellation is silent.
  Sentence previews have their own helper. Up to 128 successful meanings
  stay in memory by word, sentence and language pair.
  Startup removes the old meanings.json and meanings.tmp cache files.
- Words show their status as on the phone (a Learning word underlined in coral, a known one dimmed; owner, 2026-11-13: language colours are for the screen words); clicking one opens a card
  (meaning, Learning / Known) without taking focus. Statuses sync with
  ccez-words every 5 minutes; the server comes from
  `~/.config/ccez-keys/words-server` (one line, outside the repo).
- Dictionaries (ja, zh) come from ccez-lang-core's release, checked
  against SHA256SUMS.
- Click punctuation or space around the words to hear the translation.
  Only the card’s Copy button writes to the clipboard.
  The first left-click waits for the Mac’s double-click interval.
  Double-clicking the same word or gap replaces the text without opening a
  card or speaking. A right-click between words does nothing.

## Reliability and checks

- Translation languages… opens Language & Region and marks a missing model
  only when macOS confirms a supported language pair needs a download.
- Each translation request has a four-second deadline. A timeout discards
  the helper. A crash or temporary error gets one retry per preview after
  300 ms. A new edit cancels that retry.
- Double-click requests go to the reader holding the original field.
  The app checks focus, selection and text again before replacing anything.
  Double-click and ⌥⏎ reuse a matching selection. Otherwise the editor
  may briefly highlight the range. Keys checks immediately and waits only
  while the editor still reports the original selection or text. Keys
  verifies the replacement and the surrounding text. A slow response
  never triggers a second insertion. In writable web fields that report
  success without applying edits, Keys can type over the verified range
  directly. It checks the text and cursor after each chunk. An interruption
  can leave a partial translation. Keys never writes the whole field to
  replace one sentence or uses the clipboard for edits.
- Run `cargo test --release -p ccez-keys-desktop typing_latency -- --nocapture`
  to measure the key handler with the field reader active and busy. The test
  posts no events and does not capture system-wide input latency.

## The menu, and words only where no window is (owner, 2026-12-04)

"The random words appearing on screen [should be] disabled by default. And
the words are overlapping the content on my screen which is not what I
want. Pause is not the right word for it." So:

- **Words on screen are off by default** (prefs `words_on_screen` 0), and
  were turned off on the owner's Mac.
- **Words go only where no window is**: the bare desktop, cells no app's
  window touches (`idle::free_cells` with `idle::windows`). A window that
  opens, moves or grows over a word takes it off at once (the 0.3 s look
  under each word now asks only whether any window is there). With windows
  filling the screen, no word comes. This replaced placing words in a
  window's empty parts through Accessibility (2026-11-13 to 11-18), which
  kept missing text (Chromium apps share their page only after a wake, and
  switch it off again).
- **Translate as I type** reflects whether previews are on in the current
  app. The menu and ⌘⌘ control the same session. When the field has a
  sentence, the menu offers **Next language** and **Previous language**.
  Cycling leaves the keyboard input source unchanged.
- **Translation settings** includes “Only after ⌘⌘”, language count, readings,
  selection, word actions and in-place translation. “Off in [app]” appears in
  automatic mode. With “Only after ⌘⌘” on, it appears only for blocked
  apps so you can clear an exclusion that would prevent ⌘⌘ from working.
  Words on screen, Open at login, Hide Menu Bar Icon and Quit belong to
  ccez-keys. There is no shared menu socket or dependency on ccez-clip.
- **Hide Menu Bar Icon** removes the status item at once and is remembered
  in `mac.json` (`hide_menu_bar`). Previews, shortcuts and Services stay on;
  only the menu bar menu is gone.
- **Agent settings**: `keys mac schema`, `keys mac get [key]` and
  `keys mac set <key> <value>` read and change every Keys Translate setting
  (`mac.json` and the shared `learning.comeback` setting) without the menu.
  Changes apply live while the app is running and persist across restarts.
  For example, `keys mac set hide_menu_bar false` brings the icon back;
  `keys mac set login false` turns off Open at login.
- **Agent commands**: `keys mac status` reports what the running app says of
  itself (version, Accessibility, translating) with the last update check and
  word sync. `keys mac add "régimes de retraite"` takes the menu's steps.
  Add `--dry-run` to stop before the save. `log`, `update` and `restart`
  never take focus. A command leaves one request file in the app's folder,
  which the settings timer takes within half a second
  (`desktop/src/control.rs`). An unanswered request is dropped.

## Add Word to Learning

Select a word or short phrase, right-click and choose **Services → Add to Learning**.
If Services is missing, copy the selection and choose **Add Copied Word to
Learning** in the [keyboard menu](layout.html#mac-menu). Both save at once
for one clear language match. Otherwise, choose a language. The menu bar
shows the selection and its flag for two seconds.

Keys keeps a phrase of up to six words and 64 characters on one line as a
single review entry. For example, *régimes de retraite* saves as *régime de
retraite*. The individual words keep their own statuses.

Keys checks custom meanings and dictionary entries for the whole
phrase first, then looks for a saved translation into your default
language. This happens when you save a phrase and when a synced
phrase comes up for review.

For a missing translation, Keys sends the saved phrase and language
codes to the configured words server (`POST /review/phrase`). The server
asks DeepSeek Flash through Command Code. This request excludes the
surrounding sentence, unsaved drafts and typing previews. If the server
or plan is unavailable, Keys tries Apple Translation on the Mac, then
Apple's on-device language model for missing or unsupported packs.
If nothing works, the next review can retry.

Successful translations have no expiry. The words server shares DeepSeek
answers across Macs. Each Mac keeps its own offline copy, including local
Apple results, in `~/Library/Application Support/ccez-keys/phrase-meanings/`.
The saved phrase and both languages identify a translation. Changing a
word's review status leaves its translation intact.

To enter text directly, choose **Add Word to Learning…** in the keyboard menu.
Type or paste a word or phrase in the [field](layout.html#mac-add-word). **Auto**
shows the suggested language. Choose a language in the picker to override
it. Your choice holds through edits. Choose **Automatic** or clear the
field to resume detection.

Keys checks local dictionaries after a short pause. For a word with
multiple matches, macOS language recognition helps decide between them.
Close calls follow your learning order. If Keys has no suggestion, choose
a language yourself.

Press Return or click **Save**. A quick Return waits for detection.
Escape or clicking outside discards the draft. Only a successful save
starts word sync. Inflected forms share an entry, so French *étouffé*
appears under *étouffer*. Saving it again keeps its review schedule.

## Translate as I type

Previews start automatically in enabled apps. Double-tap ⌘ or click
**Translate as I type** to pause or resume across apps. The choice survives
restarts. Resuming requests a preview immediately for existing text.

As you type, translation starts
after 120 ms of quiet following a period, question mark or exclamation
point (including 。！？), or 900 ms mid-sentence. A space after the
punctuation keeps the short wait. Selecting text keeps its usual delay.
With one language selected, the app checks languages in learning order
and shows the first translation with an unfamiliar word. A new edit
dismisses the old translation and word card without a fade. This includes
deleting the last character and sending a message that clears the field.

⌘Delete, Return and keypad Enter (including ⌘Return) dismiss the preview
and card on key-down. The editor still handles the key. While the editor
reports the old draft, the preview stays hidden, even if a translation
finishes. Editing or clicking back into the field enables previews again.

Clicking outside the field dismisses both immediately, even if the editor
keeps its insertion point. Click back into the same sentence to restore
the last translation and language without waiting for the typing pause.

While translation is on, hold ⌘ and tap Shift to cycle forward.
If the first language was skipped because every word was known, the
first forward tap brings it back. This works even if the automatic search
showed nothing. Hold ⌘ and Control and tap Shift to go back from the
displayed language, starting at the end of the list if nothing is showing.
Keep ⌘ held to repeat and add or release Control between taps.

Both directions wrap, skip unavailable languages and show one translation
at a time without a flag or label. Editing restores automatic choice.
Vocabulary marks stay intact.

Check “Only after ⌘⌘” to start previews on demand in the current app.
In this mode, another double-tap or an app switch ends the session.
Cycling works in either mode. Each tap must take under 0.3 s. For the
toggle, leave less than 0.45 s between taps. A shortcut key or a change
to the held modifiers during a tap cancels it.

Double-click a translated line to replace the sentence or selection.
The result stays in the editor. Use ⌘Z to undo.
“⌥⏎ Translate in place” works independently of previews in compatible
editable fields across apps. It translates the selection into the first
learning language using Apple's local translator. With no selection, it
uses the current paragraph, or the whole draft in ChatGPT and Claude.
It leaves the result unsent. The app passes ⌥⏎ through if the field is
protected, the app is excluded, or no writable target is confirmed within
100 ms. A change of focus, selection or text cancels the pending edit.
The app lives in
`~/Applications/Hidden.noindex/` on the owner's Mac, out of Spotlight.

The Mac asks for the focused field once per activation through
`AXManualAccessibility`. Electron counts this and `AXEnhancedUserInterface`
together, so clearing the second would cancel the first. Only the
Chromium build of ChatGPT gets the second request when the first is
unsupported. It is released when the preview switches off or the app
changes. For diagnostics, `--probe` waits up to three seconds and reports
field metadata or Accessibility error codes in `mac.log`, without text.

## Words on screen and videos (2026-11-12)

Since 2026-12-04 words go only where no window is (above), and a video
playing counts only when something holds the display awake. What follows
is how a front window's videos were seen while words could go inside
windows (idle.rs `Videos`, still printed by `--look`).
"While a video plays" off: they leave while one plays.

- A video is playing when something holds the display awake (browsers do),
  or when the front window has a playing video with the browser's own
  controls. Claude's videos hold nothing, so only the second sees them.
- Such a video has a shape in the Accessibility tree (nothing names it): a
  group whose first child is an empty, classless group over the same
  frame. Other things have that shape too (Discord has one: the first
  build took it for a video and hid the words there), so it counts only
  with its time slider, which shows whenever it's paused or the pointer is
  on it. Seen so, its frame is content and no word sits on it; its play
  button carries the class "pause" unless it's playing. While it plays the
  controls leave and only the shape is left: it's still that video, playing,
  where one of its size was seen with controls in the last ten minutes
  (idle.rs `Videos`, tested on Claude's layout).
- Not seen: a silent or muted video with a site's own controls (YouTube
  muted, Discord), which Accessibility shows as an empty pane, and one
  that starts by itself and never shows controls.
- `ccez-keys-mac --look <pid>` prints what the words see in that app's
  window (content count, video shapes, free spots); mac.log notes a video
  in the front window starting (app and size) and stopping.
- Checks never open a browser window on the owner's Mac: a new Chromium
  takes focus and asks for the keychain password (owner, 2026-11-12).

## Words on screen: readings (owner, 2026-11-12)

A Japanese or Chinese word under the pointer shows its furigana or pinyin
over it (with the menu's "Readings over Japanese and Chinese" on): over
each piece where every reading fits over its own (た over 食 of 食べる),
else one line over the whole word ("zhuāng shì" over 装饰). It opens
above the word and the meaning below, so the word doesn't move.
`ccez-keys-mac --word-picture <lang> <word> <out.png>` draws a word as
hovered into a file, nothing on screen.

Each word is in its language's colour (owner, 2026-11-13: Chinese and
Japanese looked alike; colour, not flags): French blue, German gold,
Spanish orange, Chinese red, Japanese violet, Korean teal (float.rs
lang_color). Hovered, a Chinese or Japanese word shows what each
character is built from under its meaning, a line per character with
its parts named in a word or two, the radical underlined
(data/han.tsv, about 2,000 common characters).

Grading a word leaves the clipboard alone. A left click (Good) and a
right click (Again) say the word aloud as shown,
article and all, in its language's voice (owner, 2026-11-12/13); middle
clicks stay silent.

A new word never comes up in a spot whose word was clicked in the last 30
seconds (that spot and the ones just above and below), nor under the
pointer (owner, 2026-11-12: the next one appeared right where the click
was; 2026-11-13: two minutes over every overlapping spot sent words to
the far right). A word stays 3 minutes of time the Mac is in use (input
in the last minute): away or reading, words don't turn over unseen.

"Back after clearing" (Words on screen menu; At once, 30 s to 1 h): words
come in rounds (owner, 2026-11-15: "set how long I should wait before they
come back"). A word recalled (Good, Easy, Known) isn't replaced; one answered
Again or timed out is. Once the screen is clear, nothing comes for the
break, then a fresh screenful (owner, 2026-11-13: "a breather after
clearing the screen"). Undo puts the word back and cancels the break.

The Words on screen menu is grouped (owner, 2026-11-15: the long number
columns were clunky): how many (Off, 2, 4, 6, 8, 12), then "Come back in",
"Back after clearing" and "Languages" (All, First 1/2/3/6) as submenus,
then the While typing / While a video plays / Hide in screenshots ticks.
A stored value that isn't a preset (say 5 words, a 10 s break) keeps an
item of its own, so it still shows as set; picking a preset replaces it.

"Come back in" (1-5 min, 2 by default) is how soon a word comes back
after Again (a new word's first Good stays 10 min, and FSRS's later
intervals are unchanged). It is the core's `learning.comeback` setting,
not a Mac one: the phone grades through the same core
(`grade_screen_word`), so the value the phone holds applies there too
(Settings → Learning on the phone sets it as well).

Hovered, a word shows its reading, its meaning, then (1.5 s later, faded
in) its tags, the first being its kind (v, n, a, adv…), then for Chinese
and Japanese a line per character with its parts.

Of the empty space left, a new word takes the spot nearest the screen's
centre, whatever the app (owner, 2026-11-13: in Claude that's the gap
between the sidebar and the chat). Spots are cell-sized and slide by a
quarter cell across and half a cell down, so a gap narrower than two
cells still counts (idle::free_cells); the next word comes from the
language with the fewest words up.

## Windows and Linux (built 2026-11-10)

Owner asked for both; not Tauri: one Rust app (`desktop/`), the Mac's own
panel, egui on Linux and Windows. What it does and when is shared code
(`preview.rs`, tested), so a change to the rules changes all three.

- Translation: Mozilla's Firefox Translations models through fxtranslate
  (pure Rust), ~35-50 MB a language, fetched once from this repo's
  `models-firefox-1` release (`scripts/tools desktop-models`), then offline.
  A question typed without its "?" gets one first (the models drop the verb).
- Readings: the core's own Japanese and Chinese dictionaries.
- Linux: the field through AT-SPI (focus and caret events, a tree walk at
  start), replaced through EditableText; speech through `spd-say`. The
  preview is an X11 override-redirect window (never focused). GNOME on
  Wayland can't place windows: there it sits where the compositor puts it.
  Settings: the app list's "ccez-keys" (`--settings`); GNOME has no tray.
  Checked on f in a virtual screen (Xvfb) against a GTK field: reads it,
  translates, flags, furigana, card, right-click replace.
- Windows: the field through UI Automation (on its own thread, 300 ms
  limit), replaced by selecting the sentence and typing; speech through
  System.Speech; the window never activates (WS_EX_NOACTIVATE); a tray icon
  (Settings…, Pause, Quit). Built and tested on GitHub's Windows machines;
  no one has seen it on screen (the owner has no Windows PC).
- Releases: GitHub builds both on each release tag and attaches
  `ccez-keys-linux-<tag>.tar.gz` (with install.sh) and
  `ccez-keys-windows-<tag>.zip`.
- Not yet on Linux and Windows: updates by themselves, the cursor's own
  position on Windows (the field's frame is used), Arabic shaping (egui
  draws letters unjoined), the card's meaning-here (Apple's model only).

A screen word's sound is made when it comes up (`say -o`, one at a time,
in ~/Library/Caches/uk.ccez.keys/speech, unused ones gone after two
weeks), so a click plays a file and is heard at once. An AVSpeechSynthesizer
speaks preview words and lines without saving them. “Pronounce words
on left-click” controls speech. Right-clicks on preview words always open
the card silently.
`--say-made lang word…` makes sounds and says where they are.
