package dev.axihub.ui

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import dev.axihub.core.CallDirection
import dev.axihub.core.CallInfo
import dev.axihub.core.CallKind
import dev.axihub.core.CallRecord
import dev.axihub.core.CallState
import dev.axihub.core.Capability
import dev.axihub.core.CapabilityRole
import dev.axihub.core.DeviceType
import dev.axihub.core.MediaAction
import dev.axihub.core.MediaPlayback
import dev.axihub.core.MediaSession
import dev.axihub.core.MediaState
import dev.axihub.core.MediaVolume
import dev.axihub.core.PairedDevice
import dev.axihub.core.PhoneApps
import dev.axihub.core.SimInfo
import dev.axihub.core.SmsDirection
import dev.axihub.core.SmsKind
import dev.axihub.core.SmsMessage
import dev.axihub.core.SmsStatus
import dev.axihub.core.StorageEntry
import dev.axihub.core.StorageRoot
import dev.axihub.core.StorageRootKind
import dev.axihub.sync.Caps
import dev.axihub.sync.FakePhoneGateway
import java.io.File

/**
 * Synthetic phase 3 content for the debug demo, the screen renders and the tests. The people,
 * numbers, songs and files are invented (+1 555 01xx); nothing here is anyone's data, and it only
 * ever fills a [FakePhoneGateway], never the core.
 */
object PhoneSeed {
    private fun cap(id: String, vararg roles: CapabilityRole) = Capability(id, roles.toList(), 1u)

    private val phase3Phone = listOf(
        cap(Caps.SMS, CapabilityRole.SOURCE, CapabilityRole.SINK), cap(Caps.CALLS, CapabilityRole.SOURCE, CapabilityRole.SINK),
        cap(Caps.MEDIA, CapabilityRole.SOURCE, CapabilityRole.SINK), cap(Caps.STORAGE, CapabilityRole.SOURCE, CapabilityRole.SINK), cap(Caps.SCREEN, CapabilityRole.SOURCE, CapabilityRole.SINK),
    )
    private val phase3Computer = listOf(
        cap(Caps.SMS, CapabilityRole.SINK), cap(Caps.CALLS, CapabilityRole.SINK), cap(Caps.MEDIA, CapabilityRole.SOURCE, CapabilityRole.SINK),
        cap(Caps.STORAGE, CapabilityRole.SOURCE, CapabilityRole.SINK), cap(Caps.SCREEN, CapabilityRole.SINK),
    )
    private val phase3Tablet = listOf(
        cap(Caps.SMS, CapabilityRole.SINK), cap(Caps.CALLS, CapabilityRole.SINK), cap(Caps.MEDIA, CapabilityRole.SOURCE, CapabilityRole.SINK),
        cap(Caps.STORAGE, CapabilityRole.SOURCE, CapabilityRole.SINK), cap(Caps.SCREEN, CapabilityRole.SOURCE, CapabilityRole.SINK),
    )

    /** This device's own capabilities: every phase 3 sink. */
    val selfSinks = listOf(cap(Caps.SMS, CapabilityRole.SINK), cap(Caps.CALLS, CapabilityRole.SINK), cap(Caps.MEDIA, CapabilityRole.SINK), cap(Caps.STORAGE, CapabilityRole.SINK), cap(Caps.SCREEN, CapabilityRole.SINK))

    /** A second phone, for the phone's drill-down renders (a phone looking at another phone's texts and calls). */
    val SPARE = "d4".repeat(32)

    /** The demo's devices with phase 3: the phone is the line, the computers serve folders and play, the tablet its screen. */
    fun devices(selfType: DeviceType, now: Long, spare: Boolean = false): List<PairedDevice> {
        val base = Demo.devices(selfType, now).map { d ->
            when (d.id) {
                Demo.PHONE -> d.copy(capabilities = d.capabilities + phase3Phone, model = "Pixel 9", status = d.status?.copy(wifiName = "Home Wi-Fi"))
                Demo.TABLET -> d.copy(capabilities = d.capabilities + phase3Tablet, model = "MatePad 11.5 S", status = d.status?.copy(wifiName = "Home Wi-Fi"))
                Demo.PC -> d.copy(capabilities = d.capabilities + phase3Computer, model = "Desktop PC")
                else -> d.copy(capabilities = d.capabilities + phase3Computer)
            }
        }
        if (!spare) return base
        val phone = Demo.devices(DeviceType.TABLET, now).first { it.id == Demo.PHONE }
        return base + phone.copy(id = SPARE, name = "Work phone", capabilities = phone.capabilities + phase3Phone)
    }

