package dev.axihub.ui.theme

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * The one icon set (DESIGN.md 2.4): drawn on a 24 grid with 1.75 round strokes, as the
 * prototype's `IP` table (design/tabletop/android/app.js). The settings gear follows Lucide (ISC).
 * Face icons use a 2.0 stroke. No emoji, no icons in tinted circles.
 */
object TtIcons {
    private sealed interface Part
    private data class S(val d: String) : Part
    private data class F(val d: String) : Part

    private fun icon(name: String, stroke: Float, vararg parts: Part): ImageVector {
        val b = ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
        for (p in parts) when (p) {
            is S -> b.addPath(
                pathData = addPathNodes(p.d),
                stroke = SolidColor(Color.Black),
                strokeLineWidth = stroke,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            )
            is F -> b.addPath(pathData = addPathNodes(p.d), fill = SolidColor(Color.Black))
        }
        return b.build()
    }

    private fun i(name: String, vararg parts: Part) = icon(name, 1.75f, *parts)
    private fun face(name: String, vararg parts: Part) = icon(name, 2f, *parts)

    private fun rect(x: Float, y: Float, w: Float, h: Float, r: Float) =
        "M${x + r} ${y}h${w - 2 * r}a$r $r 0 0 1 $r ${r}v${h - 2 * r}a$r $r 0 0 1 -$r ${r}h-${w - 2 * r}a$r $r 0 0 1 -$r -${r}v-${h - 2 * r}a$r $r 0 0 1 $r -${r}z"

    private fun circle(cx: Float, cy: Float, r: Float) =
        "M${cx - r} ${cy}a$r $r 0 1 0 ${2 * r} 0a$r $r 0 1 0 -${2 * r} 0z"

