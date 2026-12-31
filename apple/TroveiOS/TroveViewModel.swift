import Foundation
import UIKit

@MainActor
final class TroveViewModel: ObservableObject {
    @Published var loading = true
    @Published var needsOnboarding = false
    @Published var pairing = false
    @Published var pairingError: String?
    @Published var pairingSafetyCode: String?
    @Published var adopting = false
    @Published var adoptError: String?
    @Published var vaultId: String?
    @Published var hubUrl: String?
    var hasTrustedPeers: Bool { devices.contains { !$0.isSelf && !$0.revoked } }
    @Published var files: [FileSummary] = []
    @Published var devices: [DeviceSummary] = []
    @Published var selectedFile: FileSummary?
    @Published var syncing = false
    @Published var syncMessage: String?
    @Published var syncError: String?
    @Published var revoked = false
    @Published var lastSummary: HubSyncSummary?
    @Published var deviceId = ""
    @Published var lanEnabled = false
    @Published var lanStatus: String?
    @Published var lanPeers: [LanPeer] = []
    @Published var lanPairingCode: String?
    @Published var lanPairingAddress: String?
    @Published var lanPairing = false
    @Published var lanPairingRequest: LanPairingRequest?
    @Published var lanPairingError: String?
    @Published var lanPairingMessage: String?
    private var lanPairingSession: LanPairingSession?

    let deviceName: String
    let lanPort: UInt16 = 47820
    let lanAnnouncePort: UInt16 = 47821
    private let repo = TroveRepository()
    private var vault: TroveVault?
    private var previewCache: [String: UIImage] = [:]
    private let discovery = LanDiscovery()
    private let advertiser = LanAdvertiser()
    private var lanListenerTask: Task<Void, Never>?
    private var lanAnnounceTask: Task<Void, Never>?

    init() {
        deviceName = repo.deviceName
        discovery.onPeers = { [weak self] peers in
            Task { @MainActor in
                self?.lanPeers = peers
            }
        }
        discovery.start()
        boot()
        startLanAnnouncementWatcher()
    }

    // MARK: LAN new-file announcements

    private func startLanAnnouncementWatcher() {
        lanAnnounceTask?.cancel()
        lanAnnounceTask = Task { [weak self] in
            while !Task.isCancelled {
                guard let self else { return }
                if self.vault == nil {
                    try? await Task.sleep(nanoseconds: 2_000_000_000)
                    continue
                }
                do {
                    if let announcement = try await lanWatchAnnouncements(
                        dataDir: self.repo.dataDir,
                        port: self.lanAnnouncePort,
                        timeoutSecs: 20
                    ) {
                        self.handleLanAnnouncement(announcement)
                    }
                } catch {
                    try? await Task.sleep(nanoseconds: 2_000_000_000)
                }
            }
        }
    }

    private func handleLanAnnouncement(_ announcement: LanAnnouncement) {
        guard announcement.vaultId == vaultId else { return }
        if syncing {
            Task { [weak self] in
                try? await Task.sleep(nanoseconds: 700_000_000)
                self?.syncNow()
            }
            return
        }
        if repo.hubUrl() != nil {
            syncNow()
        } else if let peer = nearbyPeers.first(where: { $0.deviceId == announcement.deviceId }) {
            syncWithLanPeer(peer)
        }
    }

    private func boot() {
        loading = true
        pairingError = nil
        guard repo.hasVault() else {
            loading = false
            needsOnboarding = true
            return
        }
        do {
            if let opened = try repo.openExisting() {
                _ = repo.ingestInbox(opened)
            }
            refresh()
            loading = false
            if repo.hubUrl() != nil { syncNow() }
        } catch {
            loading = false
            pairingError = error.localizedDescription
            needsOnboarding = true
        }
    }

    func adoptIntoHub(code: String) {
        let trimmed = code.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !adopting, !trimmed.isEmpty else { return }
        adopting = true
        adoptError = nil
        Task {
            do {
                _ = try await repo.adopt(code: trimmed)
                _ = try? repo.openExisting()
                adopting = false
                refresh()
                syncNow()
            } catch {
                adopting = false
                adoptError = error.localizedDescription
            }
        }
    }

    func useWithoutHub() {
        do {
            _ = try repo.openOrCreate()
            needsOnboarding = false
            refresh()
        } catch {
            pairingError = error.localizedDescription
        }
    }

