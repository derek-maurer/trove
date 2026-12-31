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
import uniffi.trove_ffi.TroveVault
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
    val path: String,
    val name: String,
    val size: Long,
)

class TroveRepository(context: Context) {
    private val appContext = context.applicationContext
    val dataDir: String = File(appContext.filesDir, "trove").absolutePath
    private val previewDir: File = File(appContext.cacheDir, "previews").apply { mkdirs() }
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

    suspend fun exportPreview(vault: TroveVault, file: FileSummary): ImageBitmap? =
        withContext(Dispatchers.IO) {
            if (!file.localAvailable || !file.mime.startsWith("image/")) return@withContext null
            val out = File(previewDir, "${file.contentHash}.img")
            try {
                if (!out.isFile || out.length() == 0L) {
                    vault.exportFile(file.contentHash, out.absolutePath)
                }
                val decoded = BitmapFactory.decodeFile(out.absolutePath) ?: return@withContext null
                // BitmapFactory ignores EXIF orientation; iOS UIImage applies it,
                // so rotate/flip here to keep previews upright on Android too.
                applyExifOrientation(out, decoded).asImageBitmap()
            } catch (_: Exception) {
                null
            }
        }

    private fun applyExifOrientation(file: File, bitmap: Bitmap): Bitmap {
        val orientation = try {
            ExifInterface(file.absolutePath)
                .getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)
        } catch (_: Exception) {
            ExifInterface.ORIENTATION_NORMAL
        }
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

    suspend fun importStaged(vault: TroveVault, staged: List<StagedShare>): List<FileSummary> =
        withContext(Dispatchers.IO) {
            staged.map { item -> vault.importFile(item.path, "android", null) }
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
}