    val Back by lazy { i("back", S("M19 12H5M11 6l-6 6 6 6")) }
    val Close by lazy { i("close", S("M6 6l12 12M18 6 6 18")) }
    val More by lazy { i("more", F(circle(12f, 5.5f, 1.25f)), F(circle(12f, 12f, 1.25f)), F(circle(12f, 18.5f, 1.25f))) }
    val Settings by lazy {
        i(
            "settings",
            S("M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"),
            S(circle(12f, 12f, 3f)),
        )
    }
    val Search by lazy { i("search", S(circle(11f, 11f, 6.5f)), S("m20 20-4.2-4.2")) }
    val Send by lazy { i("send", S("M12 15V4M7.5 8.5 12 4l4.5 4.5M5 15v3a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-3")) }
    val Clip by lazy { i("clip", S(rect(8f, 3f, 8f, 4f, 1.2f)), S("M16 5h1a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2h1")) }
    val Copy by lazy { i("copy", S(rect(8f, 8f, 12f, 12f, 2.5f)), S("M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2")) }
    val Link by lazy { i("link", S("M10 14a4.5 4.5 0 0 0 6.4 0l3-3a4.5 4.5 0 0 0-6.4-6.4l-1 1M14 10a4.5 4.5 0 0 0-6.4 0l-3 3a4.5 4.5 0 0 0 6.4 6.4l1-1")) }
    val Bell by lazy { i("bell", S("M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15zM10 20.5a2 2 0 0 0 4 0")) }
    val BellOff by lazy { i("bell-off", S("M9.5 4.6A6 6 0 0 1 18 11v3M6 9.6V16l-1.5 2H16M10 20.5a2 2 0 0 0 4 0M3 3l18 18")) }
    val Reply by lazy { i("reply", S("M9 14 4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 0 11H11")) }
    val Check by lazy { i("check", S("m5 12.5 4.5 4.5L19 7.5")) }
    val Clock by lazy { i("clock", S(circle(12f, 12f, 8.5f)), S("M12 7.5V12l3 2")) }
    val File by lazy { i("file", S("M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"), S("M14 3v5h5")) }
    val Image by lazy { i("image", S(rect(3.5f, 4.5f, 17f, 15f, 2.5f)), S(circle(9f, 10f, 1.8f)), S("m20 16-4.5-4.5L8 19")) }
    val Folder by lazy { i("folder", S("M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z")) }
    val Out by lazy { i("out", S("M7 17 17 7M8.5 7H17v8.5")) }
    val In by lazy { i("in", S("M17 7 7 17M15.5 17H7V8.5")) }
    val Qr by lazy {
        i(
            "qr", S(rect(3.5f, 3.5f, 6.5f, 6.5f, 1.2f)), S(rect(14f, 3.5f, 6.5f, 6.5f, 1.2f)), S(rect(3.5f, 14f, 6.5f, 6.5f, 1.2f)),
            S("M14 14h3v3h-3zM20.5 14v.01M14 20.5h.01M17.5 17.5h3v3h-3z"),
        )
    }
    val Keys by lazy { i("keys", S(rect(2.5f, 6f, 19f, 12f, 2.5f)), S("M6.5 10h.01M10 10h.01M14 10h.01M17.5 10h.01M7.5 14h9")) }
    val Battery by lazy { i("battery", S(rect(2.5f, 7f, 16.5f, 10f, 2.5f)), S("M21.5 10.5v3M6 10.5v3M9.5 10.5v3")) }
    val Power by lazy { i("power", S("M12 3v8.5M6.6 6.6a8 8 0 1 0 10.8 0")) }
    val Nearby by lazy { i("nearby", S(circle(12f, 12f, 1.8f)), S("M8 8a5.7 5.7 0 0 0 0 8M16 8a5.7 5.7 0 0 1 0 8M5.2 5.2a9.6 9.6 0 0 0 0 13.6M18.8 5.2a9.6 9.6 0 0 1 0 13.6")) }
    val Notif by lazy { i("notif", S("M6 16V11a6 6 0 0 1 9.5-4.9M18 11v5l1.5 2h-15M10 20.5a2 2 0 0 0 4 0"), S(circle(18f, 6f, 2.6f))) }
    val Shield by lazy { i("shield", S("M12 3 19 6v5.5c0 4.5-3 8-7 9.5-4-1.5-7-5-7-9.5V6z"), S("m9 12 2 2 4-4")) }
    val Plus by lazy { i("plus", S("M12 5v14M5 12h14")) }
    val Ext by lazy { i("ext", S("M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5")) }
    val Chev by lazy { i("chev", S("m9 6 6 6-6 6")) }
    val ChevDown by lazy { i("chev-down", S("m6 9 6 6 6-6")) }
    val Info by lazy { i("info", S(circle(12f, 12f, 8.5f)), S("M12 11v5M12 8h.01")) }
    val Pencil by lazy { i("pencil", S("M4 20h4L19 9l-4-4L4 16z"), S("m13.5 6.5 4 4")) }
    val Moon by lazy { i("moon", S("M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z")) }
    val Wifi by lazy { i("wifi", S("M2 8.8a15 15 0 0 1 20 0M5.2 12.3a10.5 10.5 0 0 1 13.6 0M8.5 15.7a6 6 0 0 1 7 0"), F(circle(12f, 19.2f, 1.1f))) }
    val Hub by lazy {
        icon(
            "hub", 1.6f,
            F(circle(12f, 4.6f, 2.3f)), F(circle(19.4f, 12f, 2.3f)), F(circle(12f, 19.4f, 2.3f)), F(circle(4.6f, 12f, 2.3f)),
            S("M12 4.6 19.4 12 12 19.4 4.6 12z"),
        )
    }
    val Flash by lazy { i("flash", S("M13 2 5 13h6l-1 9 8-11h-6z")) }
    val Trash by lazy { i("trash", S("M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3")) }
    val Log by lazy { i("log", S(rect(4f, 3.5f, 16f, 17f, 2.5f)), S("M8 8.5h8M8 12h8M8 15.5h5")) }
    val Transfers by lazy { i("transfers", S("M7 4v13M3.5 13.5 7 17l3.5-3.5M17 20V7M13.5 10.5 17 7l3.5 3.5")) }
    val Refresh by lazy { i("refresh", S("M4 12a8 8 0 0 1 13.7-5.6L20 8.5M20 4v4.5h-4.5M20 12a8 8 0 0 1-13.7 5.6L4 15.5M4 20v-4.5h4.5")) }
    val Alert by lazy { i("alert", S("M12 4 21 19.5H3z"), S("M12 10v4.5M12 17.2h.01")) }
    val Unlink by lazy { i("unlink", S("M10 14a4.5 4.5 0 0 0 6.4 0l3-3a4.5 4.5 0 0 0-3.2-7.7M14 10a4.5 4.5 0 0 0-6.4 0l-3 3a4.5 4.5 0 0 0 3.2 7.7M4 4l16 16")) }
    val Share by lazy { i("share", S("M12 15V4M7.5 8.5 12 4l4.5 4.5M5 13v5a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-5")) }
    val Device by lazy { i("device", S(rect(6f, 2.5f, 12f, 19f, 2.5f)), S("M11 18.5h2")) }

