import SwiftUI
import AVFoundation
import UIKit

private let allCategories: [Category] = [.screenshots, .photos, .documents, .media, .archives, .other]

// ───────────────────────────── onboarding ─────────────────────────────

struct OnboardingView: View {
    @EnvironmentObject private var vm: TroveViewModel
    @State private var code = ""
    @State private var scannerOpen = false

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
                    .font(.system(size: 36, weight: .bold, design: .serif))
                    .foregroundStyle(TroveColor.ink)
                Text("Hub: open Devices → Create pairing code. Nearby device (no Hub): open Devices → Pair nearby device. Scan the QR code or paste the code here; for a Hub code, approve “\(vm.deviceName)” on the Hub.")
                    .font(.subheadline)
                    .foregroundStyle(TroveColor.ink2)
                    .padding(.top, 8)

                VStack(alignment: .leading, spacing: 12) {
                    Button {
                        scannerOpen = true
                    } label: {
                        HStack(spacing: 8) {
                            Image(systemName: "qrcode.viewfinder")
                            Text("Scan QR code").fontWeight(.bold)
                        }
                        .frame(maxWidth: .infinity)
                        .frame(height: 46)
                    }
                    .buttonStyle(.bordered)
                    .tint(TroveColor.ink)
                    .disabled(vm.pairing)

                    HStack(spacing: 10) {
                        Rectangle().fill(TroveColor.line).frame(height: 1)
                        Text("or paste the code").font(.caption2).foregroundStyle(TroveColor.muted)
                        Rectangle().fill(TroveColor.line).frame(height: 1)
                    }

                    TextEditor(text: $code)
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundStyle(TroveColor.ink)
                        .scrollContentBackground(.hidden)
                        .padding(8)
                        .frame(height: 104)
                        .background(TroveColor.paper)
                        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(TroveColor.line, lineWidth: 1))
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                        .disabled(vm.pairing)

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
                        HStack(spacing: 8) {
                            if vm.pairing {
                                ProgressView().tint(TroveColor.ink)
                                Text("Pairing…").fontWeight(.bold)
                            } else {
                                Text("Pair with Hub or nearby device").fontWeight(.bold)
                            }
                        }
                        .frame(maxWidth: .infinity)
                        .frame(height: 50)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(TroveColor.amber)
                    .foregroundStyle(TroveColor.ink)
                    .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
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
                .padding(.horizontal, 2)

                Button("Use Trove without a Hub") { vm.useWithoutHub() }
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(TroveColor.ink2)
                    .frame(maxWidth: .infinity)
                    .padding(.top, 12)
                    .disabled(vm.pairing)
            }
            .padding(.horizontal, 22)
            .padding(.vertical, 22)
        }
        .background(TroveColor.paper.ignoresSafeArea())
        .scrollDismissesKeyboard(.interactively)
        .sheet(isPresented: $scannerOpen) {
            QRScannerView { scanned in
                scannerOpen = false
                code = scanned
                vm.clearPairingError()
                vm.pair(code: scanned)
            }
            .ignoresSafeArea()
        }
    }
}

// ───────────────────────────── QR scanner ─────────────────────────────

struct QRScannerView: UIViewControllerRepresentable {
    let onFound: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    func makeUIViewController(context: Context) -> ScannerViewController {
        let vc = ScannerViewController()
        vc.onFound = { value in
            dismiss()
            onFound(value)
        }
        vc.onCancel = { dismiss() }
        return vc
    }

    func updateUIViewController(_ uiViewController: ScannerViewController, context: Context) {}
}

