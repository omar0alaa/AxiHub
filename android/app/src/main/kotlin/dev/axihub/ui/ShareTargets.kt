package dev.axihub.ui

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.drawable.IconCompat
import dev.axihub.core.ConnectionState
import dev.axihub.core.PairedDevice
import dev.axihub.ui.device.Kind
import dev.axihub.ui.device.Models

/**
 * Direct Share (spec/android.md 4.6): one sharing shortcut per awake device, with the AxiHub
 * badge the system adds, so a file goes straight to that device from the share sheet. The
 * "Send to device" target still works where Direct Share is not shown (HarmonyOS).
 */
object ShareTargets {
    const val PREFIX = "send-to-"
    private const val CATEGORY = "dev.axihub.category.SEND_TO_DEVICE"

    fun publish(context: Context, devices: List<PairedDevice>, drawings: Map<String, String>) {
        val awake = devices.filter { it.state == ConnectionState.ONLINE }
        runCatching {
            val stale = ShortcutManagerCompat.getDynamicShortcuts(context).map { it.id }
                .filter { id -> id.startsWith(PREFIX) && awake.none { PREFIX + it.id == id } }
            if (stale.isNotEmpty()) ShortcutManagerCompat.removeDynamicShortcuts(context, stale)
            for (d in awake) {
                val spec = Models.select(d.deviceType, d.platform, d.name, null, drawings[d.id])
                val shortcut = ShortcutInfoCompat.Builder(context, PREFIX + d.id)
                    .setShortLabel(d.name)
                    .setLongLived(true)
                    .setCategories(setOf(CATEGORY))
                    .setIcon(IconCompat.createWithAdaptiveBitmap(icon(spec)))
                    .setIntent(
                        Intent(context, MainActivity::class.java)
                            .setAction(MainActivity.ACTION_OPEN_DEVICE)
                            .putExtra(MainActivity.EXTRA_DEVICE, d.id),
                    )
                    .build()
                ShortcutManagerCompat.pushDynamicShortcut(context, shortcut)
            }
        }
    }

    /** The device drawn small on paper, for the adaptive icon (108 x 108, the middle 66 shown). */
    private fun icon(spec: dev.axihub.ui.device.ModelSpec): Bitmap {
        val size = 216
        val bmp = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        val c = Canvas(bmp)
        c.drawColor(0xFFEDECE8.toInt())
        val box = size * 0.46f
        val g = Models.fit(spec, box, box)
        val ox = (size - g.w) / 2f
        val oy = (size - g.h) / 2f
        val p = Paint(Paint.ANTI_ALIAS_FLAG)
        val m = spec
        val b = Models.box(m)
        p.color = when (m.body) {
            dev.axihub.ui.device.Body.GRAPHITE -> 0xFF2A2B2E.toInt()
            dev.axihub.ui.device.Body.CARBON -> 0xFF1D1D1F.toInt()
            dev.axihub.ui.device.Body.ALU -> 0xFFC9CBCE.toInt()
        }
        val s = g.s
        val frame = RectF(ox + b.frameX * s, oy + b.frameY * s, ox + (b.frameX + m.frameW) * s, oy + (b.frameY + m.frameH) * s)
        c.drawRoundRect(frame, m.corner * s, m.corner * s, p)
        m.base?.let { base ->
            val bx = ox + (b.w - base.w) / 2f * s
            c.drawRoundRect(RectF(bx, oy + (b.h - base.h) * s, bx + base.w * s, oy + b.h * s), 2f * s, 2f * s, p)
        }
        if (m.kind == Kind.DESKTOP) {
            val st = m.stand!!
            p.color = 0xFFC9CBCE.toInt()
            c.drawRect(ox + (m.frameW / 2f - st.neckW / 2f) * s, oy + m.frameH * s, ox + (m.frameW / 2f + st.neckW / 2f) * s, oy + (b.h - st.footH) * s, p)
            c.drawRect(ox + (m.frameW / 2f - st.footW / 2f) * s, oy + (b.h - st.footH) * s, ox + (m.frameW / 2f + st.footW / 2f) * s, oy + b.h * s, p)
        }
        p.color = 0xFF0C0D0F.toInt()
        val sc = g.screen
        c.drawRoundRect(RectF(ox + sc.x, oy + sc.y, ox + sc.x + sc.w, oy + sc.y + sc.h), g.screenR, g.screenR, p)
        return bmp
    }
}