    // Phase 3 (design/tabletop/js/phase3.js, the same 24 grid and stroke).
    val Person by lazy { i("person", S(circle(12f, 8.5f, 3.8f)), S("M4.5 20a7.5 7.5 0 0 1 15 0")) }
    val Phone by lazy { i("phone", S("M6.6 3.5h2.6l1.6 4.2-2.1 1.4a11 11 0 0 0 6.2 6.2l1.4-2.1 4.2 1.6v2.6a2 2 0 0 1-2.2 2A16.5 16.5 0 0 1 4.6 5.7a2 2 0 0 1 2-2.2z")) }
    val HangUp by lazy { i("hang-up", S("M3.4 13.6c4.9-4.4 12.3-4.4 17.2 0l-1.6 2.7-3.6-1-.3-2.4a10.5 10.5 0 0 0-6.2 0l-.3 2.4-3.6 1z")) }
    val Missed by lazy { i("missed", S("M3 8l6 6 4-4 6 6"), S("M16 16h3v-3")) }
    val Mic by lazy { i("mic", S(rect(9f, 3f, 6f, 11f, 3f)), S("M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21")) }
    val MicOff by lazy { i("mic-off", S("M15 10.5V6a3 3 0 0 0-5.8-1.1M9 9v2a3 3 0 0 0 4.6 2.5M5.5 11a6.5 6.5 0 0 0 10.8 4.9M18.5 11a6.4 6.4 0 0 1-.4 2.2M12 17.5V21M3 3l18 18")) }
    val Message by lazy { i("message", S("M4 6.5A2.5 2.5 0 0 1 6.5 4h11A2.5 2.5 0 0 1 20 6.5v8a2.5 2.5 0 0 1-2.5 2.5H10l-4.5 3.5V17A2.5 2.5 0 0 1 4 14.5z")) }
    val Sim by lazy { i("sim", S("M7 3h7l4 4v12a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"), S(rect(8.5f, 11f, 7f, 6.5f, 1.2f))) }
    val PaperPlane by lazy { i("paper-plane", S("M21 3 10.5 13.5M21 3l-6.5 18-4-7.5L3 9.5z")) }
    val Play by lazy { i("play", F("M8 5.2v13.6a.9.9 0 0 0 1.4.8l10.4-6.8a.9.9 0 0 0 0-1.6L9.4 4.4A.9.9 0 0 0 8 5.2z")) }
    val Pause by lazy { i("pause", F(rect(6.5f, 5f, 3.8f, 14f, 1f)), F(rect(13.7f, 5f, 3.8f, 14f, 1f))) }
    val Prev by lazy { i("prev", F("M17.5 5.6v12.8a.9.9 0 0 1-1.4.7L8 12.7a.9.9 0 0 1 0-1.4l8.1-6.4a.9.9 0 0 1 1.4.7z"), S("M6 5v14")) }
    val Next by lazy { i("next", F("M6.5 5.6v12.8a.9.9 0 0 0 1.4.7l8.1-6.4a.9.9 0 0 0 0-1.4L7.9 4.9a.9.9 0 0 0-1.4.7z"), S("M18 5v14")) }
    val Volume by lazy { i("volume", S("M4 9.5h3.5L12 5.5v13l-4.5-4H4z"), S("M15.5 9a4.2 4.2 0 0 1 0 6M18 6.5a8 8 0 0 1 0 11")) }
    val VolumeOff by lazy { i("volume-off", S("M4 9.5h3.5L12 5.5v13l-4.5-4H4z"), S("m16 9.5 5 5M21 9.5l-5 5")) }
    val VolumeDown by lazy { i("volume-down", S("M4 9.5h3.5L12 5.5v13l-4.5-4H4z"), S("M15.5 12h5")) }
    val VolumeUp by lazy { i("volume-up", S("M4 9.5h3.5L12 5.5v13l-4.5-4H4z"), S("M15.5 12h5M18 9.5v5")) }
    val Note by lazy { i("note", S("M9 18V5.5l11-2V16"), S(circle(6.5f, 18f, 2.5f)), S(circle(17.5f, 16f, 2.5f))) }
    val Grid by lazy { i("grid", S(rect(4f, 4f, 7f, 7f, 1.5f)), S(rect(13f, 4f, 7f, 7f, 1.5f)), S(rect(4f, 13f, 7f, 7f, 1.5f)), S(rect(13f, 13f, 7f, 7f, 1.5f))) }
    val Rows by lazy { i("rows", S("M8.5 6.5h11.5M8.5 12h11.5M8.5 17.5h11.5"), F(circle(4.75f, 6.5f, 1.1f)), F(circle(4.75f, 12f, 1.1f)), F(circle(4.75f, 17.5f, 1.1f))) }
    val Sort by lazy { i("sort", S("M7 4v16M3.5 16.5 7 20l3.5-3.5M13 6h8M13 11h6M13 16h4")) }
    val Upload by lazy { i("upload", S("M12 16V4M7.5 8.5 12 4l4.5 4.5M5 20h14")) }
    val Download by lazy { i("download", S("M12 4v12M7.5 11.5 12 16l4.5-4.5M5 20h14")) }
    val Eye by lazy { i("eye", S("M2.5 12s3.5-6.5 9.5-6.5 9.5 6.5 9.5 6.5-3.5 6.5-9.5 6.5S2.5 12 2.5 12z"), S(circle(12f, 12f, 2.8f))) }
    val Hand by lazy { i("hand", S("M9 11V5.5a1.5 1.5 0 0 1 3 0V10M12 9.5V4.5a1.5 1.5 0 0 1 3 0v5.5M15 9.5V6.5a1.5 1.5 0 0 1 3 0v7.5a7 7 0 0 1-7 7h-.5a6.5 6.5 0 0 1-5.2-2.6L3 15.3a1.6 1.6 0 0 1 2.5-2L9 16V11")) }
    val Screen by lazy { i("screen", S(rect(3f, 4f, 18f, 12.5f, 2f)), S("M9 20.5h6M12 16.5v4")) }
    val ScreenCheck by lazy { i("screen-check", S(rect(3f, 4f, 18f, 12.5f, 2f)), S("M9 20.5h6M12 16.5v4M9 10.2l2 2 4-4")) }
    val Keyboard by lazy { i("keyboard", S(rect(2.5f, 6f, 19f, 12f, 2.5f)), S("M6.5 10h.01M10 10h.01M14 10h.01M17.5 10h.01M7.5 14h9")) }
    val KeyBack by lazy { i("key-back", S("M16 5.5v13L6 12z")) }
    val KeyHome by lazy { i("key-home", S(circle(12f, 12f, 6.5f))) }
    val KeyRecents by lazy { i("key-recents", S(rect(6f, 6f, 12f, 12f, 2f))) }
    val Backspace by lazy { i("backspace", S("M8.5 5H20a1.5 1.5 0 0 1 1.5 1.5v11A1.5 1.5 0 0 1 20 19H8.5L2.5 12z"), S("m11.5 9.5 5 5M16.5 9.5l-5 5")) }
    val Card by lazy { i("card", S("M7 3h8l4 4v12a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"), S("M9 7v3M12 7v3M15 7v3")) }
    val Lock by lazy { i("lock", S(rect(5f, 10.5f, 14f, 10f, 2.5f)), S("M8.5 10.5V7.5a3.5 3.5 0 0 1 7 0v3")) }
    val ArrowIn by lazy { i("arrow-in", S("M17 7 7 17M15.5 17H7V8.5")) }
    val ArrowOut by lazy { i("arrow-out", S("M7 17 17 7M8.5 7H17v8.5")) }