final class ScannerViewController: UIViewController, AVCaptureMetadataOutputObjectsDelegate {
    var onFound: ((String) -> Void)?
    var onCancel: (() -> Void)?
    private let session = AVCaptureSession()
    private var previewLayer: AVCaptureVideoPreviewLayer?
    private var handled = false
    private let titleLabel = UILabel()
    private let closeButton = UIButton(type: .system)
    private let hintLabel = UILabel()
    private let frameView = UIView()
    private let messageLabel = UILabel()
    private let allowButton = UIButton(type: .system)

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        buildOverlay()
        configureCamera()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        previewLayer?.frame = view.bounds
        let top = view.safeAreaInsets.top
        titleLabel.frame = CGRect(x: 24, y: top + 12, width: view.bounds.width - 100, height: 34)
        closeButton.frame = CGRect(x: view.bounds.width - 64, y: top + 8, width: 44, height: 44)
        let side = min(280, view.bounds.width - 64)
        frameView.frame = CGRect(x: (view.bounds.width - side) / 2, y: (view.bounds.height - side) / 2, width: side, height: side)
        hintLabel.frame = CGRect(x: 24, y: view.bounds.height - view.safeAreaInsets.bottom - 96, width: view.bounds.width - 48, height: 60)
        messageLabel.frame = CGRect(x: 28, y: view.bounds.midY - 110, width: view.bounds.width - 56, height: 74)
        allowButton.frame = CGRect(x: (view.bounds.width - 180) / 2, y: view.bounds.midY - 20, width: 180, height: 46)
    }

    private func buildOverlay() {
        titleLabel.text = "Scan pairing QR"
        titleLabel.textColor = .white
        titleLabel.font = .systemFont(ofSize: 19, weight: .semibold)
        view.addSubview(titleLabel)

        closeButton.setImage(UIImage(systemName: "xmark"), for: .normal)
        closeButton.tintColor = .white
        closeButton.addTarget(self, action: #selector(cancelTapped), for: .touchUpInside)
        view.addSubview(closeButton)

        frameView.layer.borderColor = UIColor(TroveColor.amber).cgColor
        frameView.layer.borderWidth = 3
        frameView.layer.cornerRadius = 26
        view.addSubview(frameView)

        hintLabel.text = "Point at the QR code shown on Hub → Devices → Create pairing code. It expires in 10 minutes."
        hintLabel.textColor = .white
        hintLabel.font = .systemFont(ofSize: 13)
        hintLabel.textAlignment = .center
        hintLabel.numberOfLines = 0
        hintLabel.backgroundColor = UIColor.black.withAlphaComponent(0.65)
        hintLabel.layer.cornerRadius = 14
        hintLabel.clipsToBounds = true
        view.addSubview(hintLabel)

        messageLabel.text = "Camera access is needed to scan the pairing QR code from your Hub."
        messageLabel.textColor = UIColor(white: 0.86, alpha: 1)
        messageLabel.font = .systemFont(ofSize: 15)
        messageLabel.textAlignment = .center
        messageLabel.numberOfLines = 0
        messageLabel.isHidden = true
        view.addSubview(messageLabel)

        allowButton.setTitle("Allow camera", for: .normal)
        allowButton.setTitleColor(.black, for: .normal)
        allowButton.titleLabel?.font = .systemFont(ofSize: 15, weight: .bold)
        allowButton.backgroundColor = UIColor(TroveColor.amber)
        allowButton.layer.cornerRadius = 23
        allowButton.isHidden = true
        allowButton.addTarget(self, action: #selector(requestCamera), for: .touchUpInside)
        view.addSubview(allowButton)
    }

    private func configureCamera() {
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized:
            setupSession()
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
                DispatchQueue.main.async {
                    if granted { self?.setupSession() } else { self?.showDenied() }
                }
            }
        default:
            showDenied()
        }
    }

    @objc private func requestCamera() {
        if AVCaptureDevice.authorizationStatus(for: .video) == .denied {
            if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
        } else {
            configureCamera()
        }
    }

    private func showDenied() {
        messageLabel.isHidden = false
        allowButton.isHidden = false
        hintLabel.isHidden = true
        frameView.isHidden = true
    }

    private func setupSession() {
        guard let device = AVCaptureDevice.default(for: .video),
              let input = try? AVCaptureDeviceInput(device: device) else { return }
        session.beginConfiguration()
        if session.canAddInput(input) { session.addInput(input) }
        let output = AVCaptureMetadataOutput()
        if session.canAddOutput(output) {
            session.addOutput(output)
            output.setMetadataObjectsDelegate(self, queue: .main)
            if output.availableMetadataObjectTypes.contains(.qr) { output.metadataObjectTypes = [.qr] }
        }
        session.commitConfiguration()

        let layer = AVCaptureVideoPreviewLayer(session: session)
        layer.videoGravity = .resizeAspectFill
        layer.frame = view.bounds
        view.layer.insertSublayer(layer, at: 0)
        previewLayer = layer
        DispatchQueue.global(qos: .userInitiated).async { [session] in session.startRunning() }
    }

    func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput metadataObjects: [AVMetadataObject], from connection: AVCaptureConnection) {
        guard !handled else { return }
        for object in metadataObjects {
            guard let qr = object as? AVMetadataMachineReadableCodeObject, let value = qr.stringValue else { continue }
            let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
            guard trimmed.hasPrefix("trove-pair:v3:") || trimmed.hasPrefix("trove-pair:v2:") else { continue }
            handled = true
            DispatchQueue.global(qos: .userInitiated).async { [session] in session.stopRunning() }
            onFound?(trimmed)
            return
        }
    }

    @objc private func cancelTapped() {
        DispatchQueue.global(qos: .userInitiated).async { [session] in session.stopRunning() }
        onCancel?()
    }
}

// ───────────────────────────── tabs + shared chrome ─────────────────────────────

struct MainTabView: View {
    @EnvironmentObject private var vm: TroveViewModel
    @State private var showRepairDialog = false

    var body: some View {
        VStack(spacing: 0) {
            if vm.revoked {
                HStack(spacing: 8) {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Color(hex: 0x8E3B41))
                    Text("This iPhone was removed from your Hub. Re-pair to sync again.")
                        .font(.footnote.weight(.semibold)).foregroundStyle(Color(hex: 0x8E3B41))
                    Spacer()
                    Button("Re-pair") { showRepairDialog = true }
                        .font(.footnote.weight(.bold)).foregroundStyle(Color(hex: 0x8E3B41))
                }
                .padding(.horizontal, 16).padding(.vertical, 10)
                .background(TroveColor.roseSoft)
            }
            TabView {
                LibraryView()
                    .tabItem { Label("Library", systemImage: "photo.on.rectangle") }
                DevicesView()
                    .tabItem { Label("Devices", systemImage: "laptopcomputer.and.iphone") }
                SettingsView(onRepair: { showRepairDialog = true })
                    .tabItem { Label("Settings", systemImage: "gearshape") }
            }
            .tint(TroveColor.ink)
        }
        .alert("Re-pair this iPhone?", isPresented: $showRepairDialog) {
            Button("Cancel", role: .cancel) {}
            Button("Clear & re-pair", role: .destructive) { vm.resetForRepair() }
        } message: {
            Text("Trove will clear the local vault on this iPhone and return to the pairing screen. After you scan a new Hub QR code, your Hub library syncs back. Anything that exists only on this iPhone will be removed.")
        }
    }
}

struct SyncPillView: View {
    @EnvironmentObject private var vm: TroveViewModel

