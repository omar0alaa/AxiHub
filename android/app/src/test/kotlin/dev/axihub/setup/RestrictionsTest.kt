package dev.axihub.setup

import dev.axihub.hub.FreezeReport
import dev.axihub.hub.Heartbeat
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RestrictionsTest {
    private val fine = SystemChecks(
        sdkInt = 36, brand = Brand.COLOR_OS, notificationsAllowed = true, pairingChannelEnabled = true,
        batteryOptimizationExempt = true, backgroundRestricted = false,
    )

    @Test
    fun `brands of the two devices`() {
        assertEquals(Brand.COLOR_OS, Brand.detect("OnePlus", "OnePlus"))
        assertEquals(Brand.COLOR_OS, Brand.detect("OPPO", "OPPO"))
        assertEquals(Brand.HUAWEI, Brand.detect("HUAWEI", "HUAWEI"))
        assertEquals(Brand.OTHER, Brand.detect("Google", "google"))
    }

    @Test
    fun `battery optimisation and missing notifications make the app look restricted`() {
        val issues = Restrictions.assess(fine.copy(batteryOptimizationExempt = false, notificationsAllowed = false), emptySet(), null, 0)
        assertTrue(Restrictions.looksRestricted(issues))
        assertEquals(listOf("battery_optimized", "notifications_off", "brand_steps"), issues.map { it.id })
    }

    @Test
    fun `brand steps that cannot be checked are a warning until marked done`() {
        val pending = Restrictions.assess(fine, emptySet(), null, 0)
        assertFalse(Restrictions.looksRestricted(pending))
        assertEquals(listOf("brand_steps"), pending.map { it.id })
        val ids = Restrictions.brandSteps(Brand.COLOR_OS).map { it.id }.toSet()
        assertTrue(Restrictions.assess(fine, ids, null, 0).isEmpty())
        assertTrue(Restrictions.assess(fine.copy(brand = Brand.OTHER), emptySet(), null, 0).isEmpty())
    }

    @Test
    fun `a recent freeze is reported plainly, an old one is not`() {
        val now = 100L * 3_600_000
        val recent = Restrictions.assess(fine, emptySet(), FreezeReport(now - 60_000, 58_900), now)
        assertEquals("frozen", recent.first().id)
        assertTrue(recent.first().detail.startsWith("For 58 s"))
        val old = Restrictions.assess(fine, emptySet(), FreezeReport(now - Restrictions.FREEZE_REPORT_WINDOW_MS - 1, 58_900), now)
        assertTrue(old.none { it.id == "frozen" })
    }

    @Test
    fun `each brand step for ColorOS and HarmonyOS ends in a screen that always exists, or has none`() {
        for (brand in listOf(Brand.COLOR_OS, Brand.HUAWEI)) {
            for (step in Restrictions.brandSteps(brand)) {
                assertTrue(step.id, step.targets.isEmpty() || step.targets.last() == SettingsTarget.AppDetails)
            }
        }
        assertEquals("huawei_app_launch", Restrictions.brandSteps(Brand.HUAWEI).first().id)
    }

    @Test
    fun `heartbeat tells a frozen app from a sleeping device`() {
        val i = Heartbeat.INTERVAL_MS
        assertEquals(Heartbeat.Gap.None, Heartbeat.classify(i, i + 300, i + 300))
        assertEquals(Heartbeat.Gap.Asleep(600_000), Heartbeat.classify(i, i + 50, i + 600_000))
        assertEquals(Heartbeat.Gap.Frozen(58_900), Heartbeat.classify(i, i + 58_900, i + 58_900))
    }
}
