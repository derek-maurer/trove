import AppKit
import QuickLook
import SwiftUI
import UniformTypeIdentifiers

// MARK: - root

struct RootView: View {
    @EnvironmentObject private var vm: MacViewModel

    var body: some View {
        ZStack {
            TroveColor.paper.ignoresSafeArea()
            if vm.loading {
                LoadingView()
            } else if vm.needsOnboarding {
                MacOnboardingView()
            } else {
                MacMainView()
            }
        }
        .frame(minWidth: 960, minHeight: 620)
        .preferredColorScheme(.light)
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            vm.onForeground()
        }
    }
}

private struct LoadingView: View {
    var body: some View {
        VStack(spacing: 14) {
            Image("AppMark")
                .resizable()
                .frame(width: 64, height: 64)
                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
            Text("Trove").font(.system(size: 30, weight: .bold, design: .serif)).foregroundStyle(TroveColor.ink)
            ProgressView().tint(TroveColor.amber)
        }
    }
}

// MARK: - onboarding

struct MacOnboardingView: View {
    @EnvironmentObject private var vm: MacViewModel
    @State private var code = ""

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 12) {
                    Image("AppMark")
                        .resizable()
                        .frame(width: 50, height: 50)
                        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Trove").font(.system(size: 28, weight: .bold, design: .serif)).foregroundStyle(TroveColor.ink)
                        Text("Your files, close by.").font(.footnote).foregroundStyle(TroveColor.muted)
                    }
                }
                .padding(.bottom, 26)

                Text("Pair with your Hub or a nearby device")
                    .font(.system(size: 34, weight: .bold, design: .serif))
                    .foregroundStyle(TroveColor.ink)
                Text("Hub: open Devices → Create pairing code and paste it here. Nearby device (no Hub): paste its LAN pairing code. For a Hub code, approve “\(vm.deviceName)” on the Hub.")
                    .font(.subheadline)
                    .foregroundStyle(TroveColor.ink2)
                    .padding(.top, 8)

                VStack(alignment: .leading, spacing: 12) {
                    TextEditor(text: $code)
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundStyle(TroveColor.ink)
                        .scrollContentBackground(.hidden)
                        .padding(8)
                        .frame(height: 110)
                        .background(TroveColor.paper)
                        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(TroveColor.line, lineWidth: 1))
                        .autocorrectionDisabled()
                        .disabled(vm.pairing)

                    HStack {
                        Button("Paste from Clipboard") {
                            if let value = NSPasteboard.general.string(forType: .string) {
                                code = value
                                vm.clearPairingError()
                            }
                        }
                        .disabled(vm.pairing)
                        Spacer()
                        if vm.pairing {
                            HStack(spacing: 6) {
                                ProgressView().controlSize(.small)
                                Text("Waiting for approval…").font(.footnote).foregroundStyle(TroveColor.muted)
                            }
                        }
                    }

                    if let error = vm.pairingError {
                        Text(error)
                            .font(.footnote)
                            .foregroundStyle(Color(hex: 0x8E3B41))
                            .padding(10)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(TroveColor.roseSoft)
                            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                    }

                    Button {
                        vm.pair(code: code)
                    } label: {
                        Text(vm.pairing ? "Pairing…" : "Pair with Hub or nearby device")
                            .fontWeight(.bold)
                            .frame(maxWidth: .infinity)
                            .frame(height: 44)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(TroveColor.amber)
                    .foregroundStyle(TroveColor.ink)
                    .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                    .disabled(vm.pairing || code.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)

                    if vm.pairing {
                        if let safety = vm.pairingSafetyCode {
                            Text("Safety code: \(safety) — confirm it matches the code on the other device, then approve there.")
                                .font(.footnote)
                                .foregroundStyle(TroveColor.ink2)
                        } else {
                            Text("For a Hub code, approve “\(vm.deviceName)” in the Hub's Devices page.")
                                .font(.footnote)
                                .foregroundStyle(TroveColor.muted)
                        }
                    }
                }
                .padding(16)
                .background(TroveColor.card)
                .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
                .shadow(color: .black.opacity(0.08), radius: 14, y: 6)
                .padding(.top, 18)

                HStack(alignment: .top, spacing: 8) {
                    Image(systemName: "lock.fill").foregroundStyle(TroveColor.moss).font(.footnote)
                    Text("Sync is end-to-end encrypted with Noise over HTTPS/WSS. There is no Trove cloud.")
                        .font(.footnote)
                        .foregroundStyle(TroveColor.muted)
                }
                .padding(.top, 16)

                Button("Use Trove without a Hub") { vm.useWithoutHub() }
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(TroveColor.ink2)
                    .buttonStyle(.plain)
                    .padding(.top, 12)
                    .disabled(vm.pairing)
            }
            .padding(.horizontal, 40)
            .padding(.vertical, 32)
            .frame(maxWidth: 620, alignment: .leading)
        }
        .background(TroveColor.paper)
    }
}

// MARK: - main window

struct MacMainView: View {
    @EnvironmentObject private var vm: MacViewModel
    @State private var quickLookURL: URL?

