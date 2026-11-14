package dev.axihub.sync

import dev.axihub.core.AxiHub
import dev.axihub.core.ClipboardContent
import dev.axihub.core.ClipboardSettings
import dev.axihub.core.ClipboardSettingsPatch
import dev.axihub.core.FileAccessException
import dev.axihub.core.FileSettings
import dev.axihub.core.FileSettingsPatch
import dev.axihub.core.HistoryApp
import dev.axihub.core.NotificationApp
import dev.axihub.core.NotificationAppMode
import dev.axihub.core.NotificationItem
import dev.axihub.core.NotificationListState
import dev.axihub.core.NotificationSettings
import dev.axihub.core.NotificationSettingsPatch
import dev.axihub.core.PostedNotification
import dev.axihub.core.Transfer
import dev.axihub.core.TransferItem
import dev.axihub.core.TransferItemObserver
import dev.axihub.core.TransferSource

/**
 * Phase 2 of the real core: every command is the hub's method of the same name
 * (docs/09-phase2-contract.md, core/README.md "Phase 2"). The blocking calls must run on
 * `Dispatchers.IO`, as with the rest of [AxiHub].
 *
 * Events do not come through here: the core delivers them to `HubListener.onEvents`, which
 * [dev.axihub.hub.HubController] forwards to [SyncController.onCoreEvents]. Shared Android items
 * are read through [reader] (see [AndroidTransferIo]); received files go to the writer the
 * service handed the core with `setTransferWriter`.
 */
class AxiHubSync(private val hub: AxiHub, private val reader: ContentReader) : SyncGateway {
    override val syncAvailable = true
    override fun setSyncListener(listener: SyncListener?) = Unit

    // Clipboard
    override fun clipboardLocalChanged(content: ClipboardContent?, sensitive: Boolean) = hub.clipboardLocalChanged(content, sensitive)
    override fun sendClipboard(deviceId: String?) = hub.sendClipboard(deviceId)
    override fun getClipboardSettings(): ClipboardSettings = hub.getClipboardSettings()
    override fun updateClipboardSettings(patch: ClipboardSettingsPatch): ClipboardSettings = hub.updateClipboardSettings(patch)
    override fun getLastClipboard(): ClipboardContent? = hub.getLastClipboard()

    // Notifications, source
    override fun notificationPosted(notification: PostedNotification) = hub.notificationPosted(notification)
    override fun notificationRemoved(key: String) = hub.notificationRemoved(key)
    override fun listNotificationApps(): List<NotificationApp> = hub.listNotificationApps()
    override fun setNotificationAppMode(appId: String, mode: NotificationAppMode) = hub.setNotificationAppMode(appId, mode)

    // Notifications, sink
    override fun listNotifications(
        source: String,
        state: NotificationListState,
        beforeSeq: ULong?,
        limit: UInt,
        query: String?,
        appId: String?,
    ): List<NotificationItem> = hub.listNotifications(source, state, beforeSeq, limit, query, appId)

    override fun listNotificationHistoryApps(source: String): List<HistoryApp> = hub.listNotificationHistoryApps(source)
    override fun notificationAction(source: String, key: String, actionId: String, text: String?) =
        hub.notificationAction(source, key, actionId, text)

    override fun notificationDismiss(source: String, key: String) = hub.notificationDismiss(source, key)
    override fun getNotificationIcon(hash: String): String? = hub.getNotificationIcon(hash)
    override fun clearNotificationHistory(source: String?) = hub.clearNotificationHistory(source)
    override fun getNotificationSettings(): NotificationSettings = hub.getNotificationSettings()
    override fun updateNotificationSettings(patch: NotificationSettingsPatch): NotificationSettings = hub.updateNotificationSettings(patch)

    // Files and links
    override fun sendFiles(deviceId: String, paths: List<String>): Transfer = hub.sendFiles(deviceId, paths)

    override fun sendContent(deviceId: String, items: List<ContentItem>): Transfer =
        hub.sendStreams(deviceId, items.map { TransferItem(it.name, it.size, it.mime) }, ContentSource(items, reader), ContentItemObserver(items, reader))

    override fun acceptTransfer(id: String) = hub.acceptTransfer(id)
    override fun declineTransfer(id: String) = hub.declineTransfer(id)
    override fun cancelTransfer(id: String) = hub.cancelTransfer(id)
    override fun listTransfers(): List<Transfer> = hub.listTransfers()
    override fun clearFinishedTransfers(): UInt = hub.clearFinishedTransfers()
    override fun getFileSettings(): FileSettings = hub.getFileSettings()
    override fun updateFileSettings(patch: FileSettingsPatch): FileSettings = hub.updateFileSettings(patch)
    override fun sendLink(deviceId: String, text: String) = hub.sendLink(deviceId, text)

    // Ring
    override fun ring(deviceId: String) = hub.ring(deviceId)
    override fun stopRing(deviceId: String) = hub.stopRing(deviceId)
    override fun ringEnded(deviceId: String?) = hub.ringEnded(deviceId)
}

/**
 * The core's `TransferSource` for one outgoing transfer: it addresses items by their position in
 * the list given to `send_streams`, which this maps to the open descriptors of [AndroidTransferIo].
 */
class ContentSource(private val items: List<ContentItem>, private val reader: ContentReader) : TransferSource {
    override fun read(item: UInt, offset: ULong, maxLen: UInt): ByteArray {
        val entry = items.getOrNull(item.toInt()) ?: throw FileAccessException.Failed("no such item: $item")
        return try {
            reader.read(entry.id, offset, maxLen)
        } catch (e: FileAccessException) {
            throw e
        } catch (e: Exception) {
            throw FileAccessException.Failed("reading '${entry.name}': ${e.message ?: e.javaClass.simpleName}")
        }
    }
}

/**
 * The core's `TransferItemObserver` for one outgoing transfer: when the other device is done with
 * an item (one stream, ended well or not), the reader may close that item's file descriptor.
 */
class ContentItemObserver(private val items: List<ContentItem>, private val reader: ContentReader) : TransferItemObserver {
    override fun itemFinished(transferId: String, item: UInt, ok: Boolean) {
        val entry = items.getOrNull(item.toInt()) ?: return
        // A foreign callback must not throw into the core.
        runCatching { reader.itemFinished(entry.id, ok) }
    }
}
