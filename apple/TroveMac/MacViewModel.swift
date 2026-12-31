import AppKit
import Foundation
import UniformTypeIdentifiers

enum SidebarItem: Hashable {
    case all
    case recents
    case starred
    case trash
    case category(Category)
    case tag(String)
    case hub
}

@MainActor
final class MacViewModel: ObservableObject {
    static let shared = MacViewModel()

    @Published var loading = true
    @Published var needsOnboarding = false
    @Published var pairing = false
    @Published var pairingError: String?
    @Published var pairingSafetyCode: String?
    @Published var adopting = false
    @Published var adoptError: String?
    @Published var vaultId: String?
    @Published var hubUrl: String?
    @Published var files: [FileSummary] = []
    @Published var devices: [DeviceSummary] = []
    @Published var selectedFile: FileSummary?
    @Published var sidebar: SidebarItem = .all
    @Published var query = ""
    @Published var syncing = false
    @Published var syncMessage: String?
    @Published var syncError: String?
    @Published var revoked = false
    @Published var importTargeted = false
    @Published var banner: String?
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
    @Published private(set) var unseenCount = 0
    @Published var chimeEnabled = true

    var onUnseenChanged: ((Int) -> Void)?
    var onNewFilesDetected: (([FileSummary]) -> Void)?
    var isUserViewingTrove: (() -> Bool)?

    var deviceName: String { repo.deviceName }
    let lanPort: UInt16 = 47820
    let lanAnnouncePort: UInt16 = 47821

    private let repo = MacRepository()
    private var vault: TroveVault?
    private var previewCache: [String: NSImage] = [:]
    private var bannerTask: Task<Void, Never>?
    private let discovery = LanDiscovery()
    private let advertiser = LanAdvertiser()
    private var lanListenerTask: Task<Void, Never>?
    private var lanAnnounceTask: Task<Void, Never>?
    private let defaults = UserDefaults.standard
    private let seenHashesKey = "trove.seenFileHashes"
    private let seenInitializedKey = "trove.seenInitialized"
    private let notifiedHashesKey = "trove.notifiedFileHashes"
    private let notifiedInitializedKey = "trove.notifiedInitialized"
    private let chimeEnabledKey = "trove.chimeEnabled"
    private var seenHashes: Set<String> = []
    private var notifiedHashes: Set<String> = []
    private var backgroundTimer: Timer?
    private var activityToken: NSObjectProtocol?

