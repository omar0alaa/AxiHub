package dev.axihub.sync

import dev.axihub.core.ClipboardSettingsPatch
import dev.axihub.core.FileSettingsPatch
import dev.axihub.core.NotificationSettingsPatch
import dev.axihub.core.TransferState

/*
 * What phase 2 needs besides the types the core generates (dev.axihub.core: ClipboardContent,
 * NotificationItem, Transfer, HubEvent and the rest of docs/09-phase2-contract.md).
 *
 * Kept free of Android classes so the controller and the reducer run in JVM unit tests.
 */

// ---- Capabilities ----

object Caps {
    const val CLIPBOARD = "clipboard"
    const val NOTIFICATIONS = "notifications"
    const val FILES = "files"
    const val LINK = "link"
    const val RING = "ring"
    val PHASE2 = listOf(CLIPBOARD, NOTIFICATIONS, FILES, LINK, RING)

    // Phase 3 (docs/10-phase3-contract.md): this device shows them (sink); the other device is the source.
    const val SMS = "sms"
    const val CALLS = "calls"
    const val MEDIA = "media"
    const val STORAGE = "storage"
    const val SCREEN = "screen"
    val PHASE3 = listOf(SMS, CALLS, MEDIA, STORAGE, SCREEN)
}

// ---- Transfers ----

/** Done, failed, cancelled or declined: nothing more will happen to it. */
val TransferState.isFinal: Boolean
    get() = this == TransferState.DONE || this == TransferState.FAILED || this == TransferState.CANCELLED || this == TransferState.DECLINED

// ---- Patches ----

/** The generated patch records have no defaults: these name only what changes. */
object Patches {
    fun clipboard(autoSend: Boolean? = null, autoApply: Boolean? = null, maxImageBytes: ULong? = null) =
        ClipboardSettingsPatch(autoSend, autoApply, maxImageBytes)

    fun notifications(showFromOthers: Boolean? = null, historyDays: UInt? = null, silentDevices: List<String>? = null) =
        NotificationSettingsPatch(showFromOthers, historyDays, silentDevices)

    fun files(receiveDir: String? = null, autoAccept: Boolean? = null, openLinks: Boolean? = null) =
        FileSettingsPatch(receiveDir, autoAccept, openLinks)
}

// ---- Shared Android content ----

/**
 * One shared Android item (a content URI opened as a file descriptor the moment it was chosen,
 * see [AndroidTransferIo.register]), as `send_streams` needs it. [id] is what [ContentReader]
 * reads by. The core addresses items by their position in the list it was given.
 */
data class ContentItem(
    val id: String,
    /** Display name, or a relative path with "/" when it came from a folder. */
    val name: String,
    val size: ULong,
    val mime: String?,
)

/** Reads shared items for the core's `TransferSource` (see [AndroidTransferIo]). */
interface ContentReader {
    /**
     * Up to [maxLen] bytes of item [contentId] from [offset]. An empty array means the end.
     * Throws when the item is gone or unreadable; the core then fails that file. Any offset is
     * accepted: a resumed transfer asks again from the bytes the receiver already has.
     */
    fun read(contentId: String, offset: ULong, maxLen: UInt): ByteArray

    /**
     * The core has sent everything the other device asked of item [contentId] on one stream
     * ([ok]), or that stream failed, the connection dropped or the transfer was cancelled
     * (not [ok]). A reader holding a file descriptor lets go of it here. After a failure the
     * other device may ask for the item again (a resumed transfer), so the next [read] must open
     * it again. Items nobody asked for are never reported.
     */
    fun itemFinished(contentId: String, ok: Boolean) {}
}

/**
 * Keeps what a transfer needs to read its items until it ends. Each item's descriptor is let go
 * of as soon as the core says the item is finished ([ContentReader.itemFinished]); this is the
 * backstop for items the other device never asked for, and for the end of the transfer:
 * [SyncController] reports each outgoing transfer's id and its final state here.
 */
interface ContentLease {
    /** [contentIds] belong to transfer [transferId]: keep them open until it ends. */
    fun bind(transferId: String, contentIds: List<String>)

    /** The transfer is over (done, failed, cancelled, declined): close what it held, for good. */
    fun release(transferId: String)

    /** Closes items that never became a transfer. */
    fun close(contentId: String)

    companion object {
        val None = object : ContentLease {
            override fun bind(transferId: String, contentIds: List<String>) = Unit
            override fun release(transferId: String) = Unit
            override fun close(contentId: String) = Unit
        }
    }
}