    var body: some View {
        let isLocalOnly = vm.hubUrl == nil && !vm.hasTrustedPeers
        let label: String = {
            if vm.syncing { return "Syncing…" }
            if isLocalOnly { return "Local only" }
            if vm.hubUrl == nil && vm.syncError == nil { return "LAN" }
            if vm.syncError != nil { return "Sync issue" }
            return "Synced"
        }()
        let bg: Color = {
            if vm.syncing { return TroveColor.amberSoft }
            if isLocalOnly { return TroveColor.paper2 }
            if vm.syncError != nil { return TroveColor.roseSoft }
            return TroveColor.mossSoft
        }()
        let fg: Color = {
            if vm.syncing { return TroveColor.amberDeep }
            if isLocalOnly { return TroveColor.muted }
            if vm.syncError != nil { return Color(hex: 0x8E3B41) }
            return Color(hex: 0x2C5D43)
        }()
        Button { vm.syncNow() } label: {
            HStack(spacing: 5) {
                if vm.syncing {
                    ProgressView().controlSize(.mini).tint(fg)
                } else {
                    Image(systemName: vm.hubUrl == nil ? "icloud.slash" : "arrow.triangle.2.circlepath").font(.caption)
                }
                Text(label).font(.caption.weight(.semibold))
            }
            .foregroundStyle(fg)
            .padding(.horizontal, 11)
            .padding(.vertical, 8)
            .background(bg)
            .clipShape(Capsule())
        }
        .buttonStyle(.plain)
    }
}

struct ChipButton: View {
    let title: String
    let selected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title)
                .font(.caption.weight(.semibold))
                .foregroundStyle(selected ? Color(hex: 0x6A3507) : TroveColor.ink2)
                .padding(.horizontal, 11)
                .padding(.vertical, 8)
                .background(selected ? Color(hex: 0xF8DDBA) : Color.clear)
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                .overlay {
                    if !selected {
                        RoundedRectangle(cornerRadius: 10, style: .continuous).stroke(TroveColor.line, lineWidth: 1)
                    }
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

struct TagPill: View {
    let text: String
    var body: some View {
        Text(text)
            .font(.system(size: 10, weight: .semibold))
            .foregroundStyle(TroveColor.ink2)
            .padding(.horizontal, 7)
            .padding(.vertical, 3)
            .background(TroveColor.paper2)
            .clipShape(Capsule())
    }
}

func categoryBadge(_ category: Category) -> Color {
    switch category {
    case .screenshots: return Color(hex: 0xFBE7CD)
    case .photos: return Color(hex: 0xE2EFE5)
    case .documents: return Color(hex: 0xE4ECF5)
    case .media: return Color(hex: 0xECE7F7)
    case .archives: return Color(hex: 0xF6E4E3)
    case .other: return Color(hex: 0xF0E8DA)
    }
}

func categoryInk(_ category: Category) -> Color {
    switch category {
    case .screenshots: return Color(hex: 0x7A3E08)
    case .photos: return Color(hex: 0x2C5D43)
    case .documents: return Color(hex: 0x2E5588)
    case .media: return Color(hex: 0x554491)
    case .archives: return Color(hex: 0x8E3B41)
    case .other: return Color(hex: 0x5E5345)
    }
}

func categoryGradient(_ category: Category) -> LinearGradient {
    let colors: [Color]
    switch category {
    case .screenshots: colors = [Color(hex: 0xF7E1C8), Color(hex: 0xE9B77D)]
    case .photos: colors = [Color(hex: 0xDDEBE1), Color(hex: 0xA9C9B5)]
    case .documents: colors = [Color(hex: 0xE2EAF4), Color(hex: 0xB5CBE3)]
    case .media: colors = [Color(hex: 0xE7E1F5), Color(hex: 0xC5B8E6)]
    case .archives: colors = [Color(hex: 0xF4E3D9), Color(hex: 0xE2BCA9)]
    case .other: colors = [Color(hex: 0xEDE5D8), Color(hex: 0xD3C3AE)]
    }
    return LinearGradient(colors: colors, startPoint: .topLeading, endPoint: .bottomTrailing)
}

// ───────────────────────────── library ─────────────────────────────

struct LibraryView: View {
    @EnvironmentObject private var vm: TroveViewModel
    @State private var query = ""
    @State private var category: Category?
    private let columns = [GridItem(.flexible(), spacing: 10), GridItem(.flexible(), spacing: 10)]

    private var filtered: [FileSummary] {
        let needle = query.trimmingCharacters(in: .whitespaces).lowercased()
        return vm.files
            .filter { category == nil || $0.category == category }
            .filter { file in
                needle.isEmpty || file.name.lowercased().contains(needle)
                    || file.tags.contains(where: { $0.lowercased().contains(needle) })
                    || file.category.title.lowercased().contains(needle)
            }
            .sorted { $0.addedAt > $1.addedAt }
    }

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 0) {
                // Header + category chips stay pinned above the scrolling grid so
                // chips can never be overlaid by (or steal taps through to) cards.
                VStack(alignment: .leading, spacing: 0) {
                    HStack(alignment: .center) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Trove").font(.system(size: 30, weight: .bold, design: .serif)).foregroundStyle(TroveColor.ink)
                            Text("Your files, close by.").font(.footnote).foregroundStyle(TroveColor.muted)
                        }
                        Spacer()
                        SyncPillView()
                    }
                    .padding(.top, 8)

                    HStack(spacing: 8) {
                        Image(systemName: "magnifyingglass").foregroundStyle(TroveColor.muted)
                        TextField("Search files and tags", text: $query)
                            .font(.subheadline)
                            .foregroundStyle(TroveColor.ink)
                            .autocorrectionDisabled()
                    }
                    .padding(.horizontal, 12)
                    .frame(height: 44)
                    .background(TroveColor.card)
                    .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).stroke(TroveColor.line, lineWidth: 1))
                    .padding(.top, 12)

                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 6) {
                            ChipButton(title: "All \(vm.files.count)", selected: category == nil) { category = nil }
                            ForEach(allCategories, id: \.title) { cat in
                                let count = vm.files.filter { $0.category == cat }.count
                                ChipButton(title: "\(cat.title) \(count)", selected: category == cat) {
                                    category = (category == cat) ? nil : cat
                                }
                            }
                        }
                        .padding(.vertical, 10)
                    }
                }
                .padding(.horizontal, 16)

                if filtered.isEmpty {
                    ScrollView {
                        VStack(spacing: 12) {
                            Image(systemName: "folder").font(.system(size: 28)).foregroundStyle(TroveColor.muted)
                                .frame(width: 62, height: 62).background(TroveColor.paper2).clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
                            Text(vm.files.isEmpty ? "Your trove is ready" : "Nothing matches")
                                .font(.title3.weight(.semibold)).foregroundStyle(TroveColor.ink)
                            Text(vm.files.isEmpty
                                 ? (vm.hubUrl == nil ? "Share a file into Trove from any app. Files will appear here." : "Tap Sync now to pull files from your Hub, or share a file into Trove.")
                                 : "Try a different search or clear the filters.")
                                .font(.footnote).foregroundStyle(TroveColor.muted).multilineTextAlignment(.center)
                            if vm.files.isEmpty && vm.hubUrl != nil {
                                Button {
                                    vm.syncNow()
                                } label: {
                                    Label(vm.syncing ? "Syncing…" : "Sync now", systemImage: "arrow.triangle.2.circlepath")
                                        .font(.subheadline.weight(.semibold))
                                        .padding(.horizontal, 16).padding(.vertical, 10)
                                        .background(TroveColor.ink).foregroundStyle(Color(hex: 0xFBF0DE))
                                        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                                }
                                .disabled(vm.syncing)
                            }
                        }
                        .frame(maxWidth: .infinity)
                        .padding(.top, 70)
                        .padding(.horizontal, 16)
                    }
                } else {
                    ScrollView {
                        LazyVGrid(columns: columns, spacing: 10) {
                            ForEach(filtered, id: \.contentHash) { file in
                                FileCardView(file: file)
                                    .onTapGesture { vm.selectedFile = file }
                            }
                        }
                        .padding(.horizontal, 16)
                        .padding(.top, 4)
                        .padding(.bottom, 18)
                    }
                }
            }
            .background(TroveColor.paper.ignoresSafeArea())
            .toolbar(.hidden, for: .navigationBar)
        }
        .sheet(isPresented: Binding(
            get: { vm.selectedFile != nil },
            set: { if !$0 { vm.selectedFile = nil } }
        )) {
            if let file = vm.selectedFile {
                FileDetailSheet(file: file).environmentObject(vm)
            }
        }
    }
}