    private fun sms(source: String, id: String, thread: String, address: String, name: String?, dir: SmsDirection, body: String, time: Long, read: Boolean = true, status: SmsStatus = if (dir == SmsDirection.INCOMING) SmsStatus.RECEIVED else SmsStatus.SENT, attachments: UInt = 0u) =
        SmsMessage(source, id, 0u, thread, address, name, dir, body, attachments, if (attachments > 0u) SmsKind.MMS else SmsKind.SMS, time.toULong(), read, status, 0u)

    fun seed(fake: FakePhoneGateway, source: String, now: Long, pictures: File?) {
        val min = 60_000L
        val day = 86_400_000L
        val inn = SmsDirection.INCOMING
        val out = SmsDirection.OUTGOING
        fake.sims[source] = listOf(SimInfo(0u, "Personal"), SimInfo(1u, "Work"))
        fake.phoneApps[source] = PhoneApps(messagingAppId = MESSAGING_APP, dialerAppId = DIALER_APP)
        fake.messages[source] = mutableListOf(
            sms(source, "s1", "1", "+1 555 0142", "Maya Okafor", out, "Perfect. Can I bring the salad anyway?", now - 39 * min),
            sms(source, "s2", "1", "+1 555 0142", "Maya Okafor", inn, "If you insist. The lemon one, please.", now - 36 * min),
            sms(source, "s3", "1", "+1 555 0142", "Maya Okafor", out, "Lemon one it is. Should I pick up Sam on the way?", now - 6 * min, status = SmsStatus.FAILED),
            sms(source, "s4", "1", "+1 555 0142", "Maya Okafor", inn, "Sam's getting a ride with Daniel.", now - 4 * min, read = false),
            sms(source, "s5", "1", "+1 555 0142", "Maya Okafor", inn, "Are you still bringing the salad? We're 8 now, not 7.", now - 3 * min, read = false),
            sms(source, "s6", "2", "+1 555 0123", "Mum", out, "That's wonderful. Call you tomorrow!", now - 130 * min),
            sms(source, "s7", "3", "+1 555 0187", "Daniel Reyes", out, "Got it, thanks. Safe trip!", now - 206 * min),
            sms(source, "s8", "4", "72000", null, inn, "Your verification code is 482913. It expires in 10 minutes.", now - 278 * min),
            sms(source, "s9", "5", "+1 555 0168", "Bright Smile Dental", out, "C", now - day - 60 * min),
            sms(source, "s10", "6", "+1 555 0175", "Sam Carter", out, "Great, see you there.", now - 2 * day),
            sms(source, "s11", "7", "+1 555 0199", null, inn, "Your parcel is waiting at the pickup point on King Street.", now - 3 * day),
            sms(source, "s12", "8", "+1 555 0131", "Priya Shah", inn, "Book club moved to Thursday, same place.", now - 4 * day, attachments = 2u),
        )
        fake.callLog[source] = mutableListOf(
            CallRecord(source, "l1", 1u, "+1 555 0187", "Daniel Reyes", CallKind.MISSED, (now - 89 * min).toULong(), 0u, 0u),
            CallRecord(source, "l2", 2u, "+1 555 0199", null, CallKind.DECLINED, (now - 181 * min).toULong(), 0u, 0u),
            CallRecord(source, "l3", 3u, "+1 555 0168", "Bright Smile Dental", CallKind.INCOMING, (now - 301 * min).toULong(), 151u, 0u),
            CallRecord(source, "l4", 4u, "+1 555 0142", "Maya Okafor", CallKind.OUTGOING, (now - 516 * min).toULong(), 768u, 1u),
            CallRecord(source, "l5", 5u, "+1 555 0123", "Mum", CallKind.INCOMING, (now - day - 160 * min).toULong(), 1450u, 0u),
            CallRecord(source, "l6", 6u, "+1 555 0175", "Sam Carter", CallKind.MISSED, (now - day - 766 * min).toULong(), 0u, 0u),
            CallRecord(source, "l7", 7u, "+1 555 0131", "Priya Shah", CallKind.OUTGOING, (now - 3 * day).toULong(), 95u, 0u),
        )
        val art1 = pictures?.let { picture(File(it, "art-slow-tide.jpg"), 0xFFD9915B.toInt(), 0xFFB7642E.toInt(), 0xFF8C4A22.toInt()) }
        val art2 = pictures?.let { picture(File(it, "art-episode.jpg"), 0xFF8FB4C8.toInt(), 0xFF3E6B4E.toInt(), 0xFF2A4A36.toInt()) }
        if (art1 != null) fake.artFiles["a1"] = art1
        if (art2 != null) fake.artFiles["a2"] = art2
        fake.media[source] = MediaState(
            source,
            listOf(
                MediaSession("m1", "com.spotify.music", "Spotify", "Slow Tide", "The Paper Lanterns", "Harbour Lights", 225_000u, 72_000u, now.toULong(), 1.0, MediaPlayback.PLAYING, "a1", listOf(MediaAction.TOGGLE, MediaAction.NEXT, MediaAction.PREVIOUS, MediaAction.SEEK)),
                MediaSession("m2", "com.example.podcasts", "Podcasts", "Episode 112: Making do", "Small Rooms", "", 3_000_000u, 900_000u, now.toULong(), 1.0, MediaPlayback.PAUSED, "a2", listOf(MediaAction.TOGGLE)),
            ),
            MediaVolume(9u, 15u, false), now.toULong(),
        )
    }

