package dev.axihub.ui.components

import android.util.Log
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.EncodeHintType
import com.google.zxing.NotFoundException
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.BitMatrix
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import dev.axihub.ui.theme.Tt
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/** Encodes text as a QR code with ZXing (UTF-8, so device names in any script survive). */
fun encodeQr(text: String): BitMatrix = QRCodeWriter().encode(
    text, BarcodeFormat.QR_CODE, 0, 0,
    mapOf(
        EncodeHintType.CHARACTER_SET to "UTF-8",
        EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M,
        EncodeHintType.MARGIN to 0,
    ),
)

/** The QR plate: dark on white in both themes (a camera must read it), dimmed when expired. */
@Composable
fun QrCode(text: String, description: String, modifier: Modifier = Modifier, dimmed: Boolean = false) {
    val matrix = remember(text) { encodeQr(text) }
    Box(
        modifier
            .aspectRatio(1f)
            .clip(Tt.r18)
            .background(Color.White)
            .padding(14.dp)
            .alpha(if (dimmed) 0.1f else 1f)
            .semantics { contentDescription = description },
    ) {
        Canvas(Modifier.fillMaxSize()) {
            val cell = size.width / matrix.width
            for (y in 0 until matrix.height) {
                var x = 0
                while (x < matrix.width) {
                    if (matrix[x, y]) {
                        var run = 1
                        while (x + run < matrix.width && matrix[x + run, y]) run++
                        drawRect(Color(0xFF111111), Offset(x * cell, y * cell), Size(run * cell + 0.5f, cell + 0.5f))
                        x += run
                    } else {
                        x++
                    }
                }
            }
        }
    }
}

/**
 * Where a code was found, as a fraction of the camera image as it is shown (already rotated
 * upright): the brackets spring onto it.
 */
data class FoundCode(val text: String, val bounds: Rect?, val imageAspect: Float)

/**
 * A camera preview that reads QR codes with ZXing, entirely on the device (no Google services:
 * the tablet has none). Calls [onFound] once with the first code and where it was. The caller
 * holds the camera permission. [torch] switches the light.
 */
@Composable
fun QrScanner(onFound: (FoundCode) -> Unit, modifier: Modifier = Modifier, torch: Boolean = false) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val callback = rememberUpdatedState(onFound)
    val done = remember { AtomicBoolean(false) }
    val executor = remember { Executors.newSingleThreadExecutor() }
    val previewView = remember { PreviewView(context).apply { scaleType = PreviewView.ScaleType.FILL_CENTER } }
    val camera = remember { arrayOfNulls<androidx.camera.core.Camera>(1) }

    DisposableEffect(lifecycleOwner) {
        val future = runCatching { ProcessCameraProvider.getInstance(context) }.getOrNull()
        var provider: ProcessCameraProvider? = null
        future?.addListener({
            val p = runCatching { future.get() }.getOrNull() ?: return@addListener
            provider = p
            val preview = Preview.Builder().build().also { it.setSurfaceProvider(previewView.surfaceProvider) }
            val analysis = ImageAnalysis.Builder().setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST).build()
            val reader = QRCodeReader()
            analysis.setAnalyzer(executor) { image ->
                val found = image.use { decode(reader, it) }
                if (found != null && done.compareAndSet(false, true)) {
                    ContextCompat.getMainExecutor(context).execute { callback.value(found) }
                }
            }
            runCatching {
                p.unbindAll()
                camera[0] = p.bindToLifecycle(lifecycleOwner, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
                camera[0]?.cameraControl?.enableTorch(torch)
            }.onFailure { Log.w("AxiHub", "camera could not start", it) }
        }, ContextCompat.getMainExecutor(context))
        onDispose {
            provider?.unbindAll()
            executor.shutdown()
        }
    }
    DisposableEffect(torch) {
        runCatching { camera[0]?.cameraControl?.enableTorch(torch) }
        onDispose { }
    }
    AndroidView(factory = { previewView }, modifier = modifier)
}

private val decodeHints = mapOf(
    DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
    DecodeHintType.TRY_HARDER to true,
    DecodeHintType.CHARACTER_SET to "UTF-8",
)

/** Reads the luminance plane of a frame (and its inverse, for dark-mode codes), with where the code is. */
private fun decode(reader: QRCodeReader, image: ImageProxy): FoundCode? {
    val plane = image.planes.firstOrNull() ?: return null
    val buffer = plane.buffer.duplicate().apply { rewind() }
    val stride = plane.rowStride
    val width = image.width
    val height = image.height
    val data = ByteArray(stride * height)
    buffer.get(data, 0, minOf(buffer.remaining(), data.size))
    val source = PlanarYUVLuminanceSource(data, stride, height, 0, 0, width, height, false)
    val rotation = image.imageInfo.rotationDegrees
    for (candidate in listOf(source, source.invert())) {
        try {
            val result = reader.decode(BinaryBitmap(HybridBinarizer(candidate)), decodeHints)
            val pts = result.resultPoints?.filterNotNull().orEmpty()
            val upright = pts.map { p -> rotate(p.x / width, p.y / height, rotation) }
            val bounds = if (upright.size >= 3) {
                // The finder patterns sit inside the code's corners; widen the box to its edge.
                val r = Rect(upright.minOf { it.x }, upright.minOf { it.y }, upright.maxOf { it.x }, upright.maxOf { it.y })
                val growX = r.width * 0.16f
                val growY = r.height * 0.16f
                Rect(r.left - growX, r.top - growY, r.right + growX, r.bottom + growY)
            } else null
            val aspect = if (rotation % 180 == 0) width.toFloat() / height else height.toFloat() / width
            return FoundCode(result.text, bounds, aspect)
        } catch (_: NotFoundException) {
        } catch (_: com.google.zxing.ChecksumException) {
        } catch (_: com.google.zxing.FormatException) {
        } finally {
            reader.reset()
        }
    }
    return null
}

/** A point in the sensor's image (fractions) turned upright as the preview shows it. */
private fun rotate(x: Float, y: Float, degrees: Int): Offset = when ((degrees % 360 + 360) % 360) {
    90 -> Offset(1f - y, x)
    180 -> Offset(1f - x, 1f - y)
    270 -> Offset(y, 1f - x)
    else -> Offset(x, y)
}
