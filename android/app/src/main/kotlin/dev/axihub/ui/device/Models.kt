package dev.axihub.ui.device

import dev.axihub.core.DeviceType
import dev.axihub.core.Platform
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.sqrt

/** What kind of object a device is drawn as. */
enum class Kind { PHONE, TABLET, LAPTOP, DESKTOP }

/** The token a part takes its colour from, so both themes work. */
enum class Body { GRAPHITE, CARBON, ALU }

data class Bezel(val l: Float, val r: Float, val t: Float, val b: Float)

/** A side button: on the left (`l`), right (`r`) or top (`t`) edge; [at] along the edge, [len] long. */
data class SideButton(val side: Char, val at: Float, val len: Float, val slider: Boolean = false)

data class Hole(val y: Float, val d: Float)

data class LaptopBase(val w: Float, val h: Float, val top: Float)

data class Stand(val neckW: Float, val neckH: Float, val footW: Float, val footH: Float)

data class Tower(val w: Float, val h: Float, val gap: Float)

/**
 * A device measured in millimetres from the real product (DESIGN.md section 3, the reference is
 * design/tabletop/js/devices.js `MODELS`). Frame is the main body; the glass is the frame minus
 * the bezel, with radius [screenR].
 */
data class ModelSpec(
    val id: String,
    val kind: Kind,
    val name: String,
    val frameW: Float,
    val frameH: Float,
    val corner: Float,
    val bezel: Bezel,
    val screenR: Float,
    val body: Body,
    val punch: Hole? = null,
    val cam: Hole? = null,
    val buttons: List<SideButton> = emptyList(),
    val commbar: Pair<Float, Float>? = null,
    val base: LaptopBase? = null,
    val baseBody: Body = body,
    val trackpoint: Boolean = false,
    val logo: Boolean = false,
    val stand: Stand? = null,
    val tower: Tower? = null,
    val generic: Boolean = false,
)

/** The object's bounding box in mm, and where its frame starts inside it. */
data class Box(val w: Float, val h: Float, val frameX: Float, val frameY: Float)

/** A rectangle in the drawing's own units (dp once scaled). */
data class Rect4(val x: Float, val y: Float, val w: Float, val h: Float)

/** The object at one scale: its size, px (dp) per mm, and the glass. */
data class Geometry(val spec: ModelSpec, val s: Float, val w: Float, val h: Float, val screen: Rect4, val screenR: Float)

object Models {
    val ONEPLUS_ACE_3 = ModelSpec(
        "oneplus-ace-3", Kind.PHONE, "OnePlus Ace 3", 75.3f, 163.3f, 9.6f, Bezel(1.9f, 1.9f, 2.1f, 2.5f), 8.2f, Body.GRAPHITE,
        punch = Hole(4.4f, 3.1f),
        buttons = listOf(SideButton('l', 30f, 9f, slider = true), SideButton('r', 44f, 10f), SideButton('r', 60f, 22f)),
    )
    val GENERIC_PHONE = ModelSpec(
        "generic-phone", Kind.PHONE, "Phone", 72f, 158f, 9f, Bezel(2.2f, 2.2f, 2.6f, 2.8f), 7.4f, Body.GRAPHITE,
        punch = Hole(5f, 3.2f), buttons = listOf(SideButton('r', 38f, 12f), SideButton('r', 56f, 20f)), generic = true,
    )
    val MATEPAD_11_5_S = ModelSpec(
        "matepad-11-5-s", Kind.TABLET, "MatePad 11.5 S", 255.9f, 176.6f, 11f, Bezel(7.6f, 7.6f, 7.6f, 7.6f), 4.2f, Body.GRAPHITE,
        cam = Hole(3.8f, 2.4f), buttons = listOf(SideButton('t', 22f, 14f), SideButton('t', 210f, 22f)),
    )
    val GENERIC_TABLET = ModelSpec(
        "generic-tablet", Kind.TABLET, "Tablet", 248f, 172f, 10f, Bezel(9f, 9f, 9f, 9f), 3.5f, Body.GRAPHITE,
        cam = Hole(4.5f, 2.4f), generic = true,
    )
    val THINKPAD_X1 = ModelSpec(
        "thinkpad-x1", Kind.LAPTOP, "ThinkPad X1 Carbon", 312.8f, 214f, 4.5f, Bezel(5.6f, 5.6f, 9.5f, 15.5f), 1.2f, Body.CARBON,
        cam = Hole(4.6f, 2.2f), commbar = 64f to 3.6f, base = LaptopBase(326f, 13f, 4.2f), trackpoint = true, logo = true,
    )
    val GENERIC_LAPTOP = ModelSpec(
        "generic-laptop", Kind.LAPTOP, "Laptop", 304f, 204f, 6f, Bezel(6.5f, 6.5f, 9f, 13f), 1.5f, Body.ALU,
        cam = Hole(4.4f, 2f), base = LaptopBase(322f, 12f, 4f), generic = true,
    )
    val DESKTOP_TOWER = ModelSpec(
        "desktop-tower", Kind.DESKTOP, "Desktop PC", 612f, 362f, 5f, Bezel(7f, 7f, 7f, 19f), 1f, Body.CARBON,
        stand = Stand(44f, 104f, 230f, 11f), tower = Tower(172f, 372f, -78f),
    )
    val GENERIC_DESKTOP = ModelSpec(
        "generic-desktop", Kind.DESKTOP, "Desktop PC", 560f, 330f, 5f, Bezel(8f, 8f, 8f, 20f), 1f, Body.CARBON,
        stand = Stand(40f, 96f, 210f, 10f), tower = Tower(160f, 350f, -72f), generic = true,
    )