struct FileCardView: View {
    @EnvironmentObject private var vm: TroveViewModel
    let file: FileSummary

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ZStack(alignment: .topLeading) {
                if let image = vm.preview(for: file) {
                    Color.clear
                        .aspectRatio(1.35, contentMode: .fit)
                        .overlay(Image(uiImage: image).resizable().scaledToFill())
                        .clipped()
                } else {
                    ZStack {
                        categoryGradient(file.category)
                        Image(systemName: file.category.symbol)
                            .font(.system(size: 28, weight: .medium))
                            .foregroundStyle(categoryInk(file.category))
                    }
                    .aspectRatio(1.35, contentMode: .fit)
                }

                Text(file.category.title)
                    .font(.system(size: 9, weight: .bold))
                    .foregroundStyle(categoryInk(file.category))
                    .padding(.horizontal, 6).padding(.vertical, 3)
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
                                .padding(.horizontal, 6).padding(.vertical, 3)
                                .background(TroveColor.ink.opacity(0.82))
                                .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                                .padding(7)
                        }
                    }
                    Spacer()
                    HStack {
                        Spacer()
                        if file.starred {
                            Image(systemName: "star.fill").font(.system(size: 10)).foregroundStyle(Color(hex: 0xF8D28F))
                                .padding(6).background(TroveColor.ink.opacity(0.8)).clipShape(Circle()).padding(7)
                        }
                    }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 13, style: .continuous))

            Text(file.name)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(TroveColor.ink)
                .lineLimit(1)
                .padding(.top, 8)
                .padding(.horizontal, 3)
            Text("\(formatBytes(file.size)) · \(file.localAvailable ? "On this iPhone" : "On Hub")")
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
        .padding(6)
        .background(TroveColor.card)
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
        .shadow(color: .black.opacity(0.06), radius: 8, y: 3)
    }
}

struct FileDetailSheet: View {
    @EnvironmentObject private var vm: TroveViewModel
    let file: FileSummary
    @State private var shareURL: URL?
    @State private var showDetails = false
    @State private var showRename = false
    @State private var renameText = ""

    private var fileExtensionLabel: String {
        guard let ext = file.name.split(separator: ".").last, ext.count <= 6, file.name.contains(".") else {
            return file.category.title.uppercased()
        }
        return String(ext).uppercased()
    }

    @ViewBuilder
    private func textPreviewView(_ text: String) -> some View {
        ScrollView {
            Group {
                if file.name.lowercased().hasSuffix(".md"), let attributed = markdownWithLinks(text) {
                    Text(attributed)
                } else {
                    Text(linkedText(text))
                }
            }
            .font(.system(size: 14))
            .foregroundStyle(TroveColor.ink)
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(16)
        }
        .frame(maxWidth: .infinity)
        .frame(maxHeight: 380)
        .background(TroveColor.paper)
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
    }

