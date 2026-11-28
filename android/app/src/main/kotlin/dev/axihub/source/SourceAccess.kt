package dev.axihub.source

import android.Manifest
import android.app.NotificationManager
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.Environment
import androidx.core.content.ContextCompat
import dev.axihub.hub.LocalPrefs
import dev.axihub.setup.Brand
import dev.axihub.setup.SystemAccess

/**
 * What this device may do as a source (docs/10: sms, calls, media, storage, screen), read from
 * the system. Every source is optional and off until the user switches it on in Settings; the
 * permissions are asked then, never at install.
 */
data class SourceGrants(
    val sdkInt: Int,
    val brand: Brand,
    /** The device has a phone line (the tablet has none). */
    val telephony: Boolean,
    val readSms: Boolean,
    val sendSms: Boolean,
    val contacts: Boolean,
    val phoneState: Boolean,
    val callLog: Boolean,
    val answerCalls: Boolean,
    val callPhone: Boolean,
    /** Do Not Disturb access: needed to silence the ringer. */
    val notificationPolicy: Boolean,
    /** Notification access (also what lets AxiHub read the players' media sessions). */
    val notificationAccess: Boolean,
    /** All files access (MANAGE_EXTERNAL_STORAGE). */
    val allFiles: Boolean,
    /** Photos, videos and music through MediaStore (the fallback without all files access). */
    val media: Boolean,
    /** Android 13+: "Allow restricted settings" for this sideloaded app. */
    val restricted: SystemAccess.RestrictedSettings,
) {
    /** What a sink needs from this phone for texts: read them, and send them. */
    val smsReady: Boolean get() = telephony && readSms && sendSms
    val callsReady: Boolean get() = telephony && phoneState
}

/** The flags the hub starts with (HubConfig, docs/10 "What each shell builds"). Pure, tested. */
data class StartFlags(
    val smsSource: Boolean,
    val callsSource: Boolean,
    val mediaSource: Boolean,
    val screenSource: Boolean,
    val screenSink: Boolean = true,
) {
    companion object {
        /**
         * `sms_source` and `calls_source` only on a device with a phone line whose user switched
         * them on and granted what they need; `media_source` when notification access is granted
         * (that is what lets AxiHub see the players); `screen_source` when the user switched it on;
         * `screen_sink` always.
         */
        fun of(g: SourceGrants, prefs: LocalPrefs) = StartFlags(
            smsSource = prefs.smsSource && g.smsReady,
            callsSource = prefs.callsSource && g.callsReady,
            mediaSource = g.notificationAccess,
            screenSource = prefs.screenSource,
        )
    }
}

object SourceAccess {
    /** The runtime permissions behind each switch, asked when the user turns it on. */
    val SMS_PERMISSIONS = listOf(Manifest.permission.READ_SMS, Manifest.permission.SEND_SMS, Manifest.permission.READ_PHONE_STATE)
    val CALLS_PERMISSIONS = listOf(Manifest.permission.READ_PHONE_STATE, Manifest.permission.READ_CALL_LOG, Manifest.permission.ANSWER_PHONE_CALLS, Manifest.permission.CALL_PHONE)
    const val CONTACTS_PERMISSION = Manifest.permission.READ_CONTACTS

    fun mediaPermissions(sdk: Int = Build.VERSION.SDK_INT): List<String> =
        if (sdk >= 33) listOf(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO, Manifest.permission.READ_MEDIA_AUDIO)
        else listOf(Manifest.permission.READ_EXTERNAL_STORAGE)

    fun read(context: Context): SourceGrants {
        fun has(p: String) = ContextCompat.checkSelfPermission(context, p) == PackageManager.PERMISSION_GRANTED
        val nm = context.getSystemService(NotificationManager::class.java)
        return SourceGrants(
            sdkInt = Build.VERSION.SDK_INT,
            brand = Brand.detect(Build.MANUFACTURER, Build.BRAND),
            telephony = hasTelephony(context),
            readSms = has(Manifest.permission.READ_SMS),
            sendSms = has(Manifest.permission.SEND_SMS),
            contacts = has(Manifest.permission.READ_CONTACTS),
            phoneState = has(Manifest.permission.READ_PHONE_STATE),
            callLog = has(Manifest.permission.READ_CALL_LOG),
            answerCalls = has(Manifest.permission.ANSWER_PHONE_CALLS),
            callPhone = has(Manifest.permission.CALL_PHONE),
            notificationPolicy = runCatching { nm.isNotificationPolicyAccessGranted }.getOrDefault(false),
            notificationAccess = dev.axihub.sync.AxiNotificationListener.isGranted(context),
            allFiles = allFiles(),
            media = mediaPermissions().all { has(it) },
            restricted = SystemAccess.restrictedSettings(context),
        )
    }

    /**
     * All files access. Android 10 has no such access (it shares the media collections only), so
     * there it is always false. Robolectric's shadow can throw here; that reads as not granted.
     */
    fun allFiles(): Boolean =
        Build.VERSION.SDK_INT >= 30 && runCatching { Environment.isExternalStorageManager() }.getOrDefault(false)

    /** A phone line: telephony that can place calls (a Wi-Fi tablet reports none). */
    fun hasTelephony(context: Context): Boolean {
        val pm = context.packageManager
        val feature = if (Build.VERSION.SDK_INT >= 33) PackageManager.FEATURE_TELEPHONY_CALLING else PackageManager.FEATURE_TELEPHONY
        return pm.hasSystemFeature(feature)
    }
}
