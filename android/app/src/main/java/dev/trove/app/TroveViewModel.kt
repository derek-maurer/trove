package dev.trove.app

import android.Manifest
import android.app.Application
import android.content.pm.PackageManager
import android.os.Build
import androidx.compose.ui.graphics.ImageBitmap
import androidx.core.content.ContextCompat
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import uniffi.trove_ffi.Category
import uniffi.trove_ffi.DeviceSummary
import uniffi.trove_ffi.FileSummary
import uniffi.trove_ffi.HubSyncSummary
import uniffi.trove_ffi.LanPairingRequest
import uniffi.trove_ffi.LanPairingSession
import uniffi.trove_ffi.TroveVault
import java.io.File

data class TroveUiState(
    val loading: Boolean = true,
    val needsOnboarding: Boolean = false,
    val vaultId: String? = null,
    val hubUrl: String? = null,
    val files: List<FileSummary> = emptyList(),
    val devices: List<DeviceSummary> = emptyList(),
    val pairing: Boolean = false,
    val pairingError: String? = null,
    val pairingSafetyCode: String? = null,
    val syncing: Boolean = false,
    val syncMessage: String? = null,
    val syncError: String? = null,
    val revoked: Boolean = false,
    val lastSummary: HubSyncSummary? = null,
    val selectedFile: FileSummary? = null,
    val deviceId: String = "",
    val lanEnabled: Boolean = false,
    val lanStatus: String? = null,
    val lanPeers: List<LanPeer> = emptyList(),
    val lanPairingCode: String? = null,
    val lanPairingAddress: String? = null,
    val lanPairing: Boolean = false,
    val lanPairingRequest: LanPairingRequest? = null,
    val lanPairingError: String? = null,
    val lanPairingMessage: String? = null,
    val adopting: Boolean = false,
    val adoptError: String? = null,
)

