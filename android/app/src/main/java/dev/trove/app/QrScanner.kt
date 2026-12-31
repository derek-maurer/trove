package dev.trove.app

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Full-screen QR scanner. Uses CameraX preview + analysis and ZXing's pure-Java
 * QR decoder, so no Play Services / network model download is required.
 */
@Composable
fun QrScannerScreen(onScanned: (String) -> Unit, onClose: () -> Unit) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    var hasPermission by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED,
        )
    }
    val permissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted -> hasPermission = granted }
    LaunchedEffect(Unit) {
        if (!hasPermission) permissionLauncher.launch(Manifest.permission.CAMERA)
    }

    var previewView by remember { mutableStateOf<PreviewView?>(null) }
    var cameraError by remember { mutableStateOf(false) }
    val providerHolder = remember { arrayOfNulls<ProcessCameraProvider>(1) }
    val executor = remember { Executors.newSingleThreadExecutor() }
    val found = remember { AtomicBoolean(false) }
    val mainExecutor = remember { ContextCompat.getMainExecutor(context) }

    DisposableEffect(Unit) {
        onDispose {
            providerHolder[0]?.unbindAll()
            executor.shutdown()
        }
    }

    LaunchedEffect(hasPermission, previewView) {
        val view = previewView ?: return@LaunchedEffect
        if (!hasPermission) return@LaunchedEffect
        val future = ProcessCameraProvider.getInstance(context)
        future.addListener({
            try {
                val provider = future.get()
                providerHolder[0] = provider
                val preview = Preview.Builder().build().also { it.setSurfaceProvider(view.surfaceProvider) }
                val analysis = ImageAnalysis.Builder()
                    .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                    .build()
                analysis.setAnalyzer(executor) { image ->
                    try {
                        if (!found.get()) {
                            val text = decodeQrImage(image)?.trim()
                            val isTroveCode = text != null &&
                                (text.startsWith("trove-pair:v3:") || text.startsWith("trove-pair:v2:"))
                            if (isTroveCode && found.compareAndSet(false, true)) {
                                view.post { onScanned(text!!) }
                            }
                        }
                    } finally {
                        image.close()
                    }
                }
                provider.unbindAll()
                provider.bindToLifecycle(
                    lifecycleOwner,
                    CameraSelector.DEFAULT_BACK_CAMERA,
                    preview,
                    analysis,
                )
            } catch (_: Exception) {
                cameraError = true
            }
        }, mainExecutor)
    }

    Box(Modifier.fillMaxSize().background(Color.Black)) {
        if (hasPermission && !cameraError) {
            AndroidView(
                factory = { ctx ->
                    PreviewView(ctx).apply {
                        scaleType = PreviewView.ScaleType.FILL_CENTER
                        previewView = this
                    }
                },
                modifier = Modifier.fillMaxSize(),
            )
            // Scan frame.
            Box(
                modifier = Modifier
                    .align(Alignment.Center)
                    .size(270.dp)
                    .border(3.dp, TroveAmber, RoundedCornerShape(26.dp)),
            )
            // Top bar.
            Row(
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .fillMaxWidth()
                    .background(Color(0xB3000000))
                    .statusBarsPadding()
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    "Scan pairing QR",
                    color = Color.White,
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.weight(1f).padding(start = 6.dp),
                )
                IconButton(onClick = onClose) {
                    Icon(Icons.Outlined.Close, contentDescription = "Close scanner", tint = Color.White)
                }
            }
            // Bottom hint.
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = Color(0xCC000000),
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .navigationBarsPadding()
                    .padding(horizontal = 20.dp, vertical = 26.dp),
            ) {
                Text(
                    "Point at the QR code shown on Hub → Devices → Create pairing code. It expires in 10 minutes.",
                    color = Color.White,
                    style = MaterialTheme.typography.bodySmall,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                )
            }
        } else {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .statusBarsPadding()
                    .navigationBarsPadding()
                    .padding(28.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Text(
                    if (cameraError) "Camera unavailable" else "Camera access needed",
                    style = MaterialTheme.typography.titleLarge,
                    color = Color.White,
                )
                Spacer(Modifier.height(8.dp))
                Text(
                    if (cameraError) "This device could not open the back camera. Enter the pairing code manually instead."
                    else "Trove uses the camera only to scan the pairing QR code from your Hub.",
                    style = MaterialTheme.typography.bodySmall,
                    color = Color(0xFFD8CFC2),
                    textAlign = TextAlign.Center,
                )
                Spacer(Modifier.height(18.dp))
                if (!cameraError && !hasPermission) {
                    Button(
                        onClick = { permissionLauncher.launch(Manifest.permission.CAMERA) },
                        shape = RoundedCornerShape(22.dp),
                        colors = ButtonDefaults.buttonColors(containerColor = TroveAmber, contentColor = TroveInk),
                    ) {
                        Text("Allow camera", fontWeight = FontWeight.Bold)
                    }
                    Spacer(Modifier.height(6.dp))
                }
                TextButton(onClick = onClose) {
                    Text("Enter code instead", color = Color.White, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}

/** Decode one QR code from the Y (luminance) plane of a CameraX image. */
internal fun decodeQrImage(image: ImageProxy): String? = try {
    val plane = image.planes[0]
    val buffer = plane.buffer
    val width = image.width
    val height = image.height
    val data = ByteArray(width * height)
    buffer.rewind()
    val rowStride = plane.rowStride
    val pixelStride = plane.pixelStride
    val limit = buffer.limit()
    for (row in 0 until height) {
        val rowStart = row * rowStride
        for (col in 0 until width) {
            val index = rowStart + col * pixelStride
            data[row * width + col] = if (index < limit) buffer.get(index) else 0
        }
    }
    decodeLuminance(data, width, height, image.imageInfo.rotationDegrees)
} catch (_: Exception) {
    null
}

/** Pure decoder entry point so rotation/orientation handling can be unit-tested. */
internal fun decodeLuminance(data: ByteArray, width: Int, height: Int, rotationDegrees: Int): String? {
    val (rotated, w, h) = rotateLuminance(data, width, height, rotationDegrees)
    return try {
        val source = PlanarYUVLuminanceSource(rotated, w, h, 0, 0, w, h, false)
        val bitmap = BinaryBitmap(HybridBinarizer(source))
        val hints: Map<DecodeHintType, Any> = mapOf(
            DecodeHintType.TRY_HARDER to true,
            DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
            DecodeHintType.CHARACTER_SET to "UTF-8",
        )
        QRCodeReader().decode(bitmap, hints).text
    } catch (_: Exception) {
        null
    }
}

private fun rotateLuminance(
    data: ByteArray,
    width: Int,
    height: Int,
    rotationDegrees: Int,
): Triple<ByteArray, Int, Int> {
    return when (((rotationDegrees % 360) + 360) % 360) {
        90 -> {
            val out = ByteArray(width * height)
            val newWidth = height
            for (y in 0 until height) {
                for (x in 0 until width) {
                    out[x * newWidth + (height - 1 - y)] = data[y * width + x]
                }
            }
            Triple(out, height, width)
        }
        180 -> {
            val out = ByteArray(width * height)
            for (y in 0 until height) {
                for (x in 0 until width) {
                    out[(height - 1 - y) * width + (width - 1 - x)] = data[y * width + x]
                }
            }
            Triple(out, width, height)
        }
        270 -> {
            val out = ByteArray(width * height)
            val newWidth = height
            for (y in 0 until height) {
                for (x in 0 until width) {
                    out[(width - 1 - x) * newWidth + y] = data[y * width + x]
                }
            }
            Triple(out, height, width)
        }
        else -> Triple(data, width, height)
    }
}
