package dev.axihub.ui.theme

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color

/**
 * The Tabletop colour tokens (design/tabletop/css/tokens.css, DESIGN.md section 2.1), both themes.
 * The room: a wall behind, a desk the devices stand on, paper lying on it, ink on the paper, one
 * accent for "you can act here", green only for the awake dot, and the devices' own materials.
 */
@Immutable
data class TtColors(
    val isDark: Boolean,
    // The room
    val wall: Color,
    val desk: Color,
    val deskEdge: Color,
    val deskLip: Color,
    val contact: Color,
    val ambient: Color,
    // Paper
    val paper: Color,
    val paper2: Color,
    val paper3: Color,
    val paperLine: Color,
    // Ink
    val ink: Color,
    val ink2: Color,
    val ink3: Color,
    val inkInv: Color,
    // Action
    val accent: Color,
    val accentInk: Color,
    val accentHover: Color,
    val onAccent: Color,
    val accentSoft: Color,
    val focus: Color,
    // Status
    val live: Color,
    val warn: Color,
    val danger: Color,
    val dangerSoft: Color,
    // Device materials (glass is glass in both themes)
    val glass: Color,
    val faceInk: Color,
    val faceInk2: Color,
    val faceInk3: Color,
    val faceLine: Color,
    val faceAccent: Color,
    val graphite: Color,
    val graphiteHi: Color,
    val carbon: Color,
    val carbonHi: Color,
    val alu: Color,
    val aluHi: Color,
    val aluLo: Color,
    val rim: Color,
    // Floating things
    val scrim: Color,
    val popShadow: Color,
) {
    /**
     * Paper lying on the desk. In dark, paper takes one more step of lightness than the shared
     * token or it disappears into the desk (spec/android.md section 2, proposed `--paper-on-desk`).
     */
    fun onDesk(): TtColors = if (!isDark) this else copy(
        paper = Color(0xFF29292C), paper2 = Color(0xFF323236), paper3 = Color(0xFF3A3A3F), paperLine = Color(0xFF36363A),
    )
}

private val faceInkBase = Color(0xFFF4F3EF)

val LightColors = TtColors(
    isDark = false,
    wall = Color(0xFFEDECE8),
    desk = Color(0xFFE0DED8),
    deskEdge = Color(0xFFD2CFC8),
    deskLip = Color(0xFFF7F6F2),
    contact = Color(0x4D1C1A16),
    ambient = Color(0x241C1A16),
    paper = Color(0xFFFFFFFF),
    paper2 = Color(0xFFF6F5F2),
    paper3 = Color(0xFFEDEBE7),
    paperLine = Color(0xFFE4E2DD),
    ink = Color(0xFF161615),
    ink2 = Color(0xFF57564F),
    ink3 = Color(0xFF737168),
    inkInv = Color(0xFFFFFFFF),
    accent = Color(0xFF2F5BFF),
    accentInk = Color(0xFF2448D8),
    accentHover = Color(0xFF2550F0),
    onAccent = Color(0xFFFFFFFF),
    accentSoft = Color(0xFFE3E9FF),
    focus = Color(0xFF2F5BFF),
    live = Color(0xFF18915A),
    warn = Color(0xFFA85A00),
    danger = Color(0xFFC8321F),
    dangerSoft = Color(0xFFFBE4E0),
    glass = Color(0xFF0C0D0F),
    faceInk = faceInkBase,
    faceInk2 = faceInkBase.copy(alpha = 0.70f),
    faceInk3 = faceInkBase.copy(alpha = 0.54f),
    faceLine = faceInkBase.copy(alpha = 0.14f),
    faceAccent = Color(0xFF8FA6FF),
    graphite = Color(0xFF2A2B2E),
    graphiteHi = Color(0xFF4A4C51),
    carbon = Color(0xFF1D1D1F),
    carbonHi = Color(0xFF3A3A3D),
    alu = Color(0xFFC9CBCE),
    aluHi = Color(0xFFE4E5E7),
    aluLo = Color(0xFFA7AAAE),
    rim = Color(0x00FFFFFF),
    scrim = Color(0x52161512),
    popShadow = Color(0x38141210),
)

val DarkColors = TtColors(
    isDark = true,
    wall = Color(0xFF111112),
    desk = Color(0xFF1D1D1F),
    deskEdge = Color(0xFF161617),
    deskLip = Color(0xFF2E2E31),
    contact = Color(0x9E000000),
    ambient = Color(0x5C000000),
    paper = Color(0xFF252528),
    paper2 = Color(0xFF2D2D30),
    paper3 = Color(0xFF37373A),
    paperLine = Color(0xFF343437),
    ink = Color(0xFFF1F0EC),
    ink2 = Color(0xFFB0AEA7),
    ink3 = Color(0xFF9C9A93),
    inkInv = Color(0xFF111112),
    accent = Color(0xFF7D97FF),
    accentInk = Color(0xFF9AAEFF),
    accentHover = Color(0xFF91A7FF),
    onAccent = Color(0xFF0D0E12),
    accentSoft = Color(0xFF232A44),
    focus = Color(0xFF9AAEFF),
    live = Color(0xFF3FC27E),
    warn = Color(0xFFE0A040),
    danger = Color(0xFFFF7A66),
    dangerSoft = Color(0xFF3A1F1B),
    glass = Color(0xFF050506),
    faceInk = faceInkBase,
    faceInk2 = faceInkBase.copy(alpha = 0.70f),
    faceInk3 = faceInkBase.copy(alpha = 0.54f),
    faceLine = faceInkBase.copy(alpha = 0.14f),
    faceAccent = Color(0xFF8FA6FF),
    graphite = Color(0xFF34363A),
    graphiteHi = Color(0xFF5A5D63),
    carbon = Color(0xFF2A2A2D),
    carbonHi = Color(0xFF4A4A4F),
    alu = Color(0xFF6E7176),
    aluHi = Color(0xFF8E9196),
    aluLo = Color(0xFF55585C),
    rim = Color(0x29FFFFFF),
    scrim = Color(0x8C000000),
    popShadow = Color(0xB3000000),
)

/** Colours that are physical, so the same in both themes. */
object Physical {
    /** The ThinkPad's TrackPoint. */
    val trackPoint = Color(0xFFE2231A)
    val towerLed = Color(0xFFE8EAED)
    val punch = Color(0xFF000000)
    val camera = Color(0xFF07080A)
    /** The "sent" check on a face. */
    val sentCheck = Color(0xFF8EE0B0)
    /** Low battery on a face (15% or less). */
    val faceLow = Color(0xFFFF8A73)
    /** A lost stream's reason on a face. */
    val faceLost = Color(0xFFFFB199)
    /** A ringing face's glass, lifted. */
    val ringingGlass = Color(0xFF191A1D)
    /** The glass while a screen request waits for Allow, and a popped-out screen's (spec/phase3.md 8.3). */
    val consentGlass = Color(0xFF15171C)
    /** A text's round initials on a face (spec/phase3.md 8.2). */
    val faceAvatar = Color(0xFF3A3B40)
    /** The drop target's tint over the glass. */
    val dropTint = Color(0x338FA6FF)
    /** The ring screen's ground. */
    val ringGround = Color(0xFF0E0E10)
    /** The camera screen's ground. */
    val cameraGround = Color(0xFF0B0B0C)
}

/** Spacing: a 4 dp scale. */
object Space {
    const val s1 = 4
    const val s2 = 8
    const val s3 = 12
    const val s4 = 16
    const val s5 = 20
    const val s6 = 24
    const val s8 = 32
    const val s10 = 40
    const val s14 = 56
    const val s18 = 72
}
