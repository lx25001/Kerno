import SwiftUI
import UIKit

enum KernoThemePreference: String, CaseIterable, Identifiable {
    case system
    case light
    case dark

    var id: String { rawValue }

    var label: String {
        switch self {
        case .system: return "跟随系统"
        case .light: return "浅色纸面"
        case .dark: return "深炭黑"
        }
    }

    var colorScheme: ColorScheme? {
        switch self {
        case .system: return nil
        case .light: return .light
        case .dark: return .dark
        }
    }

    var uiInterfaceStyle: UIUserInterfaceStyle {
        switch self {
        case .system: return .unspecified
        case .light: return .light
        case .dark: return .dark
        }
    }

    /// Applies theme immediately to all active UIWindows (including open sheets, nav bars, and resetting to .unspecified for system mode).
    @MainActor
    func applyToWindows() {
        let style = uiInterfaceStyle
        for scene in UIApplication.shared.connectedScenes {
            guard let windowScene = scene as? UIWindowScene else { continue }
            for window in windowScene.windows {
                UIView.transition(
                    with: window,
                    duration: 0.18,
                    options: .transitionCrossDissolve,
                    animations: {
                        window.overrideUserInterfaceStyle = style
                    }
                )
            }
        }
    }
}

enum KernoFontStyle: String, CaseIterable, Identifiable {
    case sans
    case serif
    case mono

    var id: String { rawValue }

    var label: String {
        switch self {
        case .sans: return "无衬线"
        case .serif: return "书卷衬线"
        case .mono: return "等宽"
        }
    }

    func font(size: CGFloat, weight: Font.Weight = .regular) -> Font {
        switch self {
        case .sans: return .system(size: size, weight: weight, design: .default)
        case .serif: return .system(size: size, weight: weight, design: .serif)
        case .mono: return .system(size: size, weight: weight, design: .monospaced)
        }
    }
}

struct KernoPalette {
    let background: Color
    let surface: Color
    let sidebar: Color
    let foreground: Color
    let muted: Color
    let border: Color
    let codeBackground: Color
    let accent: Color

    static func forScheme(_ scheme: ColorScheme) -> KernoPalette {
        if scheme == .dark {
            return KernoPalette(
                background: Color(hex: 0x191918),
                surface: Color(hex: 0x20201E),
                sidebar: Color(hex: 0x141413),
                foreground: Color(hex: 0xE6E5E0),
                muted: Color(hex: 0x9A9890),
                border: Color(hex: 0x2E2E2B),
                codeBackground: Color(hex: 0x232321),
                accent: Color(hex: 0xE0633F)
            )
        }
        return KernoPalette(
            background: Color(hex: 0xFCFBF9),
            surface: Color(hex: 0xFFFFFF),
            sidebar: Color(hex: 0xF5F4EF),
            foreground: Color(hex: 0x1E1E1D),
            muted: Color(hex: 0x6F6D66),
            border: Color(hex: 0xE6E4DD),
            codeBackground: Color(hex: 0xF3F2EC),
            accent: Color(hex: 0xD9532F)
        )
    }
}

extension Color {
    init(hex: UInt32) {
        let r = Double((hex >> 16) & 0xFF) / 255.0
        let g = Double((hex >> 8) & 0xFF) / 255.0
        let b = Double(hex & 0xFF) / 255.0
        self.init(red: r, green: g, blue: b)
    }
}
