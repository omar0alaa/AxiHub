package dev.axihub.hub

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import dev.axihub.AxiHubApp

/** Accept and Decline on the pairing notification. Answers without opening the app. */
class PairingActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val sessionId = intent.getStringExtra(EXTRA_SESSION) ?: return
        val peer = intent.getStringExtra(EXTRA_PEER) ?: ""
        val accept = when (intent.action) {
            ACTION_ACCEPT -> true
            ACTION_DECLINE -> false
            else -> return
        }
        val app = context.applicationContext as AxiHubApp
        app.notifier.answered(sessionId, peer, accept)
        // confirm_pairing does not touch the network, so it returns at once; goAsync keeps the
        // process alive until the background call is done.
        val pending = goAsync()
        app.controller.answer(sessionId, accept).invokeOnCompletion { pending.finish() }
    }

    companion object {
        const val ACTION_ACCEPT = "dev.axihub.action.PAIRING_ACCEPT"
        const val ACTION_DECLINE = "dev.axihub.action.PAIRING_DECLINE"
        const val EXTRA_SESSION = "session_id"
        const val EXTRA_PEER = "peer_name"
    }
}
