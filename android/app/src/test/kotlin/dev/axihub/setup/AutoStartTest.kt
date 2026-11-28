package dev.axihub.setup

import dev.axihub.hub.StartEvidence
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AutoStartTest {
    private val day = 86_400_000L
    private val installed = 1_000_000_000_000L

    @Test
    fun `an update the receiver never saw means the system held AxiHub back`() {
        val updated = installed + 3 * day
        val now = updated + 10 * 60_000
        val boot = installed + day
        val check = AutoStart.assess(StartEvidence(bootSeenAt = boot + 30_000), installed, updated, boot, now)
        assertEquals(AutoStartState.BLOCKED, check.state)
        assertTrue(check.reason!!.startsWith("When AxiHub was updated"))
    }

    @Test
    fun `an update the receiver saw proves AxiHub may start by itself`() {
        val updated = installed + 3 * day
        val check = AutoStart.assess(StartEvidence(replacedSeenAt = updated + 4_000), installed, updated, installed + day, updated + 3_600_000)
        assertEquals(AutoStartState.CONFIRMED, check.state)
    }

    @Test
    fun `a restart after the last update decides, once its broadcast had time to come`() {
        val updated = installed + day
        val boot = installed + 2 * day
        assertEquals(AutoStartState.BLOCKED, AutoStart.assess(StartEvidence(replacedSeenAt = updated + 1_000), installed, updated, boot, boot + 10 * 60_000).state)
        assertEquals(
            AutoStartState.CONFIRMED,
            AutoStart.assess(StartEvidence(replacedSeenAt = updated + 1_000, bootSeenAt = boot + 40_000), installed, updated, boot, boot + 10 * 60_000).state,
        )
        // Too soon after the boot to judge it: the update still decides.
        assertEquals(AutoStartState.CONFIRMED, AutoStart.assess(StartEvidence(replacedSeenAt = updated + 1_000), installed, updated, boot, boot + 60_000).state)
    }

    @Test
    fun `nothing to judge yet`() {
        assertEquals(AutoStartState.UNKNOWN, AutoStart.assess(StartEvidence(), installed, installed, installed - day, installed + 60_000).state)
    }

    @Test
    fun `restrictions make a held-back start blocking, and a proven one clears the auto-launch step`() {
        val checks = SystemChecks(34, Brand.COLOR_OS, true, true, true, false)
        val blocked = Restrictions.assess(checks, emptySet(), null, 0L, AutoStartCheck(AutoStartState.BLOCKED, "When AxiHub was updated, ..."))
        assertEquals("auto_start_blocked", blocked.first().id)
        assertEquals(Severity.BLOCKING, blocked.first().severity)
        val marked = Restrictions.assess(checks, setOf("coloros_auto_launch"), null, 0L, AutoStartCheck(AutoStartState.BLOCKED, "x"))
        assertEquals(Severity.WARNING, marked.first { it.id == "auto_start_blocked" }.severity)
        val proven = Restrictions.assess(checks, emptySet(), null, 0L, AutoStartCheck(AutoStartState.CONFIRMED))
        val pending = proven.first { it.id == "brand_steps" }.detail
        assertTrue(pending, !pending.contains("auto launch"))
    }
}