    private func markdownWithLinks(_ text: String) -> AttributedString? {
        let linkified = text.replacingOccurrences(
            of: #"(?<![<(\[])(https?://[^\s<>()]+)"#,
            with: "<$1>",
            options: [.regularExpression, .caseInsensitive]
        )
        return try? AttributedString(markdown: linkified)
    }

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

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                // Content first: a large, uncropped preview dominates the sheet.
                Group {
                    if let image = vm.preview(for: file) {
                        Image(uiImage: image)
                            .resizable()
                            .scaledToFit()
                            .frame(maxWidth: .infinity)
                            .frame(maxHeight: 520)
                    } else if let text = vm.textPreview(for: file) {
                        textPreviewView(text)
                    } else {
                        ZStack {
                            categoryGradient(file.category)
                            VStack(spacing: 10) {
                                Image(systemName: file.category.symbol)
                                    .font(.system(size: 56, weight: .medium))
                                    .foregroundStyle(categoryInk(file.category))
                                Text(fileExtensionLabel)
                                    .font(.caption.weight(.bold))
                                    .foregroundStyle(categoryInk(file.category))
                                    .padding(.horizontal, 10).padding(.vertical, 4)
                                    .background(categoryBadge(file.category))
                                    .clipShape(Capsule())
                            }
                        }
                        .frame(maxWidth: .infinity)
                        .frame(height: 240)
                    }
                }
                .frame(maxWidth: .infinity)
                .background(TroveColor.paper)
                .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))

                HStack(alignment: .firstTextBaseline) {
                    Text(file.name).font(.title3.weight(.bold)).foregroundStyle(TroveColor.ink)
                    Spacer(minLength: 8)
                    Button {
                        renameText = file.name
                        showRename = true
                    } label: {
                        Label("Rename", systemImage: "pencil")
                            .labelStyle(.iconOnly)
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(TroveColor.ink2)
                            .frame(width: 30, height: 30)
                            .background(TroveColor.paper)
                            .clipShape(Circle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Rename file")
                }
                .padding(.top, 14)
                Text("\(formatBytes(file.size)) · \(file.mime) · \(file.localAvailable ? "on this iPhone" : "on the Hub")")
                    .font(.footnote).foregroundStyle(TroveColor.muted).padding(.top, 4)

                if !file.tags.isEmpty {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 6) {
                            ForEach(file.tags, id: \.self) { TagPill(text: $0) }
                        }
                    }
                    .padding(.top, 10)
                }

                HStack(spacing: 8) {
                    Menu {
                        Button {
                            vm.setCategory(file, category: nil)
                        } label: {
                            Label("Auto (\(file.autoCategory.title))", systemImage: file.manualCategory == nil ? "checkmark" : "wand.and.stars")
                        }
                        Divider()
                        ForEach(allCategories, id: \.title) { cat in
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
                            .padding(.horizontal, 12)
                            .frame(height: 34)
                            .background(TroveColor.paper)
                            .clipShape(Capsule())
                            .overlay(Capsule().stroke(TroveColor.line, lineWidth: 1))
                    }
                    if file.manualCategory != nil {
                        Button("Auto") { vm.setCategory(file, category: nil) }
                            .font(.footnote.weight(.semibold))
                            .foregroundStyle(TroveColor.muted)
                            .buttonStyle(.plain)
                    }
                }
                .padding(.top, 10)

                if let link = vm.linkURL(for: file) {
                    Button {
                        UIApplication.shared.open(link)
                    } label: {
                        Label("Open in Browser", systemImage: "arrow.up.right.square")
                            .font(.subheadline.weight(.bold))
                            .frame(maxWidth: .infinity)
                            .frame(height: 48)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(TroveColor.amber)
                    .foregroundStyle(TroveColor.ink)
                    .clipShape(Capsule())
                    .padding(.top, 16)
                }

                // Share again / hand the original file to another app.
                Group {
                    if let shareURL {
                        ShareLink(item: shareURL) {
                            Label("Share / Open in…", systemImage: "square.and.arrow.up")
                                .font(.subheadline.weight(.bold))
                                .frame(maxWidth: .infinity)
                                .frame(height: 48)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(TroveColor.amber)
                        .foregroundStyle(TroveColor.ink)
                        .clipShape(Capsule())
                    } else {
                        Label(
                            file.localAvailable ? "Preparing file…" : "Sync to this iPhone to share",
                            systemImage: "square.and.arrow.up"
                        )
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(TroveColor.muted)
                        .frame(maxWidth: .infinity)
                        .frame(height: 48)
                        .background(TroveColor.paper)
                        .clipShape(Capsule())
                    }
                }
                .padding(.top, 16)

                HStack(spacing: 8) {
                    Button {
                        vm.togglePin(file)
                    } label: {
                        Label(file.preference == .pin ? "Unpin" : "Keep on device", systemImage: "pin")
                            .font(.footnote.weight(.semibold))
                            .frame(maxWidth: .infinity)
                            .frame(height: 38)
                    }
                    .buttonStyle(.bordered)
                    .tint(file.preference == .pin ? TroveColor.amberDeep : TroveColor.ink)
                    .clipShape(Capsule())

                    Button {
                        vm.toggleNeverAuto(file)
                    } label: {
                        Label(file.preference == .neverAuto ? "Auto-fetch on" : "No auto-fetch", systemImage: "icloud.and.arrow.down")
                            .font(.footnote.weight(.semibold))
                            .frame(maxWidth: .infinity)
                            .frame(height: 38)
                    }
                    .buttonStyle(.bordered)
                    .tint(file.preference == .neverAuto ? TroveColor.amberDeep : TroveColor.ink)
                    .clipShape(Capsule())
                }
                .padding(.top, 8)

                HStack(spacing: 10) {
                    Button {
                        vm.toggleStar(file)
                    } label: {
                        Label(file.starred ? "Unstar" : "Star", systemImage: "star")
                            .font(.subheadline.weight(.semibold)).frame(maxWidth: .infinity).frame(height: 46)
                    }
                    .buttonStyle(.bordered)
                    .tint(TroveColor.ink)
                    .clipShape(Capsule())

                    Button {
                        vm.trashFile(file)
                    } label: {
                        Label("Move to Trash", systemImage: "trash")
                            .font(.subheadline.weight(.semibold)).frame(maxWidth: .infinity).frame(height: 46)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(TroveColor.ink)
                    .clipShape(Capsule())
                }
                .padding(.top, 10)

                // Metadata stays available but secondary/collapsed by default.
                DisclosureGroup(isExpanded: $showDetails) {
                    VStack(spacing: 9) {
                        detailRow("Category", file.category.title)
                        detailRow("Auto category", file.autoCategory.title)
                        detailRow("Availability", file.localAvailable ? "On this iPhone" : "On Hub only")
                        detailRow("Sync preference", preferenceLabel(file.preference))
                        detailRow("Auto tags", file.autoTags.isEmpty ? "—" : file.autoTags.joined(separator: ", "))
                        detailRow("Fingerprint", String(file.contentHash.prefix(16)) + "…")
                    }
                    .padding(.top, 8)
                } label: {
                    Text("Details")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(TroveColor.ink2)
                }
                .tint(TroveColor.ink2)
                .padding(14)
                .background(TroveColor.paper)
                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                .padding(.top, 14)

                if file.localAvailable {
                    Button {
                        vm.removeLocalCopy(file)
                    } label: {
                        Label("Remove local copy", systemImage: "trash.slash")
                            .font(.footnote.weight(.semibold))
                            .foregroundStyle(Color(hex: 0x8E3B41))
                            .frame(maxWidth: .infinity)
                            .frame(height: 38)
                    }
                    .buttonStyle(.plain)
                    .padding(.top, 8)
                }
                Spacer().frame(height: 24)
            }
            .padding(.horizontal, 20)
            .padding(.top, 14)
        }
        .background(TroveColor.card.ignoresSafeArea())
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .task(id: file.contentHash) {
            shareURL = vm.shareURL(for: file)
        }
        .alert("Rename file", isPresented: $showRename) {
            TextField("File name", text: $renameText)
            Button("Rename") { vm.renameFile(file, name: renameText) }
            Button("Cancel", role: .cancel) {}
        }
    }

    private func preferenceLabel(_ preference: FilePreference) -> String {
        switch preference {
        case .pin: return "Pinned to this iPhone"
        case .neverAuto: return "Never auto-fetch"
        default: return "Follows device policy"
        }
    }

    private func detailRow(_ label: String, _ value: String) -> some View {
        HStack(alignment: .top) {
            Text(label).font(.footnote).foregroundStyle(TroveColor.muted).frame(width: 104, alignment: .leading)
            Text(value).font(.footnote.weight(.semibold)).foregroundStyle(TroveColor.ink2).frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

// ───────────────────────────── devices + settings ─────────────────────────────

struct DevicesView: View {
    @EnvironmentObject private var vm: TroveViewModel
    @State private var lanAddress = ""
    @State private var lanDeviceId = ""
    @State private var adoptCode = ""

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                Text("Devices").font(.system(size: 30, weight: .bold, design: .serif)).foregroundStyle(TroveColor.ink).padding(.top, 8)
                Text("Your Hub and paired nearby devices are trusted peers with their own keys.").font(.footnote).foregroundStyle(TroveColor.muted).padding(.top, 4)

                VStack(alignment: .leading, spacing: 10) {
                    Text("HUB CONNECTION").font(.system(size: 10, weight: .semibold)).tracking(1).foregroundStyle(TroveColor.amberDeep)
                    if let hub = vm.hubUrl {
                        Text(hub).font(.headline).foregroundStyle(TroveColor.ink)
                        HStack(spacing: 8) {
                            Text(vm.syncing ? "Syncing" : "Paired")
                                .font(.system(size: 10, weight: .semibold)).foregroundStyle(Color(hex: 0x2C5D43))
                                .padding(.horizontal, 8).padding(.vertical, 3).background(TroveColor.mossSoft).clipShape(Capsule())
                            Text(vm.syncMessage ?? "Not synced yet").font(.footnote).foregroundStyle(TroveColor.muted)
                        }
                    } else {
                        Text("Not paired").font(.headline).foregroundStyle(TroveColor.ink)
                        let peers = vm.devices.filter { !$0.isSelf && !$0.revoked }
                        Text(peers.isEmpty
                             ? "This vault lives only on this iPhone."
                             : "Local network vault — \(peers.count) trusted device\(peers.count == 1 ? "" : "s") over LAN, no Hub.")
                            .font(.footnote).foregroundStyle(TroveColor.muted)
                    }
                    if let error = vm.syncError {
                        Text("Last sync failed: \(error)").font(.footnote).foregroundStyle(Color(hex: 0x8E3B41))
                            .padding(10).frame(maxWidth: .infinity, alignment: .leading)
                            .background(TroveColor.roseSoft).clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                    }
                    Button {
                        vm.syncNow()
                    } label: {
                        HStack(spacing: 6) {
                            if vm.syncing { ProgressView().tint(Color(hex: 0xFBF0DE)) } else { Image(systemName: "arrow.triangle.2.circlepath") }
                            Text(vm.syncing ? "Syncing…" : "Sync now").fontWeight(.semibold)
                        }
                        .frame(maxWidth: .infinity).frame(height: 46)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(TroveColor.ink)
                    .clipShape(Capsule())
                    .disabled(vm.vaultId == nil || vm.syncing)
                    .padding(.top, 4)

                    detailRow("Vault ID", String((vm.vaultId ?? "—").prefix(16)) + "…")
                    detailRow("This device", vm.deviceName)
                }
                .padding(16)
                .background(TroveColor.card)
                .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
                .shadow(color: .black.opacity(0.06), radius: 10, y: 4)
                .padding(.top, 16)

                if vm.hubUrl == nil {
                    VStack(alignment: .leading, spacing: 10) {
                        Text("PAIR WITH HUB")
                            .font(.system(size: 10, weight: .semibold))
                            .tracking(1)
                            .foregroundStyle(TroveColor.amberDeep)
                        Text("Enter a one-time code from Hub → Devices → Create pairing code. Your local files, tags, stars and categories are kept and synced into the Hub.")
                            .font(.footnote)
                            .foregroundStyle(TroveColor.muted)
                        TextEditor(text: $adoptCode)
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(TroveColor.ink)
                            .scrollContentBackground(.hidden)
                            .padding(8)
                            .frame(height: 84)
                            .background(TroveColor.paper)
                            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                            .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(TroveColor.line, lineWidth: 1))
                            .autocorrectionDisabled()
                            .textInputAutocapitalization(.never)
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
                            Button("Paste") {
                                if let value = UIPasteboard.general.string { adoptCode = value }
                            }
                            .font(.footnote.weight(.semibold))
                            .buttonStyle(.bordered)
                            .tint(TroveColor.ink)
                            .clipShape(Capsule())
                            Spacer()
                            Button {
                                vm.adoptIntoHub(code: adoptCode)
                            } label: {
                                HStack(spacing: 6) {
                                    if vm.adopting { ProgressView().controlSize(.small) }
                                    Text(vm.adopting ? "Waiting for approval…" : "Link to Hub").fontWeight(.bold)
                                }
                                .frame(maxWidth: .infinity)
                                .frame(height: 40)
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(TroveColor.amber)
                            .foregroundStyle(TroveColor.ink)
                            .clipShape(Capsule())
                            .disabled(vm.adopting || adoptCode.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                        }
                        if vm.adopting {
                            Text("Approve “\(vm.deviceName)” in the Hub's Devices page.")
                                .font(.footnote)
                                .foregroundStyle(TroveColor.muted)
                        }
                    }
                    .padding(16)
                    .background(TroveColor.card)
                    .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
                    .shadow(color: .black.opacity(0.06), radius: 10, y: 4)
                    .padding(.top, 14)
                }

                VStack(alignment: .leading, spacing: 10) {
                    Text("PAIR NEARBY DEVICE (NO HUB)")
                        .font(.system(size: 10, weight: .semibold))
                        .tracking(1)
                        .foregroundStyle(TroveColor.amberDeep)
                    Text("Create a one-time code, then scan it on the other device (or paste it there). Both devices join the same vault and sync directly over your local network — no Hub involved.")
                        .font(.footnote)
                        .foregroundStyle(TroveColor.muted)
                    if let code = vm.lanPairingCode {
                        VStack(spacing: 10) {
                            if let qr = QRCode.image(from: code) {
                                Image(uiImage: qr)
                                    .interpolation(.none)
                                    .resizable()
                                    .frame(width: 200, height: 200)
                                    .padding(8)
                                    .background(Color.white)
                                    .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                            }
                            Text(code)
                                .font(.system(size: 9, design: .monospaced))
                                .foregroundStyle(TroveColor.ink2)
                                .textSelection(.enabled)
                                .lineLimit(4)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            HStack(spacing: 8) {
                                Button("Copy code") {
                                    UIPasteboard.general.string = code
                                }
                                .font(.footnote.weight(.semibold))
                                .buttonStyle(.bordered)
                                .tint(TroveColor.ink)
                                .clipShape(Capsule())
                                if vm.lanPairing && vm.lanPairingRequest == nil {
                                    Spacer()
                                    Button("Cancel") { vm.cancelLanPairing() }
                                        .font(.footnote.weight(.semibold))
                                        .buttonStyle(.bordered)
                                        .tint(TroveColor.ink)
                                        .clipShape(Capsule())
                                }
                            }
                            if vm.lanPairing && vm.lanPairingRequest == nil {
                                HStack(spacing: 8) {
                                    ProgressView().controlSize(.small)
                                    Text("Waiting for a nearby device…").font(.footnote).foregroundStyle(TroveColor.muted)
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
                                        .font(.system(size: 15, weight: .bold, design: .monospaced))
                                        .foregroundStyle(TroveColor.ink)
                                    Text("Confirm this matches the code shown on the other device, then approve.")
                                        .font(.caption)
                                        .foregroundStyle(TroveColor.muted)
                                    HStack(spacing: 8) {
                                        Button("Approve") { vm.approveLanPairing() }
                                            .font(.footnote.weight(.bold))
                                            .buttonStyle(.borderedProminent)
                                            .tint(TroveColor.moss)
                                            .foregroundStyle(Color.white)
                                            .clipShape(Capsule())
                                        Button("Decline") { vm.denyLanPairing() }
                                            .font(.footnote.weight(.semibold))
                                            .buttonStyle(.bordered)
                                            .tint(TroveColor.ink)
                                            .clipShape(Capsule())
                                    }
                                }
                                .padding(12)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(TroveColor.paper)
                                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                                .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(TroveColor.amber.opacity(0.5), lineWidth: 1))
                            }
                        }
                    } else {
                        Button {
                            vm.createLanPairingInvite()
                        } label: {
                            Label("Create pairing code", systemImage: "qrcode")
                                .font(.footnote.weight(.bold))
                                .frame(maxWidth: .infinity)
                                .frame(height: 44)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(TroveColor.amber)
                        .foregroundStyle(TroveColor.ink)
                        .clipShape(Capsule())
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
                .padding(16)
                .background(TroveColor.card)
                .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
                .shadow(color: .black.opacity(0.06), radius: 10, y: 4)
                .padding(.top, 14)

                VStack(alignment: .leading, spacing: 10) {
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
                        .labelsHidden()
                        .tint(TroveColor.amber)
                        .disabled(vm.vaultId == nil)
                    }
                    Text(vm.lanStatus ?? "Sync directly with paired devices on this network using Noise-encrypted TCP, without going through the Hub.")
                        .font(.footnote)
                        .foregroundStyle(TroveColor.muted)
                    if !vm.nearbyPeers.isEmpty {
                        Divider()
                        ForEach(vm.nearbyPeers) { peer in
                            HStack(spacing: 10) {
                                Image(systemName: "wifi")
                                    .font(.system(size: 14))
                                    .foregroundStyle(TroveColor.ink2)
                                    .frame(width: 22)
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(deviceName(for: peer.deviceId) ?? peer.name)
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(TroveColor.ink)
                                    Text(peer.address)
                                        .font(.caption2)
                                        .foregroundStyle(TroveColor.muted)
                                }
                                Spacer()
                                Button("Sync") { vm.syncWithLanPeer(peer) }
                                    .font(.footnote.weight(.bold))
                                    .buttonStyle(.borderedProminent)
                                    .tint(TroveColor.amber)
                                    .foregroundStyle(TroveColor.ink)
                                    .clipShape(Capsule())
                                    .disabled(vm.syncing)
                            }
                        }
                    }
                    Divider()
                    Text("Sync by address")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(TroveColor.ink2)
                    HStack(spacing: 8) {
                        Picker("Device", selection: $lanDeviceId) {
                            Text("Device").tag("")
                            ForEach(vm.devices.filter { !$0.isSelf && !$0.revoked }, id: \.deviceId) { device in
                                Text(device.name).tag(device.deviceId)
                            }
                        }
                        .labelsHidden()
                        .tint(TroveColor.ink)
                        TextField("ip:port", text: $lanAddress)
                            .font(.footnote)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .padding(.horizontal, 10)
                            .frame(height: 36)
                            .background(TroveColor.paper)
                            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).stroke(TroveColor.line, lineWidth: 1))
                        Button("Sync") {
                            let name = deviceName(for: lanDeviceId) ?? "LAN peer"
                            vm.syncWithLan(address: lanAddress, deviceId: lanDeviceId, name: name)
                        }
                        .font(.footnote.weight(.bold))
                        .buttonStyle(.borderedProminent)
                        .tint(TroveColor.ink)
                        .clipShape(Capsule())
                        .disabled(
                            vm.syncing
                                || lanAddress.trimmingCharacters(in: .whitespaces).isEmpty
                                || lanDeviceId.isEmpty
                        )
                    }
                }
                .padding(16)
                .background(TroveColor.card)
                .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
                .shadow(color: .black.opacity(0.06), radius: 10, y: 4)
                .padding(.top, 14)
                .onAppear {
                    if lanDeviceId.isEmpty, let first = vm.devices.first(where: { !$0.isSelf && !$0.revoked }) {
                        lanDeviceId = first.deviceId
                    }
                }

                Text("Trusted devices").font(.headline).foregroundStyle(TroveColor.ink).padding(.top, 18).padding(.bottom, 8)
                ForEach(vm.devices, id: \.deviceId) { device in
                    HStack(spacing: 12) {
                        Text(String(device.name.prefix(1)).uppercased())
                            .font(.system(size: 16, weight: .bold)).foregroundStyle(TroveColor.amberSoft)
                            .frame(width: 38, height: 38).background(TroveColor.ink).clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                        VStack(alignment: .leading, spacing: 2) {
                            Text(device.name).font(.subheadline.weight(.semibold)).foregroundStyle(TroveColor.ink)
                            Text("\(device.platform) · \(device.isSelf ? "this iPhone" : "paired")").font(.caption).foregroundStyle(TroveColor.muted)
                        }
                        Spacer()
                        if device.revoked { Text("Revoked").font(.caption2).foregroundStyle(TroveColor.rose) }
                    }
                    .padding(12)
                    .background(TroveColor.card)
                    .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .padding(.bottom, 8)
                }

                HStack(alignment: .top, spacing: 8) {
                    Image(systemName: "lock.fill").foregroundStyle(TroveColor.moss).font(.footnote)
                    Text("Sync uses Noise XX over your own Hub or directly over LAN. No Trove cloud, no analytics.")
                        .font(.footnote).foregroundStyle(TroveColor.muted)
                }
                .padding(.top, 8)
                .padding(.bottom, 24)
            }
            .padding(.horizontal, 18)
        }
        .background(TroveColor.paper.ignoresSafeArea())
    }

    private func detailRow(_ label: String, _ value: String) -> some View {
        HStack(alignment: .top) {
            Text(label).font(.footnote).foregroundStyle(TroveColor.muted).frame(width: 96, alignment: .leading)
            Text(value).font(.footnote.weight(.semibold)).foregroundStyle(TroveColor.ink2).frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func deviceName(for deviceId: String) -> String? {
        vm.devices.first(where: { $0.deviceId == deviceId })?.name
    }
}

struct SettingsView: View {
    @EnvironmentObject private var vm: TroveViewModel
    let onRepair: () -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text("Settings").font(.system(size: 30, weight: .bold, design: .serif)).foregroundStyle(TroveColor.ink).padding(.top, 8)

                settingsCard("Storage", "Files and the ledger live in this app's private storage and are excluded from iCloud backup. \(vm.files.count) files in this library.")

                settingsCard("Sharing", "From any app, tap Share → Trove to save a file through the Trove Share Extension. Open a file's detail sheet to share it back out to another app.")

                VStack(alignment: .leading, spacing: 8) {
                    Text("Pairing").font(.headline).foregroundStyle(TroveColor.ink)
                    Text("Pair with a fresh QR code from Hub → Devices, or clear this vault and join a nearby device with its LAN pairing code.")
                        .font(.footnote).foregroundStyle(TroveColor.ink2).fixedSize(horizontal: false, vertical: true)
                    Button {
                        onRepair()
                    } label: {
                        Text("Re-pair this iPhone…").font(.subheadline.weight(.semibold)).frame(maxWidth: .infinity).frame(height: 42)
                    }
                    .buttonStyle(.bordered)
                    .tint(TroveColor.ink)
                    .clipShape(Capsule())
                    .disabled(vm.syncing)
                }
                .padding(16)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(TroveColor.card)
                .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))

                settingsCard("About", "Trove for iOS 0.1.0 · shared Rust core \(coreVersion()) · built with SwiftUI and UniFFI.")

                Spacer(minLength: 12)
            }
            .padding(.horizontal, 18)
            .padding(.bottom, 24)
        }
        .background(TroveColor.paper.ignoresSafeArea())
    }

    private func settingsCard(_ title: String, _ body: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.headline).foregroundStyle(TroveColor.ink)
            Text(body).font(.footnote).foregroundStyle(TroveColor.ink2).fixedSize(horizontal: false, vertical: true)
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(TroveColor.card)
        .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
    }
}
