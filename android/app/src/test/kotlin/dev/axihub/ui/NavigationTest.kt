package dev.axihub.ui

import dev.axihub.sync.DeviceTab
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.nav.Destination.AddDevice
import dev.axihub.ui.nav.Destination.Device
import dev.axihub.ui.nav.Destination.Home
import dev.axihub.ui.nav.Destination.Settings
import dev.axihub.ui.nav.Destination.Setup
import dev.axihub.ui.nav.Destination.ThisDevice
import dev.axihub.ui.nav.Navigation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class NavigationTest {
    @Test
    fun `phone - the device list is the root and back returns to it`() {
        var s = Navigation.initial(compact = true)
        s = Navigation.open(s, Device("a"), compact = true)
        assertEquals(listOf(Home, Device("a")), s)
        s = Navigation.open(s, Settings, compact = true)
        assertEquals("a page replaces a page", listOf(Home, Settings), s)
        s = Navigation.open(s, Setup, compact = true)
        assertEquals(listOf(Home, Settings, Setup), s)
        assertEquals(listOf(Home, Settings), Navigation.back(s, compact = true))
        assertNull("back from the list closes the app", Navigation.back(listOf(Home), compact = true))
    }

    @Test
    fun `tablet - the rail selects one page, back goes to this device, then closes`() {
        var s = Navigation.initial(compact = false)
        assertEquals(listOf(ThisDevice), s)
        s = Navigation.open(s, AddDevice, compact = false)
        assertEquals(listOf(AddDevice), s)
        assertEquals(listOf(ThisDevice), Navigation.back(s, compact = false))
        assertNull(Navigation.back(listOf(ThisDevice), compact = false))
        assertEquals(Settings, Navigation.selected(listOf(Setup)))
    }

    @Test
    fun `an unpaired device loses its page`() {
        assertEquals(listOf(Home), Navigation.reconcile(listOf(Home, Device("gone")), setOf("other"), compact = true))
        assertEquals(listOf(ThisDevice), Navigation.reconcile(listOf(Device("gone")), emptySet(), compact = false))
        assertEquals(listOf(Home, Device("kept")), Navigation.reconcile(listOf(Home, Device("kept")), setOf("kept"), compact = true))
    }

    @Test
    fun `rotating between layouts keeps the page`() {
        assertEquals(listOf(Device("a")), Navigation.adapt(listOf(Home, Device("a")), compact = false))
        assertEquals(listOf(Home, Device("a")), Navigation.adapt(listOf(Device("a")), compact = true))
        assertEquals(listOf(ThisDevice), Navigation.adapt(listOf(Home), compact = false))
    }

    @Test
    fun `destinations survive being saved as text`() {
        for (d in listOf(Home, ThisDevice, Device("abc"), Device("abc", DeviceTab.NOTIFICATIONS), Device("abc", DeviceTab.FILES), AddDevice, Destination.Log, Settings, Setup, Destination.NotificationApps)) {
            assertEquals(d, Destination.decode(d.encode()))
        }
        assertEquals("device:abc", Device("abc").encode())
        assertEquals(Device("abc"), Destination.decode("device:abc:nonsense"))
    }

    @Test
    fun `a device's tabs replace each other, are one place in the rail, and back leaves the page`() {
        var s = Navigation.open(Navigation.initial(compact = true), Device("a"), compact = true)
        s = Navigation.switchTab(s, "a", DeviceTab.NOTIFICATIONS)
        assertEquals(listOf(Home, Device("a", DeviceTab.NOTIFICATIONS)), s)
        assertEquals(Device("a"), Navigation.selected(s))
        assertEquals(listOf(Home), Navigation.back(s, compact = true))
        assertEquals("another device's tab is not switched", s, Navigation.switchTab(s, "b", DeviceTab.FILES))
        // A notification opens a tab directly.
        assertEquals(listOf(Device("a", DeviceTab.FILES)), Navigation.open(listOf(ThisDevice), Device("a", DeviceTab.FILES), compact = false))
        assertEquals(listOf(Home), Navigation.reconcile(listOf(Home, Device("a", DeviceTab.FILES)), emptySet(), compact = true))
    }

    @Test
    fun `the apps page sits on top of this device`() {
        val s = Navigation.open(listOf(ThisDevice), Destination.NotificationApps, compact = false)
        assertEquals(listOf(ThisDevice, Destination.NotificationApps), s)
        assertEquals(ThisDevice, Navigation.selected(s))
        assertEquals(listOf(ThisDevice), Navigation.back(s, compact = false))
    }
}
