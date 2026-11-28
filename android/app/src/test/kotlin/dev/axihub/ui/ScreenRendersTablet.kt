package dev.axihub.ui

import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The tablet's renders, in a JVM of their own (Robolectric keeps process-wide state between tests). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35])
class ScreenRendersTablet {
    @Test
    fun renderTablet() = ScreenRenders().renderTablet()
}