    init() {
        seenHashes = Set(defaults.stringArray(forKey: seenHashesKey) ?? [])
        notifiedHashes = Set(defaults.stringArray(forKey: notifiedHashesKey) ?? [])
        chimeEnabled = defaults.object(forKey: chimeEnabledKey) == nil
            ? true
            : defaults.bool(forKey: chimeEnabledKey)
        // Keep background Hub sync responsive while Trove sits in the menu bar
        // instead of letting App Nap throttle the timer.
        activityToken = ProcessInfo.processInfo.beginActivity(
            options: [.userInitiatedAllowingIdleSystemSleep],
            reason: "Sync new files from the Trove Hub"
        )
        discovery.onPeers = { [weak self] peers in
            Task { @MainActor in
                self?.lanPeers = peers
            }
        }
        discovery.start()
        boot()
        startBackgroundSyncTimer()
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

    private func announceOnLan(_ files: [FileSummary]) {
        let hashes = files.map { $0.contentHash }
        guard !hashes.isEmpty else { return }
        let dataDir = repo.dataDir
        let port = lanAnnouncePort
        Task {
            try? await lanAnnounceFiles(dataDir: dataDir, files: hashes, port: port)
        }
    }

    private func startBackgroundSyncTimer() {
        let timer = Timer(timeInterval: 4, repeats: true) { [weak self] _ in
            Task { @MainActor in
                self?.backgroundSyncTick()
            }
        }
        timer.tolerance = 0.25
        RunLoop.main.add(timer, forMode: .common)
        backgroundTimer = timer
    }

    private func backgroundSyncTick() {
        guard vault != nil, !loading, !syncing, repo.hubUrl() != nil else { return }
        syncNow()
    }

    // MARK: derived library state

    var activeFiles: [FileSummary] { files.filter { !$0.trashed } }
    var trashedFiles: [FileSummary] { files.filter { $0.trashed } }

    var visibleFiles: [FileSummary] {
        let base: [FileSummary]
        switch sidebar {
        case .all, .recents:
            base = activeFiles
        case .starred:
            base = activeFiles.filter { $0.starred }
        case .trash:
            base = trashedFiles
        case .category(let category):
            base = activeFiles.filter { $0.category == category }
        case .tag(let tag):
            base = activeFiles.filter { $0.tags.contains(tag) }
        case .hub:
            base = []
        }
        let needle = query.trimmingCharacters(in: .whitespaces).lowercased()
        let filtered = needle.isEmpty ? base : base.filter { file in
            file.name.lowercased().contains(needle)
                || file.tags.contains { $0.lowercased().contains(needle) }
                || file.category.title.lowercased().contains(needle)
        }
        return filtered.sorted { $0.addedAt > $1.addedAt }
    }

    func categoryCount(_ category: Category) -> Int {
        activeFiles.filter { $0.category == category }.count
    }

    var allTags: [(name: String, count: Int)] {
        var counts: [String: Int] = [:]
        for file in activeFiles {
            for tag in file.tags { counts[tag, default: 0] += 1 }
        }
        return counts
            .sorted { $0.value != $1.value ? $0.value > $1.value : $0.key < $1.key }
            .map { (name: $0.key, count: $0.value) }
    }

    var recentFiles: [FileSummary] {
        Array(activeFiles.sorted { $0.addedAt > $1.addedAt }.prefix(8))
    }

    var trustedDevices: [DeviceSummary] {
        devices.filter { !$0.revoked }
    }

    var hasTrustedPeers: Bool {
        trustedDevices.contains { !$0.isSelf }
    }

    var removedDevices: [DeviceSummary] {
        devices.filter { $0.revoked }
    }

    // MARK: lifecycle

    private func boot() {
        loading = true
        pairingError = nil
        guard repo.hasVault() else {
            loading = false
            needsOnboarding = true
            return
        }
        do {
            _ = try repo.openExisting()
            refresh()
            loading = false
            if repo.hubUrl() != nil { syncNow() }
        } catch {
            loading = false
            pairingError = error.localizedDescription
            needsOnboarding = true
        }
    }

    private func refresh() {
        guard let opened = try? repo.openExisting() else { return }
        vault = opened
        files = opened.listFiles(includeTrashed: true)
        devices = opened.devices()
        vaultId = opened.vaultId()
        deviceId = opened.deviceId()
        hubUrl = repo.hubUrl()
        if let selected = selectedFile {
            selectedFile = files.first(where: { $0.contentHash == selected.contentHash })
        }
        updateUnseenState()
    }

    // MARK: new-file badge

    private func updateUnseenState() {
        let activeList = activeFiles
        let active = activeList.map { $0.contentHash }
        if !defaults.bool(forKey: seenInitializedKey) {
            seenHashes = Set(active)
            defaults.set(true, forKey: seenInitializedKey)
            saveSeenHashes()
        }
        if !defaults.bool(forKey: notifiedInitializedKey) {
            notifiedHashes = Set(active)
            defaults.set(true, forKey: notifiedInitializedKey)
            saveNotifiedHashes()
        }
        let newFiles = activeList.filter { !notifiedHashes.contains($0.contentHash) }
        if !newFiles.isEmpty {
            notifiedHashes.formUnion(newFiles.map { $0.contentHash })
            saveNotifiedHashes()
            // Tell paired devices listening on the LAN about the new file(s).
            announceOnLan(newFiles)
            // macOS notification + badge only when Trove isn't on screen.
            if isUserViewingTrove?() != true {
                onNewFilesDetected?(newFiles)
            }
        }
        if isUserViewingTrove?() == true {
            let before = seenHashes.count
            seenHashes.formUnion(active)
            if seenHashes.count != before { saveSeenHashes() }
            setUnseen(0)
            return
        }
        setUnseen(active.filter { !seenHashes.contains($0) }.count)
    }

    private func saveNotifiedHashes() {
        defaults.set(Array(notifiedHashes), forKey: notifiedHashesKey)
    }

    func setChimeEnabled(_ enabled: Bool) {
        chimeEnabled = enabled
        defaults.set(enabled, forKey: chimeEnabledKey)
    }

    private func setUnseen(_ count: Int) {
        if unseenCount != count {
            unseenCount = count
            onUnseenChanged?(count)
        }
    }

    func markAllFilesSeen() {
        guard !files.isEmpty else { return }
        let active = activeFiles.map { $0.contentHash }
        let before = seenHashes.count
        seenHashes.formUnion(active)
        if seenHashes.count != before { saveSeenHashes() }
        setUnseen(0)
    }

    private func saveSeenHashes() {
        defaults.set(Array(seenHashes), forKey: seenHashesKey)
    }

    func onForeground() {
        guard vault != nil, !loading, !syncing else { return }
        refresh()
        if repo.hubUrl() != nil {
            syncNow()
        } else if let peer = nearbyPeers.first {
            syncWithLanPeer(peer)
        }
    }

    func onPopoverShown() {
        guard vault != nil, !loading else { return }
        refresh()
        if repo.hubUrl() != nil && !syncing { syncNow() }
    }

    // MARK: pairing / sync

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
                _ = try? repo.openExisting()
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
                    platform: "macos",
                    timeoutSecs: 120
                )
                _ = try? repo.openExisting()
                pairing = false
                pairingSafetyCode = nil
                needsOnboarding = false
                refresh()
                lanPairingMessage = "Joined \(result.vaultName) — paired with \(result.peerName)"
                showBanner("Joined \(result.vaultName)")
                setLanEnabled(true)
                syncNow()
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
                showBanner("Paired with \(request.name)")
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

