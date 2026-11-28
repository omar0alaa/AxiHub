package dev.axihub.ui.nav

/**
 * The places in the app. Devices are the top level: home is the desk, and a device's page is
 * the device picked up from it. Everything else is pushed on top and popped by system back.
 */
sealed interface Destination {
    data object Home : Destination

    /**
     * A paired device's page, at one of its papers (spec/phase3.md 1: overview, messages, calls,
     * files), and in Messages at one conversation ([thread]). On the tablet the papers lie beside
     * the device on one page; on the phone a paper other than the overview is its own pushed page.
     */
    data class Device(val id: String, val paper: String = OVERVIEW, val thread: String? = null) : Destination

    /** Another device's screen, seen here (basic view: the device's own AxiHub captures it). */
    data class Screen(val id: String) : Destination

    /** A paired device's details: connection, what it shares, its drawing, pairing. */
    data class Details(val id: String) : Destination

    /** A device's notification history (this device's own id for its own history). */
    data class History(val id: String) : Destination

    /** The page for the device in your hand. */
    data object ThisDevice : Destination
    data object AddDevice : Destination
    data object Transfers : Destination
    data object Settings : Destination
    data object AppModes : Destination
    data object Log : Destination

    /**
     * A setup step. In the first-run flow ([flow]) the steps replace each other and end at home;
     * opened from Settings, one step is shown and Done goes back.
     */
    data class Setup(val step: String = WELCOME, val flow: Boolean = true) : Destination

    /** The device this page is about, if any. */
    val deviceId: String? get() = when (this) {
        is Device -> id
        is Screen -> id
        is Details -> id
        is History -> id
        else -> null
    }

    fun encode(): String = when (this) {
        Home -> "home"
        is Device -> "device:$id" + (if (paper != OVERVIEW || thread != null) ":$paper" else "") + (thread?.let { ":$it" } ?: "")
        is Screen -> "screen:$id"
        is Details -> "details:$id"
        is History -> "history:$id"
        ThisDevice -> "self"
        AddDevice -> "add"
        Transfers -> "transfers"
        Settings -> "settings"
        AppModes -> "apps"
        Log -> "log"
        is Setup -> "setup:$step:${if (flow) "flow" else "one"}"
    }

    companion object {
        const val WELCOME = "welcome"
        const val OVERVIEW = "overview"
        private val PAPERS = setOf(OVERVIEW, "messages", "calls", "files")

        fun decode(s: String): Destination? {
            val head = s.substringBefore(':')
            val rest = s.substringAfter(':', "")
            return when (head) {
                "home" -> Home
                "device" -> rest.takeIf { it.isNotEmpty() }?.split(':', limit = 3)?.let { p ->
                    // An older saved stack held a tab here ("notifications", "files"): only papers count.
                    Device(p[0], p.getOrNull(1)?.takeIf { it in PAPERS } ?: OVERVIEW, p.getOrNull(2)?.ifEmpty { null })
                }
                "screen" -> rest.takeIf { it.isNotEmpty() }?.let { Screen(it) }
                "details" -> rest.takeIf { it.isNotEmpty() }?.let { Details(it) }
                "history" -> rest.takeIf { it.isNotEmpty() }?.let { History(it) }
                "self" -> ThisDevice
                "add" -> AddDevice
                "transfers" -> Transfers
                "settings" -> Settings
                "apps" -> AppModes
                "log" -> Log
                "setup" -> Setup(rest.substringBefore(':').ifEmpty { WELCOME }, rest.substringAfter(':', "flow") != "one")
                else -> null
            }
        }
    }
}

/** How a change of page moves (spec/android.md section 6). */
enum class Move { PICK_UP, PUT_DOWN, PUSH, POP, REPLACE }

/** The back stack, as pure functions so it can be tested. Home is always at the bottom. */
object Navigation {
    fun initial(setupSeen: Boolean): List<Destination> =
        if (setupSeen) listOf(Destination.Home) else listOf(Destination.Setup())

    fun open(stack: List<Destination>, dest: Destination): List<Destination> {
        if (stack.lastOrNull() == dest) return stack
        if (dest == Destination.Home) return listOf(Destination.Home)
        // Opening a page that is already lower in the stack goes back to it.
        val at = stack.indexOf(dest)
        if (at >= 0) return stack.take(at + 1)
        return stack + dest
    }

    /** Replaces the top page (a step within a flow). */
    fun replace(stack: List<Destination>, dest: Destination): List<Destination> =
        if (stack.isEmpty()) listOf(dest) else stack.dropLast(1) + dest

    /** The stack after the system back gesture, or null when the app should close. */
    fun back(stack: List<Destination>): List<Destination>? {
        if (stack.size > 1) return stack.dropLast(1)
        // The first-run flow's first step closes the app; any other lone page goes home.
        val only = stack.singleOrNull() ?: return null
        return if (only == Destination.Home || (only is Destination.Setup && only.step == Destination.WELCOME)) null else listOf(Destination.Home)
    }

    /** Ends the first-run flow at home. */
    fun finishSetup(): List<Destination> = listOf(Destination.Home)

    /** Drops the pages of devices that are no longer paired. [selfId]'s own history stays. */
    fun reconcile(stack: List<Destination>, pairedIds: Set<String>, selfId: String?): List<Destination> {
        val kept = stack.filter { d -> d.deviceId.let { it == null || it in pairedIds || it == selfId } }
        return kept.ifEmpty { listOf(Destination.Home) }
    }

    /**
     * How to animate from [from] to [to]: picking a device up from home, putting it down, or a
     * push or pop. A device's page opened at another paper (from a notification) pushes.
     */
    fun move(from: Destination?, to: Destination, back: Boolean): Move = when {
        from is Destination.Setup && to is Destination.Setup -> Move.REPLACE
        from == Destination.Home && to is Destination.Device && to.paper == Destination.OVERVIEW && !back -> Move.PICK_UP
        from is Destination.Device && from.paper == Destination.OVERVIEW && to == Destination.Home && back -> Move.PUT_DOWN
        back -> Move.POP
        else -> Move.PUSH
    }
}
