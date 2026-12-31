import UIKit
import SwiftUI
import UniformTypeIdentifiers

private let troveAppGroup = "group.com.trove.native"

struct SharedItem: Identifiable {
    let id = UUID()
    let name: String
    let size: Int64
}

final class ShareModel: ObservableObject {
    @Published var loading = true
    @Published var staged: [SharedItem] = []
    @Published var error: String?
    @Published var saving = false
    @Published var savedLocally = false
    @Published var status: String?
}

final class ShareViewController: UIViewController {
    private let model = ShareModel()
    private var hosting: UIHostingController<ShareSheetView>?
    private var stagedFolders: [URL] = []
    private let foldersLock = NSLock()

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .clear
        let root = ShareSheetView(model: model, onSave: { [weak self] in self?.primaryAction() }, onCancel: { [weak self] in self?.cancel() })
        let controller = UIHostingController(rootView: root)
        controller.view.backgroundColor = .clear
        addChild(controller)
        controller.view.frame = view.bounds
        controller.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(controller.view)
        controller.didMove(toParent: self)
        hosting = controller
        loadAttachments()
    }

    private func loadAttachments() {
        guard let items = extensionContext?.inputItems as? [NSExtensionItem] else {
            model.loading = false
            model.error = "Nothing was shared with Trove."
            return
        }
        let providers = items.flatMap { $0.attachments ?? [] }
        guard !providers.isEmpty else {
            model.loading = false
            model.error = "Nothing was shared with Trove."
            return
        }
        let group = DispatchGroup()
        let lock = NSLock()
        var staged: [SharedItem] = []
        for provider in providers {
            group.enter()
            let type = provider.registeredTypeIdentifiers.first(where: { UTType($0)?.conforms(to: .data) == true }) ?? UTType.data.identifier
            provider.loadFileRepresentation(forTypeIdentifier: type) { [weak self] url, _ in
                defer { group.leave() }
                guard let self, let url, let item = self.stage(url: url, provider: provider) else { return }
                lock.lock()
                staged.append(item)
                lock.unlock()
            }
        }
        group.notify(queue: .main) { [weak self] in
            guard let self else { return }
            let sorted = staged.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
            self.model.staged = sorted
            self.model.loading = false
            if sorted.isEmpty { self.model.error = "Trove could not read the shared item. Try sharing it as a file instead." }
        }
    }

    private func stagingDirectory() -> URL? {
        let staging = FileManager.default.temporaryDirectory.appendingPathComponent("trove-share-staging", isDirectory: true)
        try? FileManager.default.createDirectory(at: staging, withIntermediateDirectories: true)
        return staging
    }

    private func stage(url: URL, provider: NSItemProvider) -> SharedItem? {
        guard let inbox = stagingDirectory() else { return nil }
        let folder = inbox.appendingPathComponent(UUID().uuidString, isDirectory: true)
        let fm = FileManager.default
        do {
            try fm.createDirectory(at: folder, withIntermediateDirectories: true)
            var name = provider.suggestedName ?? url.lastPathComponent
            if !name.contains(".") && !url.pathExtension.isEmpty { name += "." + url.pathExtension }
            name = name.replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "\\", with: "_")
            if name.isEmpty || name == "." || name == ".." { name = "shared-file" }
            let destination = folder.appendingPathComponent(name)
            try fm.copyItem(at: url, to: destination)
            let size = (try? fm.attributesOfItem(atPath: destination.path)[.size] as? NSNumber)?.int64Value ?? 0
            foldersLock.lock()
            stagedFolders.append(folder)
            foldersLock.unlock()
            return SharedItem(name: name, size: size)
        } catch {
            try? fm.removeItem(at: folder)
            return nil
        }
    }

    private func vaultDirectory() -> URL? {
        FileManager.default
            .containerURL(forSecurityApplicationGroupIdentifier: troveAppGroup)?
            .appendingPathComponent("TroveVault", isDirectory: true)
    }

    private func currentStagedFiles() -> [URL] {
        foldersLock.lock()
        let folders = stagedFolders
        foldersLock.unlock()
        var files: [URL] = []
        for folder in folders {
            let contents = (try? FileManager.default.contentsOfDirectory(
                at: folder,
                includingPropertiesForKeys: nil,
                options: [.skipsHiddenFiles]
            )) ?? []
            files.append(contentsOf: contents)
        }
        return files
    }

    private func removeStagedFolders() {
        foldersLock.lock()
        let folders = stagedFolders
        stagedFolders.removeAll()
        foldersLock.unlock()
        for folder in folders { try? FileManager.default.removeItem(at: folder) }
    }

    private func primaryAction() {
        if model.savedLocally {
            complete()
            return
        }
        save()
    }

    private func complete() {
        extensionContext?.completeRequest(returningItems: nil, completionHandler: nil)
    }

    private func save() {
        guard !model.saving, !model.savedLocally else { return }
        guard let vaultDir = vaultDirectory(),
              FileManager.default.fileExists(atPath: vaultDir.appendingPathComponent("vault.json").path) else {
            model.error = "Open Trove and pair with your Hub once before saving shared files."
            return
        }
        let files = currentStagedFiles()
        guard !files.isEmpty else { return }
        let dataDir = vaultDir.path
        model.saving = true
        model.error = nil
        model.status = "Saving to your vault…"
        Task {
            // Let the button/footer update before the synchronous FFI import runs.
            try? await Task.sleep(nanoseconds: 60_000_000)
            do {
                let vault = try TroveVault.open(dataDir: dataDir)
                var importedHashes: [String] = []
                for file in files {
                    let summary = try vault.importFile(path: file.path, platform: "ios", options: nil)
                    importedHashes.append(summary.contentHash)
                }
                removeStagedFolders()
                try? await lanAnnounceFiles(dataDir: dataDir, files: importedHashes, port: 47821)
                if hubUrlForVault(dataDir: dataDir) != nil {
                    model.status = "Syncing to your Hub…"
                    do {
                        _ = try await syncVaultWithHub(dataDir: dataDir)
                    } catch {
                        model.saving = false
                        model.savedLocally = true
                        model.error = "Saved on this iPhone, but Hub sync failed. Open Trove to retry."
                        return
                    }
                    try? await lanAnnounceFiles(dataDir: dataDir, files: importedHashes, port: 47821)
                }
                model.saving = false
                model.status = "Saved and synced to your Hub."
                try? await Task.sleep(nanoseconds: 350_000_000)
                complete()
            } catch {
                model.saving = false
                model.error = error.localizedDescription
            }
        }
    }

    private func cancel() {
        if model.saving { return }
        removeStagedFolders()
        extensionContext?.cancelRequest(withError: NSError(domain: "com.trove.native.share", code: 1, userInfo: [NSLocalizedDescriptionKey: "Cancelled"]))
    }
}

