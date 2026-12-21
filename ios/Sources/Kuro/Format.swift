import Foundation
import KuroCore

/// Texty pro UI – stejné jako na Androidu (ui/common/Format.kt).
enum Format {
    static func lang(_ iso: String) -> String {
        switch iso {
        case "cs": return "CZ"
        case "sk": return "SK"
        case "en": return "EN"
        case "ja": return "JP"
        default: return iso.uppercased()
        }
    }

    static func size(_ bytes: Int64) -> String {
        let gb = Double(bytes) / 1e9
        if gb >= 1 { return String(format: "%.1f GB", gb) }
        return String(format: "%.0f MB", Double(bytes) / 1e6)
    }

    static func runtime(_ min: Int32) -> String {
        min >= 60 ? "\(min / 60) h \(min % 60) min" : "\(min) min"
    }

    static func provider(_ p: Provider) -> String {
        switch p {
        case .webshare: return "Webshare"
        case .prehrajTo: return "Přehraj.to"
        case .hellspy: return "Hellspy"
        }
    }

    static func languageLine(_ s: StreamInfo) -> String {
        guard s.langExplicit else { return "zvuk neuveden" }
        var parts: [String] = []
        if !s.audioLangs.isEmpty {
            parts.append((s.dubbed ? "dabing " : "") + s.audioLangs.map(lang).joined(separator: " + "))
        }
        if !s.subLangs.isEmpty {
            parts.append("titulky " + s.subLangs.map(lang).joined(separator: ", "))
        }
        return parts.isEmpty ? "originál" : parts.joined(separator: " · ")
    }

    static func quality(_ s: StreamInfo) -> String {
        var q: [String] = []
        if let h = s.height { q.append(h >= 2160 ? "4K" : "\(h)p") }
        if let hdr = s.hdr { q.append(hdr) }
        if let src = s.source { q.append(src) }
        return q.joined(separator: " · ")
    }

    /// Jazyk stopy z mpv ("cze", "eng", …) → "CZ", "EN".
    static func trackLang(_ code: String) -> String {
        switch code.lowercased() {
        case "": return ""
        case "cze", "ces", "cs": return "CZ"
        case "slo", "slk", "sk": return "SK"
        case "eng", "en": return "EN"
        case "jpn", "ja": return "JP"
        case "ger", "deu", "de": return "DE"
        case "pol", "pl": return "PL"
        case "hun", "hu": return "HU"
        case "rus", "ru": return "RU"
        default: return code.uppercased()
        }
    }

    /// "2024 · seriál", "anime", …
    static func cardSubtitle(_ c: TitleCard) -> String {
        [c.year.map { String($0) }, c.anime ? "anime" : (c.kind == .series ? "seriál" : "film")]
            .compactMap { $0 }.joined(separator: " · ")
    }

    /// "2024-05-01" → "1. 5. 2024".
    static func date(_ iso: String) -> String {
        let p = iso.prefix(10).split(separator: "-").compactMap { Int($0) }
        return p.count == 3 ? "\(p[2]). \(p[1]). \(p[0])" : iso
    }

    static func episodeLabel(season: Int32, episode: Int32) -> String {
        "S\(String(format: "%02d", season))E\(String(format: "%02d", episode))"
    }
}
