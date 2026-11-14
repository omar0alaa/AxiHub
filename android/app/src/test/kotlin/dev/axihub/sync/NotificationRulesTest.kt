package dev.axihub.sync

import dev.axihub.core.PostedNotification
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Which local notifications are handed to the hub (contract: the shell filters before notification_posted). */
class NotificationRulesTest {
    private val own = "dev.axihub"

    private fun facts(
        pkg: String = "com.whatsapp",
        ongoing: Boolean = false,
        fgs: Boolean = false,
        summary: Boolean = false,
        localOnly: Boolean = false,
        category: String? = "msg",
        title: String = "Sara",
        text: String = "Are we still on for 7?",
        presentation: Boolean = false,
    ) = NotificationFacts(pkg, "0|$pkg|1|null|10123", ongoing, fgs, summary, localOnly, category, title, text, presentation)

    @Test
    fun `an ordinary message is forwarded`() {
        assertNull(NotificationRules.skipReason(facts(), own))
        assertTrue(NotificationRules.shouldForward(facts(category = null), own))
    }

    @Test
    fun `ongoing, service, summary and local-only notifications stay here`() {
        assertEquals("ongoing", NotificationRules.skipReason(facts(ongoing = true), own))
        assertEquals("a service notification", NotificationRules.skipReason(facts(fgs = true), own))
        assertEquals("a group summary", NotificationRules.skipReason(facts(summary = true), own))
        assertEquals("marked local only by its app", NotificationRules.skipReason(facts(localOnly = true), own))
    }

    @Test
    fun `media, progress, calls and system status are not news`() {
        for (c in listOf("transport", "progress", "service", "sys", "call", "navigation", "stopwatch")) {
            assertFalse(c, NotificationRules.shouldForward(facts(category = c), own))
        }
        for (c in listOf("msg", "email", "event", "reminder", "social", "alarm")) {
            assertTrue(c, NotificationRules.shouldForward(facts(category = c), own))
        }
    }

    @Test
    fun `the hub's own notifications and its presentations of other devices' never go back`() {
        assertEquals("AxiHub's own", NotificationRules.skipReason(facts(pkg = own), own))
        // A presentation carries the marker even if it were ever posted by another package.
        assertEquals("an AxiHub presentation", NotificationRules.skipReason(facts(presentation = true), own))
    }

    @Test
    fun `an empty notification is skipped`() {
        assertEquals("no text", NotificationRules.skipReason(facts(title = " ", text = ""), own))
        assertTrue(NotificationRules.shouldForward(facts(title = "", text = "only text"), own))
    }

    @Test
    fun `chats read as their last messages, and long texts are cut`() {
        val msgs = (1..7).map { "Sara" to "message $it" } + (null to "no sender")
        assertEquals("Sara: message 4\nSara: message 5\nSara: message 6\nSara: message 7\nno sender", NotificationRules.chatText(msgs))
        val long = "x".repeat(NotificationRules.MAX_TEXT + 50)
        assertEquals(NotificationRules.MAX_TEXT, NotificationRules.clip(long).length)
        assertTrue(NotificationRules.clip(long).endsWith("…"))
        assertEquals("short", NotificationRules.clip("short"))
    }

    @Test
    fun `a re-post with the same content is not sent again, and only forwarded ones report removal`() {
        val t = ForwardTracker()
        val n = PostedNotification("k", "com.whatsapp", "WhatsApp", "Sara", "Hi", 1uL, emptyList(), null)
        assertTrue(t.shouldSend("k", ForwardTracker.fingerprint(n)))
        assertFalse("same content, a new timestamp", t.shouldSend("k", ForwardTracker.fingerprint(n.copy(time = 2uL, iconPng = byteArrayOf(1)))))
        assertTrue("new text", t.shouldSend("k", ForwardTracker.fingerprint(n.copy(text = "Hi again"))))
        assertTrue(t.removed("k"))
        assertFalse("already removed", t.removed("k"))
        assertFalse("never forwarded", t.removed("other"))
    }
}
