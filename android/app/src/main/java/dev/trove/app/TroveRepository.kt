package dev.trove.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.exifinterface.media.ExifInterface
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.trove_ffi.Category
import uniffi.trove_ffi.DeviceSummary
import uniffi.trove_ffi.FileSummary
import uniffi.trove_ffi.HubPairingResult
import uniffi.trove_ffi.HubSyncSummary
import uniffi.trove_ffi.LanPairingResult
import uniffi.trove_ffi.LanPairingSession
import uniffi.trove_ffi.TroveVault
import uniffi.trove_ffi.lanPairingCodeSafety as rustLanPairingCodeSafety
import uniffi.trove_ffi.lanPairingJoin as rustLanPairingJoin
import uniffi.trove_ffi.lanPairingStart as rustLanPairingStart
import uniffi.trove_ffi.adoptVaultIntoHub as rustAdoptVaultIntoHub
import uniffi.trove_ffi.hubUrlForVault as rustHubUrlForVault
import uniffi.trove_ffi.LanAnnouncement
import uniffi.trove_ffi.lanAnnounceFiles as rustLanAnnounceFiles
import uniffi.trove_ffi.lanServePeer as rustLanServePeer
import uniffi.trove_ffi.lanSyncWithPeer as rustLanSyncWithPeer
import uniffi.trove_ffi.lanWatchAnnouncements as rustLanWatchAnnouncements
import uniffi.trove_ffi.pairWithHub as rustPairWithHub
import uniffi.trove_ffi.syncVaultWithHub as rustSyncVaultWithHub
import uniffi.trove_ffi.vaultExists as rustVaultExists
import java.io.File
import java.util.UUID


data class StagedShare(
    val path: String?,
    val name: String,
    val size: Long,
    val text: String? = null,
    val subject: String? = null,
    val isLink: Boolean = false,
)

class TroveRepository(context: Context) {
    private val appContext = context.applicationContext
    val dataDir: String = File(appContext.filesDir, "trove").absolutePath
    private val previewDir: File = File(appContext.cacheDir, "previews").apply { mkdirs() }
    private val thumbDir: File = File(appContext.cacheDir, "thumbs").apply { mkdirs() }
    private val stagingRoot: File = File(appContext.cacheDir, "share-staging").apply { mkdirs() }
    private val exportRoot: File = File(appContext.cacheDir, "export").apply { mkdirs() }

    val deviceName: String = buildString {
        append(Build.MANUFACTURER.replaceFirstChar { it.uppercase() })
        append(' ')
        append(Build.MODEL)
    }.trim().ifEmpty { "Android device" }

    fun hasVault(): Boolean = rustVaultExists(dataDir)

    fun hubUrl(): String? = rustHubUrlForVault(dataDir)

    suspend fun openOrCreate(): TroveVault = withContext(Dispatchers.IO) {
        if (hasVault()) TroveVault.open(dataDir)
        else TroveVault.create(dataDir, "My Trove", deviceName, "android")
    }

    suspend fun openExisting(): TroveVault? = withContext(Dispatchers.IO) {
        if (hasVault()) TroveVault.open(dataDir) else null
    }

    suspend fun pairWithHub(code: String, timeoutSecs: ULong = 600u): HubPairingResult =
        withContext(Dispatchers.IO) {
            rustPairWithHub(dataDir, code.trim(), deviceName, "android", timeoutSecs)
        }

    suspend fun sync(): HubSyncSummary = withContext(Dispatchers.IO) {
        rustSyncVaultWithHub(dataDir)
    }

    suspend fun adoptIntoHub(code: String, timeoutSecs: ULong = 600u): HubPairingResult =
        withContext(Dispatchers.IO) {
            rustAdoptVaultIntoHub(dataDir, code.trim(), deviceName, "android", timeoutSecs)
        }

    fun lanPairingCodeSafety(code: String): String = rustLanPairingCodeSafety(code.trim())

    fun lanPairingStart(ttlSecs: ULong = 180u): LanPairingSession =
        rustLanPairingStart(dataDir, ttlSecs)