    // Face icons for the phase 3 states.
    val FPhone by lazy { face("f-phone", S("M6.6 3.5h2.6l1.6 4.2-2.1 1.4a11 11 0 0 0 6.2 6.2l1.4-2.1 4.2 1.6v2.6a2 2 0 0 1-2.2 2A16.5 16.5 0 0 1 4.6 5.7a2 2 0 0 1 2-2.2z")) }
    val FNote by lazy { face("f-note", S("M9 18V5.5l11-2V16"), S(circle(6.5f, 18f, 2.5f)), S(circle(17.5f, 16f, 2.5f))) }
    val FPause by lazy { face("f-pause", S("M8.5 5.5v13M15.5 5.5v13")) }
    val FScreenCheck by lazy { face("f-screen-check", S(rect(3f, 4f, 18f, 12.5f, 2f)), S("M9 20.5h6M12 16.5v4M9 10.2l2 2 4-4")) }

    // Face icons (devices.js ICON), 2.0 stroke.
    val FBolt by lazy { face("f-bolt", S("M13 2 5 13h6l-1 9 8-11h-6z")) }
    val FMoon by lazy { face("f-moon", S("M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z")) }
    val FWifi by lazy { face("f-wifi", S("M2 8.8a15 15 0 0 1 20 0M5.2 12.3a10.5 10.5 0 0 1 13.6 0M8.5 15.7a6 6 0 0 1 7 0"), F(circle(12f, 19.2f, 1.2f))) }
    val FEthernet by lazy { face("f-ethernet", S(rect(5f, 4f, 14f, 11f, 2f)), S("M9 15v5M15 15v5M8.5 8h1M11.5 8h1M14.5 8h1")) }
    val FCell by lazy { face("f-cell", S("M5 19v-3M9.5 19v-6M14 19v-9M18.5 19V6")) }
    val FRelay by lazy { face("f-relay", S("M4 12h4l2-5 4 10 2-5h4")) }
    val FCopy by lazy { face("f-copy", S(rect(8f, 8f, 12f, 12f, 2.5f)), S("M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2")) }
    val FImage by lazy { face("f-image", S(rect(3.5f, 4.5f, 17f, 15f, 2.5f)), S(circle(9f, 10f, 1.8f)), S("m20 16-4.5-4.5L8 19")) }
    val FDown by lazy { face("f-down", S("M12 4v11M7 10.5l5 5 5-5M5 20h14")) }
    val FUp by lazy { face("f-up", S("M12 16V5M7 9.5l5-5 5 5M5 20h14")) }
    val FCheck by lazy { face("f-check", S("m5 12.5 4.5 4.5L19 7.5")) }
    val FBell by lazy { face("f-bell", S("M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15zM10 20.5a2 2 0 0 0 4 0")) }
    val FBlock by lazy { face("f-block", S(circle(12f, 12f, 8f)), S("M6.5 17.5 17.5 6.5")) }
    val FLink by lazy { face("f-link", S("M10 14a4.5 4.5 0 0 0 6.4 0l3-3a4.5 4.5 0 0 0-6.4-6.4l-1 1M14 10a4.5 4.5 0 0 0-6.4 0l-3 3a4.5 4.5 0 0 0 6.4 6.4l1-1")) }
}
