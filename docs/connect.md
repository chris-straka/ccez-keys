# Connect

Pair the keyboard once from a trusted Mac using Connect's pairing tool over
adb. The shell-only control provider accepts the pairing over a pipe. The
phone keeps it encrypted with Android Keystore in its no-backup directory.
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

The clipboard bar shows items deliberately sent from the Mac. On opening
an eligible field the keyboard checks for items, then waits for arrivals
while visible. The phone's clipboard stays untouched until a tap. Pictures
use the existing screenshot preview and insertion behaviour.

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
