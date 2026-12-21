package uk.ccez.keys

import org.junit.Assert.assertEquals
import org.junit.Test
import uk.ccez.keys.ui.BarMic
import uk.ccez.keys.ui.barMic

class BarMicTest {
    @Test fun typingAndEmojiShareOneTarget() {
        for (panel in listOf(Panel.KEYS, Panel.FACE, Panel.CLIPS)) {
            assertEquals(BarMic.SHARED, barMic(true, false, panel, tools = false))
        }
        assertEquals(BarMic.SHARED, barMic(true, false, Panel.FACE, tools = true))
    }

    @Test fun theGearWorksWithoutDictationAndClosesSettings() {
        for (tools in listOf(false, true)) {
            for (panel in Panel.entries) {
                assertEquals(BarMic.HIDDEN, barMic(false, false, panel, tools))
                assertEquals(BarMic.HIDDEN, barMic(true, true, panel, tools))
            }
            assertEquals(BarMic.HIDDEN, barMic(true, false, Panel.SETTINGS, tools))
        }
    }

    @Test fun aHeldToolsMicSurvivesOpeningVoice() {
        assertEquals(BarMic.TOOLS, barMic(true, false, Panel.KEYS, tools = true))
        assertEquals(BarMic.TOOLS, barMic(true, false, Panel.VOICE, tools = true))
        assertEquals(BarMic.HIDDEN, barMic(true, false, Panel.VOICE, tools = false))
    }
}
