import AppKit
import Foundation
import ImageIO

final class MacRepository {
    let dataDir: String
    private let previewDir: URL
    private let shareDir: URL

    init() {
        let fm = FileManager.default
        let support = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
        let dir = support.appendingPathComponent("TroveVault", isDirectory: true)
        let caches = fm.urls(for: .cachesDirectory, in: .userDomainMask).first!
        let previews = caches.appendingPathComponent("TrovePreviews", isDirectory: true)
        let shares = caches.appendingPathComponent("TroveShare", isDirectory: true)
        try? fm.createDirectory(at: previews, withIntermediateDirectories: true)
        try? fm.createDirectory(at: shares, withIntermediateDirectories: true)
        self.dataDir = dir.path
        self.previewDir = previews
        self.shareDir = shares
    }

    var deviceName: String { Host.current().localizedName ?? "This Mac" }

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
        return try TroveVault.create(
            dataDir: dataDir,
            vaultName: "My Trove",
            deviceName: deviceName,
            platform: "macos"
        )
    }

    func pair(code: String) async throws -> HubPairingResult {
        try await pairWithHub(
            dataDir: dataDir,
            code: code.trimmingCharacters(in: .whitespacesAndNewlines),
            name: deviceName,
            platform: "macos",
            timeoutSecs: 600
        )
    }

    func adopt(code: String) async throws -> HubPairingResult {
        try await adoptVaultIntoHub(
            dataDir: dataDir,
            code: code.trimmingCharacters(in: .whitespacesAndNewlines),
            name: deviceName,
            platform: "macos",
            timeoutSecs: 600
        )
    }

    func sync() async throws -> HubSyncSummary {
        try await syncVaultWithHub(dataDir: dataDir)
    }

    func resetAll() {
        let fm = FileManager.default
        try? fm.removeItem(atPath: dataDir)
        try? fm.removeItem(at: previewDir)
        try? fm.removeItem(at: shareDir)
        try? fm.createDirectory(at: previewDir, withIntermediateDirectories: true)
        try? fm.createDirectory(at: shareDir, withIntermediateDirectories: true)
    }

    func importFile(_ vault: TroveVault, path: String) throws -> FileSummary {
        try vault.importFile(path: path, platform: "macos", options: nil)
    }

    func importText(_ vault: TroveVault, text: String, subject: String? = nil) throws -> FileSummary {
        try vault.importText(text: text, subject: subject, platform: "macos")
    }

    /// Export a vault file directly to a caller-chosen URL (used by the
    /// NSFilePromiseProvider drag-out delegate, off the main thread).
    func exportOriginal(contentHash: String, to destination: URL) throws {
        guard let vault = try openExisting() else {
            throw NSError(domain: "Trove", code: 1, userInfo: [NSLocalizedDescriptionKey: "No Trove vault on this Mac"])
        }
        try vault.exportFile(contentHash: contentHash, destination: destination.path)
    }

    func preview(_ vault: TroveVault, for file: FileSummary) -> NSImage? {
        guard file.localAvailable, file.mime.hasPrefix("image/") else { return nil }
        let out = previewDir.appendingPathComponent("\(file.contentHash).img")
        if !FileManager.default.fileExists(atPath: out.path) {
            do {
                try vault.exportFile(contentHash: file.contentHash, destination: out.path)
            } catch {
                return nil
            }
        }
        return Self.orientedImage(url: out, maxPixel: 1600)
    }

    static func isTextLike(_ file: FileSummary) -> Bool {
        if file.mime.hasPrefix("text/") { return true }
        let ext = (file.name as NSString).pathExtension.lowercased()
        return ["md", "markdown", "txt", "json", "csv", "yml", "yaml", "log"].contains(ext)
    }

    /// Inline preview for small text/link notes (shared links are Markdown, shared text is .txt).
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
    /// notes containing the URL, either bare or `[title](url)`).
    static func firstLink(in text: String) -> URL? {
        let pattern = #"https?://[^\s<>"'）)\]]+"#
        guard let regex = try? NSRegularExpression(pattern: pattern, options: [.caseInsensitive]) else { return nil }
        let ns = text as NSString
        guard let match = regex.firstMatch(in: text, options: [], range: NSRange(location: 0, length: ns.length)) else { return nil }
        var raw = ns.substring(with: match.range)
        while let last = raw.last, ".,;:!?".contains(last) {
            raw.removeLast()
        }
        return URL(string: raw)
    }

    func linkURL(_ vault: TroveVault, for file: FileSummary) -> URL? {
        guard let text = textPreview(vault, for: file) else { return nil }
        return Self.firstLink(in: text)
    }

    /// Decode with ImageIO so EXIF orientation is applied (same behavior as iOS UIImage).
    private static func orientedImage(url: URL, maxPixel: Int) -> NSImage? {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else {
            return NSImage(contentsOf: url)
        }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixel,
            kCGImageSourceShouldCacheImmediately: true,
        ]
        if let cg = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) {
            return NSImage(cgImage: cg, size: NSSize(width: cg.width, height: cg.height))
        }
        return NSImage(contentsOf: url)
    }

    /// Materialize the original file in cache for ShareLink / Quick Look.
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
}
