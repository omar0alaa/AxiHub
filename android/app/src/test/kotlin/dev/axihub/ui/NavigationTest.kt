package dev.axihub.ui

import dev.axihub.ui.nav.Destination
import dev.axihub.ui.nav.Destination.AddDevice
import dev.axihub.ui.nav.Destination.Details
import dev.axihub.ui.nav.Destination.Device
import dev.axihub.ui.nav.Destination.History
import dev.axihub.ui.nav.Destination.Home
import dev.axihub.ui.nav.Destination.Settings
import dev.axihub.ui.nav.Destination.Setup
import dev.axihub.ui.nav.Destination.ThisDevice
import dev.axihub.ui.nav.Move
import dev.axihub.ui.nav.Navigation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class NavigationTest {
    @Test
    fun `home is the bottom of the stack, pages push on it and back pops`() {
        var s = Navigation.initial(setupSeen = true)
        assertEquals(listOf(Home), s)
        s = Navigation.open(s, Device("a"))
        s = Navigation.open(s, History("a"))
        assertEquals(listOf(Home, Device("a"), History("a")), s)
        assertEquals(listOf(Home, Device("a")), Navigation.back(s))
        assertNull("back from home closes the app", Navigation.back(listOf(Home)))
        assertEquals("opening home clears the stack", listOf(Home), Navigation.open(s, Home))
    }

    @Test
    fun `opening a page already in the stack goes back to it`() {
        val s = listOf(Home, Device("a"), Details("a"), Settings)
        assertEquals(listOf(Home, Device("a")), Navigation.open(s, Device("a")))
        assertEquals(s, Navigation.open(s, Settings))
    }

    @Test
    fun `first run starts in setup, its steps replace each other, and it ends at home`() {
        var s = Navigation.initial(setupSeen = false)
        assertEquals(listOf(Setup()), s)
        s = Navigation.replace(s, Setup("battery"))
        assertEquals(listOf(Setup("battery")), s)
        assertEquals("a lone step goes home on back", listOf(Home), Navigation.back(s))
        assertNull("the welcome step closes the app", Navigation.back(listOf(Setup())))
        assertEquals(listOf(Home), Navigation.finishSetup())
    }

    @Test
    fun `an unpaired device loses its pages, this device's own history stays`() {
        val s = listOf(Home, Device("gone"), Details("gone"))
        assertEquals(listOf(Home), Navigation.reconcile(s, setOf("other"), selfId = "me"))
        assertEquals(listOf(Home, History("me")), Navigation.reconcile(listOf(Home, History("me")), emptySet(), selfId = "me"))
        assertEquals(listOf(Home, Device("kept")), Navigation.reconcile(listOf(Home, Device("kept")), setOf("kept"), selfId = null))
    }

    @Test
    fun `picking a device up from home and putting it down are their own moves`() {
        assertEquals(Move.PICK_UP, Navigation.move(Home, Device("a"), back = false))
        assertEquals(Move.PUT_DOWN, Navigation.move(Device("a"), Home, back = true))
        assertEquals(Move.PUSH, Navigation.move(Device("a"), History("a"), back = false))
        assertEquals(Move.POP, Navigation.move(History("a"), Device("a"), back = true))
        assertEquals(Move.PUSH, Navigation.move(Home, AddDevice, back = false))
        assertEquals(Move.REPLACE, Navigation.move(Setup("battery"), Setup("autolaunch"), back = false))
    }

    @Test
    fun `destinations survive being saved as text`() {
        val all = listOf(
            Home, Device("abc"), Details("abc"), History("abc"), ThisDevice, AddDevice, Destination.Transfers, Settings,
            Destination.AppModes, Destination.Log, Setup(), Setup("battery", flow = false),
        )
        for (d in all) assertEquals(d, Destination.decode(d.encode()))
        assertEquals("device:abc", Device("abc").encode())
        assertEquals("an old saved stack with a tab still opens the device", Device("abc"), Destination.decode("device:abc:notifications"))
        assertNull(Destination.decode("nonsense"))
    }
}
