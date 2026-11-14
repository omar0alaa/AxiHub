package dev.axihub.ui

import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The same renders with the real core's phase 2 state (core 0.2.1: not available), in a JVM of its own. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35])
class ScreenRendersCore021 {
    @Test
    fun renderWithoutPhase2() = ScreenRenders().renderWithoutPhase2()
}
