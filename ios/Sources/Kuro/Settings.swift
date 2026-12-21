import Foundation
import KuroCore
import Security

/// Druh obsahu, který jde v nastavení skrýt (jako Android data/Settings.kt).
enum ContentKind: String, CaseIterable, Identifiable {
    case MOVIES, SERIES, ANIME
    var id: String { rawValue }
    var label: String {
        switch self {
        case .MOVIES: return "Filmy"
        case .SERIES: return "Seriály"
        case .ANIME: return "Anime"
        }
    }
}

/// Nastavení aplikace. Klíče a hodnoty jsou stejné jako na Androidu a
/// desktopu, takže záloha i synchronizace fungují napříč zařízeními.
@Observable
final class KuroSettings {
    static let maxTitlesOptions = [1000, 3000, 10000]
    private let d = UserDefaults.standard

    private enum K {
        static let maxTitles = "max_titles"
        static let disabled = "disabled_providers"
        static let hidden = "hidden_content"
        static let contentAt = "content_at"
        static let wifiOnly = "download_wifi_only"
    }

    var maxTitles: Int {
        didSet { d.set(maxTitles, forKey: K.maxTitles) }
    }

    /// Stahovat jen přes Wi-Fi (výchozí ano).
    var downloadWifiOnly: Bool {
        didSet { d.set(downloadWifiOnly, forKey: K.wifiOnly) }
    }

    /// Výchozí: Webshare vypnutý (potřebuje účet), zapne ho přihlášení.
    var disabledProviders: Set<Provider> {
        didSet { d.set(disabledProviders.map(Self.name).joined(separator: ","), forKey: K.disabled) }
    }

    /// Výchozí: anime skryté.
    var hiddenContent: Set<ContentKind> {
        didSet {
            d.set(hiddenContent.map(\.rawValue).joined(separator: ","), forKey: K.hidden)
            if !applyingSync { d.set(Self.nowMs(), forKey: K.contentAt) }
        }
    }

    var contentAt: Int64 { Int64(d.double(forKey: K.contentAt)) }
    private var applyingSync = false

    init() {
        let m = d.integer(forKey: K.maxTitles)
        maxTitles = Self.maxTitlesOptions.contains(m) ? m : 3000
        downloadWifiOnly = d.object(forKey: K.wifiOnly) as? Bool ?? true
        disabledProviders = d.string(forKey: K.disabled).map(Self.providers) ?? [.webshare]
        hiddenContent = d.string(forKey: K.hidden).map(Self.kinds) ?? [.ANIME]
    }

    /// Ukázat titul? Anime se řídí přepínačem Anime, ne Filmy/Seriály.
    func shows(_ card: TitleCard) -> Bool {
        let c: ContentKind = card.anime ? .ANIME : (card.kind == .movie ? .MOVIES : .SERIES)
        return !hiddenContent.contains(c)
    }

    // MARK: synchronizace a záloha

    func toSync() -> [String: String] { [K.hidden: hiddenContent.map(\.rawValue).joined(separator: ",")] }

    func applySync(_ map: [String: String], at: Int64) {
        guard let raw = map[K.hidden] else { return }
        let h = Self.kinds(raw)
        guard h.count < ContentKind.allCases.count else { return }
        applyingSync = true
        hiddenContent = h
        applyingSync = false
        d.set(Double(at), forKey: K.contentAt)
    }

    func toBackup() -> [String: String] {
        [
            K.maxTitles: String(maxTitles),
            K.wifiOnly: String(downloadWifiOnly),
            K.disabled: disabledProviders.map(Self.name).joined(separator: ","),
            K.hidden: hiddenContent.map(\.rawValue).joined(separator: ","),
        ]
    }

    func applyBackup(_ map: [String: String]) {
        if let m = map[K.maxTitles].flatMap(Int.init), Self.maxTitlesOptions.contains(m) { maxTitles = m }
        if let w = map[K.wifiOnly].flatMap(Bool.init) { downloadWifiOnly = w }
        if let raw = map[K.hidden] {
            let h = Self.kinds(raw)
            if h.count < ContentKind.allCases.count { hiddenContent = h }
        }
        if let raw = map[K.disabled] { disabledProviders = Self.providers(raw) }
    }

    // MARK: převody (názvy jako Kotlin enum: WEBSHARE, PREHRAJ_TO, HELLSPY)

    static func name(_ p: Provider) -> String {
        switch p {
        case .webshare: return "WEBSHARE"
        case .prehrajTo: return "PREHRAJ_TO"
        case .hellspy: return "HELLSPY"
        }
    }

    static let allProviders: [Provider] = [.webshare, .prehrajTo, .hellspy]

    private static func providers(_ raw: String) -> Set<Provider> {
        Set(raw.split(separator: ",").compactMap { n in
            allProviders.first { name($0) == n.trimmingCharacters(in: .whitespaces) }
        })
    }

    private static func kinds(_ raw: String) -> Set<ContentKind> {
        Set(raw.split(separator: ",").compactMap { ContentKind(rawValue: $0.trimmingCharacters(in: .whitespaces)) })
    }

    static func nowMs() -> Double { (Date().timeIntervalSince1970 * 1000).rounded() }
}

/// Token k Webshare v klíčence (Keychain), ne v UserDefaults.
enum TokenVault {
    private static let service = "app.kuro.webshare"

    static func load() -> String? {
        var out: CFTypeRef?
        let q: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess,
              let data = out as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    static func save(_ token: String?) {
        let base: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
        ]
        SecItemDelete(base as CFDictionary)
        guard let token, let data = token.data(using: .utf8) else { return }
        var add = base
        add[kSecValueData as String] = data
        add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        SecItemAdd(add as CFDictionary, nil)
    }
}
