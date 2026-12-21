import Foundation

// Ručně psaný doplněk ke generované vrstvě (kuro_ffi.swift): KuroError je
// v ní interní a jeho text je technický, tak tady jsou české hlášky pro UI.

/// Druh chyby z Rust core, jak ho potřebuje aplikace.
public enum KuroFailure: Equatable {
    case network
    case authExpired
    case badCredentials
    case notLoggedIn
    case notFound
    case other
}

extension Error {
    /// Druh chyby z core (nil = jiná chyba než z core).
    public var kuroFailure: KuroFailure? {
        guard let e = self as? KuroError else { return nil }
        switch e {
        case .Network: return .network
        case .AuthExpired: return .authExpired
        case .BadCredentials: return .badCredentials
        case .NotLoggedIn: return .notLoggedIn
        case .NotFound: return .notFound
        case .Provider, .Other: return .other
        }
    }

    /// Česká hláška pro uživatele (stejné texty jako na Androidu).
    public var kuroMessage: String {
        guard let e = self as? KuroError else { return localizedDescription }
        switch e {
        case .Network: return "Nejde se připojit. Zkontroluj internet."
        case .AuthExpired: return "Přihlášení k Webshare vypršelo. Přihlas se znovu v Nastavení."
        case .BadCredentials: return "Špatné jméno nebo heslo."
        case .NotLoggedIn: return "Webshare potřebuje přihlášení (Nastavení)."
        case .NotFound: return "Nenalezeno."
        case let .Provider(provider, _, msg): return "\(provider): \(msg)"
        case let .Other(msg): return msg
        }
    }
}