    suspend fun lanPairingJoin(code: String, name: String, timeoutSecs: ULong = 120u): LanPairingResult =
        withContext(Dispatchers.IO) { rustLanPairingJoin(dataDir, code.trim(), name, "android", timeoutSecs) }

    suspend fun lanServePeer(bindAddress: String, timeoutSecs: ULong = 600u) =
        withContext(Dispatchers.IO) {
            rustLanServePeer(dataDir, bindAddress, timeoutSecs)
        }

    suspend fun lanSyncWithPeer(address: String, expectedDeviceId: String, timeoutSecs: ULong = 120u) =
        withContext(Dispatchers.IO) {
            rustLanSyncWithPeer(dataDir, address.trim(), expectedDeviceId, timeoutSecs)
        }

    suspend fun lanAnnounceFiles(files: List<String>, port: Int = 47821) =
        withContext(Dispatchers.IO) {
            rustLanAnnounceFiles(dataDir, files, port.toUShort())
        }

    suspend fun lanWatchAnnouncements(port: Int = 47821, timeoutSecs: ULong = 20u): LanAnnouncement? =
        withContext(Dispatchers.IO) {
            rustLanWatchAnnouncements(dataDir, port.toUShort(), timeoutSecs)
        }

    /**
     * Clear the local vault and caches so the device can join again with a fresh
     * identity from a new Hub pairing code. Used when the Hub has revoked this
     * device (or when the user chooses Re-pair from Settings).
     */
    suspend fun resetVault() = withContext(Dispatchers.IO) {
        File(dataDir).deleteRecursively()
        previewDir.deleteRecursively()
        previewDir.mkdirs()
        thumbDir.deleteRecursively()
        thumbDir.mkdirs()
        stagingRoot.deleteRecursively()
        stagingRoot.mkdirs()
        exportRoot.deleteRecursively()
        exportRoot.mkdirs()
    }

    suspend fun listFiles(vault: TroveVault, includeTrashed: Boolean = false): List<FileSummary> =
        withContext(Dispatchers.IO) { vault.listFiles(includeTrashed) }

    suspend fun devices(vault: TroveVault): List<DeviceSummary> =
        withContext(Dispatchers.IO) { vault.devices() }

    suspend fun setStarred(vault: TroveVault, hash: String, starred: Boolean) =
        withContext(Dispatchers.IO) { vault.setStarred(hash, starred) }

    suspend fun setTrashed(vault: TroveVault, hash: String, trashed: Boolean) =
        withContext(Dispatchers.IO) { vault.setTrashed(hash, trashed) }

    suspend fun rename(vault: TroveVault, hash: String, name: String) =
        withContext(Dispatchers.IO) { vault.renameFile(hash, name) }

    suspend fun setManualCategory(vault: TroveVault, hash: String, category: Category) =
        withContext(Dispatchers.IO) { vault.setManualCategory(hash, category) }

    suspend fun clearManualCategory(vault: TroveVault, hash: String) =
        withContext(Dispatchers.IO) { vault.clearManualCategory(hash) }

    suspend fun pin(vault: TroveVault, hash: String) =
        withContext(Dispatchers.IO) { vault.pinFile(hash) }

    suspend fun unpin(vault: TroveVault, hash: String) =
        withContext(Dispatchers.IO) { vault.unpinFile(hash) }

    suspend fun setNeverAuto(vault: TroveVault, hash: String) =
        withContext(Dispatchers.IO) { vault.setNeverAuto(hash) }

    suspend fun clearFilePreference(vault: TroveVault, hash: String) =
        withContext(Dispatchers.IO) { vault.clearFilePreference(hash) }

    suspend fun removeLocalCopy(vault: TroveVault, hash: String): Boolean =
        withContext(Dispatchers.IO) { vault.removeLocalCopy(hash) }

    /**
     * Grid thumbnail: downsampled, EXIF-oriented, center-cropped to the card's
     * 1.35 aspect (the same crop ContentScale.Crop would do, but on a tiny
     * bitmap instead of the full-resolution original) and cached as a JPEG.
     * Full-size photos (e.g. 5712×4284 ≈ 98 MB decoded) would otherwise be
     * decoded and uploaded to the GPU per card, which janks scrolling.
     */
    suspend fun exportPreview(vault: TroveVault, file: FileSummary): ImageBitmap? =
        withContext(Dispatchers.IO) {
            try {
                val bitmap = loadThumbnail(vault, file) ?: return@withContext null
                bitmap.asImageBitmap()
            } catch (_: Exception) {
                null
            }
        }

