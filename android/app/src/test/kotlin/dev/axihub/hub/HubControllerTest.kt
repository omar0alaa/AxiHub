package dev.axihub.hub

import dev.axihub.FakeGateway
import dev.axihub.TestData
import dev.axihub.core.CoreException
import dev.axihub.core.HubEvent
import dev.axihub.core.LogEntry
import dev.axihub.core.LogLevel
import dev.axihub.core.PairingSession
import dev.axihub.core.PairingStage
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private class FakeAlerts : PairingAlerts {
    val attention = mutableListOf<String>()
    val changed = mutableListOf<Pair<String, PairingStage>>()
    var cleared = 0
    override fun requestAttention(session: PairingSession) { attention += session.sessionId }
    override fun sessionChanged(session: PairingSession) { changed += session.sessionId to session.stage }
    override fun clearRequests() { cleared++ }
}

@OptIn(ExperimentalCoroutinesApi::class)
class HubControllerTest {
    private val dispatcher = StandardTestDispatcher()
    private val scope = TestScope(dispatcher)
    private val alerts = FakeAlerts()
    private val prefs = MemoryPrefs()
    private val core = FakeGateway()
    private val controller = HubController(scope, dispatcher, alerts, prefs, clock = { 1_000L })

    private fun attached(): HubController {
        controller.attach(core)
        scope.advanceUntilIdle()
        return controller
    }

    @Test
    fun `attach marks the hub running, loads settings and keeps start-at-boot in step`() = scope.runTest {
        prefs.startAtBoot = true
        attached()
        val s = controller.state.value
        assertEquals(HubPhase.Running, s.phase)
        assertEquals("Pixel phone", s.settings?.deviceName)
        assertTrue("the core's start_at_login follows the shell's switch", s.settings!!.startAtLogin)
    }

    @Test
    fun `every event batch reaches the sync controller after the reducer, so phase 2 sees current devices`() = scope.runTest {
        attached()
        val seen = mutableListOf<Pair<Int, List<HubEvent>>>()
        controller.syncEvents = { events -> seen += controller.state.value.paired.size to events }
        val paired = listOf(TestData.paired())
        val link = HubEvent.LinkReceived(dev.axihub.core.LinkReceived(TestData.PC, "https://example.com"))
        controller.onEvents(listOf(HubEvent.PairedChanged(paired), link))
        assertEquals(1, seen.size)
        assertEquals("the paired list was already updated", 1, seen.single().first)
        assertTrue(link in seen.single().second)
        assertEquals("a phase 2 event changes nothing in the hub state", paired, controller.state.value.paired)

        controller.syncEvents = { error("a failing sync sink") }
        controller.onEvents(listOf(link))
        assertEquals(HubPhase.Running, controller.state.value.phase)
    }

    @Test
    fun `an incoming request while the app is not on screen raises the notification`() = scope.runTest {
        attached()
        controller.setAppVisible(false)
        controller.onEvents(listOf(HubEvent.PairingChanged(TestData.session(stage = PairingStage.AWAITING_CONFIRMATION))))
        assertEquals(listOf("s1"), alerts.attention)
        assertEquals(1, controller.state.value.incomingPrompts.size)
    }

    @Test
    fun `an incoming request while the app is on screen shows only the in-app prompt`() = scope.runTest {
        attached()
        controller.setAppVisible(true)
        controller.onEvents(listOf(HubEvent.PairingChanged(TestData.session(stage = PairingStage.AWAITING_CONFIRMATION))))
        assertTrue(alerts.attention.isEmpty())
        assertEquals(1, controller.state.value.incomingPrompts.size)
        controller.onEvents(listOf(HubEvent.PairingChanged(TestData.session(stage = PairingStage.PAIRED))))
        assertEquals("s1" to PairingStage.PAIRED, alerts.changed.last())
        assertTrue(controller.state.value.incomingPrompts.isEmpty())
    }

    @Test
    fun `coming on screen clears the request notifications`() = scope.runTest {
        attached()
        controller.setAppVisible(false)
        controller.setAppVisible(true)
        assertEquals(1, alerts.cleared)
    }

    @Test
    fun `pairing is open only while the pairing page shows, and the page gets an offer`() = scope.runTest {
        attached()
        controller.setAppVisible(true)
        advanceUntilIdle()
        assertFalse(controller.state.value.pairingOpen)

        controller.setPairingScreenVisible(true)
        advanceUntilIdle()
        assertTrue(controller.state.value.pairingOpen)
        assertTrue(core.openFlag)
        assertNotNull(controller.state.value.offer)
        assertEquals(1, core.offers)

        controller.setPairingScreenVisible(false)
        advanceUntilIdle()
        assertFalse(core.openFlag)
        assertNull(controller.state.value.offer)
        assertTrue("cancelPairingOffer" in core.calls)
    }

