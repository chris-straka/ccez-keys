# Connect

Pair the keyboard once from a trusted Mac using Connect's pairing tool over
adb. The shell-only control provider accepts the pairing over a pipe. The
phone keeps it encrypted with Android Keystore in its no-backup directory.
Each setup includes a random receipt. The Mac checks that Keys saved that
exact setup before testing translation. Existing pairings continue to work.
The credentials are separate from the keyring's lendable keys.

While translating an eligible sentence, the strip keeps its quick ML Kit
result and asks the paired Mac for a second translation after a pause.
It keeps ML Kit if the Mac is away. Polite rewrites and uncommon single words
still use the existing AI when configured. Turning off learning.refine
disables requests from the strip. Passwords, no-learning fields, text that
looks secret and fields excluded by the existing AI rules never qualify.
A paired Mac can receive the eligible sentence being typed. Both LAN and
remote requests encrypt the body for that Mac. The Mac translator caches
answers in memory. No typed text in logs.

Clipboard history shows items deliberately sent from the Mac. Open it
at the right end of the suggestion row. Paste on the left always uses
the current Android clipboard. On opening
an eligible field the keyboard checks for items, then waits for arrivals
while visible. The phone's clipboard stays untouched until a tap. Pictures
use the existing screenshot preview and insertion behaviour.

## Email suggestions

On entering an eligible field, Keys checks for sender addresses at most
once every six hours while running, retrying a failed check after a minute.
The encrypted request carries only a timestamp and the operation name.
The Mac returns Gmail and Outlook senders and aliases configured in Mail.
Keys caches them in app-private preferences outside backups, clears them on
pairing and matches locally, even offline. A tap inserts the address as
written in Mail. The address is never learned as a word or sent for preview.

## Vocabulary and review progress

For a paired keyboard with sync enabled, Keys exchanges word statuses and
review cards with the Mac over Connect. It uses the same local files, word
cursor, saved edits and review timestamps as direct sync. The keyboard tries
the LAN on Wi-Fi and the configured protected route when away. An unpaired
keyboard uses the configured Words server directly. Clearing `words.server`
continues to disable both kinds of sync.

Sync runs after a change and when the keyboard opens if the last successful
round was over five minutes ago. A failed round backs off twice while the
process is active. Pending changes survive restarts. Review uploads contain
only newer or missing cards. Receiving the same card twice never grades it
again. This operation is private to Keys. Other keyring clients cannot read
or write the word list through Connect.

Run `keys sync` with the authorized device selected to sync now and see the
route and incoming change counts. The command prints no vocabulary. Deploy
a Connect server with word sync support before updating the keyboard.

## For Android clients

Translate and Tube can call this after the owner has already approved the
app's signing certificate in the keyring. Use a background thread.

```kotlin
val answer = runCatching {
    ctx.contentResolver.call(
        Uri.parse("content://uk.ccez.keys.keyring"), "translate", null,
        Bundle().apply {
            putString("from", "fr")
            putString("to", "de")
            putString("text", "Où se trouve la gare ?")
        }
    )
}.getOrNull()
val translated = answer?.takeIf { it.getString("status") == "ok" }?.getString("text")
```

An answer includes via (lan or remote). Keep an offline result on errors,
older keyboards, denied, unpaired or unavailable. At most 5,000 characters
per request. Keep subtitle requests serial and cache results. The caller
does not have access to credentials or clipboard items.

## Explicit transfers

The same provider accepts method `connect` on a worker thread. It checks
the signed caller and existing approval before making a request. The
keyboard chooses the operation. Gallery can upload selected files to the
paired Mac. Tube can submit audio to the song renderer and read the mix.
Camera can append pictures and live recordings. None can fetch keyboard items or choose network endpoints.

Pass a JSON string in `request`, an Android SharedMemory region of exactly
1 MiB in `memory`, and the number of upload bytes at offset zero in `count`.
The reply is JSON in `reply`. For a song read, its `count` indicates how many
bytes the keyboard placed in memory. Keep one region per transfer, and
unmap and close it on completion. A missing reply indicates an unavailable
connection, unsupported version, busy provider or unapproved caller.

Camera (uk.ccez.camera) uses only the camera operation. Start with a UUID
in `id`, a plain filename and the start time in milliseconds (`name`,
`started`). No length is required. Repeat `start` or use `state` to resume at
`offset`. Send `part` at that offset and `finish` with `length` and lowercase
hex `sha256`. Unfinished files persist. Camera cannot cancel, replace, read
or enumerate files. The keyboard supplies the operation on every request.

For Gallery and Tube, probe with `ready`. Use a unique id for `start` (length in bytes), then
`part` with the confirmed byte offset. Finish with `finish`. Gallery includes
a batch, relative path and modified time in milliseconds and gets a saved
name. A retry with the same id resumes from the acknowledged offset. Tube
polls `status` until a result length arrives, then calls `read` by offset.
Use `cancel` on abort and after downloading a mix to free resources.

## Tube and the Mac model

On an unlocked phone, an approved Tube build can call `apple` on the
keyring provider. A call with no messages checks availability. A JSON
array in the `messages` string requests one answer from the paired
Mac's on-device model. Tube supplies the text. The keyboard does not
read a typing field, the clipboard or a key for this operation.
The encrypted exchange permits no caller-selected model or destination.
The response includes a status and, on a successful request, plain text.

## Use Mac voices

Keyboard settings → Learning shows **Use Mac voices** only on a paired
phone. It starts on. Turning it off bypasses both synthesis and cached audio.
Audio plays in the requesting app. Live speech uses the best available
Mac voice for the requested language. If the Mac takes too long or lacks a
voice, the app speaks locally. Late replies cannot start a second playback.

The voice method authenticates a fixed set of package and signing certificate
pairs separately from key access. Clients check the keyboard certificate
before sending any text. Only text to pronounce, language and speed go to
Connect. Warming sends no text. Passwords, no-learning fields and secret-like
text are excluded from keyboard requests. Short pronunciations from Tube,
Translate, Launcher and Calc share a 24 MiB private cache, separated by app,
pairing, language and speed. Keys and LLM audio is never kept for replay.
The common client lives in uk/ccez/voice/MacVoice.kt. Copy it unchanged to
each Android project's source root when updating the protocol.