    func pair(code: String) {
        let trimmed = code.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !pairing, !trimmed.isEmpty else { return }
        if trimmed.hasPrefix("trove-pair:v4:") {
            pairingSafetyCode = try? lanPairingCodeSafety(code: trimmed)
            pairNearby(code: trimmed)
            return
        }
        pairing = true
        pairingError = nil
        Task {
            do {
                _ = try await repo.pair(code: trimmed)
                _ = try repo.openExisting()
                pairing = false
                needsOnboarding = false
                refresh()
                syncNow()
            } catch {
                pairing = false
                pairingError = error.localizedDescription
            }
        }
    }

    /// Join a nearby device's vault using its LAN pairing code — no Hub needed.
    private func pairNearby(code: String) {
        pairing = true
        pairingError = nil
        Task {
            do {
                let result = try await lanPairingJoin(
                    dataDir: repo.dataDir,
                    code: code,
                    name: deviceName,
                    platform: "ios",
                    timeoutSecs: 120
                )
                _ = try? repo.openExisting()
                pairing = false
                pairingSafetyCode = nil
                needsOnboarding = false
                refresh()
                lanPairingMessage = "Joined \(result.vaultName) — paired with \(result.peerName)"
                syncMessage = lanPairingMessage
                setLanEnabled(true)
            } catch {
                pairing = false
                pairingSafetyCode = nil
                pairingError = error.localizedDescription
            }
        }
    }

    /// Create a one-time LAN pairing code and wait for a nearby device to request pairing.
    func createLanPairingInvite() {
        guard vault != nil, !lanPairing else { return }
        do {
            let session = try lanPairingStart(dataDir: repo.dataDir, ttlSecs: 180)
            lanPairingSession = session
            lanPairingCode = session.code()
            lanPairingAddress = session.address()
            lanPairingRequest = nil
            lanPairingError = nil
            lanPairingMessage = nil
            lanPairing = true
            Task {
                do {
                    let request = try await session.waitForRequest(timeoutSecs: 240)
                    lanPairingRequest = request
                } catch {
                    guard lanPairingSession === session else { return }
                    lanPairing = false
                    lanPairingCode = nil
                    lanPairingAddress = nil
                    lanPairingSession = nil
                    let message = error.localizedDescription
                    if !message.lowercased().contains("cancelled") {
                        lanPairingError = message
                    }
                }
            }
        } catch {
            lanPairingError = error.localizedDescription
        }
    }

    func approveLanPairing() {
        guard let session = lanPairingSession, let request = lanPairingRequest else { return }
        lanPairingRequest = nil
        Task {
            do {
                let result = try await session.approve()
                _ = try? repo.openExisting()
                refresh()
                previewCache.removeAll()
                lanPairingSession = nil
                lanPairing = false
                lanPairingCode = nil
                lanPairingAddress = nil
                lanPairingMessage = "Paired with \(result.peerName) — \(result.filesLocal) of \(result.filesTotal) files synced"
                syncMessage = "Paired with \(request.name)"
                setLanEnabled(true)
            } catch {
                lanPairingSession = nil
                lanPairing = false
                lanPairingCode = nil
                lanPairingAddress = nil
                lanPairingError = error.localizedDescription
            }
        }
    }

    func denyLanPairing() {
        guard let session = lanPairingSession else { return }
        lanPairingRequest = nil
        Task {
            try? await session.deny()
            try? await session.cancel()
            lanPairingSession = nil
            lanPairing = false
            lanPairingCode = nil
            lanPairingAddress = nil
            lanPairingMessage = "Pairing request declined"
        }
    }

    func cancelLanPairing() {
        guard lanPairing || lanPairingCode != nil else { return }
        let session = lanPairingSession
        lanPairingSession = nil
        lanPairing = false
        lanPairingCode = nil
        lanPairingAddress = nil
        lanPairingRequest = nil
        lanPairingError = nil
        Task { try? await session?.cancel() }
    }

    func clearPairingError() {
        pairingError = nil
    }

    func onForeground() {
        guard vault != nil, !loading, !syncing else { return }
        if let opened = try? repo.openExisting() {
            _ = repo.ingestInbox(opened)
        }
        // Always reopen + refresh: the Share Extension writes directly to the
        // shared App Group vault while this app is suspended.
        previewCache.removeAll()
        refresh()
        if repo.hubUrl() != nil {
            syncNow()
        } else if let peer = nearbyPeers.first {
            syncWithLanPeer(peer)
        }
    }

