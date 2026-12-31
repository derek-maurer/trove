import SwiftUI

enum TroveColor {
    static let ink = Color(hex: 0x211C16)
    static let ink2 = Color(hex: 0x463E34)
    static let muted = Color(hex: 0x7D7264)
    static let paper = Color(hex: 0xF8F2E7)
    static let paper2 = Color(hex: 0xEFE8DB)
    static let card = Color(hex: 0xFFFDF8)
    static let line = Color(hex: 0xE3D8C7)
    static let amber = Color(hex: 0xE58A2B)
    static let amberDeep = Color(hex: 0xB86412)
    static let amberSoft = Color(hex: 0xFBE7CD)
    static let amberWash = Color(hex: 0xFDF1DF)
    static let moss = Color(hex: 0x3E7A5A)
    static let mossSoft = Color(hex: 0xE2EFE5)
    static let blue = Color(hex: 0x3E6FB0)
    static let blueSoft = Color(hex: 0xE4ECF5)
    static let violet = Color(hex: 0x6E5BB8)
    static let violetSoft = Color(hex: 0xECE7F7)
    static let rose = Color(hex: 0xB8555B)
    static let roseSoft = Color(hex: 0xF6E4E3)
}

extension Color {
    init(hex: UInt32) {
        self.init(
            .sRGB,
            red: Double((hex >> 16) & 0xFF) / 255.0,
            green: Double((hex >> 8) & 0xFF) / 255.0,
            blue: Double(hex & 0xFF) / 255.0,
            opacity: 1.0
        )
    }
}

let allMacCategories: [Category] = [.screenshots, .photos, .documents, .media, .archives, .other]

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

func categoryBadge(_ category: Category) -> Color {
    switch category {
    case .screenshots: return Color(hex: 0xF6E7C9)
    case .photos: return TroveColor.mossSoft
    case .documents: return TroveColor.blueSoft
    case .media: return TroveColor.violetSoft
    case .archives: return TroveColor.roseSoft
    case .other: return TroveColor.paper2
    }
}

func categoryInk(_ category: Category) -> Color {
    switch category {
    case .screenshots: return Color(hex: 0x8A5A14)
    case .photos: return Color(hex: 0x2C5D43)
    case .documents: return Color(hex: 0x2F5A93)
    case .media: return Color(hex: 0x55449B)
    case .archives: return Color(hex: 0x8E3B41)
    case .other: return TroveColor.ink2
    }
}

func categoryGradient(_ category: Category) -> LinearGradient {
    let colors: [Color]
    switch category {
    case .screenshots: colors = [Color(hex: 0xF5E4C3), Color(hex: 0xEBD3A7)]
    case .photos: colors = [Color(hex: 0xD8EBDF), Color(hex: 0xB9D9C5)]
    case .documents: colors = [Color(hex: 0xDCE8F5), Color(hex: 0xC2D6EB)]
    case .media: colors = [Color(hex: 0xE6E0F7), Color(hex: 0xD0C5EE)]
    case .archives: colors = [Color(hex: 0xF5DEDC), Color(hex: 0xEAC8C5)]
    case .other: colors = [TroveColor.paper2, Color(hex: 0xE4DAC9)]
    }
    return LinearGradient(colors: colors, startPoint: .topLeading, endPoint: .bottomTrailing)
}

func formatBytes(_ bytes: UInt64) -> String {
    let value = Double(bytes)
    if value >= 1_073_741_824 { return String(format: "%.2f GB", value / 1_073_741_824) }
    if value >= 1_048_576 { return String(format: "%.1f MB", value / 1_048_576) }
    if value >= 1024 { return String(format: "%.0f KB", value / 1024) }
    return "\(bytes) B"
}

func relativeAge(millis: UInt64) -> String {
    let date = Date(timeIntervalSince1970: Double(millis) / 1000.0)
    let formatter = RelativeDateTimeFormatter()
    formatter.unitsStyle = .abbreviated
    return formatter.localizedString(for: date, relativeTo: Date())
}

func platformLabel(_ platform: String) -> String {
    switch platform {
    case "ios": return "iPhone"
    case "android": return "Android"
    case "macos": return "Mac"
    case "hub": return "Hub"
    default: return platform.capitalized
    }
}

func deviceSymbol(_ platform: String) -> String {
    switch platform {
    case "ios": return "iphone"
    case "android": return "phone"
    case "macos": return "laptopcomputer"
    case "hub": return "server.rack"
    default: return "desktopcomputer"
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
