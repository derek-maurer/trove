import SwiftUI
import UIKit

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

@main
struct TroveApp: App {
    @StateObject private var vm = TroveViewModel()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(vm)
                .preferredColorScheme(.light)
                .onChange(of: scenePhase) { _, phase in
                    if phase == .active { vm.onForeground() }
                }
        }
    }
}

struct RootView: View {
    @EnvironmentObject private var vm: TroveViewModel

    var body: some View {
        ZStack {
            TroveColor.paper.ignoresSafeArea()
            if vm.loading {
                LoadingView()
            } else if vm.needsOnboarding {
                OnboardingView()
            } else {
                MainTabView()
            }
        }
        .tint(TroveColor.ink)
    }
}

struct LoadingView: View {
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