    func syncNow() {
        guard vault != nil, !syncing else { return }
        guard repo.hubUrl() != nil else {
            if let peer = nearbyPeers.first {
                syncWithLanPeer(peer)
            } else {
                syncMessage = "Local only — pair a device over LAN or a Hub to sync"
                syncError = nil
            }
            return
        }
        syncing = true
        syncError = nil
        syncMessage = "Syncing with Hub…"
        Task {
            do {
                let summary = try await repo.sync()
                _ = try repo.openExisting()
                refresh()
                previewCache.removeAll()
                // Re-export previews lazily after the cache was cleared.
                lastSummary = summary
                syncMessage = "Synced · \(summary.filesLocal) of \(summary.filesTotal) files on this iPhone"
                revoked = false
                syncing = false
            } catch {
                let message = error.localizedDescription.lowercased()
                if message.contains("revoked") || message.contains("not trusted") {
                    revoked = true
                    syncMessage = "Removed from Hub"
                } else {
                    syncMessage = "Sync failed"
                }
                syncError = error.localizedDescription
                syncing = false
            }
        }
    }

    /// Clear the local vault and return to onboarding so a new Hub QR can be scanned.
    func resetForRepair() {
        guard !syncing else { return }
        setLanEnabled(false)
        repo.resetAll()
        vault = nil
        files = []
        devices = []
        selectedFile = nil
        previewCache.removeAll()
        hubUrl = nil
        vaultId = nil
        deviceId = ""
        syncError = nil
        syncMessage = nil
        lastSummary = nil
        revoked = false
        pairingError = nil
        needsOnboarding = true
    }

    private func refresh() {
        // Sync/import run in their own core sessions, so always reopen before reading.
        guard let opened = try? repo.openExisting() else { return }
        vault = opened
        files = opened.listFiles(includeTrashed: false)
        devices = opened.devices()
        vaultId = opened.vaultId()
        deviceId = opened.deviceId()
        hubUrl = repo.hubUrl()
        if let selected = selectedFile {
            selectedFile = files.first(where: { $0.contentHash == selected.contentHash })
        }
    }

    // MARK: LAN direct sync

    var nearbyPeers: [LanPeer] {
        lanPeers.filter { peer in
            peer.vaultId == vaultId
                && peer.deviceId != deviceId
                && devices.contains { $0.deviceId == peer.deviceId && !$0.revoked }
        }
    }

    func setLanEnabled(_ enabled: Bool) {
        guard enabled != lanEnabled else { return }
        lanEnabled = enabled
        if enabled {
            guard let vaultId, !vaultId.isEmpty, !deviceId.isEmpty else {
                lanEnabled = false
                return
            }
            advertiser.start(
                name: "Trove-\(deviceId.prefix(8))",
                port: lanPort,
                vaultId: vaultId,
                deviceId: deviceId
            )
            lanStatus = "Discoverable on port \(lanPort)"
            lanListenerTask?.cancel()
            lanListenerTask = Task { [weak self] in
                await self?.listenForLanPeers()
            }
        } else {
            lanListenerTask?.cancel()
            lanListenerTask = nil
            advertiser.stop()
            lanStatus = nil
        }
    }

    private func listenForLanPeers() async {
        while lanEnabled && !Task.isCancelled {
            do {
                let summary = try await lanServePeer(
                    dataDir: repo.dataDir,
                    bindAddress: "0.0.0.0:\(lanPort)",
                    timeoutSecs: 600
                )
                guard !Task.isCancelled else { break }
                _ = try? repo.openExisting()
                refresh()
                previewCache.removeAll()
                syncMessage = "Synced with \(summary.peerName) over LAN"
                syncNow()
            } catch {
                if Task.isCancelled || !lanEnabled { break }
                let message = error.localizedDescription
                if message.lowercased().contains("timed out") { continue }
                lanEnabled = false
                advertiser.stop()
                lanStatus = "LAN listener stopped: \(message)"
                break
            }
        }
    }

    func syncWithLanPeer(_ peer: LanPeer) {
        syncWithLan(address: peer.address, deviceId: peer.deviceId, name: peer.name)
    }

    func syncWithLan(address: String, deviceId targetDeviceId: String, name: String) {
        let trimmed = address.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !syncing, vault != nil, !trimmed.isEmpty, !targetDeviceId.isEmpty else { return }
        syncing = true
        syncError = nil
        syncMessage = "Syncing with \(name) over LAN…"
        Task {
            do {
                let summary = try await lanSyncWithPeer(
                    dataDir: repo.dataDir,
                    address: trimmed,
                    expectedDeviceId: targetDeviceId,
                    timeoutSecs: 120
                )
                _ = try? repo.openExisting()
                refresh()
                previewCache.removeAll()
                syncMessage = "Synced with \(name) over LAN · \(summary.filesLocal) of \(summary.filesTotal) files on this iPhone"
                revoked = false
                syncing = false
            } catch {
                let message = error.localizedDescription.lowercased()
                if message.contains("revoked") || message.contains("not trusted") {
                    revoked = true
                    syncMessage = "Removed from Hub"
                } else {
                    syncMessage = "LAN sync failed"
                }
                syncError = error.localizedDescription
                syncing = false
            }
        }
    }