    private fun loadThumbnail(vault: TroveVault, file: FileSummary): Bitmap? {
        if (!file.localAvailable || !file.mime.startsWith("image/")) return null
        val thumbFile = File(thumbDir, "${file.contentHash}.thumb.jpg")
        if (thumbFile.isFile && thumbFile.length() > 0L) {
            BitmapFactory.decodeFile(thumbFile.absolutePath)?.let { return it }
        }
        val out = exportedOriginal(vault, file) ?: return null
        val orientation = exifOrientation(out)
        val bounds = boundsOf(out) ?: return null
        val (orientedWidth, orientedHeight) = orientedSize(bounds.first, bounds.second, orientation)
        val targetWidth = THUMB_WIDTH
        val targetHeight = (targetWidth / THUMB_ASPECT).toInt()
        // Largest power-of-two downsample that still covers the cropped card.
        var sample = 1
        while (orientedWidth / (sample * 2) >= targetWidth && orientedHeight / (sample * 2) >= targetHeight) {
            sample *= 2
        }
        val decoded = decodeSampled(out, sample) ?: return null
        // BitmapFactory ignores EXIF orientation; rotate/flip before cropping.
        val oriented = applyExifOrientation(decoded, orientation)
        val cropped = centerCrop(oriented, THUMB_ASPECT)
        val thumb = if (cropped.width > targetWidth) {
            Bitmap.createScaledBitmap(cropped, targetWidth, targetHeight, true)
        } else {
            cropped
        }
        if (cropped !== oriented && cropped !== thumb) cropped.recycle()
        try {
            val tmp = File(thumbDir, "${file.contentHash}.thumb.tmp")
            tmp.outputStream().use { thumb.compress(Bitmap.CompressFormat.JPEG, 85, it) }
            if (!tmp.renameTo(thumbFile)) {
                tmp.copyTo(thumbFile, overwrite = true)
                tmp.delete()
            }
        } catch (_: Exception) {
            // Disk cache is best-effort; the in-memory bitmap is still returned.
        }
        return thumb
    }

    /**
     * Detail-sheet preview: larger, uncropped, downsampled to at most
     * [DETAIL_MAX_PX] on the long side. Only loaded for the one open sheet.
     */
    suspend fun exportDetailPreview(vault: TroveVault, file: FileSummary): ImageBitmap? =
        withContext(Dispatchers.IO) {
            try {
                if (!file.localAvailable || !file.mime.startsWith("image/")) return@withContext null
                val out = exportedOriginal(vault, file) ?: return@withContext null
                val orientation = exifOrientation(out)
                val bounds = boundsOf(out) ?: return@withContext null
                val (orientedWidth, orientedHeight) = orientedSize(bounds.first, bounds.second, orientation)
                var sample = 1
                while (maxOf(orientedWidth, orientedHeight) / (sample * 2) >= DETAIL_MAX_PX) sample *= 2
                val decoded = decodeSampled(out, sample) ?: return@withContext null
                val oriented = applyExifOrientation(decoded, orientation)
                val longest = maxOf(oriented.width, oriented.height)
                val result = if (longest > DETAIL_MAX_PX) {
                    val scale = DETAIL_MAX_PX.toFloat() / longest
                    Bitmap.createScaledBitmap(
                        oriented,
                        (oriented.width * scale).toInt().coerceAtLeast(1),
                        (oriented.height * scale).toInt().coerceAtLeast(1),
                        true,
                    )
                } else {
                    oriented
                }
                result.asImageBitmap()
            } catch (_: Exception) {
                null
            }
        }

    private fun exportedOriginal(vault: TroveVault, file: FileSummary): File? {
        val out = File(previewDir, "${file.contentHash}.img")
        if (!out.isFile || out.length() == 0L) {
            vault.exportFile(file.contentHash, out.absolutePath)
        }
        return if (out.isFile && out.length() > 0L) out else null
    }