    fun seedComputer(fake: FakePhoneGateway, pc: String, now: Long, pictures: File?) {
        val art = pictures?.let { picture(File(it, "art-northern.jpg"), 0xFFC9B79C.toInt(), 0xFFA98E6A.toInt(), 0xFF6F5A40.toInt()) }
        if (art != null) fake.artFiles["a3"] = art
        fake.media[pc] = MediaState(
            pc, listOf(MediaSession("m3", "spotify", "Spotify", "Northern Lines", "Ada Vale", "Field Notes", 251_000u, 103_000u, now.toULong(), 1.0, MediaPlayback.PLAYING, "a3", listOf(MediaAction.TOGGLE, MediaAction.NEXT, MediaAction.PREVIOUS, MediaAction.SEEK))),
            MediaVolume(40u, 100u, false), now.toULong(),
        )
        fake.rootsOf[pc] = listOf(StorageRoot("received", "Received files", StorageRootKind.FOLDER, null, null, true))
        val dune = pictures?.let { picture(File(it, "dune.jpg"), 0xFFB9CDE0.toInt(), 0xFFD98E4E.toInt(), 0xFFB86A33.toInt()) }
        val lake = pictures?.let { picture(File(it, "lake.jpg"), 0xFFBFD8EA.toInt(), 0xFF3F6E4A.toInt(), 0xFF2C4F5E.toInt()) }
        fake.folders[pc] = mapOf(
            "received" to mapOf(
                "" to listOf(
                    StorageEntry("Hegra at sunset.jpg", "Hegra at sunset.jpg", false, 6_800_000u, (now - 60 * 60_000).toULong(), "image/jpeg", true, null),
                    StorageEntry("Receipt.pdf", "Receipt.pdf", false, 400_000u, (now - 90 * 60_000).toULong(), "application/pdf", false, null),
                    StorageEntry("IMG_20261114_184512.jpg", "IMG_20261114_184512.jpg", false, 2_300_000u, (now - 3 * 3_600_000).toULong(), "image/jpeg", true, null),
                    StorageEntry("Contract draft v3.docx", "Contract draft v3.docx", false, 300_000u, (now - 5 * 3_600_000).toULong(), null, false, null),
                ),
            ),
        )
        dune?.let { fake.thumbFiles["Hegra at sunset.jpg"] = it }
        lake?.let { fake.thumbFiles["IMG_20261114_184512.jpg"] = it }
    }

