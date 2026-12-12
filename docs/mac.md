# ccez-keys for Mac (decided 2026-11-09)

A menu bar app, on at login: while the owner types English anywhere on the
Mac, a small preview shows the sentence in the languages they're learning,
like the phone's strip. Design page with mockups:
https://claude.ai/artifact/BMPuXSqMHX8s5msaQwv6NV

## Decided by the owner

1. Align the preview with the start of the text, just above the field in
   any app. Use the space below if needed. In a tall document, use the
   line being edited.
2. Use the selected number of languages in learning order.
3. Double-tap ⌘ to turn previews on or off in the current app. Hold Shift
   and tap ⌘ once to cycle through languages, including familiar ones.
4. Skip password fields and the apps excluded in the menu.
5. Click a word for its meaning and the Learning and Known controls.

- Preview the sentence up to the cursor. A new sentence or line starts
  fresh. Show the beginning first and wrap to a second line when space
  allows. Only a clipped ending gets “…” (Shift-scroll to read on).
  Copy and right-click replacement use the full translation.
- Never the AI (and no preview) for password fields or anything that looks
  like a password, API key or token (long mixed letter/digit runs, sk-…,
  ghp_…). Security, privacy and performance first.

## How it's built (agent's call)

- Rust, like ccez-clip (menu bar, objc2), sharing ccez-keys' core and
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
  listener sends only a wake signal. Text comes from the focused field.
- The native menu in `desktop/mac/KeyboardMenu.m` follows the active macOS
  input source. Carbon Text Input Sources supplies the enabled keyboards,
  switches them and opens Emoji & Symbols. The badge follows external
  switches too. The separate translation list comes from `languages.learning`.
- Keyboard Viewer uses the system Input menu's private viewer controller
  when present. If it disappears, the command opens Keyboard Settings.
  To bring back Apple's menu, use Keyboard → Text Input → Edit → Show Input
  menu in menu bar. The system's input sources stay installed either way.
- A small Swift helper calls Apple's on-device translator (macOS 15+).
  The worker caches answers by language and the text sent to the helper.
- For a typed status update consisting of just “testing”, “checking”,
  “waiting”, “trying” or “thinking” followed by a single period or
  exclamation point, the preview and ⌥⏎ supply the implied “I am” to the
  translator. “Testing.” then gives “Je teste.” in French. The draft and
  replacement range stay intact. Selections and questions stay literal.
- In a chat composer that expands above the field, Accessibility bounds
  place the preview beside the attachments, 6 pt above the text field.
  If the row is full or its items have no usable bounds, prefer the space
  above the composer. The ordinary 20 pt top inset still applies in chats
  without attachments.

## Built so far

- Languages appear in order (1/2/4/6/8/All, default 1), with furigana and
  per-character pinyin. Automatic previews skip fully known translations
  and translations identical to the original. Shift + ⌘ allows both.
- Keyboard abbreviations such as “cmd” carried over from the source are
  dimmed and left out of vocabulary study. They stay in the translation.
- Word cards open above the clicked word when space permits. The card
  stays on the same display, with its actions reachable as meanings arrive.
  Hovering over a word or action shows a pointing hand.
- Words show their status as on the phone (a Learning word underlined in coral, a known one dimmed; owner, 2026-11-13: language colours are for the screen words); clicking one opens a card
  (meaning, Learning / Known) without taking focus. Statuses sync with
  ccez-words every 5 minutes; the server comes from
  `~/.config/ccez-keys/words-server` (one line, outside the repo).
- Dictionaries (ja, zh) come from ccez-lang-core's release, checked
  against SHA256SUMS.
- Click a line's flag or blank space: read aloud and copied. A pointing hand over words; the card has Copy. Right-click a line: it replaces the sentence typed (Accessibility where the app takes it, else typed over; ⌘Z undoes it). Not yet: hover to hear.

## Next (owner, 2026-11-09)

- Card meanings from Apple's on-device model (Foundation Models, macOS 26+):
  the word's meaning in this sentence, free and offline, kept on disk
  (meanings.json, 500); the dictionary's alone while the model isn't there.
  Built; on the owner's Mac the model is still downloading ("not ready"), so
  its answers are unchecked.
- The menu's "Translation languages…" (in Translation settings) opens System Settings' Language &
  Region page (Translation Languages is there) and names any language the
  Mac couldn't translate into.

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
  sentence, the menu names the next language in the cycle. Choosing it
  leaves the input source unchanged.
- **Translation settings** includes “Only after ⌘⌘”, language count, readings,
  selection, word actions and in-place translation. “Off in [app]” appears in
  automatic mode. With “Only after ⌘⌘” on, it appears only for blocked
  apps so you can clear an exclusion that would prevent ⌘⌘ from working.
  Words on screen, Open at login and Quit belong to ccez-keys. There is
  no shared menu socket or dependency on ccez-clip.

## Only after ⌘⌘

Double-tap ⌘ to turn translation on in the current app. The preview
starts immediately for existing text. As you type, translation starts
after 120 ms of quiet following a period, question mark or exclamation
point (including 。！？), or 900 ms mid-sentence. A space after the
punctuation keeps the short wait. Selecting text keeps its usual delay.
With one language selected, the app checks languages in learning order
and shows the first translation with an unfamiliar word. A new edit
dismisses the old translation and word card without a fade. This includes
deleting the last character and sending a message that clears the field.
Return keeps the preview if the editor leaves the text unchanged.
Clicking outside the field dismisses both immediately, even if the editor
keeps its insertion point. Click
back into the same sentence to restore the last translation and language
without waiting for the typing pause. Double-tap ⌘ again or switch apps
to stop.

While translation is on, hold Shift and tap ⌘ once to see the first
learning language even if every word is known. This also works when the
automatic search found nothing. If the first language is already showing,
the gesture goes straight to the next one. Repeat to cycle in learning
order, one language at a time. Unavailable languages are skipped. Editing
the sentence restores automatic choice. Vocabulary marks stay intact.
A flag appears on the right for 1.5 seconds after a cycled result arrives.
It aligns with the main text below any readings. Click the space around
the words to hear and copy the line even after the flag disappears.

“Only after ⌘⌘” is on by default. Uncheck it for automatic previews in
all enabled apps. Shift + ⌘ works in either mode. Each tap must take
under 0.3 s. For the toggle, leave less than 0.45 s between taps. Pressing another key or
changing modifiers during the gesture cancels it.

Right-click a translated line to replace the sentence. ⌘Z undoes it.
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

A left click (Good) and a right click (Again) say the word aloud as shown,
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
  `models-firefox-1` release (`scripts/desktop-models.py`), then offline.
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
weeks), so a click plays a file and is heard at once. Anything not made
ahead (a preview word, a line) is spoken by one AVSpeechSynthesizer and
made for next time. "Say a word when clicked" in the menu turns it off.
`--say-made lang word…` makes sounds and says where they are.
