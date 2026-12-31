import SwiftUI
import UniformTypeIdentifiers

extension Notification.Name {
    static let troveOpenMainWindow = Notification.Name("trove.openMainWindow")
}

@MainActor
func openMainWindowFromPopover(select file: FileSummary? = nil) {
    if let file {
        MacViewModel.shared.select(file)
    }
    NotificationCenter.default.post(name: .troveOpenMainWindow, object: nil)
}

extension View {
    /// Makes a row/card a real file drag source. The original file is exported
    /// to the cache with its original name, then handed out as a `public.file-url`
    /// item provider — destinations such as Finder, Mail, Preview and Electron
    /// apps (e.g. the OpenCode composer) receive a real file it can read.
    @ViewBuilder
    func troveFileDrag(enabled: Bool = true, url: @escaping () -> URL?) -> some View {
        if enabled {
            self.onDrag {
                guard let fileURL = url(), let provider = NSItemProvider(contentsOf: fileURL) else {
                    return NSItemProvider()
                }
                return provider
            }
        } else {
            self
        }
    }
}

/// Visual drag grip shown on local recent rows. The whole row is draggable.
struct FileDragGrip: View {
    let file: FileSummary

    private var draggable: Bool { file.localAvailable && !file.trashed }

    var body: some View {
        Image(systemName: draggable ? "circle.grid.3x3.fill" : "icloud.and.arrow.down")
            .font(.system(size: 13))
            .foregroundStyle(TroveColor.muted.opacity(draggable ? 0.75 : 0.65))
            .frame(width: 24, height: 30)
            .help(draggable ? "Drag into another app" : "On Hub only")
    }
}