class TroveViewModel(application: Application) : AndroidViewModel(application) {
    private val appContext = application
    private val repo = TroveRepository(application)
    private var vault: TroveVault? = null
    private val previewCache = object : LinkedHashMap<String, ImageBitmap>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, ImageBitmap>?): Boolean =
            size > MAX_CACHED_THUMBS
    }
    private var detailPreviewKey: String? = null
    private var detailPreviewCache: ImageBitmap? = null
    private var lanPairingSession: LanPairingSession? = null
    private val lanNsd = LanNsd(application) { peers -> _ui.update { it.copy(lanPeers = peers) } }
    private var lanJob: Job? = null
    val lanPort: Int = 47820

    private val _ui = MutableStateFlow(TroveUiState())
    val ui: StateFlow<TroveUiState> = _ui.asStateFlow()

    val deviceName: String get() = repo.deviceName

    init {
        boot()
        startLanAnnouncementWatcher()
    }

    private fun startLanAnnouncementWatcher() {
        viewModelScope.launch {
            while (isActive) {
                if (vault == null) {
                    delay(2000)
                    continue
                }
                try {
                    val announcement = repo.lanWatchAnnouncements(47821, 20u)
                    if (announcement != null && announcement.vaultId == _ui.value.vaultId) {
                        if (_ui.value.syncing) delay(700)
                        if (repo.hubUrl() != null) {
                            syncNow()
                        } else {
                            val peer = _ui.value.lanPeers.firstOrNull { it.deviceId == announcement.deviceId }
                            if (peer != null) syncWithLan(peer.address, peer.deviceId, peer.name)
                        }
                    }
                } catch (_: Exception) {
                    delay(2000)
                }
            }
        }
    }

    private fun boot() {
        viewModelScope.launch {
            _ui.update { it.copy(loading = true, pairingError = null) }
            if (!repo.hasVault()) {
                _ui.update { it.copy(loading = false, needsOnboarding = true) }
                return@launch
            }
            val opened = repo.openExisting()
            if (opened == null) {
                _ui.update { it.copy(loading = false, needsOnboarding = true) }
                return@launch
            }
            vault = opened
            refresh()
            if (canUseLan()) lanNsd.startDiscovery()
            if (repo.hubUrl() != null) {
                SyncScheduler.schedule(appContext)
                syncNow()
            }
        }
    }

    private fun canUseLan(): Boolean = Build.VERSION.SDK_INT < 36 ||
        ContextCompat.checkSelfPermission(appContext, Manifest.permission.ACCESS_LOCAL_NETWORK) == PackageManager.PERMISSION_GRANTED

    fun useWithoutHub() {
        viewModelScope.launch {
            _ui.update { it.copy(loading = true, pairingError = null) }
            try {
                vault = repo.openOrCreate()
                _ui.update { it.copy(needsOnboarding = false) }
                refresh()
            } catch (e: Exception) {
                _ui.update { it.copy(loading = false, pairingError = e.message ?: "Could not create the vault") }
            }
        }
    }

    fun pair(code: String) {
        val trimmed = code.trim()
        if (trimmed.isBlank() || _ui.value.pairing) return
        if (trimmed.startsWith("trove-pair:v4:")) {
            val safety = runCatching { repo.lanPairingCodeSafety(trimmed) }.getOrNull()
            _ui.update { it.copy(pairingSafetyCode = safety) }
            pairNearby(trimmed)
            return
        }
        _ui.update { it.copy(pairing = true, pairingError = null) }
        viewModelScope.launch {
            try {
                repo.pairWithHub(trimmed)
                val opened = repo.openExisting()
                if (opened == null) error("Vault was not created")
                vault = opened
                _ui.update { it.copy(pairing = false, needsOnboarding = false, pairingError = null) }
                refresh()
                SyncScheduler.schedule(appContext)
                syncNow()
            } catch (e: Exception) {
                _ui.update {
                    it.copy(
                        pairing = false,
                        pairingError = e.message ?: "Pairing failed",
                    )
                }
            }
        }
    }

    /** Join a nearby device's vault using its LAN pairing code — no Hub needed. */
    private fun pairNearby(code: String) {
        _ui.update { it.copy(pairing = true, pairingError = null) }
        viewModelScope.launch {
            try {
                val result = repo.lanPairingJoin(code, repo.deviceName)
                vault = repo.openExisting()
                _ui.update {
                    it.copy(
                        pairing = false,
                        pairingSafetyCode = null,
                        needsOnboarding = false,
                        pairingError = null,
                        lanPairingMessage = "Joined ${result.vaultName} — paired with ${result.peerName}",
                        syncMessage = "Joined ${result.vaultName} — paired with ${result.peerName}",
                    )
                }
                refresh()
                if (canUseLan()) setLanEnabled(true)
            } catch (e: Exception) {
                _ui.update {
                    it.copy(
                        pairing = false,
                        pairingSafetyCode = null,
                        pairingError = e.message ?: "Pairing failed",
                    )
                }
            }
        }
    }

    /** Create a one-time LAN pairing code and wait for a nearby device to request pairing. */
    fun createLanPairingInvite() {
        if (vault == null || _ui.value.lanPairing) return
        try {
            val session = repo.lanPairingStart(180u)
            lanPairingSession = session
            _ui.update {
                it.copy(
                    lanPairingCode = session.code(),
                    lanPairingAddress = session.address(),
                    lanPairingRequest = null,
                    lanPairing = true,
                    lanPairingError = null,
                    lanPairingMessage = null,
                )
            }
            viewModelScope.launch {
                try {
                    val request = session.waitForRequest(240u)
                    if (lanPairingSession === session) {
                        _ui.update { it.copy(lanPairingRequest = request) }
                    }
                } catch (e: Exception) {
                    if (lanPairingSession === session) {
                        lanPairingSession = null
                        val message = e.message ?: "Pairing failed"
                        _ui.update {
                            it.copy(
                                lanPairing = false,
                                lanPairingCode = null,
                                lanPairingAddress = null,
                                lanPairingError = if (message.contains("cancelled", ignoreCase = true)) null else message,
                            )
                        }
                    }
                }
            }
        } catch (e: Exception) {
            _ui.update { it.copy(lanPairingError = e.message ?: "Could not create pairing code") }
        }
    }

    fun approveLanPairing() {
        val session = lanPairingSession ?: return
        val request = _ui.value.lanPairingRequest ?: return
        _ui.update { it.copy(lanPairingRequest = null) }
        viewModelScope.launch {
            try {
                val result = session.approve()
                refresh()
                clearPreviews()
                lanPairingSession = null
                _ui.update {
                    it.copy(
                        lanPairing = false,
                        lanPairingCode = null,
                        lanPairingAddress = null,
                        lanPairingMessage = "Paired with ${result.peerName} — ${result.filesLocal} of ${result.filesTotal} files synced",
                        syncMessage = "Paired with ${request.name}",
                    )
                }
                if (canUseLan()) setLanEnabled(true)
            } catch (e: Exception) {
                lanPairingSession = null
                _ui.update {
                    it.copy(
                        lanPairing = false,
                        lanPairingCode = null,
                        lanPairingAddress = null,
                        lanPairingError = e.message ?: "Pairing failed",
                    )
                }
            }
        }
    }

    fun denyLanPairing() {
        val session = lanPairingSession ?: return
        lanPairingSession = null
        _ui.update {
            it.copy(
                lanPairingRequest = null,
                lanPairing = false,
                lanPairingCode = null,
                lanPairingAddress = null,
                lanPairingMessage = "Pairing request declined",
            )
        }
        viewModelScope.launch {
            runCatching { session.deny() }
            runCatching { session.cancel() }
        }
    }

    fun cancelLanPairing() {
        val session = lanPairingSession ?: return
        lanPairingSession = null
        _ui.update {
            it.copy(
                lanPairing = false,
                lanPairingCode = null,
                lanPairingAddress = null,
                lanPairingRequest = null,
                lanPairingError = null,
            )
        }
        viewModelScope.launch { runCatching { session.cancel() } }
    }

    fun adoptIntoHub(code: String) {
        val trimmed = code.trim()
        if (trimmed.isEmpty() || _ui.value.adopting) return
        _ui.update { it.copy(adopting = true, adoptError = null) }
        viewModelScope.launch {
            try {
                repo.adoptIntoHub(trimmed)
                val opened = repo.openExisting()
                if (opened == null) error("Vault was not created")
                vault = opened
                clearPreviews()
                _ui.update { it.copy(adopting = false, adoptError = null) }
                refresh()
                SyncScheduler.schedule(appContext)
                syncNow()
            } catch (e: Exception) {
                _ui.update { it.copy(adopting = false, adoptError = e.message ?: "Could not link to the Hub") }
            }
        }
    }

    fun clearPairingError() {
        _ui.update { it.copy(pairingError = null) }
    }

    fun syncNow() {
        if (vault == null) return
        if (_ui.value.syncing) return
        if (repo.hubUrl() == null) {
            val state = _ui.value
            val peer = state.lanPeers.firstOrNull { p ->
                p.vaultId == state.vaultId && p.deviceId != state.deviceId &&
                    state.devices.any { it.deviceId == p.deviceId && !it.revoked }
            }
            if (peer != null) {
                syncWithLan(peer.address, peer.deviceId, peer.name)
            } else {
                _ui.update { it.copy(syncMessage = "Local only — pair a device over LAN or a Hub to sync", syncError = null) }
            }
            return
        }
        _ui.update { it.copy(syncing = true, syncMessage = "Syncing with Hub…", syncError = null) }
        viewModelScope.launch {
            try {
                val summary = repo.sync()
                refresh()
                _ui.update {
                    it.copy(
                        syncing = false,
                        lastSummary = summary,
                        syncMessage = "Synced · ${summary.filesLocal} of ${summary.filesTotal} files on this phone",
                        syncError = null,
                        revoked = false,
                    )
                }
                // A sync can change local availability; drop stale decoded previews.
                clearPreviews()
            } catch (e: Exception) {
                val message = e.message ?: "Unknown error"
                val revoked = message.contains("revoked", ignoreCase = true) ||
                    message.contains("not trusted", ignoreCase = true)
                _ui.update {
                    it.copy(
                        syncing = false,
                        syncMessage = if (revoked) "Removed from Hub" else "Sync failed",
                        syncError = message,
                        revoked = it.revoked || revoked,
                    )
                }
            }
        }
    }

    /** Clear local vault state and return to onboarding so a new Hub QR can be scanned. */
    fun resetForRepair() {
        if (_ui.value.syncing) return
        lanJob?.cancel()
        lanJob = null
        lanNsd.stopAll()
        SyncScheduler.cancel(appContext)
        viewModelScope.launch {
            try {
                repo.resetVault()
                vault = null
                clearPreviews()
                _ui.value = TroveUiState(loading = false, needsOnboarding = true)
            } catch (e: Exception) {
                _ui.update { it.copy(syncError = e.message ?: "Could not reset the local vault") }
            }
        }
    }

    fun onAppForeground() {
        if (vault == null || _ui.value.loading || _ui.value.syncing) return
        if (repo.hubUrl() != null) {
            syncNow()
        } else {
            // A share-target save may have landed while this activity was paused.
            viewModelScope.launch {
                refresh()
                if (canUseLan()) {
                    lanNsd.startDiscovery()
                    val state = _ui.value
                    val peer = state.lanPeers.firstOrNull { p ->
                        p.vaultId == state.vaultId && p.deviceId != state.deviceId &&
                            state.devices.any { it.deviceId == p.deviceId && !it.revoked }
                    }
                    if (peer != null) syncWithLan(peer.address, peer.deviceId, peer.name)
                }
            }
        }
    }

    private suspend fun refresh() {
        // Sync and share ingestion run in their own core sessions against the same
        // data directory, so reopen the vault to materialize their changes before
        // reading files/devices into the UI.
        val current = repo.openExisting() ?: return
        vault = current
        val files = repo.listFiles(current)
        val devices = repo.devices(current)
        val hub = repo.hubUrl()
        val selected = _ui.value.selectedFile?.let { old -> files.firstOrNull { it.contentHash == old.contentHash } }
        _ui.update {
            it.copy(
                loading = false,
                vaultId = current.vaultId(),
                deviceId = current.deviceId(),
                hubUrl = hub,
                files = files,
                devices = devices,
                selectedFile = selected,
            )
        }
    }

    // ───────────────────────────── LAN direct sync ─────────────────────────────

    fun startLanDiscovery() {
        lanNsd.startDiscovery()
    }

    fun onLocalNetworkPermissionDenied() {
        _ui.update { it.copy(lanStatus = "Local network permission is needed for LAN sync. Allow Nearby devices in system settings.") }
    }

    fun setLanEnabled(enabled: Boolean) {
        if (enabled == _ui.value.lanEnabled) return
        if (!enabled) {
            lanJob?.cancel()
            lanJob = null
            lanNsd.stopAll()
            _ui.update { it.copy(lanEnabled = false, lanStatus = null) }
            return
        }
        val state = _ui.value
        val vaultId = state.vaultId ?: return
        val deviceId = state.deviceId
        if (deviceId.isEmpty()) return
        _ui.update { it.copy(lanEnabled = true, lanStatus = "Discoverable on port $lanPort") }
        lanNsd.startAdvertising("Trove-${deviceId.take(8)}", lanPort, vaultId, deviceId)
        lanNsd.startDiscovery()
        lanJob?.cancel()
        lanJob = viewModelScope.launch {
            while (_ui.value.lanEnabled) {
                try {
                    val summary = repo.lanServePeer("0.0.0.0:$lanPort", 600u)
                    if (!_ui.value.lanEnabled) break
                    refresh()
                    clearPreviews()
                    _ui.update { it.copy(syncMessage = "Synced with ${summary.peerName} over LAN") }
                } catch (e: Exception) {
                    if (!_ui.value.lanEnabled) break
                    val msg = e.message ?: "LAN listener error"
                    if (msg.contains("timed out", ignoreCase = true)) continue
                    lanNsd.stopAll()
                    _ui.update { it.copy(lanEnabled = false, lanStatus = "LAN listener stopped: $msg") }
                    break
                }
            }
        }
    }

    fun syncWithLan(address: String, deviceId: String, name: String) {
        if (_ui.value.syncing) return
        val trimmed = address.trim()
        if (trimmed.isEmpty() || deviceId.isEmpty()) return
        _ui.update { it.copy(syncing = true, syncError = null, syncMessage = "Syncing with $name over LAN…") }
        viewModelScope.launch {
            try {
                val summary = repo.lanSyncWithPeer(trimmed, deviceId)
                refresh()
                clearPreviews()
                _ui.update {
                    it.copy(
                        syncing = false,
                        syncMessage = "Synced with $name over LAN · ${summary.filesLocal} of ${summary.filesTotal} files on this phone",
                        syncError = null,
                        revoked = false,
                    )
                }
            } catch (e: Exception) {
                val message = e.message ?: "LAN sync failed"
                val revoked = message.contains("revoked", ignoreCase = true) ||
                    message.contains("not trusted", ignoreCase = true)
                _ui.update {
                    it.copy(
                        syncing = false,
                        syncMessage = if (revoked) "Removed from Hub" else "LAN sync failed",
                        syncError = message,
                        revoked = it.revoked || revoked,
                    )
                }
            }
        }
    }

    fun openFile(file: FileSummary) {
        _ui.update { it.copy(selectedFile = file) }
    }

    fun closeFile() {
        _ui.update { it.copy(selectedFile = null) }
    }

    fun toggleStar(file: FileSummary) {
        val current = vault ?: return
        viewModelScope.launch {
            try {
                repo.setStarred(current, file.contentHash, !file.starred)
                refresh()
            } catch (e: Exception) {
                _ui.update { it.copy(syncError = e.message ?: "Could not update the file") }
            }
        }
    }

    fun renameFile(file: FileSummary, name: String) {
        val current = vault ?: return
        val trimmed = name.trim()
        if (trimmed.isEmpty()) return
        viewModelScope.launch {
            try {
                repo.rename(current, file.contentHash, trimmed)
                refresh()
                if (repo.hubUrl() != null) syncNow()
            } catch (e: Exception) {
                _ui.update { it.copy(syncError = e.message ?: "Could not rename the file") }
            }
        }
    }

    fun setCategory(file: FileSummary, category: Category?) {
        val current = vault ?: return
        viewModelScope.launch {
            try {
                if (category != null) repo.setManualCategory(current, file.contentHash, category)
                else repo.clearManualCategory(current, file.contentHash)
                refresh()
                if (repo.hubUrl() != null) syncNow()
            } catch (e: Exception) {
                _ui.update { it.copy(syncError = e.message ?: "Could not change the category") }
            }
        }
    }

    fun togglePin(file: FileSummary) {
        val current = vault ?: return
        viewModelScope.launch {
            try {
                if (file.preference == uniffi.trove_ffi.FilePreference.PIN) repo.unpin(current, file.contentHash)
                else repo.pin(current, file.contentHash)
                refresh()
                if (repo.hubUrl() != null) syncNow()
            } catch (e: Exception) {
                _ui.update { it.copy(syncError = e.message ?: "Could not update the sync preference") }
            }
        }
    }

    fun toggleNeverAuto(file: FileSummary) {
        val current = vault ?: return
        viewModelScope.launch {
            try {
                if (file.preference == uniffi.trove_ffi.FilePreference.NEVER_AUTO) repo.clearFilePreference(current, file.contentHash)
                else repo.setNeverAuto(current, file.contentHash)
                refresh()
                if (repo.hubUrl() != null) syncNow()
            } catch (e: Exception) {
                _ui.update { it.copy(syncError = e.message ?: "Could not update the sync preference") }
            }
        }
    }

    fun removeLocalCopy(file: FileSummary) {
        val current = vault ?: return
        viewModelScope.launch {
            try {
                repo.removeLocalCopy(current, file.contentHash)
                clearPreviews()
                refresh()
                _ui.update { it.copy(syncMessage = "Removed local copy of ${file.name}") }
            } catch (e: Exception) {
                _ui.update { it.copy(syncError = e.message ?: "Could not remove the local copy") }
            }
        }
    }

    fun trashFile(file: FileSummary) {
        val current = vault ?: return
        viewModelScope.launch {
            try {
                repo.setTrashed(current, file.contentHash, true)
                _ui.update { it.copy(selectedFile = null) }
                refresh()
                syncNow()
            } catch (e: Exception) {
                _ui.update { it.copy(syncError = e.message ?: "Could not move the file to Trash") }
            }
        }
    }

    suspend fun exportForShare(file: FileSummary): File? {
        val current = vault ?: return null
        return repo.exportForShare(current, file)
    }

    override fun onCleared() {
        lanJob?.cancel()
        lanNsd.stopAll()
        super.onCleared()
    }

    /** Small cropped thumbnail for the library grid. */
    suspend fun preview(file: FileSummary): ImageBitmap? {
        val current = vault ?: return null
        val key = "${file.contentHash}:${file.localAvailable}"
        previewCache[key]?.let { return it }
        val bitmap = repo.exportPreview(current, file) ?: return null
        previewCache[key] = bitmap
        return bitmap
    }

    /** Larger uncropped preview for the open detail sheet. */
    suspend fun detailPreview(file: FileSummary): ImageBitmap? {
        val current = vault ?: return null
        val key = "${file.contentHash}:${file.localAvailable}"
        if (detailPreviewKey == key) detailPreviewCache?.let { return it }
        val bitmap = repo.exportDetailPreview(current, file) ?: return null
        detailPreviewKey = key
        detailPreviewCache = bitmap
        return bitmap
    }

    suspend fun textPreview(file: FileSummary): String? {
        val current = vault ?: return null
        return repo.textPreview(current, file)
    }

    private fun clearPreviews() {
        previewCache.clear()
        detailPreviewKey = null
        detailPreviewCache = null
    }

    private companion object {
        const val MAX_CACHED_THUMBS = 16
    }
}
