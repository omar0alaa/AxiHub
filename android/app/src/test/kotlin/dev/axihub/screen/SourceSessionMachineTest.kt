package dev.axihub.screen

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SourceSessionMachineTest {
    private var now = 1_000L
    private val m = SourceSessionMachine(clock = { now })
    private val request = ScreenRequest(maxSize = 1280, maxFps = 30, bitrate = 4_000_000, audio = true, control = true)

    private fun published(effects: List<SourceEffect>) = effects.filterIsInstance<SourceEffect.Publish>().last().session

    private fun live(): List<SourceEffect> {
        m.handle(SourceEvent.Requested("s1", "peer-a", "Study PC", request))
        m.handle(SourceEvent.ConsentAccepted("s1"))
        return m.handle(SourceEvent.CaptureStarted("s1", 720, 1600, 0, audio = true, control = ScreenControl.TOUCH))
    }

    @Test
    fun `a request goes through consent and capture to live`() {
        val asked = m.handle(SourceEvent.Requested("s1", "peer-a", "Study PC", request))
        assertEquals(SourceEffect.ShowConsent("s1", "Study PC", request), asked[0])
        val waiting = published(asked)
        assertEquals(ScreenState.AWAITING_CONSENT, waiting.state)
        assertEquals(ScreenRole.SOURCE, waiting.role)
        assertEquals("peer-a", waiting.peer)
        assertEquals(1_000L, waiting.startedAt)
        assertEquals(0, waiting.width)

        val starting = m.handle(SourceEvent.ConsentAccepted("s1"))
        assertEquals(SourceEffect.StartCapture("s1", "Study PC", request), starting[0])
        assertEquals(ScreenState.STARTING, published(starting).state)

        val started = m.handle(SourceEvent.CaptureStarted("s1", 720, 1600, 0, audio = true, control = ScreenControl.TOUCH))
        assertEquals(SourceEffect.Accept("s1", 720, 1600, 0, true, ScreenControl.TOUCH), started[0])
        val s = published(started)
        assertEquals(ScreenState.LIVE, s.state)
        assertEquals(720 to 1600, s.width to s.height)
        assertTrue(s.audio)
        assertEquals(ScreenControl.TOUCH, s.control)
        assertEquals("h264", s.codec)
    }

    @Test
    fun `a turn is reported once, then the session ends here with screen_end`() {
        live()
        val turned = m.handle(SourceEvent.SourceChanged("s1", 1600, 720, 90, ScreenControl.TOUCH))
        assertEquals(SourceEffect.Changed("s1", 1600, 720, 90, ScreenControl.TOUCH), turned[0])
        assertEquals(90, published(turned).rotation)
        assertTrue(m.handle(SourceEvent.SourceChanged("s1", 1600, 720, 90, ScreenControl.TOUCH)).isEmpty())
        val ended = m.handle(SourceEvent.EndedHere("s1", SourceSessionMachine.REASON_STOPPED_HERE))
        assertEquals(
            listOf(SourceEffect.StopCapture("s1", SourceSessionMachine.REASON_STOPPED_HERE), SourceEffect.End("s1", SourceSessionMachine.REASON_STOPPED_HERE)),
            ended.dropLast(1),
        )
        val s = published(ended)
        assertEquals(ScreenState.ENDED, s.state)
        assertEquals(SourceSessionMachine.REASON_STOPPED_HERE, s.error)
        assertFalse(m.active)
    }

    @Test
    fun `control switched off and on mid-session goes out as a snapshot with the same size`() {
        live()
        val off = m.handle(SourceEvent.SourceChanged("s1", 720, 1600, 0, ScreenControl.NONE))
        assertEquals(SourceEffect.Changed("s1", 720, 1600, 0, ScreenControl.NONE), off[0])
        assertEquals(ScreenControl.NONE, published(off).control)
        assertEquals(ScreenControl.NONE, m.session?.control)
        assertTrue("an unchanged snapshot sends nothing", m.handle(SourceEvent.SourceChanged("s1", 720, 1600, 0, ScreenControl.NONE)).isEmpty())
        val on = m.handle(SourceEvent.SourceChanged("s1", 720, 1600, 0, ScreenControl.TOUCH))
        assertEquals(SourceEffect.Changed("s1", 720, 1600, 0, ScreenControl.TOUCH), on[0])
        // A turn keeps the control in force.
        val turned = m.handle(SourceEvent.SourceChanged("s1", 1600, 720, 90, ScreenControl.TOUCH))
        assertEquals(ScreenControl.TOUCH, published(turned).control)
    }

    @Test
    fun `control changes before live are ignored`() {
        m.handle(SourceEvent.Requested("s1", "peer-a", "Study PC", request))
        assertTrue(m.handle(SourceEvent.SourceChanged("s1", 720, 1600, 0, ScreenControl.TOUCH)).isEmpty())
        m.handle(SourceEvent.ConsentAccepted("s1"))
        assertTrue(m.handle(SourceEvent.SourceChanged("s1", 720, 1600, 0, ScreenControl.TOUCH)).isEmpty())
        assertEquals(ScreenControl.NONE, m.session?.control)
    }

    @Test
    fun `the viewer stopping ends it without screen_end and without an error`() {
        live()
        val stopped = m.handle(SourceEvent.StoppedByCore("s1", "the viewer stopped"))
        assertEquals(listOf(SourceEffect.StopCapture("s1", "the viewer stopped")), stopped.dropLast(1))
        assertNull(published(stopped).error)
    }

    @Test
    fun `one viewer at a time - a second request is declined as busy`() {
        m.handle(SourceEvent.Requested("s1", "peer-a", "Study PC", request))
        val second = m.handle(SourceEvent.Requested("s2", "peer-b", "Tablet", request))
        assertEquals(listOf(SourceEffect.Decline("s2", SourceSessionMachine.REASON_BUSY)), second)
        assertEquals("s1", m.session?.id)
        live()
        assertEquals(listOf(SourceEffect.Decline("s3", "busy")), m.handle(SourceEvent.Requested("s3", "peer-b", "Tablet", request)))
    }

    @Test
    fun `declining and the minute without an answer both decline`() {
        m.handle(SourceEvent.Requested("s1", "peer-a", "Study PC", request))
        val no = m.handle(SourceEvent.ConsentDeclined("s1", SourceSessionMachine.REASON_DECLINED))
        assertEquals(listOf(SourceEffect.DismissConsent("s1"), SourceEffect.Decline("s1", "declined")), no.dropLast(1))
        assertEquals("declined", published(no).error)

        m.handle(SourceEvent.Requested("s2", "peer-a", "Study PC", request))
        now += SourceSessionMachine.CONSENT_TIMEOUT_MS - 1
        assertTrue(m.handle(SourceEvent.Tick).isEmpty())
        now += 1
        val timeout = m.handle(SourceEvent.Tick)
        assertEquals(listOf(SourceEffect.DismissConsent("s2"), SourceEffect.Decline("s2", SourceSessionMachine.REASON_NO_ANSWER)), timeout.dropLast(1))
        assertEquals(ScreenState.ENDED, published(timeout).state)
        // Over: a new request is welcome.
        assertTrue(m.handle(SourceEvent.Requested("s3", "peer-a", "Study PC", request)).first() is SourceEffect.ShowConsent)
    }

    @Test
    fun `stopped while the prompt shows only closes the prompt`() {
        m.handle(SourceEvent.Requested("s1", "peer-a", "Study PC", request))
        val stopped = m.handle(SourceEvent.StoppedByCore("s1", "connection lost"))
        assertEquals(listOf(SourceEffect.DismissConsent("s1")), stopped.dropLast(1))
        // A late answer from the prompt changes nothing.
        assertTrue(m.handle(SourceEvent.ConsentAccepted("s1")).isEmpty())
    }

    @Test
    fun `a capture that fails declines before live and ends after`() {
        m.handle(SourceEvent.Requested("s1", "peer-a", "Study PC", request))
        m.handle(SourceEvent.ConsentAccepted("s1"))
        val early = m.handle(SourceEvent.CaptureFailed("s1", "no encoder"))
        assertEquals(listOf(SourceEffect.StopCapture("s1", "no encoder"), SourceEffect.Decline("s1", "no encoder")), early.dropLast(1))

        m.handle(SourceEvent.Requested("s2", "peer-a", "Study PC", request))
        m.handle(SourceEvent.ConsentAccepted("s2"))
        m.handle(SourceEvent.CaptureStarted("s2", 720, 1600, 0, false, ScreenControl.NONE))
        val late = m.handle(SourceEvent.CaptureFailed("s2", "encoder stopped"))
        assertEquals(listOf(SourceEffect.StopCapture("s2", "encoder stopped"), SourceEffect.End("s2", "encoder stopped")), late.dropLast(1))
    }

    @Test
    fun `the system ending the projection or the screen locking ends it here`() {
        live()
        val locked = m.handle(SourceEvent.EndedHere("s1", SourceSessionMachine.REASON_LOCKED))
        assertTrue(locked.contains(SourceEffect.End("s1", SourceSessionMachine.REASON_LOCKED)))
        // Ended twice (the receiver and the projection callback): the second is ignored.
        assertTrue(m.handle(SourceEvent.EndedHere("s1", SourceSessionMachine.REASON_PROJECTION_STOPPED)).isEmpty())
    }

    @Test
    fun `events for another session id are ignored`() {
        live()
        assertTrue(m.handle(SourceEvent.SourceChanged("other", 1, 1, 0, ScreenControl.NONE)).isEmpty())
        assertTrue(m.handle(SourceEvent.StoppedByCore("other", "x")).isEmpty())
        assertTrue(m.handle(SourceEvent.EndedHere("other", "x")).isEmpty())
        assertTrue(m.handle(SourceEvent.CaptureStarted("s1", 1, 1, 0, false, ScreenControl.NONE)).isEmpty())
        assertEquals(ScreenState.LIVE, m.session?.state)
    }

    @Test
    fun `requests are brought within what the engine can do`() {
        m.handle(SourceEvent.Requested("s1", "peer-a", "Study PC", ScreenRequest(maxSize = 0, maxFps = 500, bitrate = -1)))
        val r = m.activeRequest!!
        assertEquals(ScreenRequest.DEFAULT_MAX_SIZE, r.maxSize)
        assertEquals(ScreenRequest.MAX_FPS, r.maxFps)
        assertEquals(ScreenRequest.DEFAULT_BITRATE, r.bitrate)
        assertEquals(ScreenRequest.MIN_SIZE, ScreenRequest(maxSize = 64).sanitized().maxSize)
    }
}
