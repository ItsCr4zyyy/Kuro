import Foundation
import KuroCore
import UIKit

/// Synchronizace s Kuro na počítači v domácí síti (logika v Rust core),
/// stejně jako Android (sync/SyncManager.kt).
///
/// iPhone jen odpovídá: dokud je aplikace otevřená a je s čím
/// synchronizovat, poslouchá v síti a počítač si ho najde sám.
@Observable
final class SyncManager: SyncHost, @unchecked Sendable {
    @ObservationIgnored private weak var app: AppModel?
    @ObservationIgnored private var foreground = false
    @ObservationIgnored private var running = false

    private(set) var peers: [SyncPeer] = []
    /// Zvýší se po každé synchronizaci (obrazovky se načtou znovu).
    private(set) var version = 0
    /// Poslední výsledek pro nastavení.
    private(set) var status: String?
    /// Uživatel čeká na přihlášení z počítače.
    private(set) var wantLogin = false
    /// Zpráva pro přihlašovací obrazovku.
    private(set) var loginMessage: String?

    init(app: AppModel) {
        self.app = app
        peers = (try? app.core?.syncPeers()) ?? []
    }

    func setForeground(_ on: Bool) {
        foreground = on
        update()
    }

    private func update() {
        let should = foreground && !peers.isEmpty
        guard should != running, let core = app?.core else { return }
        if should {
            do {
                try core.syncServeStart(host: self)
                running = true
            } catch {
                status = "Synchronizace nejde spustit: \(error.kuroMessage)"
            }
        } else {
            core.syncServeStop()
            running = false
        }
    }

    func refreshPeers() {
        peers = (try? app?.core?.syncPeers()) ?? []
        update()
    }

    /// Text z QR kódu nebo opsaný kód.
    func pair(_ text: String) throws {
        guard let core = app?.core else { return }
        let peer = try core.syncPairAccept(text: text.trimmingCharacters(in: .whitespacesAndNewlines))
        status = "Spárováno s \(peer.name). Synchronizace proběhne, jakmile tě počítač najde (do půl minuty)."
        refreshPeers()
    }

    func unpair(_ id: String) {
        try? app?.core?.syncUnpair(id: id)
        status = nil
        refreshPeers()
    }

    func addresses() -> [String] { app?.core?.syncLocalAddresses() ?? [] }

    func requestLogin(_ on: Bool) {
        loginMessage = nil
        wantLogin = on
    }

    // MARK: SyncHost (volá Rust z vlastního vlákna)

    func localState() -> SyncLocal {
        DispatchQueue.main.sync {
            SyncLocal(
                name: UIDevice.current.name,
                settings: app?.settings.toSync() ?? [:],
                settingsAt: app?.settings.contentAt ?? 0,
                wantLogin: wantLogin && !(app?.core?.isWebshareLoggedIn() ?? false)
            )
        }
    }

    func onSynced(result: SyncResult) {
        DispatchQueue.main.async { self.apply(result) }
    }

    func onError(message: String) {
        DispatchQueue.main.async { self.status = "Synchronizace se nepovedla: \(message)" }
    }

    private func apply(_ r: SyncResult) {
        guard let app else { return }
        if let s = r.settings { app.settings.applySync(s, at: r.settingsAt) }
        if let login = r.login { app.logIn(token: login) }
        if wantLogin {
            wantLogin = false
            if r.login == nil && !(app.core?.isWebshareLoggedIn() ?? false) {
                loginMessage = "Počítač není přihlášený k Webshare. Přihlas se tam, nebo tady jménem a heslem."
            }
        }
        var what: [String] = []
        if r.watchlist > 0 { what.append(Self.count(r.watchlist, "oblíbený", "oblíbené", "oblíbených")) }
        if r.watchlistRemoved > 0 {
            what.append(Self.count(r.watchlistRemoved, "odebraný z oblíbených", "odebrané z oblíbených",
                                   "odebraných z oblíbených"))
        }
        if r.progress > 0 { what.append(Self.count(r.progress, "pozice", "pozice", "pozic")) }
        if r.login != nil { what.append("přihlášení k Webshare") }
        status = what.isEmpty
            ? "Synchronizováno s \(r.peerName) (nic nového)."
            : "Synchronizováno s \(r.peerName): nově \(what.joined(separator: ", "))."
        peers = (try? app.core?.syncPeers()) ?? []
        version += 1
    }

    /// "1 pozice", "3 pozice", "5 pozic".
    private static func count(_ n: UInt32, _ one: String, _ few: String, _ many: String) -> String {
        "\(n) " + (n == 1 ? one : (2...4).contains(n) ? few : many)
    }
}