    @Test
    fun `leaving the app on the pairing page keeps pairing open for the grace period, then closes it`() = scope.runTest {
        attached()
        controller.setAppVisible(true)
        controller.setPairingScreenVisible(true)
        advanceUntilIdle()
        controller.setAppVisible(false)
        runCurrent()
        assertTrue("still open right after leaving", core.openFlag)
        advanceTimeBy(HubController.PAIRING_GRACE_MS - 1_000)
        assertTrue(core.openFlag)
        advanceTimeBy(2_000)
        runCurrent()
        assertFalse("closed after the grace period", core.openFlag)
        assertNull(controller.state.value.offer)
    }

    @Test
    fun `ping results and failures are kept per device`() = scope.runTest {
        attached()
        controller.onEvents(listOf(HubEvent.PairedChanged(listOf(TestData.paired()))))
        controller.ping(TestData.PC)
        assertEquals(PingView.Running, controller.state.value.pings[TestData.PC])
        advanceUntilIdle()
        val answered = controller.state.value.pings[TestData.PC] as PingView.Answered
        assertEquals(9.5, answered.result.rttMs, 0.0)

        core.pingResult = { throw CoreException.Unreachable("Study PC did not answer") }
        controller.ping(TestData.PC)
        advanceUntilIdle()
        val failed = controller.state.value.pings[TestData.PC] as PingView.Failed
        assertEquals("Study PC did not answer", failed.message)
    }

    @Test
    fun `answers, tokens and unpair go to the core and clear their busy flags`() = scope.runTest {
        attached()
        controller.answer("s1", accept = true)
        assertTrue(controller.state.value.isBusy(Busy.answer("s1")))
        advanceUntilIdle()
        assertFalse(controller.state.value.isBusy(Busy.answer("s1")))
        assertTrue("confirmPairing(s1,true)" in core.calls)

        controller.acceptToken(" axihub0:abc\n:def ")
        advanceUntilIdle()
        assertTrue("whitespace is removed from a pasted token", "acceptPairingToken(axihub0:abc:def)" in core.calls)
        assertEquals("t1", controller.state.value.currentOutgoing?.session?.sessionId)

        controller.unpair(TestData.PC, "Study PC")
        advanceUntilIdle()
        assertTrue("unpair(${TestData.PC})" in core.calls)
    }

    @Test
    fun `a command without a running hub reports it instead of failing silently`() = scope.runTest {
        val notice = async { controller.notices.first() }
        runCurrent()
        controller.pairWithNearby(TestData.TABLET)
        advanceUntilIdle()
        assertEquals("The hub is not running", notice.await().text)
    }

    @Test
    fun `log events are kept apart from the state, capped`() = scope.runTest {
        attached()
        val many = (1..HubController.MAX_LOG + 10).map { HubEvent.Log(LogEntry(it.toULong(), LogLevel.INFO, "line $it")) }
        controller.onEvents(many)
        assertEquals(HubController.MAX_LOG, controller.logs.value.size)
        assertEquals("line ${HubController.MAX_LOG + 10}", controller.logs.value.last().message)
    }

    @Test
    fun `detach shows paired devices offline and closes pairing`() = scope.runTest {
        attached()
        controller.onEvents(listOf(HubEvent.PairedChanged(listOf(TestData.paired()))))
        controller.detach(HubPhase.Stopping)
        val s = controller.state.value
        assertEquals(HubPhase.Stopping, s.phase)
        assertEquals(dev.axihub.core.ConnectionState.OFFLINE, s.paired.single().state)
        assertFalse(s.pairingOpen)
        controller.finishStopping()
        assertEquals(HubPhase.Off, controller.state.value.phase)
    }

    @Test
    fun `a freeze report is stored and shown until cleared`() = scope.runTest {
        controller.reportFreeze(FreezeReport(at = 5, durationMs = 58_900))
        assertEquals(58_900L, prefs.lastFreeze?.durationMs)
        assertEquals(58_900L, controller.state.value.lastFreeze?.durationMs)
        controller.clearFreeze()
        assertNull(prefs.lastFreeze)
    }
    @Test
    fun `restart discovery asks the core and restarts the platform's discovery`() = scope.runTest {
        attached()
        var nsdRestarts = 0
        controller.onDiscoveryRestart = { nsdRestarts++ }
        controller.restartDiscovery()
        advanceUntilIdle()
        assertTrue("restartDiscovery" in core.calls)
        assertEquals(1, nsdRestarts)
        assertFalse(controller.state.value.isBusy(Busy.DISCOVERY))
    }

    @Test
    fun `every new log line goes to the log sink, once`() = scope.runTest {
        val seen = mutableListOf<String>()
        val mirrored = HubController(scope, dispatcher, alerts, prefs, clock = { 1_000L }, logSink = { seen += it.message })
        mirrored.attach(core)
        advanceUntilIdle()
        mirrored.onEvents(listOf(HubEvent.Log(LogEntry(5u, LogLevel.INFO, "[mdns] summary: x"))))
        mirrored.log("from the app")
        assertEquals(listOf("[mdns] summary: x", "[app] from the app"), seen)
    }
}