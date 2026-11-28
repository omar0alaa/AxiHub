package dev.axihub.sync

import dev.axihub.core.Transfer
import dev.axihub.core.TransferState
import java.io.File

/**
 * The copies made for uploads to another device's folders. The core sends files by path, so what
 * the user picks (content URIs) is copied into one batch folder under [root] first. A batch is
 * deleted when its transfer ends (done, failed, cancelled or declined), at once when the send
 * could not start, and every leftover is swept when the app starts (no transfer outlives the
 * process that started it). Nothing here logs a file name. Pure java.io, tested.
 */
class UploadCache(private val root: File, private val clock: () -> Long = System::currentTimeMillis) {
    private val batches = HashMap<String, File>()

    /** Every batch this process made and has not deleted (the sweep leaves them alone). */
    private val made = HashSet<File>()

    /** Transfers that ended before their batch was known (the event can beat the reply). */
    private val ended = LinkedHashSet<String>()
    private var serial = 0

    /** A new, empty folder for one upload's copies. */
    @Synchronized
    fun newBatch(): File = File(root, "${clock()}-${serial++}").also { made += it; it.mkdirs() }

    /** [batch] belongs to [transferId]; deleted now if that transfer already ended. */
    fun track(transferId: String, batch: File) {
        val now = synchronized(this) {
            if (ended.remove(transferId)) true else { batches[transferId] = batch; false }
        }
        if (now) delete(batch)
    }

    /** The send did not start: nothing will ever read [batch]. */
    fun discard(batch: File) = delete(batch)

    /** Deletes the batch of every transfer in [transfers] that has ended. */
    fun transfersChanged(transfers: List<Transfer>) {
        for (t in transfers) {
            if (t.state !in END) continue
            val batch = synchronized(this) {
                batches.remove(t.id) ?: run {
                    ended += t.id
                    while (ended.size > MAX_ENDED) ended.remove(ended.first())
                    null
                }
            }
            batch?.let { delete(it) }
        }
    }

    /** At app start: removes every batch left by an earlier process. Returns how many. */
    fun sweep(): Int {
        val left = root.listFiles().orEmpty()
        val mine = synchronized(this) { made.toSet() }
        var n = 0
        for (f in left) if (f !in mine && f.deleteRecursively()) n++
        return n
    }

    /** Batches still waiting for their transfer to end. */
    val pending: Int @Synchronized get() = batches.size

    private fun delete(batch: File) {
        // Only ever a folder directly under the cache's root.
        if (batch.parentFile?.absolutePath != root.absolutePath) return
        batch.deleteRecursively()
        synchronized(this) { made -= batch }
    }

    companion object {
        val END = setOf(TransferState.DONE, TransferState.FAILED, TransferState.CANCELLED, TransferState.DECLINED)
        private const val MAX_ENDED = 64
    }
}
