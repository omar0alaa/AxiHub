package dev.axihub.sync

import dev.axihub.core.ActivityEntry
import dev.axihub.core.CallAction
import dev.axihub.core.CallInfo
import dev.axihub.core.CallRecord
import dev.axihub.core.ClipboardRecord
import dev.axihub.core.CoreException
import dev.axihub.core.DiscoveryState
import dev.axihub.core.HubEvent
import dev.axihub.core.MediaAction
import dev.axihub.core.MediaState
import dev.axihub.core.MediaVolume
import dev.axihub.core.NetworkHealth
import dev.axihub.core.PhoneApps
import dev.axihub.core.PostedCall
import dev.axihub.core.PostedCallRecord
import dev.axihub.core.PostedMediaSession
import dev.axihub.core.PostedSms
import dev.axihub.core.RelayState
import dev.axihub.core.ScreenControl
import dev.axihub.core.ScreenInput
import dev.axihub.core.ScreenPacketSink
import dev.axihub.core.ScreenRequest
import dev.axihub.core.ScreenRole
import dev.axihub.core.ScreenSession
import dev.axihub.core.ScreenSourceHandler
import dev.axihub.core.ScreenState
import dev.axihub.core.SimInfo
import dev.axihub.core.SmsMessage
import dev.axihub.core.SmsSendRequest
import dev.axihub.core.SmsSendState
import dev.axihub.core.SmsSettings
import dev.axihub.core.SmsSettingsPatch
import dev.axihub.core.SmsThread
import dev.axihub.core.StorageEntry
import dev.axihub.core.StorageListing
import dev.axihub.core.StorageProvider
import dev.axihub.core.StorageRoot
import dev.axihub.core.StorageSort
import dev.axihub.core.Transfer
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferItem
import dev.axihub.core.TransferOrigin
import dev.axihub.core.TransferState

/**
 * A phase 3 core in memory, for the tests, the screen renders and the debug demo (as
 * [FakeSyncGateway] is for phase 2). It starts empty; only synthetic content is put in it
 * ([dev.axihub.ui.PhoneSeed]). It keeps the sink's view of other devices (conversations, call
 * log, calls, media, folders) as the core would list them, and records what the source side was
 * asked. Nothing is sent anywhere.
 */
class FakePhoneGateway(private val clock: () -> Long = System::currentTimeMillis) : PhoneGateway {
    override val phoneAvailable = true

    val calls: MutableList<String> = java.util.Collections.synchronizedList(mutableListOf())
    var onEvents: (List<HubEvent>) -> Unit = {}

    val messages = mutableMapOf<String, MutableList<SmsMessage>>()
    val sims = mutableMapOf<String, List<SimInfo>>()
    val callLog = mutableMapOf<String, MutableList<CallRecord>>()
    val live = mutableMapOf<String, List<CallInfo>>()
    val media = mutableMapOf<String, MediaState>()
    val activity = mutableListOf<ActivityEntry>()
    var smsConfig = SmsSettings(showFromOthers = true, keepDays = 0u)
    /** Folders per device: root id to (path to entries). */
    val folders = mutableMapOf<String, Map<String, Map<String, List<StorageEntry>>>>()
    val rootsOf = mutableMapOf<String, List<StorageRoot>>()
    var unreachable: (String) -> Boolean = { false }
    var screenAnswer: (String) -> ScreenState = { ScreenState.REQUESTING }
    var screenControl = ScreenControl.TOUCH
    var screenError: String? = null
    var provider: StorageProvider? = null
    private var nextRequest = 0

    private fun reach(device: String) {
        if (unreachable(device)) throw CoreException.Unreachable("That device is not connected")
    }

    override fun getNetworkHealth() = NetworkHealth(RelayState.CONNECTED, "relay.example", 48.0, DiscoveryState.RUNNING, listOf("192.0.2.10"), clock().toULong())
    override fun getLastClipboardFor(deviceId: String): ClipboardRecord? = null
    override fun listActivity(deviceId: String?, beforeId: ULong?, limit: UInt) = activity.filter { deviceId == null || it.device == deviceId }.filter { beforeId == null || it.id < beforeId }.take(limit.toInt().coerceAtLeast(1))
    override fun clearActivity(deviceId: String?): UInt { val n = activity.size; activity.clear(); return n.toUInt() }
    override fun addActivity(kind: String, deviceId: String?, detail: Map<String, String>): ActivityEntry =
        ActivityEntry((activity.size + 1).toULong(), clock().toULong(), deviceId, kind, detail).also { activity.add(0, it) }