    func shareURL(for file: FileSummary) -> URL? {
        guard let vault else { return nil }
        return repo.shareFileURL(vault, for: file)
    }

    func preview(for file: FileSummary) -> UIImage? {
        guard let vault else { return nil }
        let key = "\(file.contentHash):\(file.localAvailable)"
        if let cached = previewCache[key] { return cached }
        guard let image = repo.preview(vault, for: file) else { return nil }
        previewCache[key] = image
        return image
    }

    func textPreview(for file: FileSummary) -> String? {
        guard let vault else { return nil }
        return repo.textPreview(vault, for: file)
    }

    func linkURL(for file: FileSummary) -> URL? {
        guard let vault else { return nil }
        return repo.linkURL(vault, for: file)
    }

    func toggleStar(_ file: FileSummary) {
        guard let vault else { return }
        do {
            try vault.setStarred(contentHash: file.contentHash, starred: !file.starred)
            refresh()
        } catch {
            syncError = error.localizedDescription
        }
    }

    func renameFile(_ file: FileSummary, name: String) {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let vault, !trimmed.isEmpty else { return }
        do {
            try vault.renameFile(contentHash: file.contentHash, name: trimmed)
            refresh()
            if repo.hubUrl() != nil { syncNow() }
        } catch {
            syncError = error.localizedDescription
        }
    }

    func setCategory(_ file: FileSummary, category: Category?) {
        guard let vault else { return }
        do {
            if let category {
                try vault.setManualCategory(contentHash: file.contentHash, category: category)
            } else {
                try vault.clearManualCategory(contentHash: file.contentHash)
            }
            refresh()
            if repo.hubUrl() != nil { syncNow() }
        } catch {
            syncError = error.localizedDescription
        }
    }

    func togglePin(_ file: FileSummary) {
        guard let vault else { return }
        do {
            if file.preference == .pin {
                try vault.unpinFile(contentHash: file.contentHash)
            } else {
                try vault.pinFile(contentHash: file.contentHash)
            }
            refresh()
            if repo.hubUrl() != nil { syncNow() }
        } catch {
            syncError = error.localizedDescription
        }
    }

    func toggleNeverAuto(_ file: FileSummary) {
        guard let vault else { return }
        do {
            if file.preference == .neverAuto {
                try vault.clearFilePreference(contentHash: file.contentHash)
            } else {
                try vault.setNeverAuto(contentHash: file.contentHash)
            }
            refresh()
            if repo.hubUrl() != nil { syncNow() }
        } catch {
            syncError = error.localizedDescription
        }
    }

    func removeLocalCopy(_ file: FileSummary) {
        guard let vault else { return }
        do {
            _ = try vault.removeLocalCopy(contentHash: file.contentHash)
            previewCache.removeAll()
            refresh()
            syncMessage = "Removed local copy of \(file.name)"
        } catch {
            syncError = error.localizedDescription
        }
    }

    func trashFile(_ file: FileSummary) {
        guard let vault else { return }
        do {
            try vault.setTrashed(contentHash: file.contentHash, trashed: true)
            selectedFile = nil
            refresh()
            syncNow()
        } catch {
            syncError = error.localizedDescription
        }
    }
}

extension Category {
    var title: String {
        switch self {
        case .screenshots: return "Screenshots"
        case .photos: return "Photos"
        case .documents: return "Documents"
        case .media: return "Media"
        case .archives: return "Archives"
        case .other: return "Other"
        }
    }

    var symbol: String {
        switch self {
        case .screenshots, .photos: return "photo"
        case .documents: return "doc.text"
        case .media: return "play.rectangle"
        case .archives: return "folder"
        case .other: return "doc"
        }
    }
}

func formatBytes(_ bytes: UInt64) -> String {
    let value = Double(bytes)
    if value >= 1_073_741_824 { return String(format: "%.2f GB", value / 1_073_741_824) }
    if value >= 1_048_576 { return String(format: "%.1f MB", value / 1_048_576) }
    if value >= 1024 { return String(format: "%.0f KB", value / 1024) }
    return "\(bytes) B"
}
