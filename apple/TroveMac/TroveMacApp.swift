import AppKit
import SwiftUI
import UserNotifications

@main
struct TroveMacApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate

    var body: some Scene {
        Settings {
            MacSettingsView()
                .environmentObject(MacViewModel.shared)
        }
    }
}

struct MacSettingsView: View {
    @EnvironmentObject private var vm: MacViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                Image("AppMark")
                    .resizable()
                    .frame(width: 44, height: 44)
                    .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                VStack(alignment: .leading, spacing: 2) {
                    Text("Trove").font(.system(size: 22, weight: .bold, design: .serif)).foregroundStyle(TroveColor.ink)
                    Text("Your files, close by.")
                        .font(.footnote)
                        .foregroundStyle(TroveColor.muted)
                }
            }
            Divider()
            Text("Core version \(coreVersion())")
                .font(.footnote)
                .foregroundStyle(TroveColor.ink2)
            Text(vm.hubUrl == nil ? "Not paired with a Hub" : "Hub: \(vm.hubUrl ?? "")")
                .font(.footnote)
                .foregroundStyle(TroveColor.muted)
                .textSelection(.enabled)
            Text("Vault: \(vm.vaultId ?? "—")")
                .font(.footnote)
                .foregroundStyle(TroveColor.muted)
                .textSelection(.enabled)
        }
        .padding(20)
        .frame(width: 420, alignment: .leading)
        .background(TroveColor.paper)
        .preferredColorScheme(.light)
    }
}

/// Monochrome template glyph echoing the Trove app mark: a slightly tilted
/// card (square + text lines) tucked into the rounded tray, with the tray's
/// slot cut out. Drawn at 18×18pt so it reads crisply in the menu bar.
enum TroveMenuBarIcon {
    static let glyphSize: CGFloat = 18

    static func drawGlyph(in rect: NSRect) {
        let s = rect.width / glyphSize
        func r(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat) -> NSRect {
            NSRect(x: rect.minX + x * s, y: rect.minY + y * s, width: w * s, height: h * s)
        }

        // Card tucked behind the tray.
        let card = NSBezierPath()
        card.windingRule = .evenOdd
        card.appendRoundedRect(r(3.9, 6.0, 10.2, 10.8), xRadius: 2.3 * s, yRadius: 2.3 * s)
        card.appendRoundedRect(r(5.2, 13.6, 2.0, 2.0), xRadius: 0.6 * s, yRadius: 0.6 * s)
        for (x, y, w) in [(5.2, 11.8, 6.6), (5.2, 10.0, 4.6), (5.2, 8.2, 5.8)] {
            card.appendRoundedRect(r(x, y, w, 1.05), xRadius: 0.525 * s, yRadius: 0.525 * s)
        }
        let pivot = NSPoint(x: rect.midX, y: rect.minY + 11.4 * s)
        let transform = NSAffineTransform()
        transform.translateX(by: pivot.x, yBy: pivot.y)
        transform.rotate(byDegrees: 5)
        transform.translateX(by: -pivot.x, yBy: -pivot.y)
        card.transform(using: transform as AffineTransform)
        NSColor.black.setFill()
        if let context = NSGraphicsContext.current?.cgContext {
            // Clip the card at the tray line so the tray's slot hole stays open.
            context.saveGState()
            context.clip(to: r(-1.0, 7.3, 20.0, 12.0))
            card.fill()
            context.restoreGState()
        } else {
            card.fill()
        }

        // Rounded tray in front with the slot cut out.
        let tray = NSBezierPath()
        tray.windingRule = .evenOdd
        tray.appendRoundedRect(r(1.5, 1.5, 15.0, 6.3), xRadius: 2.9 * s, yRadius: 2.9 * s)
        tray.appendRoundedRect(r(6.1, 4.8, 5.8, 1.5), xRadius: 0.75 * s, yRadius: 0.75 * s)
        tray.fill()
    }

    static func image() -> NSImage {
        let image = NSImage(size: NSSize(width: glyphSize, height: glyphSize), flipped: false) { rect in
            drawGlyph(in: rect)
            return true
        }
        image.isTemplate = true
        return image
    }
}

enum TroveMenuBarBadge {
    static func image(count: Int) -> NSImage {
        let label = count > 99 ? "99+" : "\(count)"
        let badgeDiameter: CGFloat = label.count > 1 ? 15 : 13
        let width: CGFloat = badgeDiameter + TroveMenuBarIcon.glyphSize
        let height: CGFloat = 20
        let image = NSImage(size: NSSize(width: width, height: height), flipped: false) { _ in
            TroveMenuBarIcon.drawGlyph(in: NSRect(
                x: 1,
                y: 1,
                width: TroveMenuBarIcon.glyphSize,
                height: TroveMenuBarIcon.glyphSize
            ))
            let badgeRect = NSRect(
                x: width - badgeDiameter,
                y: height - badgeDiameter,
                width: badgeDiameter,
                height: badgeDiameter
            )
            NSColor.black.setFill()
            NSBezierPath(ovalIn: badgeRect).fill()
            let font = NSFont.systemFont(ofSize: label.count > 1 ? 8.5 : 9.5, weight: .bold)
            let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: NSColor.black]
            let text = NSAttributedString(string: label, attributes: attributes)
            let textSize = text.size()
            let textRect = NSRect(
                x: badgeRect.midX - textSize.width / 2,
                y: badgeRect.midY - textSize.height / 2,
                width: textSize.width,
                height: textSize.height
            )
            if let context = NSGraphicsContext.current?.cgContext {
                context.saveGState()
                context.setBlendMode(.clear)
                text.draw(in: textRect)
                context.restoreGState()
            }
            return true
        }
        image.isTemplate = true
        return image
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate, NSPopoverDelegate, UNUserNotificationCenterDelegate {
    private var statusItem: NSStatusItem?
    private let popover = NSPopover()
    private var mainWindow: NSWindow?
    private var observers: [NSObjectProtocol] = []

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.appearance = NSAppearance(named: .aqua)
        let notificationCenter = UNUserNotificationCenter.current()
        notificationCenter.delegate = self
        notificationCenter.requestAuthorization(options: [.alert, .sound]) { _, _ in }
        setupStatusItem()
        setupPopover()
        setupNotifications()
        MainActor.assumeIsolated { self.configureViewModel() }
        showMainWindow()
        NSApp.activate(ignoringOtherApps: true)
        MainActor.assumeIsolated {
            MacViewModel.shared.markAllFilesSeen()
        }
    }