    private fun boundsOf(file: File): Pair<Int, Int>? {
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(file.absolutePath, options)
        if (options.outWidth <= 0 || options.outHeight <= 0) return null
        return options.outWidth to options.outHeight
    }

    private fun decodeSampled(file: File, sample: Int): Bitmap? {
        val options = BitmapFactory.Options().apply { inSampleSize = sample }
        return BitmapFactory.decodeFile(file.absolutePath, options)
    }

    private fun exifOrientation(file: File): Int = try {
        ExifInterface(file.absolutePath)
            .getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)
    } catch (_: Exception) {
        ExifInterface.ORIENTATION_NORMAL
    }

    private fun orientedSize(width: Int, height: Int, orientation: Int): Pair<Int, Int> =
        if (orientation in ROTATED_ORIENTATIONS) height to width else width to height

    private fun centerCrop(source: Bitmap, aspect: Float): Bitmap {
        val sourceAspect = source.width.toFloat() / source.height
        if (kotlin.math.abs(sourceAspect - aspect) < 0.01f) return source
        return if (sourceAspect > aspect) {
            val cropWidth = (source.height * aspect).toInt().coerceIn(1, source.width)
            val x = (source.width - cropWidth) / 2
            Bitmap.createBitmap(source, x, 0, cropWidth, source.height)
        } else {
            val cropHeight = (source.width / aspect).toInt().coerceIn(1, source.height)
            val y = (source.height - cropHeight) / 2
            Bitmap.createBitmap(source, 0, y, source.width, cropHeight)
        }
    }

    private fun isTextLike(file: FileSummary): Boolean {
        if (file.mime.startsWith("text/")) return true
        val ext = file.name.substringAfterLast('.', "").lowercase()
        return ext in setOf("md", "markdown", "txt", "json", "csv", "yml", "yaml", "log")
    }

    /** Inline preview for small text/link notes (shared links are Markdown, shared text is .txt). */
    suspend fun textPreview(vault: TroveVault, file: FileSummary): String? = withContext(Dispatchers.IO) {
        if (!file.localAvailable || !isTextLike(file) || file.size > 256UL * 1024UL) return@withContext null
        val out = File(previewDir, "${file.contentHash}.txt")
        try {
            if (!out.isFile) vault.exportFile(file.contentHash, out.absolutePath)
            out.readText().take(20_000)
        } catch (_: Exception) {
            null
        }
    }

    private fun applyExifOrientation(bitmap: Bitmap, orientation: Int): Bitmap {
        val matrix = Matrix()
        when (orientation) {
            ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> matrix.setScale(-1f, 1f)
            ExifInterface.ORIENTATION_ROTATE_180 -> matrix.setRotate(180f)
            ExifInterface.ORIENTATION_FLIP_VERTICAL -> {
                matrix.setRotate(180f)
                matrix.postScale(-1f, 1f)
            }
            ExifInterface.ORIENTATION_TRANSPOSE -> {
                matrix.setRotate(90f)
                matrix.postScale(-1f, 1f)
            }
            ExifInterface.ORIENTATION_ROTATE_90 -> matrix.setRotate(90f)
            ExifInterface.ORIENTATION_TRANSVERSE -> {
                matrix.setRotate(-90f)
                matrix.postScale(-1f, 1f)
            }
            ExifInterface.ORIENTATION_ROTATE_270 -> matrix.setRotate(-90f)
            else -> return bitmap
        }
        return try {
            val transformed = Bitmap.createBitmap(bitmap, 0, 0, bitmap.width, bitmap.height, matrix, true)
            if (transformed !== bitmap) bitmap.recycle()
            transformed
        } catch (_: Exception) {
            bitmap
        }
    }

    /** Materialize the original file in cache for the system share sheet. */
    suspend fun exportForShare(vault: TroveVault, file: FileSummary): File? = withContext(Dispatchers.IO) {
        if (!file.localAvailable) return@withContext null
        val safeName = file.name
            .replace('/', '_')
            .replace('\\', '_')
            .trim()
            .trim('.')
            .ifEmpty { "file" }
            .take(160)
        val dir = File(exportRoot, file.contentHash).apply { mkdirs() }
        val out = File(dir, safeName)
        try {
            if (!out.isFile || out.length() != file.size.toLong()) {
                out.delete()
                vault.exportFile(file.contentHash, out.absolutePath)
            }
            out
        } catch (_: Exception) {
            null
        }
    }

    /** Copy content:// URIs into private staging immediately (the grant is temporary). */
    suspend fun stageSharedUris(uris: List<Uri>): List<StagedShare> = withContext(Dispatchers.IO) {
        uris.map { uri ->
            val name = displayName(uri)
            val dir = File(stagingRoot, UUID.randomUUID().toString()).apply { mkdirs() }
            val out = File(dir, name)
            appContext.contentResolver.openInputStream(uri)?.use { input ->
                out.outputStream().use { output -> input.copyTo(output) }
            } ?: error("Could not read the shared item")
            StagedShare(out.absolutePath, name, out.length())
        }
    }

    /**
     * Stage shared text or a link (ACTION_SEND with EXTRA_TEXT). The core turns
     * it into a small note file when imported; here we only keep a preview name.
     */
    fun stageSharedText(text: String, subject: String?): StagedShare? {
        val trimmed = text.trim()
        if (trimmed.isEmpty()) return null
        val isLink = singleUrl(trimmed)
        val effectiveSubject = subject
            ?.trim()
            ?.takeIf { it.isNotEmpty() && it != trimmed && !singleUrl(it) }
        val preview = effectiveSubject ?: if (isLink) {
            runCatching { Uri.parse(trimmed).host }.getOrNull()?.removePrefix("www.") ?: "Link"
        } else {
            trimmed.lineSequence().firstOrNull { it.isNotBlank() }?.trim()?.take(64) ?: "Text"
        }
        return StagedShare(
            path = null,
            name = preview,
            size = trimmed.toByteArray(Charsets.UTF_8).size.toLong(),
            text = trimmed,
            subject = effectiveSubject,
            isLink = isLink,
        )
    }

    private fun singleUrl(text: String): Boolean {
        if (text.isEmpty() || text.any { it.isWhitespace() }) return false
        val lower = text.lowercase()
        if (!lower.startsWith("http://") && !lower.startsWith("https://")) return false
        val rest = text.substringAfter("://")
        return rest.isNotEmpty() && !rest.startsWith("/") && !rest.startsWith("?") && !rest.startsWith("#")
    }

    suspend fun importStaged(vault: TroveVault, staged: List<StagedShare>): List<FileSummary> =
        withContext(Dispatchers.IO) {
            staged.map { item ->
                if (item.text != null) {
                    vault.importText(item.text, item.subject, "android")
                } else {
                    vault.importFile(item.path ?: error("Could not read the shared item"), "android", null)
                }
            }
        }

    private fun displayName(uri: Uri): String {
        val queried = runCatching {
            appContext.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { cursor ->
                    if (cursor.moveToFirst()) {
                        val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                        if (index >= 0) cursor.getString(index) else null
                    } else null
                }
        }.getOrNull()
        val raw = queried ?: uri.lastPathSegment ?: "shared-file"
        val cleaned = raw.replace('/', '_').replace('\\', '_').trim().trim('.').ifEmpty { "shared-file" }
        return cleaned.take(160)
    }

    companion object {
        const val THUMB_WIDTH = 1080
        const val THUMB_ASPECT = 1.35f
        const val DETAIL_MAX_PX = 1600
        val ROTATED_ORIENTATIONS = setOf(
            ExifInterface.ORIENTATION_ROTATE_90,
            ExifInterface.ORIENTATION_ROTATE_270,
            ExifInterface.ORIENTATION_TRANSPOSE,
            ExifInterface.ORIENTATION_TRANSVERSE,
        )

        /** First http(s) URL in a text/link note, for opening in the browser. */
        fun firstLink(text: String): String? {
            val regex = Regex("""https?://[^\s<>"'）)\]]+""", RegexOption.IGNORE_CASE)
            return regex.find(text)?.value?.trimEnd('.', ',', ';', ':', '!', '?')
        }
    }
}
