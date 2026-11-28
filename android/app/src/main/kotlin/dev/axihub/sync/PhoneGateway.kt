package dev.axihub.sync

import dev.axihub.core.ActivityEntry
import dev.axihub.core.AxiHub
import dev.axihub.core.PhoneApps
import dev.axihub.core.CallAction
import dev.axihub.core.CallInfo
import dev.axihub.core.CallRecord
import dev.axihub.core.ClipboardRecord
import dev.axihub.core.CoreException
import dev.axihub.core.MediaAction
import dev.axihub.core.MediaState
import dev.axihub.core.MediaVolume
import dev.axihub.core.NetworkHealth
import dev.axihub.core.PostedCall
import dev.axihub.core.PostedCallRecord
import dev.axihub.core.PostedMediaSession
import dev.axihub.core.PostedSms
import dev.axihub.core.ScreenControl
import dev.axihub.core.ScreenInput
import dev.axihub.core.ScreenPacketSink
import dev.axihub.core.ScreenRequest
import dev.axihub.core.ScreenSession
import dev.axihub.core.ScreenSourceHandler
import dev.axihub.core.SimInfo
import dev.axihub.core.SmsMessage
import dev.axihub.core.SmsSendRequest
import dev.axihub.core.SmsSettings
import dev.axihub.core.SmsSettingsPatch
import dev.axihub.core.SmsThread
import dev.axihub.core.StorageListing
import dev.axihub.core.StorageProvider
import dev.axihub.core.StorageRoot
import dev.axihub.core.StorageSort
import dev.axihub.core.Transfer

/**
 * The phase 3 commands of docs/10-phase3-contract.md that the app uses, as an interface, beside
 * [SyncGateway]: [dev.axihub.hub.CoreGateway] extends both. Every method blocks: call it from a
 * background dispatcher. Failures are `CoreException`s.
 *
 * Both halves are here: this device as a source (the phone's texts, calls, media, folders and
 * screen) and as a sink (another device's). [AxiHubPhone] calls the hub; [FakePhoneGateway] is an
 * in-memory stand-in for tests and the screen renders.
 */
interface PhoneGateway {
    /** False while the hub has no phase 3 (a stand-in without it). */
    val phoneAvailable: Boolean

    // The gaps: network health, the clipboard per device, activity
    fun getNetworkHealth(): NetworkHealth
    fun getLastClipboardFor(deviceId: String): ClipboardRecord?
    fun listActivity(deviceId: String?, beforeId: ULong?, limit: UInt): List<ActivityEntry>
    fun clearActivity(deviceId: String?): UInt
    fun addActivity(kind: String, deviceId: String?, detail: Map<String, String>): ActivityEntry

    // SMS, this phone as a source
    fun smsUpsert(messages: List<PostedSms>)
    fun smsRemoved(ids: List<String>)
    fun smsSetInfo(defaultAppId: String?, sims: List<SimInfo>)
    fun smsSendResult(requestId: String, ok: Boolean, error: String?, messageId: String?)

    // SMS, every device as a sink
    fun listSmsThreads(source: String, beforeTime: ULong?, beforeThread: String?, limit: UInt, query: String?): List<SmsThread>
    fun listSms(source: String, thread: String, beforeTime: ULong?, beforeId: String?, limit: UInt): List<SmsMessage>
    fun sendSms(source: String, address: String, body: String, sim: UInt?): SmsSendRequest
    fun smsMarkRead(source: String, thread: String)
    fun listSmsSims(source: String): List<SimInfo>
    fun clearSmsHistory(source: String?)
    fun getSmsSettings(): SmsSettings
    fun updateSmsSettings(patch: SmsSettingsPatch): SmsSettings

    // Calls, source
    fun callsSet(calls: List<PostedCall>)
    fun callsSetInfo(dialerAppId: String?)

    /** A phone's messaging and dialler apps, each null while unknown or while its texts / calls are not shared. */
    fun getPhoneApps(source: String): PhoneApps
    fun callLogUpsert(records: List<PostedCallRecord>)
    fun callLogRemoved(ids: List<String>)
    fun callRequestResult(requestId: String, ok: Boolean, error: String?)

    // Calls, sink
    fun listCalls(source: String?): List<CallInfo>
    fun callAction(source: String, callId: String, action: CallAction)
    fun dial(source: String, number: String, sim: UInt?)
    fun listCallHistory(source: String, beforeTime: ULong?, beforeId: String?, limit: UInt, query: String?): List<CallRecord>

