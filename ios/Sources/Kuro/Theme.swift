import SwiftUI

/// Barvy Kuro – stejné jako Android (ui/theme/Theme.kt) a desktop.
enum Theme {
    static let accent = Color(hex: 0xE5484D)
    static let accentDim = Color(hex: 0x8C2A2E)
    static let background = Color(hex: 0x0B0A0D)
    static let surface = Color(hex: 0x141217)
    static let surfaceHigh = Color(hex: 0x1D1A21)
    static let onSurface = Color(hex: 0xF2EFF4)
    static let muted = Color(hex: 0xA19BA8)
}

extension Color {
    init(hex: UInt32) {
        self.init(
            red: Double((hex >> 16) & 0xFF) / 255,
            green: Double((hex >> 8) & 0xFF) / 255,
            blue: Double(hex & 0xFF) / 255
        )
    }
}

extension View {
    /// Tmavé pozadí Kuro pod seznamy a scroll view.
    func kuroBackground() -> some View {
        scrollContentBackground(.hidden)
            .background(Theme.background.ignoresSafeArea())
    }
}

/// Tlačítka Kuro: vlastní vzhled místo systémových stylů (ty na iOS
/// kreslí kolem tlačítek obrysy v barvě akcentu).
struct KuroButtonStyle: ButtonStyle {
    enum Kind { case primary, secondary }
    var kind: Kind = .primary
    var expand = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(.white)
            .padding(.horizontal, 18)
            .padding(.vertical, 11)
            .frame(maxWidth: expand ? .infinity : nil)
            .background(
                kind == .primary ? Theme.accent : Color.white.opacity(0.14),
                in: RoundedRectangle(cornerRadius: 10)
            )
            .opacity(configuration.isPressed ? 0.7 : 1)
            .contentShape(RoundedRectangle(cornerRadius: 10))
    }
}

/// Přepínač ve tvaru "pilulky" (sekce na domovské stránce, série).
struct Chip: View {
    let text: String
    let selected: Bool
    var onDark = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(text)
                .font(.subheadline.weight(.medium))
                .foregroundStyle(.white)
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
                .frame(minHeight: 40)
                .background(
                    selected ? Theme.accent : (onDark ? Color.black.opacity(0.45) : Theme.surfaceHigh),
                    in: Capsule()
                )
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
    }
}

/// Výška horního okraje (výřez, Dynamic Island) – pro obsah pod průhlednou lištou.
@MainActor
enum Screen {
    static var topInset: CGFloat {
        let scene = UIApplication.shared.connectedScenes.first { $0 is UIWindowScene } as? UIWindowScene
        return scene?.windows.first { $0.isKeyWindow }?.safeAreaInsets.top
            ?? scene?.windows.first?.safeAreaInsets.top ?? 47
    }
}

/// Plakát s náhradou, když obrázek není nebo se nenačte.
struct Poster: View {
    let url: String?
    let title: String
    var corner: CGFloat = 10

    var body: some View {
        // Obrázek vyplní rámec, který dostane, ale sám ho nezvětší:
        // scaledToFill by jinak udělal stránku širší než displej.
        Color.clear.overlay {
            image
        }
        .clipShape(RoundedRectangle(cornerRadius: corner))
    }

    private var image: some View {
        AsyncImage(url: url.flatMap(URL.init(string:))) { phase in
            switch phase {
            case let .success(img):
                img.resizable().scaledToFill()
            default:
                ZStack {
                    Theme.surfaceHigh
                    Text(title)
                        .font(.caption2)
                        .foregroundStyle(Theme.muted)
                        .multilineTextAlignment(.center)
                        .padding(6)
                }
            }
        }
    }
}
