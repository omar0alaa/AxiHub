package dev.axihub.ui.nav

import dev.axihub.sync.DeviceTab

/** The places in the app. Devices are the top level: this device, then each paired one. */
sealed interface Destination {
    /** Compact layout only: the list of devices and the utility entries. */
    data object Home : Destination
    data object ThisDevice : Destination

    /** A paired device's page, on one of its views. */
    data class Device(val id: String, val tab: DeviceTab = DeviceTab.OVERVIEW) : Destination
    data object AddDevice : Destination
    data object Log : Destination
    data object Settings : Destination
    /** First-run setup, also reachable from Settings and from the "restricted" banner. */
    data object Setup : Destination
    /** This device's notifying apps and their sync modes (from This device). */
    data object NotificationApps : Destination

    val isTopLevel: Boolean get() = this != Home && this != Setup && this != NotificationApps

    /** The page without its view: a device's tabs are one place in the rail. */
    val place: Destination get() = if (this is Device && tab != DeviceTab.OVERVIEW) Device(id) else this

    fun encode(): String = when (this) {
        Home -> "home"
        ThisDevice -> "self"
        is Device -> if (tab == DeviceTab.OVERVIEW) "device:$id" else "device:$id:${tab.name.lowercase()}"
        AddDevice -> "add"
        Log -> "log"
        Settings -> "settings"
        Setup -> "setup"
        NotificationApps -> "apps"
    }

    companion object {
        fun decode(s: String): Destination? = when {
            s == "home" -> Home
            s == "self" -> ThisDevice
            s.startsWith("device:") -> {
                val rest = s.removePrefix("device:")
                val id = rest.substringBefore(':')
                val tab = rest.substringAfter(':', "").let { t -> DeviceTab.entries.firstOrNull { it.name.equals(t, ignoreCase = true) } }
                Device(id, tab ?: DeviceTab.OVERVIEW)
            }
            s == "add" -> AddDevice
            s == "log" -> Log
            s == "settings" -> Settings
            s == "setup" -> Setup
            s == "apps" -> NotificationApps
            else -> null
        }
    }
}

/**
 * The back stack, as pure functions so it can be tested. In the compact layout (phone) the
 * device list is the root and every page sits on top of it; in the expanded layout (tablet)
 * the rail is always visible, so the stack holds only the selected page (plus Setup).
 */
object Navigation {
    fun initial(compact: Boolean): List<Destination> =
        if (compact) listOf(Destination.Home) else listOf(Destination.ThisDevice)

    fun open(stack: List<Destination>, dest: Destination, compact: Boolean): List<Destination> {
        if (stack.lastOrNull() == dest) return stack
        if (!dest.isTopLevel) {
            return if (dest == Destination.Home) initial(compact) else stack + dest
        }
        return if (compact) listOf(Destination.Home, dest) else listOf(dest)
    }

    /** Switching a device page's view replaces the page instead of stacking views for back. */
    fun switchTab(stack: List<Destination>, id: String, tab: DeviceTab): List<Destination> {
        val top = stack.lastOrNull()
        if (top !is Destination.Device || top.id != id) return stack
        return stack.dropLast(1) + Destination.Device(id, tab)
    }

    /** The stack after the system back gesture, or null when the app should close. */
    fun back(stack: List<Destination>, compact: Boolean): List<Destination>? {
        if (stack.size > 1) return stack.dropLast(1)
        if (!compact && stack.firstOrNull() != Destination.ThisDevice) return listOf(Destination.ThisDevice)
        return null
    }

    /** Drops pages of devices that are no longer paired (unpaired here or by the other side). */
    fun reconcile(stack: List<Destination>, pairedIds: Set<String>, compact: Boolean): List<Destination> {
        val kept = stack.filter { it !is Destination.Device || it.id in pairedIds }
        return adapt(kept.ifEmpty { initial(compact) }, compact)
    }

    /** Converts a stack when the window changes between compact and expanded. */
    fun adapt(stack: List<Destination>, compact: Boolean): List<Destination> {
        return if (compact) {
            if (stack.firstOrNull() == Destination.Home) stack else listOf(Destination.Home) + stack
        } else {
            val rest = stack.filter { it != Destination.Home }
            rest.ifEmpty { listOf(Destination.ThisDevice) }
        }
    }

    /** The place selected in the rail (Setup counts as Settings, the apps page as This device). */
    fun selected(stack: List<Destination>): Destination? =
        stack.lastOrNull { it.isTopLevel }?.place ?: when (stack.lastOrNull()) {
            Destination.Setup -> Destination.Settings
            Destination.NotificationApps -> Destination.ThisDevice
            else -> null
        }
}
