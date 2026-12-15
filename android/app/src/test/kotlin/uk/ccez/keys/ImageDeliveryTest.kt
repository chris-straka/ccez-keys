package uk.ccez.keys

import org.junit.Assert.assertEquals
import org.junit.Test
import uk.ccez.keys.learn.ImageDelivery
import uk.ccez.keys.learn.deliverImage

class ImageDeliveryTest {
    @Test fun acceptedOnceWithoutTouchingTheClipboard() {
        var copies = 0
        var pastes = 0
        assertEquals(ImageDelivery.INSERTED, deliverImage(true, true, { true }, { copies++; true }, { pastes++; true }))
        assertEquals(0, copies + pastes)
    }

    @Test fun rejectionAndMissingTypeCanBothUsePaste() {
        for (accepts in listOf(true, false)) {
            val calls = mutableListOf<String>()
            assertEquals(ImageDelivery.PASTE_REQUESTED, deliverImage(accepts, true,
                { calls.add("insérer"); false }, { calls.add("copier") }, { calls.add("coller") }))
            assertEquals(if (accepts) listOf("insérer", "copier", "coller") else listOf("copier", "coller"), calls)
        }
    }

    @Test fun neverPasteAnEarlierClipOrAUriIntoPlainText() {
        var pastes = 0
        assertEquals(ImageDelivery.FAILED, deliverImage(false, true, { false }, { false }, { pastes++; true }))
        assertEquals(ImageDelivery.COPIED, deliverImage(false, false, { false }, { true }, { pastes++; true }))
        assertEquals(0, pastes)
        assertEquals(ImageDelivery.COPIED, deliverImage(true, true, { error("refus") }, { true }, { false }))
    }
}
