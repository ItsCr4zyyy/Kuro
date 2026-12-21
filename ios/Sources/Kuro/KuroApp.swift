import SwiftUI
import KuroCore

@main
struct KuroApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @State private var model = AppModel()
    @Environment(\.scenePhase) private var phase

    init() {
        // Tmavé lišty v barvách Kuro (jinak iOS dává šedé průhledné).
        let bar = UINavigationBarAppearance()
        bar.configureWithOpaqueBackground()
        bar.backgroundColor = UIColor(Theme.background)
        bar.shadowColor = .clear
        bar.titleTextAttributes = [.foregroundColor: UIColor(Theme.onSurface)]
        bar.largeTitleTextAttributes = [.foregroundColor: UIColor(Theme.onSurface)]
        UINavigationBar.appearance().standardAppearance = bar
        UINavigationBar.appearance().scrollEdgeAppearance = bar
        UINavigationBar.appearance().compactAppearance = bar

        let tab = UITabBarAppearance()
        tab.configureWithOpaqueBackground()
        tab.backgroundColor = UIColor(Theme.surface)
        UITabBar.appearance().standardAppearance = tab
        UITabBar.appearance().scrollEdgeAppearance = tab
    }

    var body: some Scene {
        WindowGroup {
            Group {
                if model.core != nil {
                    RootView()
                        .environment(model)
                        .environment(\.kuro, model.core)
                } else {
                    ContentUnavailableView(
                        "Kuro se nespustilo",
                        systemImage: "exclamationmark.triangle",
                        description: Text(model.error ?? "")
                    )
                }
            }
            .preferredColorScheme(.dark)
            .tint(Theme.accent)
        }
        .onChange(of: phase, initial: true) { _, p in
            model.sync?.setForeground(p == .active)
        }
    }
}

/// Orientace: aplikace na výšku, přehrávač na šířku.
final class AppDelegate: NSObject, UIApplicationDelegate {
    static var orientations: UIInterfaceOrientationMask = .portrait

    func application(_ application: UIApplication,
                     supportedInterfaceOrientationsFor window: UIWindow?) -> UIInterfaceOrientationMask {
        Self.orientations
    }

    /// Stahování dokončené na pozadí: systém aplikaci probudí a čeká na zavolání.
    func application(_ application: UIApplication, handleEventsForBackgroundURLSession identifier: String,
                     completionHandler: @escaping () -> Void) {
        if identifier == DownloadManager.sessionId { DownloadManager.backgroundCompletion = completionHandler }
    }

    /// Přepne povolené orientace a otočí obrazovku.
    static func rotate(landscape: Bool) {
        orientations = landscape ? .landscape : .portrait
        guard let scene = UIApplication.shared.connectedScenes.first(where: { $0 is UIWindowScene }) as? UIWindowScene
        else { return }
        for w in scene.windows { w.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations() }
        scene.requestGeometryUpdate(.iOS(interfaceOrientations: orientations)) { _ in }
    }
}

/// Jedna instance Rust core na celou aplikaci + nastavení a synchronizace.
@Observable
final class AppModel {
    @ObservationIgnored let core: KuroCore?
    let error: String?
    let settings = KuroSettings()
    @ObservationIgnored private(set) var sync: SyncManager?
    @ObservationIgnored private(set) var downloads: DownloadManager?
    /// Přihlášení k Webshare (mění se v nastavení a synchronizací).
    private(set) var loggedIn = false

    init() {
        do {
            let dir = try FileManager.default.url(
                for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true
            )
            // Náhodné id zařízení (Webshare podle něj počítá zařízení), jako na Androidu.
            let key = "device_id"
            let deviceId = UserDefaults.standard.string(forKey: key) ?? {
                let id = UUID().uuidString.lowercased()
                UserDefaults.standard.set(id, forKey: key)
                return id
            }()
            let core = try KuroCore(dbPath: dir.appendingPathComponent("kuro.db").path, deviceId: deviceId)
            core.setWebshareToken(token: TokenVault.load())
            self.core = core
            error = nil
        } catch {
            core = nil
            self.error = error.kuroMessage
        }
        loggedIn = core?.isWebshareLoggedIn() ?? false
        applyProviders()
        sync = SyncManager(app: self)
        downloads = DownloadManager(app: self)
        // Úklid databáze na pozadí (jako Android při startu).
        let max = Int32(settings.maxTitles)
        if let core {
            Task.detached(priority: .background) { _ = try? core.prune(maxTitles: max) }
        }
    }

    func applyProviders() {
        try? core?.setDisabledProviders(providers: Array(settings.disabledProviders))
    }

    func setProvider(_ p: Provider, on: Bool) {
        if on { settings.disabledProviders.remove(p) } else { settings.disabledProviders.insert(p) }
        applyProviders()
    }

    /// Token z přihlášení nebo ze spárovaného počítače.
    func logIn(token: String) {
        TokenVault.save(token)
        core?.setWebshareToken(token: token)
        loggedIn = true
        // Kdo se přihlásí, chce Webshare používat.
        setProvider(.webshare, on: true)
    }

    func logOut() {
        TokenVault.save(nil)
        core?.setWebshareToken(token: nil)
        loggedIn = false
    }
}

private struct KuroKey: EnvironmentKey {
    static let defaultValue: KuroCore? = nil
}

extension EnvironmentValues {
    var kuro: KuroCore? {
        get { self[KuroKey.self] }
        set { self[KuroKey.self] = newValue }
    }
}

struct RootView: View {
    var body: some View {
        TabView {
            NavigationStack { HomeView() }
                .tabItem { Label("Domů", systemImage: "house.fill") }
            NavigationStack { SearchView() }
                .tabItem { Label("Hledat", systemImage: "magnifyingglass") }
            NavigationStack { LibraryView() }
                .tabItem { Label("Knihovna", systemImage: "books.vertical.fill") }
            NavigationStack { SettingsView() }
                .tabItem { Label("Nastavení", systemImage: "gearshape.fill") }
        }
    }
}
