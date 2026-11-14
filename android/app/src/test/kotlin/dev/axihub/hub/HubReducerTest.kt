package dev.axihub.hub

import dev.axihub.TestData
import dev.axihub.core.HubEvent
import dev.axihub.core.LogEntry
import dev.axihub.core.LogLevel
import dev.axihub.core.PairingDirection
import dev.axihub.core.PairingStage
import dev.axihub.core.PathKind
import dev.axihub.core.PingResult
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class HubReducerTest {
    @Test
    fun `full-state events replace what the state holds`() {
        val s = HubReducer.apply(
            HubState(),
            listOf(
                HubEvent.SelfChanged(TestData.self()),
                HubEvent.PairedChanged(listOf(TestData.paired())),
                HubEvent.NearbyChanged(listOf(TestData.nearby())),
                HubEvent.Log(LogEntry(1uL, LogLevel.INFO, "ignored here")),
            ),
            now = 10,
        )
        assertEquals("Pixel phone", s.self?.name)
        assertEquals(1, s.paired.size)
        assertEquals(listOf(TestData.nearby()), s.nearbyUnpaired)
    }

    @Test
    fun `a session is added once and then updated in place, keeping when it was first seen`() {
        var s = HubReducer.upsertSession(HubState(), TestData.session(stage = PairingStage.CONNECTING), now = 100)
        s = HubReducer.upsertSession(s, TestData.session(stage = PairingStage.AWAITING_CONFIRMATION), now = 200)
        assertEquals(1, s.sessions.size)
        assertEquals(100, s.sessions[0].firstSeen)
        assertEquals(PairingStage.AWAITING_CONFIRMATION, s.sessions[0].session.stage)
        assertEquals(1, s.incomingPrompts.size)
    }

    @Test
    fun `ended sessions are pruned beyond the limit but running ones stay`() {
        var s = HubReducer.upsertSession(HubState(), TestData.session(id = "running", stage = PairingStage.CONNECTING), 0)
        repeat(HubReducer.MAX_ENDED_SESSIONS + 5) { i ->
            s = HubReducer.upsertSession(s, TestData.session(id = "e$i", stage = PairingStage.EXPIRED), i.toLong())
        }
        assertEquals(HubReducer.MAX_ENDED_SESSIONS + 1, s.sessions.size)
        assertTrue(s.sessions.any { it.session.sessionId == "running" })
        assertTrue(s.sessions.none { it.session.sessionId == "e0" })
    }

    @Test
    fun `an unpaired device loses its ping result`() {
        val s0 = HubState(
            paired = listOf(TestData.paired()),
            pings = mapOf(TestData.PC to PingView.Answered(PingResult(3.0, PathKind.DIRECT), 1)),
        )
        val s1 = HubReducer.pairedChanged(s0, emptyList())
        assertTrue(s1.pings.isEmpty())
    }

    @Test
    fun `the outgoing session followed by the pairing page is the newest one not dismissed`() {
        var s = HubReducer.upsertSession(HubState(), TestData.session(id = "a", direction = PairingDirection.OUTGOING, stage = PairingStage.FAILED), 0)
        s = HubReducer.upsertSession(s, TestData.session(id = "b", direction = PairingDirection.OUTGOING, stage = PairingStage.CONNECTING), 1)
        assertEquals("b", s.currentOutgoing?.session?.sessionId)
        s = HubReducer.dismissSession(s, "b")
        assertEquals("a", s.currentOutgoing?.session?.sessionId)
        s = HubReducer.dismissSession(s, "a")
        assertNull(s.currentOutgoing)
    }

    @Test
    fun `final stages`() {
        val finals = PairingStage.entries.filter { it.isFinal }.toSet()
        assertEquals(setOf(PairingStage.PAIRED, PairingStage.DECLINED, PairingStage.FAILED, PairingStage.EXPIRED, PairingStage.CANCELLED), finals)
    }
}
