package dev.axihub.setup

import android.Manifest
import android.app.ActivityManager
import android.app.AppOpsManager
import android.app.NotificationManager
import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import dev.axihub.hub.PairingNotifier

/** Reads [SystemChecks] and opens system settings screens. */
object SystemAccess {
    fun read(context: Context): SystemChecks {
        val pm = context.getSystemService(PowerManager::class.java)
        val am = context.getSystemService(ActivityManager::class.java)
        val nm = context.getSystemService(NotificationManager::class.java)
        val permission = Build.VERSION.SDK_INT < 33 ||
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
        val channel = nm.getNotificationChannel(PairingNotifier.CHANNEL)
        return SystemChecks(
            sdkInt = Build.VERSION.SDK_INT,
            brand = Brand.detect(Build.MANUFACTURER, Build.BRAND),
            notificationsAllowed = permission && NotificationManagerCompat.from(context).areNotificationsEnabled(),
            pairingChannelEnabled = channel == null || channel.importance != NotificationManager.IMPORTANCE_NONE,
            batteryOptimizationExempt = pm.isIgnoringBatteryOptimizations(context.packageName),
            backgroundRestricted = am.isBackgroundRestricted,
        )
    }

    /** Whether the system has been letting AxiHub start by itself (see [AutoStart]). */
    fun autoStart(context: Context, evidence: dev.axihub.hub.StartEvidence, now: Long = System.currentTimeMillis()): AutoStartCheck {
        val info = runCatching { context.packageManager.getPackageInfo(context.packageName, 0) }.getOrNull()
            ?: return AutoStartCheck(AutoStartState.UNKNOWN)
        val bootTime = now - android.os.SystemClock.elapsedRealtime()
        return AutoStart.assess(evidence, info.firstInstallTime, info.lastUpdateTime, bootTime, now)
    }

    /** Whether this device is on Wi-Fi or Ethernet, where AxiHub finds devices nearby. */
    fun onLocalNetwork(context: Context): Boolean {
        val cm = context.getSystemService(android.net.ConnectivityManager::class.java) ?: return false
        val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return false
        return caps.hasTransport(android.net.NetworkCapabilities.TRANSPORT_WIFI) || caps.hasTransport(android.net.NetworkCapabilities.TRANSPORT_ETHERNET)
    }

    /** Tries each target in order; returns a description of what opened, or null. */
    fun open(context: Context, targets: List<SettingsTarget>): String? {
        for (t in targets) {
            val intent = intentFor(context, t).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            try {
                context.startActivity(intent)
                return describe(t)
            } catch (_: ActivityNotFoundException) {
            } catch (_: SecurityException) {
                // Vendor screens are often not exported to other apps.
            }
        }
        return null
    }

    fun intentFor(context: Context, target: SettingsTarget): Intent = when (target) {
        is SettingsTarget.Component -> Intent().setComponent(ComponentName(target.pkg, target.cls))
        is SettingsTarget.Action ->
            if (target.withPackage) Intent(target.action, Uri.parse("package:${context.packageName}")) else Intent(target.action)
        SettingsTarget.AppDetails ->
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}"))
    }

    /** The direct "Stop optimising battery usage?" dialog, else the list of apps. */
    fun batteryTargets() = listOf(
        SettingsTarget.Action(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, withPackage = true),
        SettingsTarget.Action(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS),
        SettingsTarget.AppDetails,
    )

    fun openNotificationSettings(context: Context): Boolean {
        val intent = Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
            .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return try {
            context.startActivity(intent); true
        } catch (_: ActivityNotFoundException) {
            open(context, listOf(SettingsTarget.AppDetails)) != null
        }
    }

    /** Whether "Allow restricted settings" is needed and done (Android 13 and later, sideloaded apps). */
    enum class RestrictedSettings {
        /** Before Android 13 there is no such step. */
        NOT_NEEDED,
        /** The user allowed restricted settings for AxiHub. */
        ALLOWED,
        /** Not allowed (or Android does not say): the notification-access switch may be greyed out. */
        MAYBE_BLOCKED,
    }

    fun restrictedSettings(context: Context): RestrictedSettings {
        if (Build.VERSION.SDK_INT < 33) return RestrictedSettings.NOT_NEEDED
        val ops = context.getSystemService(AppOpsManager::class.java)
        val mode = runCatching {
            @Suppress("DEPRECATION")
            ops.unsafeCheckOpNoThrow("android:access_restricted_settings", context.applicationInfo.uid, context.packageName)
        }.getOrNull()
        return if (mode == AppOpsManager.MODE_ALLOWED) RestrictedSettings.ALLOWED else RestrictedSettings.MAYBE_BLOCKED
    }

    /** The notification-access switch for AxiHub itself where the system has that screen, else the list. */
    fun openNotificationAccess(context: Context): Boolean {
        val component = android.content.ComponentName(context, dev.axihub.sync.AxiNotificationListener::class.java)
        val direct = if (Build.VERSION.SDK_INT >= 30) {
            Intent(Settings.ACTION_NOTIFICATION_LISTENER_DETAIL_SETTINGS)
                .putExtra(Settings.EXTRA_NOTIFICATION_LISTENER_COMPONENT_NAME, component.flattenToString())
        } else {
            null
        }
        for (intent in listOfNotNull(direct, Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))) {
            try {
                context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                return true
            } catch (_: ActivityNotFoundException) {
            } catch (_: SecurityException) {
            }
        }
        return open(context, listOf(SettingsTarget.AppDetails)) != null
    }

    private fun describe(t: SettingsTarget) = when (t) {
        is SettingsTarget.Component -> t.cls.substringAfterLast('.')
        is SettingsTarget.Action -> t.action
        SettingsTarget.AppDetails -> "app info"
    }
}