    var body: some View {
        HStack(spacing: 0) {
            SidebarView()
                .frame(width: 228)
            Rectangle().fill(TroveColor.line.opacity(0.75)).frame(width: 1)
            Group {
                if vm.sidebar == .hub {
                    HubPane()
                } else {
                    LibraryContent(quickLookURL: $quickLookURL)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(TroveColor.paper)
            Rectangle().fill(TroveColor.line.opacity(0.75)).frame(width: 1)
            InspectorView(quickLookURL: $quickLookURL)
                .frame(width: 322)
                .background(TroveColor.card)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(TroveColor.paper)
        .preferredColorScheme(.light)
        .dropDestination(for: URL.self) { urls, _ in
            vm.importURLs(urls)
            return true
        } isTargeted: { targeted in
            vm.importTargeted = targeted
        }
        .overlay {
            if vm.importTargeted {
                DropOverlay()
            }
        }
        .overlay(alignment: .bottomTrailing) {
            if let banner = vm.banner {
                Text(banner)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(Color(hex: 0xFBF0DE))
                    .padding(.horizontal, 14)
                    .padding(.vertical, 9)
                    .background(TroveColor.ink.opacity(0.92))
                    .clipShape(Capsule())
                    .padding(18)
                    .transition(.opacity)
            }
        }
        .overlay(alignment: .top) {
            if vm.revoked {
                HStack(spacing: 8) {
                    Image(systemName: "exclamationmark.triangle.fill")
                    Text("This Mac was removed from your Hub. Re-pair to sync again.")
                        .font(.footnote.weight(.semibold))
                    Button("Re-pair") {
                        vm.sidebar = .hub
                    }
                    .font(.footnote.weight(.bold))
                }
                .foregroundStyle(Color(hex: 0x8E3B41))
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .background(TroveColor.roseSoft)
                .clipShape(Capsule())
                .padding(.top, 8)
            }
        }
        .quickLookPreview($quickLookURL)
    }
}

private struct DropOverlay: View {
    var body: some View {
        ZStack {
            TroveColor.amberWash.opacity(0.94)
            VStack(spacing: 10) {
                Image(systemName: "tray.and.arrow.down.fill")
                    .font(.system(size: 36))
                    .foregroundStyle(TroveColor.amberDeep)
                Text("Drop files to add them to Trove")
                    .font(.headline)
                    .foregroundStyle(TroveColor.ink)
            }
        }
        .overlay(
            RoundedRectangle(cornerRadius: 18, style: .continuous)
                .strokeBorder(TroveColor.amber, style: StrokeStyle(lineWidth: 3, dash: [10]))
                .padding(16)
        )
        .allowsHitTesting(false)
    }
}

// MARK: - sidebar

private let sidebarBackground = Color(hex: 0xF2EBDD)

struct SidebarView: View {
    @EnvironmentObject private var vm: MacViewModel

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    section("Library") {
                        SidebarRow(title: "All Files", symbol: "tray.full", count: vm.activeFiles.count, selected: vm.sidebar == .all) { vm.sidebar = .all }
                        SidebarRow(title: "Recents", symbol: "clock", count: min(vm.activeFiles.count, 12), selected: vm.sidebar == .recents) { vm.sidebar = .recents }
                        SidebarRow(title: "Starred", symbol: "star", count: vm.activeFiles.filter { $0.starred }.count, selected: vm.sidebar == .starred) { vm.sidebar = .starred }
                        SidebarRow(title: "Trash", symbol: "trash", count: vm.trashedFiles.count, selected: vm.sidebar == .trash) { vm.sidebar = .trash }
                    }
                    section("Smart Collections") {
                        ForEach(allMacCategories, id: \.title) { category in
                            SidebarRow(
                                title: category.title,
                                symbol: category.symbol,
                                count: vm.categoryCount(category),
                                selected: vm.sidebar == .category(category)
                            ) { vm.sidebar = .category(category) }
                        }
                    }
                    if !vm.allTags.isEmpty {
                        section("Tags") {
                            ForEach(vm.allTags, id: \.name) { tag in
                                SidebarRow(
                                    title: tag.name,
                                    symbol: "tag",
                                    count: tag.count,
                                    selected: vm.sidebar == .tag(tag.name)
                                ) { vm.sidebar = .tag(tag.name) }
                            }
                        }
                    }
                    section("Devices") {
                        ForEach(vm.trustedDevices, id: \.deviceId) { device in
                            HStack(spacing: 9) {
                                Image(systemName: deviceSymbol(device.platform))
                                    .font(.system(size: 13, weight: .medium))
                                    .foregroundStyle(TroveColor.ink2)
                                    .frame(width: 18)
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(device.isSelf ? "\(device.name) (This Mac)" : device.name)
                                        .font(.system(size: 12.5, weight: .semibold))
                                        .foregroundStyle(TroveColor.ink)
                                        .lineLimit(1)
                                    Text(device.isSelf ? "This Mac" : platformLabel(device.platform))
                                        .font(.system(size: 10))
                                        .foregroundStyle(TroveColor.muted)
                                }
                                Spacer(minLength: 4)
                                Circle()
                                    .fill(device.isSelf ? TroveColor.moss : TroveColor.muted.opacity(0.35))
                                    .frame(width: 6, height: 6)
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 4)
                        }
                        Button {
                            vm.sidebar = .hub
                        } label: {
                            HStack(spacing: 8) {
                                Image(systemName: "arrow.triangle.2.circlepath")
                                    .font(.system(size: 12, weight: .semibold))
                                Text(vm.hubUrl == nil ? "Pair with Hub…" : "Hub & Sync…")
                                    .font(.system(size: 12, weight: .semibold))
                                Spacer()
                            }
                            .foregroundStyle(vm.sidebar == .hub ? TroveColor.amber : TroveColor.amberDeep)
                            .padding(.horizontal, 10)
                            .frame(height: 30)
                            .background(
                                RoundedRectangle(cornerRadius: 9, style: .continuous)
                                    .fill(vm.sidebar == .hub ? TroveColor.ink : Color.clear)
                            )
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 12)
                .padding(.top, 14)
                .padding(.bottom, 12)
            }
            SidebarFooter()
        }
        .background(sidebarBackground)
    }

    private func section<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(title.uppercased())
                .font(.system(size: 10, weight: .bold))
                .tracking(1.1)
                .foregroundStyle(TroveColor.muted)
                .padding(.horizontal, 10)
                .padding(.bottom, 3)
            content()
        }
    }
}

private struct SidebarRow: View {
    let title: String
    let symbol: String
    let count: Int?
    let selected: Bool
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 9) {
                Image(systemName: symbol)
                    .font(.system(size: 13, weight: .medium))
                    .frame(width: 18)
                Text(title)
                    .font(.system(size: 13, weight: selected ? .semibold : .medium))
                    .lineLimit(1)
                Spacer(minLength: 4)
                if let count {
                    Text("\(count)")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(selected ? Color(hex: 0xFBF0DE).opacity(0.72) : TroveColor.muted)
                }
            }
            .foregroundStyle(selected ? Color(hex: 0xFBF0DE) : TroveColor.ink2)
            .padding(.horizontal, 10)
            .frame(height: 30)
            .background(
                RoundedRectangle(cornerRadius: 9, style: .continuous)
                    .fill(selected ? TroveColor.ink : (hovering ? TroveColor.card.opacity(0.8) : Color.clear))
            )
            .contentShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
    }
}

private struct SidebarFooter: View {
    @EnvironmentObject private var vm: MacViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Circle()
                    .fill(vm.hubUrl == nil && !vm.hasTrustedPeers ? TroveColor.muted.opacity(0.5) : TroveColor.moss)
                    .frame(width: 7, height: 7)
                Text(sidebarStatus)
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(TroveColor.ink2)
            }
            Text(vm.syncing ? "Syncing with your Hub…" : (vm.syncMessage ?? "All metadata on this Mac"))
                .font(.system(size: 10.5))
                .foregroundStyle(TroveColor.muted)
                .lineLimit(2)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(11)
        .background(TroveColor.card)
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(TroveColor.line.opacity(0.8), lineWidth: 1))
        .padding(10)
    }

    private var sidebarStatus: String {
        if vm.hubUrl != nil { return "\(vm.trustedDevices.count) devices paired" }
        let peers = vm.trustedDevices.filter { !$0.isSelf }.count
        return peers > 0 ? "Local network · \(peers) device\(peers == 1 ? "" : "s")" : "Local only"
    }
}

struct MacSyncPill: View {
    @EnvironmentObject private var vm: MacViewModel

    private var isLocalOnly: Bool { vm.hubUrl == nil && !vm.hasTrustedPeers }

    private var label: String {
        if vm.syncing { return "Syncing…" }
        if isLocalOnly { return "Local only" }
        if vm.hubUrl == nil && vm.syncError == nil { return "LAN" }
        if vm.syncError != nil { return "Sync issue" }
        return "Synced"
    }

    private var background: Color {
        if vm.syncing { return TroveColor.amberSoft }
        if isLocalOnly { return TroveColor.paper2 }
        if vm.syncError != nil { return TroveColor.roseSoft }
        return TroveColor.mossSoft
    }

    private var foreground: Color {
        if vm.syncing { return TroveColor.amberDeep }
        if isLocalOnly { return TroveColor.muted }
        if vm.syncError != nil { return Color(hex: 0x8E3B41) }
        return Color(hex: 0x2C5D43)
    }

    var body: some View {
        Button {
            vm.syncNow()
        } label: {
            HStack(spacing: 5) {
                if vm.syncing {
                    ProgressView().controlSize(.mini).tint(foreground)
                } else {
                    Image(systemName: vm.hubUrl == nil ? (vm.hasTrustedPeers ? "wifi" : "icloud.slash") : "arrow.triangle.2.circlepath")
                        .font(.system(size: 11, weight: .semibold))
                }
                Text(label).font(.system(size: 11.5, weight: .semibold))
            }
            .foregroundStyle(foreground)
            .padding(.horizontal, 11)
            .frame(height: 30)
            .background(background)
            .clipShape(Capsule())
        }
        .buttonStyle(.plain)
        .help(vm.hubUrl == nil ? "Sync with nearby devices over LAN" : "Sync with your Hub")
    }
}

// MARK: - library content

struct LibraryContent: View {
    @EnvironmentObject private var vm: MacViewModel
    @Binding var quickLookURL: URL?