    // Media
    fun mediaSet(sessions: List<PostedMediaSession>, volume: MediaVolume?)
    fun mediaArt(artKey: String, image: ByteArray)
    fun listMedia(): List<MediaState>
    fun mediaCommand(source: String, sessionId: String, action: MediaAction, positionMs: ULong?)
    fun setMediaVolume(source: String, level: UInt)
    fun getMediaArt(hash: String): String?

    // Storage
    fun setStorageProvider(provider: StorageProvider?)
    fun storageRoots(deviceId: String): List<StorageRoot>
    fun storageList(deviceId: String, root: String, path: String, cursor: String?, limit: UInt, sort: StorageSort, descending: Boolean): StorageListing
    fun storageThumbnail(deviceId: String, root: String, path: String, maxPx: UInt): String?
    fun storageFetch(deviceId: String, root: String, paths: List<String>, destDir: String?): Transfer
    fun storageOpen(deviceId: String, root: String, path: String): String
    fun sendFilesTo(deviceId: String, paths: List<String>, root: String, dirPath: String): Transfer

    // Screen, viewer
    fun screenStart(deviceId: String, request: ScreenRequest, sink: ScreenPacketSink): ScreenSession
    fun screenStop(sessionId: String)
    fun screenInput(sessionId: String, events: List<ScreenInput>)
    fun screenRequestKeyframe(sessionId: String)
    fun listScreenSessions(): List<ScreenSession>

    // Screen, source
    fun screenAccept(sessionId: String, width: Int, height: Int, rotation: Int, audio: Boolean, control: ScreenControl, handler: ScreenSourceHandler)
    fun screenDecline(sessionId: String, reason: String)
    fun screenPushVideo(sessionId: String, config: Boolean, key: Boolean, ptsUs: Long, data: ByteArray)
    fun screenPushAudio(sessionId: String, ptsUs: Long, data: ByteArray)
    fun screenSourceChanged(sessionId: String, width: Int, height: Int, rotation: Int, control: ScreenControl)
    fun screenEnd(sessionId: String, reason: String)
}

/** Phase 3 of the real core: every command is the hub's method of the same name. */
class AxiHubPhone(private val hub: AxiHub) : PhoneGateway {
    override val phoneAvailable = true

    override fun getNetworkHealth() = hub.getNetworkHealth()
    override fun getLastClipboardFor(deviceId: String) = hub.getLastClipboardFor(deviceId)
    override fun listActivity(deviceId: String?, beforeId: ULong?, limit: UInt) = hub.listActivity(deviceId, beforeId, limit)
    override fun clearActivity(deviceId: String?) = hub.clearActivity(deviceId)
    override fun addActivity(kind: String, deviceId: String?, detail: Map<String, String>) = hub.addActivity(kind, deviceId, detail)

    override fun smsUpsert(messages: List<PostedSms>) = hub.smsUpsert(messages)
    override fun smsRemoved(ids: List<String>) = hub.smsRemoved(ids)
    override fun smsSetInfo(defaultAppId: String?, sims: List<SimInfo>) = hub.smsSetInfo(defaultAppId, sims)
    override fun smsSendResult(requestId: String, ok: Boolean, error: String?, messageId: String?) = hub.smsSendResult(requestId, ok, error, messageId)

    override fun listSmsThreads(source: String, beforeTime: ULong?, beforeThread: String?, limit: UInt, query: String?) =
        hub.listSmsThreads(source, beforeTime, beforeThread, limit, query)
    override fun listSms(source: String, thread: String, beforeTime: ULong?, beforeId: String?, limit: UInt) = hub.listSms(source, thread, beforeTime, beforeId, limit)
    override fun sendSms(source: String, address: String, body: String, sim: UInt?) = hub.sendSms(source, address, body, sim)
    override fun smsMarkRead(source: String, thread: String) = hub.smsMarkRead(source, thread)
    override fun listSmsSims(source: String) = hub.listSmsSims(source)
    override fun clearSmsHistory(source: String?) = hub.clearSmsHistory(source)
    override fun getSmsSettings() = hub.getSmsSettings()
    override fun updateSmsSettings(patch: SmsSettingsPatch) = hub.updateSmsSettings(patch)

