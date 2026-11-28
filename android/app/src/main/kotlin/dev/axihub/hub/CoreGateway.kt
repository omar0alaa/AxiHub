package dev.axihub.hub

import dev.axihub.core.AxiHub
import dev.axihub.core.LogEntry
import dev.axihub.core.NearbyDevice
import dev.axihub.core.PairedDevice
import dev.axihub.core.PairingOffer
import dev.axihub.core.PairingSession
import dev.axihub.core.PingResult
import dev.axihub.core.SelfInfo
import dev.axihub.core.Settings
import dev.axihub.core.SettingsPatch
import dev.axihub.sync.AxiHubPhone
import dev.axihub.sync.PhoneGateway
import dev.axihub.sync.SyncGateway

/**
 * The commands of the app contract (docs/08-app-contract.md) that the app uses, as an interface
 * so [HubController] can be tested without the native library. Every method blocks: call it
 * from a background dispatcher. Failures are `CoreException`s.
 *
 * Phase 2 (docs/09-phase2-contract.md) adds its commands through [SyncGateway], phase 3
 * (docs/10-phase3-contract.md) through [PhoneGateway].
 */
interface CoreGateway : SyncGateway, PhoneGateway {
    fun getSelf(): SelfInfo
    fun listPaired(): List<PairedDevice>
    fun listNearby(): List<NearbyDevice>
    fun listPairingSessions(): List<PairingSession>
    fun setPairingOpen(open: Boolean)
    fun pairWithNearby(deviceId: String): PairingSession
    fun createPairingOffer(): PairingOffer
    fun cancelPairingOffer()
    fun acceptPairingToken(token: String): PairingSession
    fun confirmPairing(sessionId: String, accept: Boolean)
    fun cancelPairing(sessionId: String)
    fun unpair(deviceId: String)
    fun setCapabilityEnabled(deviceId: String, capabilityId: String, enabled: Boolean)
    fun ping(deviceId: String): PingResult
    fun getSettings(): Settings
    fun updateSettings(patch: SettingsPatch): Settings
    fun exportLogs(): String
    fun recentLogs(max: Int): List<LogEntry>

    // Platform commands
    fun networkChanged()
    fun statusChanged()
    fun addNearbyHint(instance: String, userData: String, addrs: List<String>)
    fun restartDiscovery()
}

/**
 * The real core. Its phase 2 half is [sync] ([dev.axihub.sync.AxiHubSync] in the app: calls to
 * `hub`), its phase 3 half [phone] ([dev.axihub.sync.AxiHubPhone]); tests pass fakes.
 */
class AxiHubGateway(private val hub: AxiHub, sync: SyncGateway, phone: PhoneGateway = AxiHubPhone(hub)) :
    CoreGateway, SyncGateway by sync, PhoneGateway by phone {
    override fun getSelf() = hub.getSelf()
    override fun listPaired() = hub.listPaired()
    override fun listNearby() = hub.listNearby()
    override fun listPairingSessions() = hub.listPairingSessions()
    override fun setPairingOpen(open: Boolean) = hub.setPairingOpen(open)
    override fun pairWithNearby(deviceId: String) = hub.pairWithNearby(deviceId)
    override fun createPairingOffer() = hub.createPairingOffer()
    override fun cancelPairingOffer() = hub.cancelPairingOffer()
    override fun acceptPairingToken(token: String) = hub.acceptPairingToken(token)
    override fun confirmPairing(sessionId: String, accept: Boolean) = hub.confirmPairing(sessionId, accept)
    override fun cancelPairing(sessionId: String) = hub.cancelPairing(sessionId)
    override fun unpair(deviceId: String) = hub.unpair(deviceId)
    override fun setCapabilityEnabled(deviceId: String, capabilityId: String, enabled: Boolean) =
        hub.setCapabilityEnabled(deviceId, capabilityId, enabled)
    override fun ping(deviceId: String) = hub.ping(deviceId)
    override fun getSettings() = hub.getSettings()
    override fun updateSettings(patch: SettingsPatch) = hub.updateSettings(patch)
    override fun exportLogs() = hub.exportLogs()
    override fun recentLogs(max: Int) = hub.recentLogs(max.coerceAtLeast(0).toUInt())
    override fun networkChanged() = hub.networkChanged()
    override fun statusChanged() = hub.statusChanged()
    override fun addNearbyHint(instance: String, userData: String, addrs: List<String>) =
        hub.addNearbyHint(instance, userData, addrs)
    override fun restartDiscovery() = hub.restartDiscovery()
}