    private let columns = [GridItem(.adaptive(minimum: 160, maximum: 230), spacing: 14)]

    private var title: String {
        switch vm.sidebar {
        case .all: return "All Files"
        case .recents: return "Recents"
        case .starred: return "Starred"
        case .trash: return "Trash"
        case .category(let category): return category.title
        case .tag(let tag): return "#\(tag)"
        case .hub: return "Hub & Sync"
        }
    }

    private var subtitle: String {
        let files = vm.visibleFiles
        let localCount = files.filter { $0.localAvailable }.count
        let totalBytes = files.reduce(UInt64(0)) { $0 + $1.size }
        if files.isEmpty { return "Nothing here yet" }
        return "\(files.count) file\(files.count == 1 ? "" : "s") · \(localCount) on this Mac · \(formatBytes(totalBytes))"
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                HStack(alignment: .center, spacing: 10) {
                    VStack(alignment: .leading, spacing: 3) {
                        Text(title)
                            .font(.system(size: 26, weight: .bold, design: .serif))
                            .foregroundStyle(TroveColor.ink)
                        Text(subtitle)
                            .font(.footnote)
                            .foregroundStyle(TroveColor.muted)
                    }
                    Spacer(minLength: 4)
                    MacSyncPill()
                    Button {
                        vm.importClipboardText()
                    } label: {
                        Image(systemName: "link.badge.plus")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(TroveColor.ink)
                            .frame(width: 32, height: 32)
                            .background(TroveColor.paper)
                            .clipShape(Circle())
                            .overlay(Circle().stroke(TroveColor.line, lineWidth: 1))
                    }
                    .buttonStyle(.plain)
                    .help("Save clipboard text or link into Trove")
                    Button {
                        vm.importViaPanel()
                    } label: {
                        Image(systemName: "plus")
                            .font(.system(size: 14, weight: .bold))
                            .foregroundStyle(TroveColor.ink)
                            .frame(width: 32, height: 32)
                            .background(TroveColor.amber)
                            .clipShape(Circle())
                    }
                    .buttonStyle(.plain)
                    .help("Import files into Trove")
                }
                .padding(.top, 4)

                HStack(spacing: 8) {
                    Image(systemName: "magnifyingglass")
                        .foregroundStyle(TroveColor.muted)
                    TextField("Search files and tags", text: $vm.query)
                        .textFieldStyle(.plain)
                        .font(.subheadline)
                        .foregroundStyle(TroveColor.ink)
                }
                .padding(.horizontal, 12)
                .frame(height: 38)
                .background(TroveColor.card)
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(TroveColor.line, lineWidth: 1))

                if vm.visibleFiles.isEmpty {
                    emptyState
                } else {
                    LazyVGrid(columns: columns, spacing: 14) {
                        ForEach(vm.visibleFiles, id: \.contentHash) { file in
                            FileGridCard(file: file, selected: vm.selectedFile?.contentHash == file.contentHash)
                                .troveFileDrag(enabled: file.localAvailable && !file.trashed) {
                                    vm.shareURL(for: file)
                                }
                                .onTapGesture { vm.select(file) }
                                .contextMenu {
                                    if let link = vm.linkURL(for: file) {
                                        Button("Open Link in Browser") { NSWorkspace.shared.open(link) }
                                    }
                                    Button(file.starred ? "Unstar" : "Star") { vm.toggleStar(file) }
                                    if file.localAvailable {
                                        Button("Quick Look") {
                                            if let url = vm.shareURL(for: file) { quickLookURL = url }
                                        }
                                        Button("Export…") { vm.exportWithPanel(file) }
                                    }
                                    if file.trashed {
                                        Button("Restore") { vm.restoreFile(file) }
                                    } else {
                                        Divider()
                                        Button("Move to Trash", role: .destructive) { vm.trashFile(file) }
                                    }
                                }
                        }
                    }
                    .padding(.top, 2)
                }
            }
            .padding(.horizontal, 22)
            .padding(.vertical, 16)
        }
    }

    private var emptyState: some View {
        VStack(spacing: 12) {
            Image(systemName: "folder")
                .font(.system(size: 30))
                .foregroundStyle(TroveColor.muted)
                .frame(width: 64, height: 64)
                .background(TroveColor.paper2)
                .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
            Text(vm.activeFiles.isEmpty ? "Your trove is ready" : "Nothing matches")
                .font(.title3.weight(.semibold))
                .foregroundStyle(TroveColor.ink)
            Text(vm.activeFiles.isEmpty
                 ? (vm.hubUrl == nil ? "Drop files here or choose Import to add them to Trove." : "Tap Sync now to pull files from your Hub, or drop a file here.")
                 : "Try a different search or clear the filters.")
                .font(.footnote)
                .foregroundStyle(TroveColor.muted)
                .multilineTextAlignment(.center)
            HStack(spacing: 10) {
                Button {
                    vm.importViaPanel()
                } label: {
                    Label("Import files…", systemImage: "plus")
                }
                if vm.activeFiles.isEmpty && vm.hubUrl != nil {
                    Button {
                        vm.syncNow()
                    } label: {
                        Label(vm.syncing ? "Syncing…" : "Sync now", systemImage: "arrow.triangle.2.circlepath")
                    }
                    .disabled(vm.syncing)
                }
            }
            .padding(.top, 2)
        }
        .frame(maxWidth: .infinity)
        .padding(.top, 60)
    }
}

struct FileThumb: View {
    @EnvironmentObject private var vm: MacViewModel
    let file: FileSummary
    @State private var image: NSImage?

    var body: some View {
        ZStack {
            if let image {
                Image(nsImage: image)
                    .resizable()
                    .scaledToFill()
            } else {
                categoryGradient(file.category)
                Image(systemName: file.category.symbol)
                    .font(.system(size: 26, weight: .medium))
                    .foregroundStyle(categoryInk(file.category))
            }
        }
        .task(id: "\(file.contentHash):\(file.localAvailable)") {
            image = vm.preview(for: file)
        }
    }
}

struct FileGridCard: View {
    @EnvironmentObject private var vm: MacViewModel
    let file: FileSummary
    let selected: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ZStack(alignment: .topLeading) {
                FileThumb(file: file)
                    .frame(maxWidth: .infinity)
                    .aspectRatio(1.35, contentMode: .fit)
                    .clipped()

                Text(file.category.title)
                    .font(.system(size: 9, weight: .bold))
                    .foregroundStyle(categoryInk(file.category))
                    .padding(.horizontal, 6)
                    .padding(.vertical, 3)
                    .background(categoryBadge(file.category))
                    .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                    .padding(7)

                VStack {
                    HStack {
                        Spacer()
                        if !file.localAvailable {
                            Text("On Hub")
                                .font(.system(size: 9, weight: .semibold))
                                .foregroundStyle(Color(hex: 0xFBF0DE))
                                .padding(.horizontal, 6)
                                .padding(.vertical, 3)
                                .background(TroveColor.ink.opacity(0.82))
                                .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                                .padding(7)
                        }
                    }
                    Spacer()
                    HStack {
                        Spacer()
                        if file.starred {
                            Image(systemName: "star.fill")
                                .font(.system(size: 10))
                                .foregroundStyle(Color(hex: 0xF8D28F))
                                .padding(6)
                                .background(TroveColor.ink.opacity(0.8))
                                .clipShape(Circle())
                                .padding(7)
                        }
                    }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))

