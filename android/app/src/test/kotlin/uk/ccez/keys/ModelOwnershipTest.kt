package uk.ccez.keys

import org.junit.Assert.*
import org.junit.Test
import uk.ccez.keys.keyring.adoptedNano
import uk.ccez.keys.learn.CohereModel
import uk.ccez.keys.learn.NanoRoute
import uk.ccez.keys.learn.nanoRoute

class ModelOwnershipTest {
    @Test fun retirementRequiresTheExactReceiptAndLength() {
        assertFalse(adoptedNano(null, CohereModel.SIZE))
        assertFalse(adoptedNano("ok", CohereModel.SIZE))
        assertFalse(adoptedNano(CohereModel.SHA, CohereModel.SIZE - 1))
        assertTrue(adoptedNano(CohereModel.SHA, CohereModel.SIZE))
    }

    @Test fun anOlderOrStandaloneInstallCanDownloadAndAModernOneDoesNotRaceModels() {
        assertEquals(NanoRoute.LOCAL, nanoRoute(null, false, false))
        assertEquals(NanoRoute.READY, nanoRoute(null, true, false))
        assertEquals(NanoRoute.READY, nanoRoute(0, false, false))
        assertEquals(NanoRoute.RETRY, nanoRoute(1, false, false))
        assertEquals(NanoRoute.LOCAL, nanoRoute(1, false, true))
        for (state in listOf(-1, 2, 3)) {
            assertEquals(NanoRoute.RETRY, nanoRoute(state, false, false))
            assertEquals(NanoRoute.RETRY, nanoRoute(state, false, true))
        }
    }
}