    @MainActor
    private func configureViewModel() {
        let model = MacViewModel.shared
        model.isUserViewingTrove = { [weak self] in
            guard let self else { return false }
            if self.popover.isShown { return true }
            if let window = self.mainWindow {
                return window.isVisible && window.isKeyWindow && NSApp.isActive
            }
            return false
        }
        model.onUnseenChanged = { [weak self] count in
            MainActor.assumeIsolated {
                self?.updateBadge(count)
            }
        }
        model.onNewFilesDetected = { [weak self] files in
            self?.postNewFileNotification(files)
        }
        updateBadge(model.unseenCount)
    }

    private func setupNotifications() {
        let center = NotificationCenter.default
        observers.append(
            center.addObserver(forName: .troveOpenMainWindow, object: nil, queue: .main) { [weak self] _ in
                self?.popover.performClose(nil)
                MainActor.assumeIsolated { MacViewModel.shared.markAllFilesSeen() }
                self?.showMainWindow()
            }
        )
        observers.append(
            center.addObserver(forName: NSWindow.didBecomeKeyNotification, object: nil, queue: .main) { [weak self] note in
                guard let self, let window = note.object as? NSWindow, window === self.mainWindow else { return }
                MainActor.assumeIsolated { MacViewModel.shared.markAllFilesSeen() }
            }
        )
    }

    @MainActor
    private func postNewFileNotification(_ files: [FileSummary]) {
        guard !files.isEmpty else { return }
        if MacViewModel.shared.chimeEnabled {
            playNewFileChime()
        }
        let content = UNMutableNotificationContent()
        content.title = files.count == 1 ? "New file in Trove" : "\(files.count) new files in Trove"
        if files.count == 1 {
            content.body = files[0].name
        } else {
            content.body = "\(files[0].name) and \(files.count - 1) more"
        }
        // The chime is played explicitly above so it also works when
        // notification permission is denied or alerts are muted.
        content.sound = nil
        let request = UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)
        UNUserNotificationCenter.current().add(request)
    }

    private func playNewFileChime() {
        if let sound = NSSound(named: NSSound.Name("Glass")) {
            sound.stop()
            sound.play()
        } else {
            NSSound.beep()
        }
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .list, .sound])
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                MacViewModel.shared.markAllFilesSeen()
                self.showMainWindow()
            }
            completionHandler()
        }
    }

    private func updateBadge(_ count: Int) {
        guard let button = statusItem?.button else { return }
        if count <= 0 {
            button.image = TroveMenuBarIcon.image()
            button.title = ""
            button.toolTip = "Trove"
            return
        }
        button.image = TroveMenuBarBadge.image(count: count)
        button.title = ""
        button.toolTip = count == 1 ? "1 new file" : "\(count) new files"
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag {
            showMainWindow()
        }
        return true
    }

    private func setupStatusItem() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        if let button = item.button {
            button.image = TroveMenuBarIcon.image()
            button.toolTip = "Trove"
            button.target = self
            button.action = #selector(togglePopover(_:))
            button.sendAction(on: [.leftMouseUp, .rightMouseUp])
        }
        statusItem = item
    }

    private func setupPopover() {
        popover.behavior = .transient
        popover.appearance = NSAppearance(named: .aqua)
        popover.animates = true
        popover.delegate = self
        popover.contentSize = NSSize(width: 360, height: 520)
        popover.contentViewController = NSHostingController(
            rootView: MenuBarView().environmentObject(MacViewModel.shared)
        )
    }

    @objc private func togglePopover(_ sender: Any?) {
        if popover.isShown {
            popover.performClose(sender)
        } else if let button = statusItem?.button {
            MainActor.assumeIsolated { MacViewModel.shared.onPopoverShown() }
            popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
            popover.contentViewController?.view.window?.makeKey()
        }
    }

    func popoverDidShow(_ notification: Notification) {
        MainActor.assumeIsolated { MacViewModel.shared.onPopoverShown() }
    }

    func showMainWindow() {
        if mainWindow == nil {
            let hosting = NSHostingController(
                rootView: RootView().environmentObject(MacViewModel.shared)
            )
            let window = NSWindow(
                contentRect: NSRect(x: 0, y: 0, width: 1180, height: 760),
                styleMask: [.titled, .closable, .miniaturizable, .resizable],
                backing: .buffered,
                defer: false
            )
            window.title = "Trove"
            window.appearance = NSAppearance(named: .aqua)
            window.backgroundColor = NSColor(red: 0.972, green: 0.949, blue: 0.906, alpha: 1)
            window.titlebarAppearsTransparent = true
            window.contentViewController = hosting
            window.setFrameAutosaveName("TroveMainWindow")
            window.minSize = NSSize(width: 960, height: 620)
            window.isReleasedWhenClosed = false
            window.tabbingMode = .disallowed
            window.center()
            mainWindow = window
        }
        mainWindow?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    deinit {
        observers.forEach { NotificationCenter.default.removeObserver($0) }
    }
}