    // Source side: recorded.
    val upserted = mutableListOf<PostedSms>()
    override fun smsUpsert(messages: List<PostedSms>) { calls += "smsUpsert(${messages.size})"; upserted += messages }
    override fun smsRemoved(ids: List<String>) { calls += "smsRemoved(${ids.joinToString(",")})" }
    override fun smsSetInfo(defaultAppId: String?, sims: List<SimInfo>) { calls += "smsSetInfo($defaultAppId,${sims.size})" }
    override fun smsSendResult(requestId: String, ok: Boolean, error: String?, messageId: String?) { calls += "smsSendResult($requestId,$ok,$error,$messageId)" }

    override fun listSmsThreads(source: String, beforeTime: ULong?, beforeThread: String?, limit: UInt, query: String?): List<SmsThread> {
        val q = query?.trim()?.lowercase()
        return messages[source].orEmpty().groupBy { it.thread }.map { (thread, list) ->
            val newest = list.sortedWith(compareByDescending<SmsMessage> { it.time }.thenByDescending { it.id })
            val matched = if (q == null) null else newest.firstOrNull { it.body.lowercase().contains(q) || (it.contactName ?: "").lowercase().contains(q) || it.address.contains(q) }
            SmsThread(source, thread, list.map { it.address }.distinct(), newest.first().contactName, newest.first(), list.count { !it.read }.toUInt(), list.size.toUInt(), matched)
        }.filter { q == null || it.matched != null }
            .sortedByDescending { it.last.time }
            .filter { beforeTime == null || it.last.time < beforeTime || (it.last.time == beforeTime && it.thread < (beforeThread ?: "")) }
            .take(if (limit == 0u) 50 else limit.toInt())
    }

    override fun listSms(source: String, thread: String, beforeTime: ULong?, beforeId: String?, limit: UInt): List<SmsMessage> =
        messages[source].orEmpty().filter { it.thread == thread }
            .sortedWith(compareByDescending<SmsMessage> { it.time }.thenByDescending { it.id })
            .filter { beforeTime == null || it.time < beforeTime || (it.time == beforeTime && it.id < (beforeId ?: "")) }
            .take(if (limit == 0u) 50 else limit.toInt())

    override fun sendSms(source: String, address: String, body: String, sim: UInt?): SmsSendRequest {
        reach(source)
        calls += "sendSms($source,${body.length},$sim)"
        return SmsSendRequest("r${++nextRequest}", source, address, body, sim, SmsSendState.QUEUED, null, null, clock().toULong())
    }

    override fun smsMarkRead(source: String, thread: String) {
        calls += "smsMarkRead($source,$thread)"
        messages[source]?.replaceAll { if (it.thread == thread) it.copy(read = true) else it }
    }
    override fun listSmsSims(source: String) = sims[source].orEmpty()
    override fun clearSmsHistory(source: String?) { calls += "clearSmsHistory($source)" }
    override fun getSmsSettings() = smsConfig
    override fun updateSmsSettings(patch: SmsSettingsPatch): SmsSettings {
        smsConfig = SmsSettings(patch.showFromOthers ?: smsConfig.showFromOthers, patch.keepDays ?: smsConfig.keepDays)
        return smsConfig
    }

    val postedCalls = mutableListOf<List<PostedCall>>()
    override fun callsSet(calls: List<PostedCall>) { this.calls += "callsSet(${calls.size})"; postedCalls += calls }
    override fun callsSetInfo(dialerAppId: String?) { calls += "callsSetInfo($dialerAppId)" }

    /** Each phone's messaging and dialler apps, as get_phone_apps would name them. */
    val phoneApps = mutableMapOf<String, PhoneApps>()
    override fun getPhoneApps(source: String): PhoneApps = phoneApps[source] ?: PhoneApps()
    override fun callLogUpsert(records: List<PostedCallRecord>) { calls += "callLogUpsert(${records.size})" }
    override fun callLogRemoved(ids: List<String>) { calls += "callLogRemoved(${ids.size})" }
    override fun callRequestResult(requestId: String, ok: Boolean, error: String?) { calls += "callRequestResult($requestId,$ok,$error)" }

    override fun listCalls(source: String?) = if (source == null) live.values.flatten() else live[source].orEmpty()
    var callRefusal: String? = null
    override fun callAction(source: String, callId: String, action: CallAction) {
        reach(source)
        calls += "callAction($source,$callId,$action)"
        callRefusal?.let { throw CoreException.Failed(it) }
    }
    override fun dial(source: String, number: String, sim: UInt?) { reach(source); calls += "dial($source,$sim)" }
    override fun listCallHistory(source: String, beforeTime: ULong?, beforeId: String?, limit: UInt, query: String?) =
        callLog[source].orEmpty().sortedByDescending { it.time }
            .filter { beforeTime == null || it.time < beforeTime || (it.time == beforeTime && it.id < (beforeId ?: "")) }
            .take(if (limit == 0u) 50 else limit.toInt())

