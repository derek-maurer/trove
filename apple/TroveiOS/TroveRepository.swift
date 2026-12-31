import Foundation
import UIKit

final class TroveRepository {
    static let appGroup = "group.com.trove.native"
    static let vaultFolderName = "TroveVault"

    let dataDir: String
    private let previewDir: URL
    private let shareDir: URL

    init() {
        let fm = FileManager.default
        let support = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
        let legacy = support.appendingPathComponent(Self.vaultFolderName, isDirectory: true)
        let groupDir = fm
            .containerURL(forSecurityApplicationGroupIdentifier: Self.appGroup)?
            .appendingPathComponent(Self.vaultFolderName, isDirectory: true)
        let dir = groupDir ?? legacy

        // Move an existing app-private vault into the App Group container once
        // so the Share Extension can import + sync directly.
        if let groupDir,
           fm.fileExists(atPath: legacy.appendingPathComponent("vault.json").path),
           !fm.fileExists(atPath: groupDir.appendingPathComponent("vault.json").path) {
            try? fm.createDirectory(at: groupDir.deletingLastPathComponent(), withIntermediateDirectories: true)
            do {
                try fm.moveItem(at: legacy, to: groupDir)
            } catch {
                if (try? fm.copyItem(at: legacy, to: groupDir)) != nil {
                    try? fm.removeItem(at: legacy)
                }
            }
        }

        let caches = fm.urls(for: .cachesDirectory, in: .userDomainMask).first!
        let previews = caches.appendingPathComponent("TrovePreviews", isDirectory: true)
        try? fm.createDirectory(at: previews, withIntermediateDirectories: true)
        let shares = caches.appendingPathComponent("TroveShare", isDirectory: true)
        try? fm.createDirectory(at: shares, withIntermediateDirectories: true)
        self.dataDir = dir.path
        self.previewDir = previews
        self.shareDir = shares
        excludeFromBackup()
    }

    func prepareVaultDirectory() {
        try? FileManager.default.createDirectory(atPath: dataDir, withIntermediateDirectories: true)
        excludeFromBackup()
    }

    var deviceName: String { UIDevice.current.name }

    func hasVault() -> Bool { vaultExists(dataDir: dataDir) }
    func hubUrl() -> String? { hubUrlForVault(dataDir: dataDir) }

    func openExisting() throws -> TroveVault? {
        guard hasVault() else { return nil }
        return try TroveVault.open(dataDir: dataDir)
    }

    func openOrCreate() throws -> TroveVault {
        if hasVault() {
            return try TroveVault.open(dataDir: dataDir)
        }
        let vault = try TroveVault.create(
            dataDir: dataDir,
            vaultName: "My Trove",
            deviceName: deviceName,
            platform: "ios"
        )
        excludeFromBackup()
        return vault
    }

    func pair(code: String) async throws -> HubPairingResult {
        let result = try await pairWithHub(
            dataDir: dataDir,
            code: code.trimmingCharacters(in: .whitespacesAndNewlines),
            name: deviceName,
            platform: "ios",
            timeoutSecs: 600
        )
        excludeFromBackup()
        return result
    }

    func adopt(code: String) async throws -> HubPairingResult {
        try await adoptVaultIntoHub(
            dataDir: dataDir,
            code: code.trimmingCharacters(in: .whitespacesAndNewlines),
            name: deviceName,
            platform: "ios",
            timeoutSecs: 600
        )
    }

    func sync() async throws -> HubSyncSummary {
        try await syncVaultWithHub(dataDir: dataDir)
    }

    /// Remove the local vault and previews so the phone can join again with a fresh Hub identity.
    func resetAll() {
        let fm = FileManager.default
        try? fm.removeItem(atPath: dataDir)
        try? fm.removeItem(at: previewDir)
        try? fm.createDirectory(at: previewDir, withIntermediateDirectories: true)
        try? fm.removeItem(at: shareDir)
        try? fm.createDirectory(at: shareDir, withIntermediateDirectories: true)
    }

