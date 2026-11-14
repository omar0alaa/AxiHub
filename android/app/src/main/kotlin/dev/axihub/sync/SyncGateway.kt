package dev.axihub.sync

import dev.axihub.core.ClipboardContent
import dev.axihub.core.ClipboardSettings
import dev.axihub.core.ClipboardSettingsPatch
import dev.axihub.core.CoreException
import dev.axihub.core.FileSettings
import dev.axihub.core.FileSettingsPatch
import dev.axihub.core.HistoryApp
import dev.axihub.core.HubEvent
import dev.axihub.core.NotificationApp
import dev.axihub.core.NotificationAppMode
import dev.axihub.core.NotificationItem
import dev.axihub.core.NotificationListState
import dev.axihub.core.NotificationSettings
import dev.axihub.core.NotificationSettingsPatch
import dev.axihub.core.PostedNotification
import dev.axihub.core.Transfer

/**
 * The phase 2 commands of docs/09-phase2-contract.md, as an interface. [dev.axihub.hub.CoreGateway]
 * extends it, so the app has one gateway to the core. Every method blocks: call it from a
 * background dispatcher. Failures are `CoreException`s.
 *
 * [AxiHubSync] is the real implementation (it calls the hub); [FakeSyncGateway] is the realistic
 * stand-in for tests and for the debug demo; [UnavailableSync] is what a hub without phase 2
 * would use (none exists any more, but it keeps the seam honest and serves the tests).
 */
interface SyncGateway {
    /** False while the hub has no phase 2. The UI then shows the features as not available yet. */
    val syncAvailable: Boolean

    /**
     * Where phase 2 events go. The fake calls it directly; the real core delivers them through
     * `HubListener.onEvents` (which [dev.axihub.hub.HubController] forwards to
     * [SyncController.onCoreEvents]), so its gateway ignores this.
     */
    fun setSyncListener(listener: SyncListener?)

    // Clipboard
    fun clipboardLocalChanged(content: ClipboardContent?, sensitive: Boolean)
    fun sendClipboard(deviceId: String?)
    fun getClipboardSettings(): ClipboardSettings
    fun updateClipboardSettings(patch: ClipboardSettingsPatch): ClipboardSettings
    fun getLastClipboard(): ClipboardContent?

    // Notifications, this device as a source
    fun notificationPosted(notification: PostedNotification)
    fun notificationRemoved(key: String)
    fun listNotificationApps(): List<NotificationApp>
    fun setNotificationAppMode(appId: String, mode: NotificationAppMode)

    // Notifications, every device as a sink
    fun listNotifications(
        source: String,
        state: NotificationListState,
        beforeSeq: ULong?,
        limit: UInt,
        query: String?,
        appId: String?,
    ): List<NotificationItem>
    fun listNotificationHistoryApps(source: String): List<HistoryApp>
    fun notificationAction(source: String, key: String, actionId: String, text: String?)
    fun notificationDismiss(source: String, key: String)
    fun getNotificationIcon(hash: String): String?
    fun clearNotificationHistory(source: String?)
    fun getNotificationSettings(): NotificationSettings
    fun updateNotificationSettings(patch: NotificationSettingsPatch): NotificationSettings

    // Files and links
    fun sendFiles(deviceId: String, paths: List<String>): Transfer

    /** Android: shared content, read through the core's `TransferSource` (`send_streams`). */
    fun sendContent(deviceId: String, items: List<ContentItem>): Transfer
    fun acceptTransfer(id: String)
    fun declineTransfer(id: String)
    fun cancelTransfer(id: String)
    fun listTransfers(): List<Transfer>

    /** Forgets finished transfers; returns how many. */
    fun clearFinishedTransfers(): UInt
    fun getFileSettings(): FileSettings
    fun updateFileSettings(patch: FileSettingsPatch): FileSettings
    fun sendLink(deviceId: String, text: String)

    // Ring
    fun ring(deviceId: String)
    fun stopRing(deviceId: String)

    /** This device stopped ringing locally; null tells every device that asked. */
    fun ringEnded(deviceId: String?)
}

/** Receives phase 2 events (the fake calls it; the real core's reach it through [SyncController.onCoreEvents]). */
fun interface SyncListener {
    fun onSyncEvents(events: List<HubEvent>)
}

/**
 * A hub without phase 2: nothing is available and every command fails with one plain sentence,
 * so a stray call cannot crash the app.
 */
object UnavailableSync : SyncGateway {
    const val MESSAGE = "Not available: this version of the hub does not include everyday sync."

    override val syncAvailable = false
    override fun setSyncListener(listener: SyncListener?) = Unit

    private fun no(): Nothing = throw CoreException.Failed(MESSAGE)

    override fun clipboardLocalChanged(content: ClipboardContent?, sensitive: Boolean) = no()
    override fun sendClipboard(deviceId: String?) = no()
    override fun getClipboardSettings(): ClipboardSettings = no()
    override fun updateClipboardSettings(patch: ClipboardSettingsPatch): ClipboardSettings = no()
    override fun getLastClipboard(): ClipboardContent? = no()
    override fun notificationPosted(notification: PostedNotification) = no()
    override fun notificationRemoved(key: String) = no()
    override fun listNotificationApps(): List<NotificationApp> = no()
    override fun setNotificationAppMode(appId: String, mode: NotificationAppMode) = no()
    override fun listNotifications(source: String, state: NotificationListState, beforeSeq: ULong?, limit: UInt, query: String?, appId: String?): List<NotificationItem> = no()
    override fun listNotificationHistoryApps(source: String): List<HistoryApp> = no()
    override fun notificationAction(source: String, key: String, actionId: String, text: String?) = no()
    override fun notificationDismiss(source: String, key: String) = no()
    override fun getNotificationIcon(hash: String): String? = no()
    override fun clearNotificationHistory(source: String?) = no()
    override fun getNotificationSettings(): NotificationSettings = no()
    override fun updateNotificationSettings(patch: NotificationSettingsPatch): NotificationSettings = no()
    override fun sendFiles(deviceId: String, paths: List<String>): Transfer = no()
    override fun sendContent(deviceId: String, items: List<ContentItem>): Transfer = no()
    override fun acceptTransfer(id: String) = no()
    override fun declineTransfer(id: String) = no()
    override fun cancelTransfer(id: String) = no()
    override fun listTransfers(): List<Transfer> = no()
    override fun clearFinishedTransfers(): UInt = no()
    override fun getFileSettings(): FileSettings = no()
    override fun updateFileSettings(patch: FileSettingsPatch): FileSettings = no()
    override fun sendLink(deviceId: String, text: String) = no()
    override fun ring(deviceId: String) = no()
    override fun stopRing(deviceId: String) = no()
    override fun ringEnded(deviceId: String?) = no()
}