    override fun mediaSet(sessions: List<PostedMediaSession>, volume: MediaVolume?) { calls += "mediaSet(${sessions.size})" }
    override fun mediaArt(artKey: String, image: ByteArray) { calls += "mediaArt($artKey)" }
    override fun listMedia() = media.values.toList()
    override fun mediaCommand(source: String, sessionId: String, action: MediaAction, positionMs: ULong?) { reach(source); calls += "mediaCommand($source,$action)" }
    override fun setMediaVolume(source: String, level: UInt) { reach(source); calls += "setMediaVolume($source,$level)" }
    /** Pictures by hash, as local files (renders). */
    val artFiles = mutableMapOf<String, String>()
    override fun getMediaArt(hash: String): String? = artFiles[hash]

    override fun setStorageProvider(provider: StorageProvider?) { calls += "setStorageProvider(${provider != null})"; this.provider = provider }
    override fun storageRoots(deviceId: String): List<StorageRoot> { reach(deviceId); return rootsOf[deviceId] ?: throw CoreException.Failed("that device shares no folders") }
    override fun storageList(deviceId: String, root: String, path: String, cursor: String?, limit: UInt, sort: StorageSort, descending: Boolean): StorageListing {
        reach(deviceId)
        val entries = folders[deviceId]?.get(root)?.get(path) ?: throw CoreException.NotFound("not found")
        val (page, next) = dev.axihub.source.StoragePaths.page(entries, cursor, if (limit == 0u) 200 else limit.toInt(), sort, descending)
        return StorageListing(root, path, page, next)
    }
    /** Thumbnails by path, as local files (renders). */
    val thumbFiles = mutableMapOf<String, String>()
    override fun storageThumbnail(deviceId: String, root: String, path: String, maxPx: UInt): String? = thumbFiles[path]
    override fun storageFetch(deviceId: String, root: String, paths: List<String>, destDir: String?): Transfer {
        reach(deviceId)
        calls += "storageFetch($deviceId,$root,${paths.size})"
        return Transfer("f${++nextRequest}", deviceId, TransferDirection.INCOMING, paths.map { TransferItem(it.substringAfterLast('/'), 1000u, null) }, 1000uL * paths.size.toULong(), 0u, TransferState.TRANSFERRING, null, emptyList(), clock().toULong(), TransferOrigin.STORAGE)
    }
    override fun storageOpen(deviceId: String, root: String, path: String): String { reach(deviceId); return "/data/open/${path.substringAfterLast('/')}" }
    override fun sendFilesTo(deviceId: String, paths: List<String>, root: String, dirPath: String): Transfer {
        reach(deviceId)
        calls += "sendFilesTo($deviceId,$root,$dirPath,${paths.size})"
        return Transfer("u${++nextRequest}", deviceId, TransferDirection.OUTGOING, paths.map { TransferItem(it.substringAfterLast('/'), 1000u, null) }, 1000u, 0u, TransferState.OFFERED, null, emptyList(), clock().toULong(), TransferOrigin.SEND)
    }

    val sinks = mutableMapOf<String, ScreenPacketSink>()
    override fun screenStart(deviceId: String, request: ScreenRequest, sink: ScreenPacketSink): ScreenSession {
        reach(deviceId)
        val id = "v${++nextRequest}"
        sinks[id] = sink
        calls += "screenStart($deviceId,${request.control})"
        val state = screenAnswer(deviceId)
        val live = state == ScreenState.LIVE
        return ScreenSession(id, deviceId, ScreenRole.VIEWER, state, if (live) 1080 else 0, if (live) 2400 else 0, 0, "h264", false, if (live) screenControl else ScreenControl.NONE, if (state == ScreenState.ENDED) screenError else null, (clock() - 8_000).toULong())
    }
    override fun screenStop(sessionId: String) { calls += "screenStop($sessionId)" }
    override fun screenInput(sessionId: String, events: List<ScreenInput>) { calls += "screenInput($sessionId,${events.size})" }
    override fun screenRequestKeyframe(sessionId: String) { calls += "screenRequestKeyframe($sessionId)" }
    override fun listScreenSessions() = emptyList<ScreenSession>()
    override fun screenAccept(sessionId: String, width: Int, height: Int, rotation: Int, audio: Boolean, control: ScreenControl, handler: ScreenSourceHandler) { calls += "screenAccept($sessionId,$width,$height,$control)" }
    override fun screenDecline(sessionId: String, reason: String) { calls += "screenDecline($sessionId,$reason)" }
    override fun screenPushVideo(sessionId: String, config: Boolean, key: Boolean, ptsUs: Long, data: ByteArray) { calls += "pushVideo" }
    override fun screenPushAudio(sessionId: String, ptsUs: Long, data: ByteArray) { calls += "pushAudio" }
    override fun screenSourceChanged(sessionId: String, width: Int, height: Int, rotation: Int, control: ScreenControl) { calls += "screenSourceChanged($sessionId,$control)" }
    override fun screenEnd(sessionId: String, reason: String) { calls += "screenEnd($sessionId,$reason)" }
}