struct ShareSheetView: View {
    @ObservedObject var model: ShareModel
    let onSave: () -> Void
    let onCancel: () -> Void

    private let ink = Color(red: 0.129, green: 0.110, blue: 0.086)
    private let ink2 = Color(red: 0.275, green: 0.243, blue: 0.204)
    private let muted = Color(red: 0.490, green: 0.447, blue: 0.392)
    private let paper = Color(red: 0.973, green: 0.949, blue: 0.906)
    private let card = Color(red: 1.0, green: 0.992, blue: 0.973)
    private let amber = Color(red: 0.898, green: 0.541, blue: 0.169)
    private let moss = Color(red: 0.243, green: 0.478, blue: 0.353)
    private let roseSoft = Color(red: 0.965, green: 0.894, blue: 0.890)

    var body: some View {
        ZStack(alignment: .bottom) {
            Color.black.opacity(0.45).ignoresSafeArea()
            VStack(alignment: .leading, spacing: 0) {
                Capsule().fill(Color(red: 0.776, green: 0.725, blue: 0.647)).frame(width: 36, height: 4)
                    .frame(maxWidth: .infinity).padding(.top, 9).padding(.bottom, 12)

                HStack(spacing: 10) {
                    ZStack {
                        RoundedRectangle(cornerRadius: 10, style: .continuous).fill(amber)
                        Image(systemName: "tray.and.arrow.down.fill").foregroundStyle(ink).font(.system(size: 16, weight: .semibold))
                    }.frame(width: 38, height: 38)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Save to Trove").font(.system(size: 20, weight: .bold)).foregroundStyle(ink)
                        Text(model.loading ? "Reading shared item…" : "\(model.staged.count) file\(model.staged.count == 1 ? "" : "s") from another app")
                            .font(.footnote).foregroundStyle(muted)
                    }
                }

                if !model.staged.isEmpty {
                    VStack(spacing: 6) {
                        ForEach(model.staged.prefix(4)) { item in
                            HStack(spacing: 10) {
                                Image(systemName: "doc").foregroundStyle(Color(red: 0.722, green: 0.392, blue: 0.071))
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(item.name).font(.subheadline.weight(.semibold)).foregroundStyle(ink).lineLimit(1)
                                    Text(formatSize(item.size)).font(.caption).foregroundStyle(muted)
                                }
                                Spacer()
                            }
                            .padding(10)
                            .background(paper)
                            .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                        }
                        if model.staged.count > 4 {
                            Text("+ \(model.staged.count - 4) more").font(.caption).foregroundStyle(muted).frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    .padding(.top, 14)
                }

                if let error = model.error {
                    Text(error).font(.footnote).foregroundStyle(Color(red: 0.557, green: 0.231, blue: 0.255))
                        .padding(10).frame(maxWidth: .infinity, alignment: .leading)
                        .background(roseSoft).clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                        .padding(.top, 12)
                }

                HStack(alignment: .top, spacing: 7) {
                    Image(systemName: model.status == "Saved and synced to your Hub." ? "checkmark.circle.fill" : "lock.fill")
                        .foregroundStyle(moss).font(.caption)
                    Text(model.status ?? "Saves to your Trove vault and syncs straight to your Hub — no cloud.")
                        .font(.caption).foregroundStyle(muted)
                }
                .padding(.top, 14)

                Button(action: onSave) {
                    HStack(spacing: 8) {
                        if model.saving { ProgressView().tint(ink) }
                        Text(buttonTitle).font(.system(size: 16, weight: .bold)).foregroundStyle(ink)
                    }
                    .frame(maxWidth: .infinity).frame(height: 50)
                    .background(amber).clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                }
                .disabled(buttonDisabled)
                .opacity(buttonDisabled ? 0.5 : 1)
                .padding(.top, 16)

                if !model.savedLocally {
                    Button(action: onCancel) {
                        Text("Cancel").font(.subheadline.weight(.semibold)).foregroundStyle(ink2)
                            .frame(maxWidth: .infinity).frame(height: 36)
                    }
                    .disabled(model.saving)
                    .padding(.top, 2)
                }
            }
            .padding(.horizontal, 18)
            .padding(.bottom, 18)
            .background(card)
            .clipShape(UnevenRoundedRectangle(topLeadingRadius: 28, topTrailingRadius: 28, style: .continuous))
        }
        .ignoresSafeArea(edges: .bottom)
    }

    private var buttonTitle: String {
        if model.savedLocally { return "Done" }
        if model.saving {
            if model.status == "Syncing to your Hub…" { return "Syncing to your Hub…" }
            return "Saving…"
        }
        return "Save to Trove"
    }

    private var buttonDisabled: Bool {
        if model.savedLocally { return false }
        return model.loading || model.saving || model.staged.isEmpty || model.error != nil
    }

    private func formatSize(_ bytes: Int64) -> String {
        let value = Double(bytes)
        if value >= 1_048_576 { return String(format: "%.1f MB", value / 1_048_576) }
        if value >= 1024 { return String(format: "%.0f KB", value / 1024) }
        return "\(bytes) B"
    }
}