    override fun callsSet(calls: List<PostedCall>) = hub.callsSet(calls)
    override fun callsSetInfo(dialerAppId: String?) = hub.callsSetInfo(dialerAppId)
    override fun getPhoneApps(source: String): PhoneApps = hub.getPhoneApps(source)
    override fun callLogUpsert(records: List<PostedCallRecord>) = hub.callLogUpsert(records)
    override fun callLogRemoved(ids: List<String>) = hub.callLogRemoved(ids)
    override fun callRequestResult(requestId: String, ok: Boolean, error: String?) = hub.callRequestResult(requestId, ok, error)

    override fun listCalls(source: String?) = hub.listCalls(source)
    override fun callAction(source: String, callId: String, action: CallAction) = hub.callAction(source, callId, action)
    override fun dial(source: String, number: String, sim: UInt?) = hub.dial(source, number, sim)
    override fun listCallHistory(source: String, beforeTime: ULong?, beforeId: String?, limit: UInt, query: String?) =
        hub.listCallHistory(source, beforeTime, beforeId, limit, query)

    override fun mediaSet(sessions: List<PostedMediaSession>, volume: MediaVolume?) = hub.mediaSet(sessions, volume)
    override fun mediaArt(artKey: String, image: ByteArray) = hub.mediaArt(artKey, image)
    override fun listMedia() = hub.listMedia()
    override fun mediaCommand(source: String, sessionId: String, action: MediaAction, positionMs: ULong?) = hub.mediaCommand(source, sessionId, action, positionMs)
    override fun setMediaVolume(source: String, level: UInt) = hub.setMediaVolume(source, level)
    override fun getMediaArt(hash: String) = hub.getMediaArt(hash)

    override fun setStorageProvider(provider: StorageProvider?) = hub.setStorageProvider(provider)
    override fun storageRoots(deviceId: String) = hub.storageRoots(deviceId)
    override fun storageList(deviceId: String, root: String, path: String, cursor: String?, limit: UInt, sort: StorageSort, descending: Boolean) =
        hub.storageList(deviceId, root, path, cursor, limit, sort, descending)
    override fun storageThumbnail(deviceId: String, root: String, path: String, maxPx: UInt) = hub.storageThumbnail(deviceId, root, path, maxPx)
    override fun storageFetch(deviceId: String, root: String, paths: List<String>, destDir: String?) = hub.storageFetch(deviceId, root, paths, destDir)
    override fun storageOpen(deviceId: String, root: String, path: String) = hub.storageOpen(deviceId, root, path)
    override fun sendFilesTo(deviceId: String, paths: List<String>, root: String, dirPath: String) = hub.sendFilesTo(deviceId, paths, root, dirPath)

    override fun screenStart(deviceId: String, request: ScreenRequest, sink: ScreenPacketSink) = hub.screenStart(deviceId, request, sink)
    override fun screenStop(sessionId: String) = hub.screenStop(sessionId)
    override fun screenInput(sessionId: String, events: List<ScreenInput>) = hub.screenInput(sessionId, events)
    override fun screenRequestKeyframe(sessionId: String) = hub.screenRequestKeyframe(sessionId)
    override fun listScreenSessions() = hub.listScreenSessions()

    override fun screenAccept(sessionId: String, width: Int, height: Int, rotation: Int, audio: Boolean, control: ScreenControl, handler: ScreenSourceHandler) =
        hub.screenAccept(sessionId, width, height, rotation, audio, control, handler)
    override fun screenDecline(sessionId: String, reason: String) = hub.screenDecline(sessionId, reason)
    override fun screenPushVideo(sessionId: String, config: Boolean, key: Boolean, ptsUs: Long, data: ByteArray) = hub.screenPushVideo(sessionId, config, key, ptsUs, data)
    override fun screenPushAudio(sessionId: String, ptsUs: Long, data: ByteArray) = hub.screenPushAudio(sessionId, ptsUs, data)
    override fun screenSourceChanged(sessionId: String, width: Int, height: Int, rotation: Int, control: ScreenControl) =
        hub.screenSourceChanged(sessionId, width, height, rotation, control)
    override fun screenEnd(sessionId: String, reason: String) = hub.screenEnd(sessionId, reason)
}

/** A hub without phase 3: every command fails with one plain sentence. */
object UnavailablePhone : PhoneGateway {
    const val MESSAGE = "Not available: this version of the hub does not include messages, calls, media, folders or the screen."

    override val phoneAvailable = false
    private fun no(): Nothing = throw CoreException.Failed(MESSAGE)