    val ALL = listOf(ONEPLUS_ACE_3, GENERIC_PHONE, MATEPAD_11_5_S, GENERIC_TABLET, THINKPAD_X1, GENERIC_LAPTOP, DESKTOP_TOWER, GENERIC_DESKTOP)

    fun byId(id: String?): ModelSpec? = ALL.firstOrNull { it.id == id }

    fun generic(kind: Kind): ModelSpec = when (kind) {
        Kind.PHONE -> GENERIC_PHONE
        Kind.TABLET -> GENERIC_TABLET
        Kind.LAPTOP -> GENERIC_LAPTOP
        Kind.DESKTOP -> GENERIC_DESKTOP
    }

    fun kindOf(type: DeviceType): Kind = when (type) {
        DeviceType.PHONE -> Kind.PHONE
        DeviceType.TABLET -> Kind.TABLET
        DeviceType.LAPTOP -> Kind.LAPTOP
        DeviceType.DESKTOP -> Kind.DESKTOP
    }

    /** The drawings a user may choose for a device of [kind] ("Looks like" on its details page). */
    fun choices(kind: Kind): List<ModelSpec> = ALL.filter { it.kind == kind }

    /**
     * Android build model codes of the owner's known devices (Build.MODEL). The OnePlus Ace 3
     * is PJE110 in China and sold as the OnePlus 12R elsewhere; the MatePad 11.5 S reports SLG-W09 (adb lists it as SLG_W09).
     */
    private val buildModels = listOf(
        Regex("^(PJE110|CPH2585|CPH2609|CPH2611)$", RegexOption.IGNORE_CASE) to ONEPLUS_ACE_3,
        Regex("^SLG[-_]", RegexOption.IGNORE_CASE) to MATEPAD_11_5_S,
    )

    /** Words in a name or model string that identify a known model (only within its kind). */
    private val words = listOf(
        Regex("\\b(ace\\s*3|oneplus\\s*12r)\\b", RegexOption.IGNORE_CASE) to ONEPLUS_ACE_3,
        Regex("\\bmatepad\\b", RegexOption.IGNORE_CASE) to MATEPAD_11_5_S,
        Regex("\\b(thinkpad|x1\\s*carbon)\\b", RegexOption.IGNORE_CASE) to THINKPAD_X1,
    )

    /**
     * Chooses the drawing for a device from what is known about it, most specific first:
     * 1. the user's own choice for this device ([override], a model id), if it fits its kind;
     * 2. for this device, the Android build model ([buildModel]);
     * 3. a known model named in [name] or [buildModel] (the core reports no model for other
     *    devices, so their name is the only hint);
     * 4. the kind's deliberate generic drawing.
     * A computer whose kind is unknown is drawn as a desktop; nothing ever looks like a placeholder.
     */
    fun select(type: DeviceType, platform: Platform? = null, name: String? = null, buildModel: String? = null, override: String? = null): ModelSpec {
        val kind = kindOf(type)
        byId(override)?.takeIf { it.kind == kind }?.let { return it }
        if (buildModel != null) {
            buildModels.firstOrNull { (re, spec) -> spec.kind == kind && re.containsMatchIn(buildModel.trim()) }?.let { return it.second }
        }
        for (text in listOfNotNull(name, buildModel)) {
            words.firstOrNull { (re, spec) -> spec.kind == kind && re.containsMatchIn(text) }?.let { return it.second }
        }
        // The platform does not change the drawing: an Android tablet and a Windows tablet are both tablets.
        return generic(kind)
    }

    // ---- Geometry (devices.js bbox / measure) ----

    fun box(m: ModelSpec): Box = when (m.kind) {
        Kind.DESKTOP -> {
            val t = m.tower!!
            val st = m.stand!!
            Box(m.frameW + t.gap + t.w, m.frameH + st.neckH * 0.55f + st.footH, 0f, 0f)
        }
        Kind.LAPTOP -> {
            val w = max(m.frameW, m.base!!.w)
            Box(w, m.frameH + m.base.h + (m.commbar?.second ?: 0f), (w - m.frameW) / 2f, m.commbar?.second ?: 0f)
        }
        Kind.TABLET -> Box(m.frameW + 2f, m.frameH + 1.2f, 1f, 1.2f)
        Kind.PHONE -> Box(m.frameW + 2f, m.frameH, 1f, 0f)
    }

    /** The diagonal of the bounding box, which sets the displayed scale: s = k / sqrt(diagonal). */
    fun diagonal(m: ModelSpec): Float = box(m).let { hypot(it.w, it.h) }

    /** The object at the desk's scale [k]: px (dp) per mm = k / sqrt(diagonal mm). */
    fun measure(m: ModelSpec, k: Float): Geometry = atScale(m, k / sqrt(diagonal(m)))

    /** The object scaled so that it fits [w] x [h] (dp), keeping its proportions. */
    fun fit(m: ModelSpec, w: Float, h: Float): Geometry {
        val b = box(m)
        return atScale(m, minOf(w / b.w, h / b.h))
    }

    /** The scale k at which the object fits [w] x [h]. */
    fun kToFit(m: ModelSpec, w: Float, h: Float): Float {
        val unit = measure(m, 1f)
        return minOf(w / unit.w, h / unit.h)
    }

    fun atScale(m: ModelSpec, s: Float): Geometry {
        val b = box(m)
        val sx = (b.frameX + m.bezel.l) * s
        val sy = (b.frameY + m.bezel.t) * s
        val sw = (m.frameW - m.bezel.l - m.bezel.r) * s
        val sh = (m.frameH - m.bezel.t - m.bezel.b) * s
        return Geometry(m, s, b.w * s, b.h * s, Rect4(sx, sy, sw, sh), m.screenR * s)
    }
}
