package dev.axihub.ui

import dev.axihub.TestData
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceStatus
import dev.axihub.core.DeviceType
import dev.axihub.core.NetworkKind
import dev.axihub.core.PairingDirection
import dev.axihub.core.PairingMethod
import dev.axihub.core.PairingStage
import dev.axihub.core.Platform
import dev.axihub.ui.format.FeatureArea
import dev.axihub.ui.format.Format
import dev.axihub.ui.format.Format.StepState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FormatTest {
    @Test
    fun `round trips`() {
        assertEquals("under 1 ms", Format.rtt(0.4))
        assertEquals("18 ms", Format.rtt(17.6))
    }

    @Test
    fun `countdowns never go negative and round up`() {
        assertEquals("1:30", Format.countdown(90_000))
        assertEquals("0:01", Format.countdown(1))
        assertEquals("0:00", Format.countdown(-5_000))
    }

    @Test
    fun `relative times`() {
        val now = 10L * 86_400_000
        assertEquals("just now", Format.relative(now - 10_000, now))
        assertEquals("4 min ago", Format.relative(now - 4 * 60_000, now))
        assertEquals("2 h ago", Format.relative(now - 2 * 3_600_000 - 60_000, now))
        assertEquals("yesterday", Format.relative(now - 30 * 3_600_000L, now))
        assertEquals("3 days ago", Format.relative(now - 3 * 86_400_000L, now))
    }

    @Test
    fun `battery view`() {
        val b = Format.battery(DeviceStatus(64u, false, NetworkKind.WIFI, 0u))!!
        assertEquals(64, b.percent)
        assertEquals("On battery", b.label)
        assertEquals(Format.BatteryLevel.OK, b.level)
        assertEquals("Fully charged", Format.battery(DeviceStatus(100u, true, null, 0u))!!.label)
        assertEquals(Format.BatteryLevel.CRITICAL, Format.battery(DeviceStatus(8u, true, null, 0u))!!.level)
        assertEquals("Charging state unknown", Format.battery(DeviceStatus(50u, null, null, 0u))!!.label)
        assertNull("a desktop without a battery", Format.battery(DeviceStatus(null, null, NetworkKind.ETHERNET, 0u)))
    }

    @Test
    fun `labels`() {
        assertEquals("Phone · Android", Format.kindLine(DeviceType.PHONE, Platform.ANDROID))
        assertEquals("Desktop", Format.kindLine(DeviceType.DESKTOP, null))
        assertEquals("Mobile data", Format.network(NetworkKind.CELLULAR))
        assertEquals("No network", Format.network(NetworkKind.NO_NETWORK))
        assertEquals("aaaaaaaa…aaaa", Format.deviceId(TestData.PC))
        assertEquals(8, Format.deviceId(TestData.PC, full = true).split(" ").size)
        assertEquals("123 456", Format.pairingCode("123456"))
        assertEquals("123 456", Format.pairingCode("123 456"))
    }

    @Test
    fun `connection lines`() {
        val now = 2_000_000L
        assertEquals("Direct · 12 ms", Format.connectionDetail(TestData.paired(), now))
        assertEquals("Direct · 12 ms", Format.slotLine(TestData.paired(), now))
        val off = TestData.paired(state = ConnectionState.OFFLINE, lastSeen = now - 2 * 3_600_000)
        assertEquals("Last seen 2 h ago", Format.connectionDetail(off, now))
        assertEquals("Offline · 2 h ago", Format.slotLine(off, now))
        assertEquals("Never connected", Format.connectionDetail(TestData.paired(state = ConnectionState.OFFLINE, lastSeen = null), now))
        assertEquals("Connecting…", Format.slotLine(TestData.paired(state = ConnectionState.CONNECTING), now))
    }

    @Test
    fun `code pairing has four steps, token pairing skips the compare step`() {
        val code = Format.pairingSteps(TestData.session(stage = PairingStage.AWAITING_CONFIRMATION, direction = PairingDirection.OUTGOING))
        assertEquals(listOf("Reach the device", "Compare codes", "Other device confirms", "Paired"), code.map { it.label })
        assertEquals(listOf(StepState.DONE, StepState.CURRENT, StepState.TODO, StepState.TODO), code.map { it.state })

        val token = Format.pairingSteps(TestData.session(stage = PairingStage.WAITING_FOR_PEER, method = PairingMethod.TOKEN))
        assertEquals(3, token.size)
        assertEquals(StepState.CURRENT, token[1].state)

        assertTrue(Format.pairingSteps(TestData.session(stage = PairingStage.FAILED)).isEmpty())
        assertTrue(Format.pairingSteps(TestData.session(stage = PairingStage.PAIRED)).all { it.state == StepState.DONE })
    }

    @Test
    fun `pairing texts`() {
        val (title, text) = Format.pairingRequestText(TestData.session())
        assertEquals("Pair with Study PC?", title)
        assertTrue(text.startsWith("Code 123 456."))
        val (tokenTitle, tokenText) = Format.pairingRequestText(TestData.session(method = PairingMethod.TOKEN))
        assertEquals("Study PC wants to pair", tokenTitle)
        assertEquals("Study PC used this device's pairing code. Pair with it?", tokenText)
        assertEquals("declined on the other device", Format.pairingOutcome(TestData.session(stage = PairingStage.DECLINED, error = "declined on the other device"))!!.second)
        assertNull(Format.pairingOutcome(TestData.session(stage = PairingStage.CONNECTING)))
    }

    @Test
    fun `feature areas planned per device, with no controls for the unbuilt ones`() {
        val phone = FeatureArea.upcoming(FeatureArea.Target(DeviceType.PHONE, Platform.ANDROID))
        assertTrue(FeatureArea.MESSAGES in phone)
        assertTrue(FeatureArea.NOTIFICATIONS in phone)
        assertTrue("status is built and implemented", FeatureArea.STATUS !in phone)
        // Built areas the hub does not implement yet (core 0.2.1) are still listed as to come.
        assertTrue(FeatureArea.CLIPBOARD in phone)
        val withSync = FeatureArea.upcoming(FeatureArea.Target(DeviceType.PHONE, Platform.ANDROID), setOf("status", "clipboard", "notifications", "files"))
        assertEquals(listOf(FeatureArea.SCREEN, FeatureArea.MEDIA, FeatureArea.MESSAGES), withSync)
        val pc = FeatureArea.upcoming(FeatureArea.Target(DeviceType.DESKTOP, Platform.WINDOWS))
        assertTrue(FeatureArea.NOTIFICATIONS !in pc && FeatureArea.MESSAGES !in pc)
        assertEquals(phone.map { it.phase }.sorted(), phone.map { it.phase })
        assertEquals("Status", FeatureArea.describeCapability("status").first)
        assertEquals("Clipboard", FeatureArea.describeCapability("clipboard").first)
        assertEquals("screen", FeatureArea.describeCapability("screen").first)
    }
}