    override fun getNetworkHealth(): NetworkHealth = no()
    override fun getLastClipboardFor(deviceId: String): ClipboardRecord? = no()
    override fun listActivity(deviceId: String?, beforeId: ULong?, limit: UInt): List<ActivityEntry> = no()
    override fun clearActivity(deviceId: String?): UInt = no()
    override fun addActivity(kind: String, deviceId: String?, detail: Map<String, String>): ActivityEntry = no()
    override fun smsUpsert(messages: List<PostedSms>) = no()
    override fun smsRemoved(ids: List<String>) = no()
    override fun smsSetInfo(defaultAppId: String?, sims: List<SimInfo>) = no()
    override fun smsSendResult(requestId: String, ok: Boolean, error: String?, messageId: String?) = no()
    override fun listSmsThreads(source: String, beforeTime: ULong?, beforeThread: String?, limit: UInt, query: String?): List<SmsThread> = no()
    override fun listSms(source: String, thread: String, beforeTime: ULong?, beforeId: String?, limit: UInt): List<SmsMessage> = no()
    override fun sendSms(source: String, address: String, body: String, sim: UInt?): SmsSendRequest = no()
    override fun smsMarkRead(source: String, thread: String) = no()
    override fun listSmsSims(source: String): List<SimInfo> = no()
    override fun clearSmsHistory(source: String?) = no()
    override fun getSmsSettings(): SmsSettings = no()
    override fun updateSmsSettings(patch: SmsSettingsPatch): SmsSettings = no()
    override fun callsSet(calls: List<PostedCall>) = no()
    override fun callsSetInfo(dialerAppId: String?) = no()
    override fun getPhoneApps(source: String): PhoneApps = no()
    override fun callLogUpsert(records: List<PostedCallRecord>) = no()
    override fun callLogRemoved(ids: List<String>) = no()
    override fun callRequestResult(requestId: String, ok: Boolean, error: String?) = no()
    override fun listCalls(source: String?): List<CallInfo> = no()
    override fun callAction(source: String, callId: String, action: CallAction) = no()
    override fun dial(source: String, number: String, sim: UInt?) = no()
    override fun listCallHistory(source: String, beforeTime: ULong?, beforeId: String?, limit: UInt, query: String?): List<CallRecord> = no()
    override fun mediaSet(sessions: List<PostedMediaSession>, volume: MediaVolume?) = no()
    override fun mediaArt(artKey: String, image: ByteArray) = no()
    override fun listMedia(): List<MediaState> = no()
    override fun mediaCommand(source: String, sessionId: String, action: MediaAction, positionMs: ULong?) = no()
    override fun setMediaVolume(source: String, level: UInt) = no()
    override fun getMediaArt(hash: String): String? = no()
    override fun setStorageProvider(provider: StorageProvider?) = no()
    override fun storageRoots(deviceId: String): List<StorageRoot> = no()
    override fun storageList(deviceId: String, root: String, path: String, cursor: String?, limit: UInt, sort: StorageSort, descending: Boolean): StorageListing = no()
    override fun storageThumbnail(deviceId: String, root: String, path: String, maxPx: UInt): String? = no()
    override fun storageFetch(deviceId: String, root: String, paths: List<String>, destDir: String?): Transfer = no()
    override fun storageOpen(deviceId: String, root: String, path: String): String = no()
    override fun sendFilesTo(deviceId: String, paths: List<String>, root: String, dirPath: String): Transfer = no()
    override fun screenStart(deviceId: String, request: ScreenRequest, sink: ScreenPacketSink): ScreenSession = no()
    override fun screenStop(sessionId: String) = no()
    override fun screenInput(sessionId: String, events: List<ScreenInput>) = no()
    override fun screenRequestKeyframe(sessionId: String) = no()
    override fun listScreenSessions(): List<ScreenSession> = no()
    override fun screenAccept(sessionId: String, width: Int, height: Int, rotation: Int, audio: Boolean, control: ScreenControl, handler: ScreenSourceHandler) = no()
    override fun screenDecline(sessionId: String, reason: String) = no()
    override fun screenPushVideo(sessionId: String, config: Boolean, key: Boolean, ptsUs: Long, data: ByteArray) = no()
    override fun screenPushAudio(sessionId: String, ptsUs: Long, data: ByteArray) = no()
    override fun screenSourceChanged(sessionId: String, width: Int, height: Int, rotation: Int, control: ScreenControl) = no()
    override fun screenEnd(sessionId: String, reason: String) = no()
}