    /// Import anything the Share Extension staged in the App Group inbox. Each
    /// shared item is one folder; folders are removed only after every file imports.
    func ingestInbox(_ vault: TroveVault) -> Int {
        guard let container = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group.com.trove.native") else {
            return 0
        }
        let fm = FileManager.default
        let inbox = container.appendingPathComponent("inbox", isDirectory: true)
        try? fm.createDirectory(at: inbox, withIntermediateDirectories: true)
        guard let folders = try? fm.contentsOfDirectory(at: inbox, includingPropertiesForKeys: [.isDirectoryKey], options: [.skipsHiddenFiles]) else {
            return 0
        }
        var imported = 0
        for folder in folders {
            var isDirectory: ObjCBool = false
            guard fm.fileExists(atPath: folder.path, isDirectory: &isDirectory), isDirectory.boolValue else { continue }
            let files = (try? fm.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles])) ?? []
            var allOk = true
            for file in files {
                do {
                    _ = try vault.importFile(path: file.path, platform: "ios", options: nil)
                    imported += 1
                } catch {
                    allOk = false
                }
            }
            if allOk || files.isEmpty {
                try? fm.removeItem(at: folder)
            }
        }
        return imported
    }

    func preview(_ vault: TroveVault, for file: FileSummary) -> UIImage? {
        guard file.localAvailable, file.mime.hasPrefix("image/") else { return nil }
        let out = previewDir.appendingPathComponent("\(file.contentHash).img")
        if !FileManager.default.fileExists(atPath: out.path) {
            do {
                try vault.exportFile(contentHash: file.contentHash, destination: out.path)
            } catch {
                return nil
            }
        }
        return UIImage(contentsOfFile: out.path)
    }

    static func isTextLike(_ file: FileSummary) -> Bool {
        if file.mime.hasPrefix("text/") { return true }
        let ext = (file.name as NSString).pathExtension.lowercased()
        return ["md", "markdown", "txt", "json", "csv", "yml", "yaml", "log"].contains(ext)
    }

    /// Small text/link notes (shared links are Markdown, shared text is .txt)
    /// are previewed inline in the detail sheet.
    func textPreview(_ vault: TroveVault, for file: FileSummary) -> String? {
        guard file.localAvailable, Self.isTextLike(file), file.size <= 256 * 1024 else { return nil }
        let out = previewDir.appendingPathComponent("\(file.contentHash).txt")
        if !FileManager.default.fileExists(atPath: out.path) {
            do {
                try vault.exportFile(contentHash: file.contentHash, destination: out.path)
            } catch {
                return nil
            }
        }
        guard let data = try? Data(contentsOf: out) else { return nil }
        return String(data: data, encoding: .utf8)
    }

    /// First http(s) URL found in text (shared links are stored as Markdown
    /// notes containing the URL).
    static func firstLink(in text: String) -> URL? {
        let pattern = #"https?://[^\s<>"'）)\]]+"#
        guard let regex = try? NSRegularExpression(pattern: pattern, options: [.caseInsensitive]) else { return nil }
        let ns = text as NSString
        guard let match = regex.firstMatch(in: text, options: [], range: NSRange(location: 0, length: ns.length)) else { return nil }
        var raw = ns.substring(with: match.range)
        while let last = raw.last, ".,;:!?".contains(last) { raw.removeLast() }
        return URL(string: raw)
    }

    func linkURL(_ vault: TroveVault, for file: FileSummary) -> URL? {
        guard let text = textPreview(vault, for: file) else { return nil }
        return Self.firstLink(in: text)
    }

    /// Materialize a local copy of the original file so the system share sheet
    /// (AirDrop, Messages, Open in another app…) can hand it to another app.
    func shareFileURL(_ vault: TroveVault, for file: FileSummary) -> URL? {
        guard file.localAvailable else { return nil }
        let fm = FileManager.default
        let dir = shareDir.appendingPathComponent(file.contentHash, isDirectory: true)
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        let cleaned = file.name
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: ":", with: "_")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let out = dir.appendingPathComponent(cleaned.isEmpty ? "file" : cleaned)
        if let attrs = try? fm.attributesOfItem(atPath: out.path),
           let size = attrs[.size] as? NSNumber, size.uint64Value == file.size {
            return out
        }
        try? fm.removeItem(at: out)
        do {
            try vault.exportFile(contentHash: file.contentHash, destination: out.path)
            return out
        } catch {
            return nil
        }
    }

    private func excludeFromBackup() {
        var url = URL(fileURLWithPath: dataDir, isDirectory: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? url.setResourceValues(values)
    }
}
