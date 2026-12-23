package uk.ccez.keys

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import uk.ccez.keys.learn.WordSync

/** Tube has committed a review. Fetch it through the configured sync route.
 * No words, grades, URLs or credentials pass through the broadcast. Older
 * Android releases without verifiable sender identity use the normal timer. */
class ReviewSyncReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != "uk.ccez.keys.REFRESH_REVIEWS" || Build.VERSION.SDK_INT < 34) return
        if (sentFromPackage != "uk.ccez.tube") return
        WordSync.soon(250)
    }
}