            Text(file.name)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(TroveColor.ink)
                .lineLimit(1)
                .padding(.top, 8)
                .padding(.horizontal, 3)
            Text("\(formatBytes(file.size)) · \(file.localAvailable ? "On this Mac" : "On Hub")")
                .font(.system(size: 10))
                .foregroundStyle(TroveColor.muted)
                .lineLimit(1)
                .padding(.top, 2)
                .padding(.horizontal, 3)
            HStack(spacing: 4) {
                ForEach(file.tags.prefix(2), id: \.self) { TagPill(text: $0) }
            }
            .padding(.top, 6)
            .padding(.horizontal, 3)
            .padding(.bottom, 4)
        }
        .padding(7)
        .background(TroveColor.card)
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .stroke(selected ? TroveColor.amber : TroveColor.line.opacity(0.65), lineWidth: selected ? 2 : 1)
        )
        .shadow(color: .black.opacity(0.05), radius: 7, y: 2)
        .contentShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
    }
}

// MARK: - inspector

struct InspectorView: View {
    @EnvironmentObject private var vm: MacViewModel
    @Binding var quickLookURL: URL?
    @State private var shareURL: URL?
    @State private var showDetails = false
    @State private var showRename = false
    @State private var renameText = ""

    var body: some View {
        Group {
            if let file = vm.selectedFile {
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        preview(for: file)
                            .frame(maxWidth: .infinity)
                            .background(TroveColor.paper)
                            .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))

                        HStack(alignment: .firstTextBaseline, spacing: 8) {
                            Text(file.name)
                                .font(.title3.weight(.bold))
                                .foregroundStyle(TroveColor.ink)
                                .textSelection(.enabled)
                            Spacer(minLength: 4)
                            Button {
                                renameText = file.name
                                showRename = true
                            } label: {
                                Image(systemName: "pencil")
                                    .font(.footnote.weight(.semibold))
                                    .foregroundStyle(TroveColor.ink2)
                                    .frame(width: 26, height: 26)
                                    .background(TroveColor.paper)
                                    .clipShape(Circle())
                            }
                            .buttonStyle(.plain)
                            .help("Rename file")
                        }
                        .padding(.top, 12)
                        Text("\(formatBytes(file.size)) · \(file.mime) · \(file.localAvailable ? "on this Mac" : "on the Hub")")
                            .font(.footnote)
                            .foregroundStyle(TroveColor.muted)
                            .padding(.top, 3)

                        if !file.tags.isEmpty {
                            ScrollView(.horizontal, showsIndicators: false) {
                                HStack(spacing: 5) {
                                    ForEach(file.tags, id: \.self) { TagPill(text: $0) }
                                }
                            }
                            .padding(.top, 8)
                        }

                        HStack(spacing: 8) {
                            Menu {
                                Button {
                                    vm.setCategory(file, category: nil)
                                } label: {
                                    Label("Auto (\(file.autoCategory.title))", systemImage: file.manualCategory == nil ? "checkmark" : "wand.and.stars")
                                }
                                Divider()
                                ForEach(allMacCategories, id: \.title) { cat in
                                    Button {
                                        vm.setCategory(file, category: cat)
                                    } label: {
                                        Label(cat.title, systemImage: file.category == cat ? "checkmark" : cat.symbol)
                                    }
                                }
                            } label: {
                                Label("Category: \(file.category.title)", systemImage: "folder")
                                    .font(.footnote.weight(.semibold))
                                    .foregroundStyle(TroveColor.ink)
                            }
                            .menuStyle(.borderlessButton)
                            .fixedSize()
                            if file.manualCategory != nil {
                                Button("Auto") { vm.setCategory(file, category: nil) }
                                    .buttonStyle(.plain)
                                    .font(.footnote.weight(.semibold))
                                    .foregroundStyle(TroveColor.muted)
                            }
                        }
                        .padding(.top, 10)

                        Group {
                            if let shareURL {
                                ShareLink(item: shareURL) {
                                    Label("Share / Open in…", systemImage: "square.and.arrow.up")
                                        .font(.subheadline.weight(.bold))
                                        .frame(maxWidth: .infinity)
                                        .frame(height: 36)
                                }
                                .buttonStyle(.borderedProminent)
                                .tint(TroveColor.amber)
                                .foregroundStyle(TroveColor.ink)
                                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                            } else {
                                Label(
                                    file.localAvailable ? "Preparing file…" : "Sync to this Mac to share",
                                    systemImage: "square.and.arrow.up"
                                )
                                .font(.footnote.weight(.semibold))
                                .foregroundStyle(TroveColor.muted)
                                .frame(maxWidth: .infinity)
                                .frame(height: 36)
                                .background(TroveColor.paper)
                                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                            }
                        }
                        .padding(.top, 12)

                        HStack(spacing: 8) {
                            Button {
                                if let url = vm.shareURL(for: file) { quickLookURL = url }
                            } label: {
                                Label("Quick Look", systemImage: "eye")
                                    .frame(maxWidth: .infinity)
                            }
                            .disabled(!file.localAvailable)

                            Button {
                                vm.exportWithPanel(file)
                            } label: {
                                Label("Export…", systemImage: "square.and.arrow.down")
                                    .frame(maxWidth: .infinity)
                            }
                            .disabled(!file.localAvailable)
                        }
                        .padding(.top, 8)

                        HStack(spacing: 8) {
                            Button {
                                vm.toggleStar(file)
                            } label: {
                                Label(file.starred ? "Unstar" : "Star", systemImage: "star")
                                    .frame(maxWidth: .infinity)
                            }

                            if file.trashed {
                                Button {
                                    vm.restoreFile(file)
                                } label: {
                                    Label("Restore", systemImage: "arrow.uturn.backward")
                                        .frame(maxWidth: .infinity)
                                }
                                .buttonStyle(.borderedProminent)
                                .tint(TroveColor.moss)
                            } else {
                                Button(role: .destructive) {
                                    vm.trashFile(file)
                                } label: {
                                    Label("Move to Trash", systemImage: "trash")
                                        .frame(maxWidth: .infinity)
                                }
                                .buttonStyle(.borderedProminent)
                                .tint(TroveColor.ink)
                            }
                        }
                        .padding(.top, 8)

                        HStack(spacing: 8) {
                            Button {
                                vm.togglePin(file)
                            } label: {
                                Label(file.preference == .pin ? "Unpin" : "Keep on device", systemImage: "pin")
                                    .font(.footnote.weight(.semibold))
                                    .frame(maxWidth: .infinity)
                            }
                            .tint(file.preference == .pin ? TroveColor.amberDeep : TroveColor.ink)

                            Button {
                                vm.toggleNeverAuto(file)
                            } label: {
                                Label(file.preference == .neverAuto ? "Auto-fetch on" : "No auto-fetch", systemImage: "icloud.and.arrow.down")
                                    .font(.footnote.weight(.semibold))
                                    .frame(maxWidth: .infinity)
                            }
                            .tint(file.preference == .neverAuto ? TroveColor.amberDeep : TroveColor.ink)
                        }
                        .padding(.top, 8)

                        DisclosureGroup(isExpanded: $showDetails) {
                            VStack(spacing: 8) {
                                detailRow("Category", file.category.title)
                                detailRow("Auto category", file.autoCategory.title)
                                detailRow("Availability", file.localAvailable ? "On this Mac" : "On Hub only")
                                detailRow("Sync preference", preferenceLabel(file.preference))
                                detailRow("Auto tags", file.autoTags.isEmpty ? "—" : file.autoTags.joined(separator: ", "))
                                detailRow("Origin", "\(platformLabel(file.originPlatform)) · \(String(file.originDevice.prefix(10)))…")
                                detailRow("Added", relativeAge(millis: file.addedAt))
                                detailRow("Fingerprint", String(file.contentHash.prefix(16)) + "…")
                            }
                            .padding(.top, 8)
                        } label: {
                            Text("Details")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(TroveColor.ink2)
                        }
                        .tint(TroveColor.ink2)
                        .padding(12)
                        .background(TroveColor.paper)
                        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                        .padding(.top, 14)

                        if file.localAvailable {
                            Button {
                                vm.removeLocalCopy(file)
                            } label: {
                                Label("Remove local copy", systemImage: "trash.slash")
                                    .font(.footnote.weight(.semibold))
                                    .foregroundStyle(Color(hex: 0x8E3B41))
                            }
                            .buttonStyle(.plain)
                            .padding(.top, 10)
                        }
                        Spacer().frame(height: 18)
                    }
                    .padding(18)
                }
                .task(id: file.contentHash) {
                    shareURL = vm.shareURL(for: file)
                }
                .alert("Rename file", isPresented: $showRename) {
                    TextField("File name", text: $renameText)
                    Button("Rename") { vm.renameFile(file, name: renameText) }
                    Button("Cancel", role: .cancel) {}
                }
            } else {
                VStack(spacing: 12) {
                    Image(systemName: "photo.on.rectangle.angled")
                        .font(.system(size: 28, weight: .medium))
                        .foregroundStyle(TroveColor.muted)
                        .frame(width: 64, height: 64)
                        .background(TroveColor.paper)
                        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 18, style: .continuous).stroke(TroveColor.line.opacity(0.8), lineWidth: 1))
                    Text("Select a file to preview it")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(TroveColor.ink)
                    Text("Drag files into the window or the menu bar popover to add them.")
                        .font(.footnote)
                        .foregroundStyle(TroveColor.muted)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 32)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(TroveColor.card)
            }
        }
        .background(TroveColor.card)
    }

    @ViewBuilder
    private func preview(for file: FileSummary) -> some View {
        if let image = vm.preview(for: file) {
            Image(nsImage: image)
                .resizable()
                .scaledToFit()
                .frame(maxHeight: 300)
        } else if let text = vm.textPreview(for: file) {
            if let link = vm.linkURL(for: file),
               file.tags.contains("link") || file.autoTags.contains("link") || looksLikeLinkNote(text) {
                linkPreview(link: link, file: file)
            } else {
                ScrollView {
                    Group {
                        if file.name.lowercased().hasSuffix(".md"), let attributed = markdownWithLinks(text) {
                            Text(attributed)
                        } else {
                            Text(linkedText(text))
                        }
                    }
                    .font(.system(size: 12))
                    .foregroundStyle(TroveColor.ink)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(14)
                }
                .frame(height: 220)
                .background(TroveColor.paper)
                .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            }
        } else {
            ZStack {
                categoryGradient(file.category)
                VStack(spacing: 8) {
                    Image(systemName: file.category.symbol)
                        .font(.system(size: 46, weight: .medium))
                        .foregroundStyle(categoryInk(file.category))
                    Text(extensionLabel(for: file))
                        .font(.caption.weight(.bold))
                        .foregroundStyle(categoryInk(file.category))
                        .padding(.horizontal, 9)
                        .padding(.vertical, 3)
                        .background(categoryBadge(file.category))
                        .clipShape(Capsule())
                }
            }
            .frame(height: 180)
        }
    }

    private func extensionLabel(for file: FileSummary) -> String {
        let ext = (file.name as NSString).pathExtension
        if !ext.isEmpty && ext.count <= 6 { return ext.uppercased() }
        return file.category.title.uppercased()
    }

    /// Link notes (shared links) get a dedicated preview card with a clickable
    /// URL and an "Open in Browser" button.
    @ViewBuilder
    private func linkPreview(link: URL, file: FileSummary) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .top, spacing: 12) {
                ZStack {
                    RoundedRectangle(cornerRadius: 10, style: .continuous).fill(TroveColor.amberSoft)
                    Image(systemName: "link")
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundStyle(TroveColor.amberDeep)
                }
                .frame(width: 38, height: 38)
                VStack(alignment: .leading, spacing: 4) {
                    Text(linkTitle(for: file))
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(TroveColor.ink)
                        .lineLimit(2)
                    Link(link.absoluteString, destination: link)
                        .font(.footnote)
                        .foregroundStyle(TroveColor.amberDeep)
                        .lineLimit(2)
                        .help("Open in your default browser")
                }
                Spacer(minLength: 0)
            }
            Button {
                NSWorkspace.shared.open(link)
            } label: {
                Label("Open in Browser", systemImage: "arrow.up.right.square")
                    .font(.footnote.weight(.semibold))
                    .frame(maxWidth: .infinity)
                    .frame(height: 34)
            }
            .buttonStyle(.borderedProminent)
            .tint(TroveColor.amber)
            .foregroundStyle(TroveColor.ink)
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(TroveColor.paper)
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .stroke(TroveColor.line.opacity(0.8), lineWidth: 1)
        )
    }

    private func linkTitle(for file: FileSummary) -> String {
        let base = (file.name as NSString).deletingPathExtension
        return base.isEmpty ? file.name : base
    }

    /// True when the note is effectively just a link (optionally with a
    /// Markdown heading/title line), as produced by shared links.
    private func looksLikeLinkNote(_ text: String) -> Bool {
        let lines = text
            .split(whereSeparator: \.isNewline)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty && !$0.hasPrefix("#") }
        return lines.count == 1 && MacRepository.firstLink(in: lines[0]) != nil
    }

    /// Markdown parsing normally leaves bare URLs non-clickable; wrap them in
    /// autolinks first so link notes open in the default browser when clicked.
    private func markdownWithLinks(_ text: String) -> AttributedString? {
        let linkified = text.replacingOccurrences(
            of: #"(?<![<(\[])(https?://[^\s<>()]+)"#,
            with: "<$1>",
            options: [.regularExpression, .caseInsensitive]
        )
        return try? AttributedString(markdown: linkified)
    }

    /// Plain notes: make any URLs inside the text tappable links.
    private func linkedText(_ text: String) -> AttributedString {
        var attributed = AttributedString(text)
        guard let detector = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue) else {
            return attributed
        }
        let ns = text as NSString
        for match in detector.matches(in: text, options: [], range: NSRange(location: 0, length: ns.length)) {
            guard let url = match.url,
                  let range = Range(match.range, in: text),
                  let attributedRange = Range(range, in: attributed) else { continue }
            attributed[attributedRange].link = url
        }
        return attributed
    }

    private func detailRow(_ label: String, _ value: String) -> some View {
        HStack(alignment: .top) {
            Text(label)
                .font(.footnote)
                .foregroundStyle(TroveColor.muted)
                .frame(width: 96, alignment: .leading)
            Text(value)
                .font(.footnote.weight(.semibold))
                .foregroundStyle(TroveColor.ink2)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func preferenceLabel(_ preference: FilePreference) -> String {
        switch preference {
        case .pin: return "Pinned to this Mac"
        case .neverAuto: return "Never auto-fetch"
        default: return "Follows device policy"
        }
    }
}

// MARK: - hub & sync pane

struct HubPane: View {
    @EnvironmentObject private var vm: MacViewModel
    @State private var showRepairDialog = false
    @State private var lanAddress = ""
    @State private var lanDeviceId = ""
    @State private var adoptCode = ""

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                VStack(alignment: .leading, spacing: 3) {
                    Text("Hub & Sync")
                        .font(.system(size: 26, weight: .bold, design: .serif))
                        .foregroundStyle(TroveColor.ink)
                    Text("Your Hub is a trusted peer with its own keys and storage.")
                        .font(.footnote)
                        .foregroundStyle(TroveColor.muted)
                }
                .padding(.top, 6)

                card {
                    Text("HUB CONNECTION")
                        .font(.system(size: 10, weight: .semibold))
                        .tracking(1)
                        .foregroundStyle(TroveColor.amberDeep)
                    if let hub = vm.hubUrl {
                        Text(hub)
                            .font(.headline)
                            .foregroundStyle(TroveColor.ink)
                            .textSelection(.enabled)
                        HStack(spacing: 8) {
                            Text(vm.syncing ? "Syncing" : "Paired")
                                .font(.system(size: 10, weight: .semibold))
                                .foregroundStyle(Color(hex: 0x2C5D43))
                                .padding(.horizontal, 8)
                                .padding(.vertical, 3)
                                .background(TroveColor.mossSoft)
                                .clipShape(Capsule())
                            Text(vm.syncMessage ?? "Not synced yet")
                                .font(.footnote)
                                .foregroundStyle(TroveColor.muted)
                        }
                    } else {
                        Text("Not paired")
                            .font(.headline)
                            .foregroundStyle(TroveColor.ink)
                        let peers = vm.devices.filter { !$0.isSelf && !$0.revoked }
                        Text(peers.isEmpty
                             ? "This vault lives only on this Mac."
                             : "Local network vault — \(peers.count) trusted device\(peers.count == 1 ? "" : "s") over LAN, no Hub.")
                            .font(.footnote)
                            .foregroundStyle(TroveColor.muted)
                    }
                    if let error = vm.syncError {
                        Text("Last sync failed: \(error)")
                            .font(.footnote)
                            .foregroundStyle(Color(hex: 0x8E3B41))
                            .padding(10)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(TroveColor.roseSoft)
                            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                    }
                    Button {
                        vm.syncNow()
                    } label: {
                        HStack(spacing: 6) {
                            if vm.syncing {
                                ProgressView().controlSize(.small)
                            } else {
                                Image(systemName: "arrow.triangle.2.circlepath")
                            }
                            Text(vm.syncing ? "Syncing…" : "Sync now").fontWeight(.semibold)
                        }
                        .frame(maxWidth: .infinity)
                        .frame(height: 38)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(TroveColor.ink)
                    .disabled(vm.vaultId == nil || vm.syncing)
                }

                if vm.hubUrl == nil {
                    card {
                        Text("PAIR WITH HUB")
                            .font(.system(size: 10, weight: .semibold))
                            .tracking(1)
                            .foregroundStyle(TroveColor.amberDeep)
                        Text("Enter a one-time pairing code from Hub → Devices → Create pairing code. Your local files, tags, stars and categories are kept and synced into the Hub.")
                            .font(.footnote)
                            .foregroundStyle(TroveColor.muted)
                        TextEditor(text: $adoptCode)
                            .font(.system(size: 11, design: .monospaced))
                            .frame(height: 70)
                            .padding(6)
                            .background(TroveColor.paper)
                            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).stroke(TroveColor.line, lineWidth: 1))
                        if let error = vm.adoptError {
                            Text(error)
                                .font(.footnote)
                                .foregroundStyle(Color(hex: 0x8E3B41))
                                .padding(10)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(TroveColor.roseSoft)
                                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                        }
                        HStack {
                            Button("Paste from Clipboard") {
                                if let value = NSPasteboard.general.string(forType: .string) { adoptCode = value }
                            }
                            .controlSize(.small)
                            Spacer()
                            Button {
                                vm.adoptIntoHub(code: adoptCode)
                            } label: {
                                if vm.adopting {
                                    HStack(spacing: 6) { ProgressView().controlSize(.small); Text("Waiting for approval…") }
                                } else {
                                    Text("Link to Hub & keep local files").fontWeight(.semibold)
                                }
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(TroveColor.amber)
                            .foregroundStyle(TroveColor.ink)
                            .disabled(vm.adopting || adoptCode.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                        }
                        if vm.adopting {
                            Text("Approve “\(vm.deviceName)” in the Hub's Devices page.")
                                .font(.footnote)
                                .foregroundStyle(TroveColor.muted)
                        }
                    }
                }

                card {
                    Text("PAIR NEARBY DEVICE (NO HUB)")
                        .font(.system(size: 10, weight: .semibold))
                        .tracking(1)
                        .foregroundStyle(TroveColor.amberDeep)
                    Text("Create a one-time code, then scan or paste it on the other device. Both devices join the same vault and sync directly over your local network — no Hub involved.")
                        .font(.footnote)
                        .foregroundStyle(TroveColor.muted)
                    if let code = vm.lanPairingCode {
                        VStack(spacing: 10) {
                            if let qr = QRCode.image(from: code) {
                                Image(nsImage: qr)
                                    .interpolation(.none)
                                    .resizable()
                                    .frame(width: 170, height: 170)
                                    .padding(8)
                                    .background(Color.white)
                                    .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                            }
                            Text(code)
                                .font(.system(size: 9, design: .monospaced))
                                .foregroundStyle(TroveColor.ink2)
                                .textSelection(.enabled)
                                .lineLimit(4)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            HStack(spacing: 8) {
                                Button("Copy code") {
                                    NSPasteboard.general.clearContents()
                                    NSPasteboard.general.setString(code, forType: .string)
                                }
                                .controlSize(.small)
                                if vm.lanPairing && vm.lanPairingRequest == nil {
                                    HStack(spacing: 6) {
                                        ProgressView().controlSize(.small)
                                        Text("Waiting for a nearby device…").font(.footnote).foregroundStyle(TroveColor.muted)
                                    }
                                    Spacer()
                                    Button("Cancel") { vm.cancelLanPairing() }
                                        .controlSize(.small)
                                }
                            }
                            if let address = vm.lanPairingAddress {
                                Text("Listening on \(address)")
                                    .font(.caption2)
                                    .foregroundStyle(TroveColor.muted)
                            }
                            if let request = vm.lanPairingRequest {
                                VStack(alignment: .leading, spacing: 8) {
                                    Text("PAIRING REQUEST")
                                        .font(.system(size: 10, weight: .semibold))
                                        .tracking(1)
                                        .foregroundStyle(TroveColor.amberDeep)
                                    Text("\(request.name) · \(request.platform)")
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(TroveColor.ink)
                                    Text("Safety code: \(request.safetyCode)")
                                        .font(.system(size: 14, weight: .bold, design: .monospaced))
                                        .foregroundStyle(TroveColor.ink)
                                    Text("Confirm this matches the code shown on the other device, then approve.")
                                        .font(.caption)
                                        .foregroundStyle(TroveColor.muted)
                                    HStack(spacing: 8) {
                                        Button("Approve") { vm.approveLanPairing() }
                                            .buttonStyle(.borderedProminent)
                                            .tint(TroveColor.moss)
                                            .foregroundStyle(Color.white)
                                        Button("Decline") { vm.denyLanPairing() }
                                    }
                                    .controlSize(.small)
                                }
                                .padding(12)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(TroveColor.card)
                                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                                .overlay(
                                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                                        .stroke(TroveColor.amber.opacity(0.5), lineWidth: 1)
                                )
                            }
                        }
                    } else {
                        Button {
                            vm.createLanPairingInvite()
                        } label: {
                            Label("Create pairing code", systemImage: "qrcode")
                                .fontWeight(.semibold)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(TroveColor.amber)
                        .foregroundStyle(TroveColor.ink)
                        .disabled(vm.lanPairing || vm.vaultId == nil)
                    }
                    if let message = vm.lanPairingMessage {
                        Text(message)
                            .font(.footnote.weight(.semibold))
                            .foregroundStyle(Color(hex: 0x2C5D43))
                    }
                    if let error = vm.lanPairingError {
                        Text(error)
                            .font(.footnote)
                            .foregroundStyle(Color(hex: 0x8E3B41))
                            .padding(10)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(TroveColor.roseSoft)
                            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                    }
                }

                card {
                    HStack {
                        Text("NEARBY (LAN)")
                            .font(.system(size: 10, weight: .semibold))
                            .tracking(1)
                            .foregroundStyle(TroveColor.amberDeep)
                        Spacer()
                        Toggle("Discoverable", isOn: Binding(
                            get: { vm.lanEnabled },
                            set: { vm.setLanEnabled($0) }
                        ))
                        .toggleStyle(.switch)
                        .controlSize(.small)
                        .disabled(vm.vaultId == nil)
                        .help("Advertise this Mac on the local network and accept sync from paired devices")
                    }
                    Text(vm.lanStatus ?? "Sync directly with paired devices on this network using Noise-encrypted TCP, without going through the Hub.")
                        .font(.footnote)
                        .foregroundStyle(TroveColor.muted)
                    if !vm.nearbyPeers.isEmpty {
                        Divider().padding(.vertical, 2)
                        ForEach(vm.nearbyPeers) { peer in
                            HStack(spacing: 10) {
                                Image(systemName: "wifi")
                                    .font(.system(size: 13))
                                    .foregroundStyle(TroveColor.ink2)
                                    .frame(width: 20)
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(deviceName(for: peer.deviceId) ?? peer.name)
                                        .font(.system(size: 13, weight: .semibold))
                                        .foregroundStyle(TroveColor.ink)
                                    Text(peer.address)
                                        .font(.caption2)
                                        .foregroundStyle(TroveColor.muted)
                                }
                                Spacer()
                                Button("Sync") { vm.syncWithLanPeer(peer) }
                                    .controlSize(.small)
                                    .disabled(vm.syncing)
                            }
                        }
                    }
                    Divider().padding(.vertical, 2)
                    Text("Sync by address")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(TroveColor.ink2)
                    HStack(spacing: 8) {
                        Picker("Device", selection: $lanDeviceId) {
                            Text("Choose device").tag("")
                            ForEach(vm.trustedDevices.filter { !$0.isSelf }, id: \.deviceId) { device in
                                Text(device.name).tag(device.deviceId)
                            }
                        }
                        .labelsHidden()
                        .frame(width: 140)
                        TextField("ip:port", text: $lanAddress)
                            .textFieldStyle(.roundedBorder)
                            .frame(width: 130)
                        Button("Sync") {
                            let name = deviceName(for: lanDeviceId) ?? "LAN peer"
                            vm.syncWithLan(address: lanAddress, deviceId: lanDeviceId, name: name)
                        }
                        .controlSize(.small)
                        .disabled(
                            vm.syncing
                                || lanAddress.trimmingCharacters(in: .whitespaces).isEmpty
                                || lanDeviceId.isEmpty
                        )
                    }
                }

                card {
                    Text("THIS MAC")
                        .font(.system(size: 10, weight: .semibold))
                        .tracking(1)
                        .foregroundStyle(TroveColor.amberDeep)
                    infoRow("Name", vm.deviceName)
                    infoRow("Platform", "macOS")
                    infoRow("Vault", vm.vaultId.map { String($0.prefix(12)) + "…" } ?? "—")
                    infoRow("Core", coreVersion())
                }

                card {
                    HStack {
                        Text("TRUSTED DEVICES")
                            .font(.system(size: 10, weight: .semibold))
                            .tracking(1)
                            .foregroundStyle(TroveColor.amberDeep)
                        Spacer()
                        Text("\(vm.trustedDevices.count)")
                            .font(.footnote.weight(.semibold))
                            .foregroundStyle(TroveColor.muted)
                    }
                    if vm.trustedDevices.isEmpty {
                        Text("No devices yet")
                            .font(.footnote)
                            .foregroundStyle(TroveColor.muted)
                    } else {
                        VStack(spacing: 8) {
                            ForEach(vm.trustedDevices, id: \.deviceId) { device in
                                HStack(spacing: 10) {
                                    Image(systemName: deviceSymbol(device.platform))
                                        .font(.system(size: 15))
                                        .foregroundStyle(TroveColor.ink2)
                                        .frame(width: 22)
                                    VStack(alignment: .leading, spacing: 1) {
                                        Text(device.name)
                                            .font(.system(size: 13, weight: .semibold))
                                            .foregroundStyle(TroveColor.ink)
                                        Text(device.isSelf ? "This Mac" : platformLabel(device.platform))
                                            .font(.caption2)
                                            .foregroundStyle(TroveColor.muted)
                                    }
                                    Spacer()
                                    if device.isSelf {
                                        Text("This Mac")
                                            .font(.system(size: 10, weight: .semibold))
                                            .foregroundStyle(Color(hex: 0x2C5D43))
                                            .padding(.horizontal, 7)
                                            .padding(.vertical, 2)
                                            .background(TroveColor.mossSoft)
                                            .clipShape(Capsule())
                                    }
                                }
                            }
                        }
                    }
                    if !vm.removedDevices.isEmpty {
                        Divider().padding(.vertical, 2)
                        Text("Removed devices")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(TroveColor.muted)
                        ForEach(vm.removedDevices, id: \.deviceId) { device in
                            HStack(spacing: 8) {
                                Image(systemName: deviceSymbol(device.platform))
                                    .font(.system(size: 12))
                                    .foregroundStyle(TroveColor.muted)
                                    .frame(width: 22)
                                Text(device.name)
                                    .font(.footnote)
                                    .foregroundStyle(TroveColor.muted)
                                Spacer()
                                Text("Removed")
                                    .font(.caption2.weight(.semibold))
                                    .foregroundStyle(Color(hex: 0x8E3B41))
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(TroveColor.roseSoft)
                                    .clipShape(Capsule())
                            }
                        }
                    }
                }

                card {
                    Text("ALERTS")
                        .font(.system(size: 10, weight: .semibold))
                        .tracking(1)
                        .foregroundStyle(TroveColor.amberDeep)
                    Text("New files show a macOS notification, a menu-bar badge, and play a chime when Trove isn't on screen.")
                        .font(.footnote)
                        .foregroundStyle(TroveColor.muted)
                    Toggle("Play chime for new files", isOn: Binding(
                        get: { vm.chimeEnabled },
                        set: { vm.setChimeEnabled($0) }
                    ))
                    .toggleStyle(.switch)
                    .controlSize(.small)
                }

                card {
                    Text("STORAGE & PRIVACY")
                        .font(.system(size: 10, weight: .semibold))
                        .tracking(1)
                        .foregroundStyle(TroveColor.amberDeep)
                    Text("Trove keeps its vault in this Mac's Application Support folder. Cloud backups are excluded. No Trove account, no telemetry.")
                        .font(.footnote)
                        .foregroundStyle(TroveColor.ink2)
                    Divider().padding(.vertical, 2)
                    Button("Clear vault & pair again…") { showRepairDialog = true }
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(Color(hex: 0x8E3B41))
                        .buttonStyle(.plain)
                        .disabled(vm.syncing)
                }
            }
            .padding(.horizontal, 22)
            .padding(.vertical, 18)
        }
        .background(TroveColor.paper)
        .alert("Clear this vault & pair again?", isPresented: $showRepairDialog) {
            Button("Cancel", role: .cancel) {}
            Button("Clear & re-pair", role: .destructive) { vm.resetForRepair() }
        } message: {
            Text("Trove will clear the local vault on this Mac and return to the pairing screen. After you enter a new Hub pairing code, your Hub library syncs back. Anything that exists only on this Mac will be removed.")
        }
    }

    private func card<Content: View>(@ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            content()
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(TroveColor.card)
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).stroke(TroveColor.line.opacity(0.7), lineWidth: 1))
    }

    private func infoRow(_ label: String, _ value: String) -> some View {
        HStack(alignment: .top) {
            Text(label).font(.footnote).foregroundStyle(TroveColor.muted).frame(width: 80, alignment: .leading)
            Text(value).font(.footnote.weight(.semibold)).foregroundStyle(TroveColor.ink2).textSelection(.enabled)
            Spacer()
        }
    }

    private func deviceName(for deviceId: String) -> String? {
        vm.trustedDevices.first(where: { $0.deviceId == deviceId })?.name
    }
}

