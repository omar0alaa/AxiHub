package dev.axihub.worker

/**
 * Who may connect to the shell worker: only the AxiHub app. Pure, so it is tested on the JVM.
 *
 * Two proofs, both used when available:
 * - the caller's uid: the owner of the client end of the loopback connection in /proc/net/tcp,
 *   compared with the app's uid from `pm list packages -U`;
 * - the token from the handshake file the app writes into its own external files folder,
 *   which the shell user can read and other apps cannot.
 * A connection is accepted when at least one proof is available and passes and none fails.
 */
object WorkerAuth {
    data class Decision(val accepted: Boolean, val how: String)

    /**
     * @param peerUid the caller's uid, or -1 when /proc/net/tcp could not tell
     * @param appUid the app's uid, or -1 when unknown
     * @param presented the token the caller sent, or null
     * @param expected the token from the handshake file, or null when it could not be read
     */
    fun decide(peerUid: Int, appUid: Int, presented: String?, expected: String?): Decision {
        val uidKnown = peerUid >= 0 && appUid >= 0
        val tokenKnown = !expected.isNullOrEmpty()
        if (uidKnown && peerUid != appUid) return Decision(false, "caller uid $peerUid is not the app's ($appUid)")
        if (tokenKnown && presented != expected) return Decision(false, "wrong token")
        return when {
            uidKnown && tokenKnown -> Decision(true, "uid and token")
            uidKnown -> Decision(true, "uid (no handshake file to check the token against)")
            tokenKnown -> Decision(true, "token (the caller's uid could not be read)")
            else -> Decision(false, "neither the caller's uid nor a token could be checked")
        }
    }

    /**
     * The owner uid of the client end of a loopback TCP connection, from the lines of
     * /proc/net/tcp or tcp6 (header included): the row whose local port is [clientPort] and
     * remote port is [serverPort]. -1 when there is none.
     * Columns: sl local_address rem_address st tx:rx tr:when retrnsmt uid ...
     */
    fun parseTcpUid(lines: List<String>, clientPort: Int, serverPort: Int): Int {
        for (line in lines.drop(1)) {
            val f = line.trim().split(Regex("\\s+"))
            if (f.size < 8) continue
            val local = f[1].substringAfterLast(':').toIntOrNull(16) ?: continue
            val remote = f[2].substringAfterLast(':').toIntOrNull(16) ?: continue
            if (local == clientPort && remote == serverPort) return f[7].toIntOrNull() ?: -1
        }
        return -1
    }

    /** The uid in `pm list packages -U <pkg>` output ("package:dev.axihub uid:10578"), or -1. */
    fun parsePmUid(output: String, pkg: String): Int =
        Regex("""package:${Regex.escape(pkg)}\s+uid:(\d+)""").find(output)?.groupValues?.get(1)?.toIntOrNull() ?: -1

    /** The token in the handshake file's JSON, without needing org.json (tested on the JVM). */
    fun parseHandshakeToken(json: String): String? =
        Regex(""""token"\s*:\s*"([A-Za-z0-9_-]{16,128})"""").find(json)?.groupValues?.get(1)
}