    /** The phone's folders: with all files access (Internal storage, DCIM/Camera), or only its media collections. */
    fun seedPhoneFiles(fake: FakePhoneGateway, phone: String, now: Long, pictures: File?, allFiles: Boolean) {
        val palettes = listOf(
            Triple(0xFFB9CDE0.toInt(), 0xFFD98E4E.toInt(), 0xFFB86A33.toInt()), Triple(0xFFBFD8EA.toInt(), 0xFF3F6E4A.toInt(), 0xFF2C4F5E.toInt()),
            Triple(0xFFA9C4D8.toInt(), 0xFF496B47.toInt(), 0xFF2F4A3A.toInt()), Triple(0xFFE2C9A8.toInt(), 0xFFC98B55.toInt(), 0xFFA66A3C.toInt()),
        )
        val camera = (0 until 12).map { i ->
            val video = i == 2 || i == 7
            val name = "PXL_202611${(14 - i / 3).toString().padStart(2, '0')}_${(211802 - i * 3071).toString().padStart(6, '0')}${if (video) ".mp4" else ".jpg"}"
            pictures?.let { p -> val (a, b, c) = palettes[i % palettes.size]; fake.thumbFiles["DCIM/Camera/$name"] = picture(File(p, "cam$i.jpg"), a, b, c) }
            StorageEntry(name, "DCIM/Camera/$name", false, if (video) (48_600_000u + i.toULong() * 1_000_000u) else (3_400_000u - i.toULong() * 90_000u), (now - i * 5 * 3_600_000L).toULong(), if (video) "video/mp4" else "image/jpeg", true, if (video) (42_000u + i.toULong() * 10_000u) else null)
        }
        if (allFiles) {
            fake.rootsOf[phone] = listOf(
                StorageRoot("internal", "Internal storage", StorageRootKind.INTERNAL, 128_000_000_000u, 41_200_000_000u, true),
                StorageRoot("sd-0000", "SD card", StorageRootKind.REMOVABLE, 64_000_000_000u, 50_000_000_000u, true),
            )
            fake.folders[phone] = mapOf(
                "internal" to mapOf(
                    "" to listOf(StorageEntry("DCIM", "DCIM", true, 0u, now.toULong(), null, false, null), StorageEntry("Download", "Download", true, 0u, (now - 86_400_000).toULong(), null, false, null)),
                    "DCIM" to listOf(StorageEntry("Camera", "DCIM/Camera", true, 0u, now.toULong(), null, false, null)),
                    "DCIM/Camera" to camera,
                ),
            )
        } else {
            fake.rootsOf[phone] = listOf(
                StorageRoot("photos", "Photos and videos", StorageRootKind.FOLDER, null, null, false),
                StorageRoot("music", "Music and audio", StorageRootKind.FOLDER, null, null, false),
                StorageRoot("downloads", "Downloads", StorageRootKind.FOLDER, null, null, true),
            )
            fake.folders[phone] = mapOf("photos" to mapOf("" to listOf(StorageEntry("DCIM", "DCIM", true, 0u, now.toULong(), null, false, null))))
        }
    }

    /** The demo phone's messaging and dialler apps (what get_phone_apps names while texts and calls are shared). */
    const val MESSAGING_APP = "com.android.mms"
    const val DIALER_APP = "com.android.dialer"

    /**
     * The debug demo's phase 3 (Settings › Developer › Demo desk): the demo phone's texts, calls,
     * what it plays and its folders, the PC's player and received files. [pictures] is where the
     * synthetic album art and photos are drawn (the app's cache).
     */
    fun demoGateway(now: Long, pictures: File?): FakePhoneGateway = FakePhoneGateway().also { fake ->
        seed(fake, Demo.PHONE, now, pictures)
        seedPhoneFiles(fake, Demo.PHONE, now, pictures, allFiles = true)
        seedComputer(fake, Demo.PC, now, pictures)
        // Asked for its screen, the demo phone answers at once but sends no picture: the viewer waits.
        fake.screenAnswer = { dev.axihub.core.ScreenState.AWAITING_CONSENT }
    }

    fun ringing(phone: String, now: Long) = listOf(CallInfo(phone, "c1", CallState.RINGING, CallDirection.INCOMING, "+1 555 0142", "Maya Okafor", (now - 4_000).toULong(), null, 0u, null))
    fun inCall(phone: String, now: Long) = listOf(CallInfo(phone, "c1", CallState.ACTIVE, CallDirection.INCOMING, "+1 555 0142", "Maya Okafor", (now - 200_000).toULong(), (now - 187_000).toULong(), 0u, false))

    /** A flat synthetic picture (sky, land, a darker band): a stand-in for photos and album art. */
    fun picture(file: File, sky: Int, land: Int, shade: Int): String {
        if (!file.exists()) {
            file.parentFile?.mkdirs()
            val w = 400; val h = 300
            val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
            val c = Canvas(bmp)
            val p = Paint(Paint.ANTI_ALIAS_FLAG)
            c.drawColor(sky)
            p.color = land
            c.drawPath(Path().apply { moveTo(0f, h * 0.55f); cubicTo(w * 0.3f, h * 0.35f, w * 0.6f, h * 0.7f, w.toFloat(), h * 0.45f); lineTo(w.toFloat(), h.toFloat()); lineTo(0f, h.toFloat()); close() }, p)
            p.color = shade
            c.drawPath(Path().apply { moveTo(0f, h * 0.8f); cubicTo(w * 0.4f, h * 0.65f, w * 0.7f, h * 0.9f, w.toFloat(), h * 0.75f); lineTo(w.toFloat(), h.toFloat()); lineTo(0f, h.toFloat()); close() }, p)
            file.outputStream().use { bmp.compress(Bitmap.CompressFormat.JPEG, 90, it) }
        }
        return file.absolutePath
    }
}