    func dismissLanPairing() {
        lanPairingMessage = nil
        lanPairingError = nil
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
                showBanner("Linked to your Hub")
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

    func clearPairingError() {
        pairingError = nil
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
                _ = try? repo.openExisting()
                refresh()
                previewCache.removeAll()
                syncMessage = "Synced · \(summary.filesLocal) of \(summary.filesTotal) files on this Mac"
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

    func resetForRepair() {
        guard !syncing else { return }
        setLanEnabled(false)
        repo.resetAll()
        deviceId = ""
        vault = nil
        files = []
        devices = []
        selectedFile = nil
        previewCache.removeAll()
        hubUrl = nil
        vaultId = nil
        syncError = nil
        syncMessage = nil
        revoked = false
        pairingError = nil
        sidebar = .all
        defaults.removeObject(forKey: seenHashesKey)
        defaults.removeObject(forKey: seenInitializedKey)
        defaults.removeObject(forKey: notifiedHashesKey)
        defaults.removeObject(forKey: notifiedInitializedKey)
        seenHashes = []
        notifiedHashes = []
        unseenCount = 0
        onUnseenChanged?(0)
        needsOnboarding = true
    }

    // MARK: LAN direct sync

    /// Discovered peers in this vault that are trusted, non-revoked devices.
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
                showBanner("LAN synced with \(summary.peerName)")
            } catch {
                if Task.isCancelled || !lanEnabled { break }
                let message = error.localizedDescription
                if message.lowercased().contains("timed out") {
                    continue
                }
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
                syncMessage = "Synced with \(name) over LAN · \(summary.filesLocal) of \(summary.filesTotal) files on this Mac"
                revoked = false
                syncing = false
                showBanner("LAN synced with \(name)")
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

    // MARK: file actions

    func select(_ file: FileSummary) {
        selectedFile = file
    }

    func preview(for file: FileSummary) -> NSImage? {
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

    /// Open a link note in the default browser. Returns false when the file
    /// has no http(s) link (callers fall back to selecting the file).
    @discardableResult
    func openLink(for file: FileSummary) -> Bool {
        guard let url = linkURL(for: file) else { return false }
        NSWorkspace.shared.open(url)
        return true
    }

    func shareURL(for file: FileSummary) -> URL? {
        guard let vault else { return nil }
        return repo.shareFileURL(vault, for: file)
    }

    /// Save whatever text or link is on the pasteboard as a note (links become
    /// Markdown link notes) so it syncs to the paired phones like any other file.
    func importClipboardText() {
        guard let vault else { return }
        guard let raw = NSPasteboard.general.string(forType: .string),
              !raw.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            showBanner("Clipboard has no text or link to save")
            return
        }
        do {
            let summary = try repo.importText(vault, text: raw)
            refresh()
            previewCache.removeAll()
            showBanner("Saved \(summary.name)")
            if repo.hubUrl() != nil { syncNow() }
        } catch {
            showBanner("Import failed: \(error.localizedDescription)")
        }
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

    func trashFile(_ file: FileSummary) {
        guard let vault else { return }
        do {
            try vault.setTrashed(contentHash: file.contentHash, trashed: true)
            if selectedFile?.contentHash == file.contentHash {
                selectedFile = nil
            }
            refresh()
            if repo.hubUrl() != nil { syncNow() }
            showBanner("Moved \(file.name) to Trash")
        } catch {
            syncError = error.localizedDescription
        }
    }

    func restoreFile(_ file: FileSummary) {
        guard let vault else { return }
        do {
            try vault.setTrashed(contentHash: file.contentHash, trashed: false)
            refresh()
            if repo.hubUrl() != nil { syncNow() }
            showBanner("Restored \(file.name)")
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
            showBanner(file.preference == .pin ? "No longer pinned" : "Pinned to this Mac")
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
            showBanner("Removed local copy of \(file.name)")
        } catch {
            syncError = error.localizedDescription
        }
    }

    func importURLs(_ urls: [URL]) {
        guard let vault, !urls.isEmpty else { return }
        var imported = 0
        var lastError: String?
        for url in urls {
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            do {
                _ = try repo.importFile(vault, path: url.path)
                imported += 1
            } catch {
                lastError = error.localizedDescription
            }
        }
        refresh()
        previewCache.removeAll()
        if imported > 0 {
            showBanner(imported == 1 ? "Saved \(urls[0].lastPathComponent)" : "Saved \(imported) files")
        } else if let lastError {
            showBanner("Import failed: \(lastError)")
        }
        if repo.hubUrl() != nil { syncNow() }
    }

    func importViaPanel() {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        panel.canChooseFiles = true
        panel.prompt = "Add to Trove"
        panel.message = "Choose files to save into Trove"
        if panel.runModal() == .OK {
            importURLs(panel.urls)
        }
    }

    func exportWithPanel(_ file: FileSummary) {
        guard let vault, file.localAvailable else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = file.name
        panel.canCreateDirectories = true
        panel.prompt = "Export"
        if panel.runModal() == .OK, let url = panel.url {
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            do {
                try vault.exportFile(contentHash: file.contentHash, destination: url.path)
                showBanner("Exported \(file.name)")
            } catch {
                showBanner("Export failed: \(error.localizedDescription)")
            }
        }
    }

    func showBanner(_ message: String) {
        banner = message
        bannerTask?.cancel()
        bannerTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 2_800_000_000)
            if !Task.isCancelled {
                self?.banner = nil
            }
        }
    }
}