// MARK: - menu bar popover

struct MenuBarView: View {
    @EnvironmentObject private var vm: MacViewModel
    @State private var dropTargeted = false

    var body: some View {
        VStack(spacing: 0) {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 3) {
                    Text("Recents")
                        .font(.system(size: 24, weight: .bold, design: .serif))
                        .foregroundStyle(TroveColor.ink)
                    HStack(spacing: 6) {
                        Circle()
                            .fill(vm.hubUrl == nil ? TroveColor.muted.opacity(0.5) : TroveColor.moss)
                            .frame(width: 7, height: 7)
                        Text(statusLine)
                            .font(.system(size: 11))
                            .foregroundStyle(TroveColor.muted)
                    }
                }
                Spacer()
                Button {
                    openMainWindowFromPopover()
                } label: {
                    Image(systemName: "arrow.up.right")
                        .font(.system(size: 12, weight: .semibold))
                        .frame(width: 28, height: 28)
                }
                .buttonStyle(.plain)
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .stroke(TroveColor.line, lineWidth: 1)
                )
                .help("Open Trove")
            }
            .padding(.horizontal, 16)
            .padding(.top, 14)
            .padding(.bottom, 10)

            if vm.needsOnboarding {
                VStack(spacing: 10) {
                    Image(systemName: "link.badge.plus")
                        .font(.system(size: 28))
                        .foregroundStyle(TroveColor.amberDeep)
                    Text("Pair this Mac with your Hub")
                        .font(.headline)
                        .foregroundStyle(TroveColor.ink)
                    Text("Open Trove to paste a pairing code and finish pairing.")
                        .font(.footnote)
                        .foregroundStyle(TroveColor.muted)
                        .multilineTextAlignment(.center)
                    Button("Open Trove") { openMainWindowFromPopover() }
                        .buttonStyle(.borderedProminent)
                        .tint(TroveColor.amber)
                        .foregroundStyle(TroveColor.ink)
                }
                .padding(24)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if vm.recentFiles.isEmpty {
                VStack(spacing: 10) {
                    Image(systemName: "tray")
                        .font(.system(size: 28))
                        .foregroundStyle(TroveColor.muted)
                    Text("No files yet")
                        .font(.headline)
                        .foregroundStyle(TroveColor.ink)
                    Text("Drop a file below or share one from your phone.")
                        .font(.footnote)
                        .foregroundStyle(TroveColor.muted)
                        .multilineTextAlignment(.center)
                }
                .padding(24)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    VStack(spacing: 8) {
                        ForEach(vm.recentFiles, id: \.contentHash) { file in
                            RecentRow(file: file)
                        }
                    }
                    .padding(.horizontal, 12)
                    .padding(.bottom, 8)
                }
            }

            Divider()

            HStack(spacing: 8) {
                Image(systemName: "tray.and.arrow.down")
                    .foregroundStyle(TroveColor.ink2)
                Text("Drop files here to add to Trove")
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(TroveColor.ink2)
                Spacer()
            }
            .padding(.horizontal, 10)
            .frame(height: 44)
            .background(dropTargeted ? TroveColor.amberWash : TroveColor.card)
            .clipShape(RoundedRectangle(cornerRadius: 11, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 11, style: .continuous)
                    .strokeBorder(TroveColor.line, style: StrokeStyle(lineWidth: 1, dash: [4]))
            )
            .padding(.horizontal, 12)
            .padding(.top, 10)
            .dropDestination(for: URL.self) { urls, _ in
                vm.importURLs(urls)
                return true
            } isTargeted: { targeted in
                dropTargeted = targeted
            }
            .onTapGesture {
                vm.importViaPanel()
            }

            HStack(spacing: 10) {
                Button {
                    if vm.needsOnboarding {
                        openMainWindowFromPopover()
                    } else {
                        vm.sidebar = .hub
                        openMainWindowFromPopover()
                    }
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: vm.hubUrl == nil && !vm.hasTrustedPeers ? "qrcode" : "laptopcomputer.and.iphone")
                            .font(.system(size: 12, weight: .semibold))
                        Text(vm.hubUrl == nil && !vm.hasTrustedPeers ? "Pair device" : "Devices")
                            .font(.system(size: 12.5, weight: .semibold))
                    }
                    .foregroundStyle(TroveColor.ink2)
                    .frame(maxWidth: .infinity)
                    .frame(height: 38)
                    .background(TroveColor.card)
                    .clipShape(RoundedRectangle(cornerRadius: 11, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 11, style: .continuous).stroke(TroveColor.line, lineWidth: 1))
                }
                .buttonStyle(.plain)

                Button {
                    openMainWindowFromPopover()
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "macwindow")
                            .font(.system(size: 12, weight: .bold))
                        Text("Open Trove")
                            .font(.system(size: 12.5, weight: .bold))
                    }
                    .foregroundStyle(TroveColor.ink)
                    .frame(maxWidth: .infinity)
                    .frame(height: 38)
                    .background(TroveColor.amber)
                    .clipShape(RoundedRectangle(cornerRadius: 11, style: .continuous))
                }
                .buttonStyle(.plain)
            }
            .padding(12)
        }
        .frame(width: 360, height: 520)
        .background(TroveColor.paper)
        .preferredColorScheme(.light)
    }

    private var statusLine: String {
        if vm.syncing { return "Syncing with your Hub…" }
        if vm.hubUrl == nil {
            return vm.hasTrustedPeers ? "Local network · paired with nearby devices" : "Local only · saved on this Mac"
        }
        let count = vm.trustedDevices.count
        return "\(count) device\(count == 1 ? "" : "s") paired · \(vm.syncMessage ?? "synced")"
    }
}

