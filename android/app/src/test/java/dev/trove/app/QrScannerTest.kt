package dev.trove.app

import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import org.junit.Assert.assertEquals
import org.junit.Test

class QrScannerTest {
    private fun qrLuminance(text: String, scale: Int = 3): Triple<ByteArray, Int, Int> {
        val hints = mapOf(
            EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.L,
            EncodeHintType.MARGIN to 4,
            EncodeHintType.CHARACTER_SET to "UTF-8",
        )
        val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, 0, 0, hints)
        val w = matrix.width * scale
        val h = matrix.height * scale
        val data = ByteArray(w * h) { 255.toByte() }
        for (y in 0 until matrix.height) {
            for (x in 0 until matrix.width) {
                if (matrix[x, y]) {
                    for (dy in 0 until scale) for (dx in 0 until scale) {
                        data[(y * scale + dy) * w + (x * scale + dx)] = 0
                    }
                }
            }
        }
        return Triple(data, w, h)
    }

    /** Rotate luminance counter-clockwise; used to build camera-style frames for each rotation hint. */
    private fun rotateCcw(data: ByteArray, w: Int, h: Int, degrees: Int): Triple<ByteArray, Int, Int> {
        var d = data
        var cw = w
        var ch = h
        repeat(degrees / 90) {
            val out = ByteArray(cw * ch)
            // 90 CCW: new width = ch, new height = cw; out[(cw - 1 - x) * ch + y] = in[y * cw + x]
            for (y in 0 until ch) for (x in 0 until cw) out[(cw - 1 - x) * ch + y] = d[y * cw + x]
            d = out
            val t = cw
            cw = ch
            ch = t
        }
        return Triple(d, cw, ch)
    }

    @Test
    fun decodesDensePairingQrInEveryRotation() {
        // Same length and alphabet as a real Hub pairing code.
        val payload = "trove-pair:v3:" + (0 until 780).map { "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"[it % 64] }.joinToString("")
        val (upright, w, h) = qrLuminance(payload, scale = 3)
        for (rotation in listOf(0, 90, 180, 270)) {
            val (input, iw, ih) = rotateCcw(upright, w, h, rotation)
            assertEquals("rotation $rotation", payload, decodeLuminance(input, iw, ih, rotation))
        }
    }

    @Test
    fun returnsNullForBlankInput() {
        assertEquals(null, decodeLuminance(ByteArray(64 * 64) { 255.toByte() }, 64, 64, 0))
    }
}
