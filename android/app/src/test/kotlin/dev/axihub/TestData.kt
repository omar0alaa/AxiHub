package dev.axihub

import dev.axihub.core.Capability
import dev.axihub.core.CapabilityRole
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceStatus
import dev.axihub.core.DeviceType
import dev.axihub.core.LogEntry
import dev.axihub.core.NearbyDevice
import dev.axihub.core.NetworkKind
import dev.axihub.core.PairedDevice
import dev.axihub.core.PairingDirection
import dev.axihub.core.PairingMethod
import dev.axihub.core.PairingOffer
import dev.axihub.core.PairingSession
import dev.axihub.core.PairingStage
import dev.axihub.core.PathKind
import dev.axihub.core.PeerInfo
import dev.axihub.core.PingResult
import dev.axihub.core.Platform
import dev.axihub.core.SelfInfo
import dev.axihub.core.Settings
import dev.axihub.core.SettingsPatch
import dev.axihub.hub.CoreGateway
import dev.axihub.sync.FakePhoneGateway
import dev.axihub.sync.FakeSyncGateway
import dev.axihub.sync.SyncGateway

object TestData {
    val PC = "a".repeat(64)
    val TABLET = "b".repeat(64)

    val status = Capability("status", listOf(CapabilityRole.SOURCE, CapabilityRole.SINK), 1u)

    fun paired(
        id: String = PC,
        name: String = "Study PC",
        state: ConnectionState = ConnectionState.ONLINE,
        path: PathKind? = if (state == ConnectionState.ONLINE) PathKind.DIRECT else null,
        rtt: Double? = if (state == ConnectionState.ONLINE) 12.4 else null,
        lastSeen: Long? = 1_000_000L,
        type: DeviceType = DeviceType.DESKTOP,
    ) = PairedDevice(
        id = id, name = name, deviceType = type, platform = Platform.WINDOWS, pairedAt = 500_000uL, state = state,
        path = path, rttMs = rtt, lastSeen = lastSeen?.toULong(),
        status = DeviceStatus(80u, false, NetworkKind.ETHERNET, 900_000uL),
        capabilities = listOf(status), disabledCapabilities = emptyList(),
    )

    fun nearby(id: String = TABLET, name: String = "MatePad", paired: Boolean = false) =
        NearbyDevice(id, name, DeviceType.TABLET, null, paired)

    fun session(
        id: String = "s1",
        stage: PairingStage = PairingStage.AWAITING_CONFIRMATION,
        direction: PairingDirection = PairingDirection.INCOMING,
        method: PairingMethod = PairingMethod.CODE,
        code: String? = if (method == PairingMethod.CODE && stage != PairingStage.CONNECTING) "123 456" else null,
        expiresAt: Long = 90_000,
        error: String? = null,
    ) = PairingSession(id, PeerInfo(PC, "Study PC", DeviceType.DESKTOP), direction, method, stage, code, error, expiresAt.toULong())

    fun self() = SelfInfo("c".repeat(64), "Pixel phone", DeviceType.PHONE, Platform.ANDROID, "0.2.0", null, listOf(status))
}

/** A core that records what the controller asked of it; phase 2 is a [FakeSyncGateway], phase 3 a [FakePhoneGateway]. */
class FakeGateway(val sync: FakeSyncGateway = FakeSyncGateway(), val phone: FakePhoneGateway = FakePhoneGateway()) :
    CoreGateway, SyncGateway by sync, dev.axihub.sync.PhoneGateway by phone {
    val calls = mutableListOf<String>()
    var openFlag = false
    var stored = Settings("Pixel phone", startAtLogin = false, localNetworkOnly = false)
    var pingResult: () -> PingResult = { PingResult(9.5, PathKind.DIRECT) }
    var offers = 0

    override fun getSelf() = TestData.self()
    override fun listPaired() = listOf(TestData.paired())
    override fun listNearby() = emptyList<NearbyDevice>()
    override fun listPairingSessions() = emptyList<PairingSession>()
    override fun setPairingOpen(open: Boolean) { calls += "setPairingOpen($open)"; openFlag = open }
    override fun pairWithNearby(deviceId: String): PairingSession {
        calls += "pairWithNearby($deviceId)"
        return TestData.session(stage = PairingStage.CONNECTING, direction = PairingDirection.OUTGOING)
    }
    override fun createPairingOffer(): PairingOffer { offers++; calls += "createPairingOffer"; return PairingOffer("axihub0:x", Long.MAX_VALUE.toULong()) }
    override fun cancelPairingOffer() { calls += "cancelPairingOffer" }
    override fun acceptPairingToken(token: String): PairingSession {
        calls += "acceptPairingToken($token)"
        return TestData.session(id = "t1", stage = PairingStage.CONNECTING, direction = PairingDirection.OUTGOING, method = PairingMethod.TOKEN)
    }
    override fun confirmPairing(sessionId: String, accept: Boolean) { calls += "confirmPairing($sessionId,$accept)" }
    override fun cancelPairing(sessionId: String) { calls += "cancelPairing($sessionId)" }
    override fun unpair(deviceId: String) { calls += "unpair($deviceId)" }
    override fun setCapabilityEnabled(deviceId: String, capabilityId: String, enabled: Boolean) { calls += "cap($capabilityId,$enabled)" }
    override fun ping(deviceId: String) = pingResult()
    override fun getSettings() = stored
    override fun updateSettings(patch: SettingsPatch): Settings {
        calls += "updateSettings"
        stored = Settings(
            patch.deviceName ?: stored.deviceName,
            patch.startAtLogin ?: stored.startAtLogin,
            patch.localNetworkOnly ?: stored.localNetworkOnly,
        )
        return stored
    }
    override fun exportLogs() = "/data/axihub/logs/x.log"
    override fun recentLogs(max: Int) = emptyList<LogEntry>()
    override fun networkChanged() { calls += "networkChanged" }
    override fun statusChanged() { calls += "statusChanged" }
    override fun addNearbyHint(instance: String, userData: String, addrs: List<String>) { calls += "hint($instance)" }
    override fun restartDiscovery() { calls += "restartDiscovery" }
}