struct RecentRow: View {
    @EnvironmentObject private var vm: MacViewModel
    let file: FileSummary

    var body: some View {
        HStack(spacing: 10) {
            FileThumb(file: file)
                .frame(width: 46, height: 46)
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))

            VStack(alignment: .leading, spacing: 3) {
                Text(file.name)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(TroveColor.ink)
                    .lineLimit(2)
                    .multilineTextAlignment(.leading)
                HStack(spacing: 6) {
                    Text(file.category.title)
                        .font(.system(size: 9, weight: .bold))
                        .foregroundStyle(categoryInk(file.category))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(categoryBadge(file.category))
                        .clipShape(Capsule())
                    Text(relativeAge(millis: file.addedAt))
                        .font(.caption2)
                        .foregroundStyle(TroveColor.muted)
                    if !file.localAvailable {
                        Text("On Hub")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(TroveColor.muted)
                    }
                }
            }

            Spacer(minLength: 4)
            FileDragGrip(file: file)
        }
        .padding(8)
        .background(TroveColor.card)
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(TroveColor.line.opacity(0.8), lineWidth: 1))
        .contentShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        .troveFileDrag(enabled: file.localAvailable && !file.trashed) {
            vm.shareURL(for: file)
        }
        .onTapGesture {
            // Clicking a link note opens it in the default browser; other
            // files open in the main window as before.
            if !vm.openLink(for: file) {
                openMainWindowFromPopover(select: file)
            }
        }
        .contextMenu {
            if let link = vm.linkURL(for: file) {
                Button("Open Link in Browser") { NSWorkspace.shared.open(link) }
            }
            Button("Show in Trove") { openMainWindowFromPopover(select: file) }
        }
        .help(vm.linkURL(for: file) != nil ? "Open link in browser" : "")
    }
}
