import SwiftUI
import UniformTypeIdentifiers
import KuroCore

/// Nastavení – stejné části jako na Androidu (ui/settings/SettingsScreen.kt).
struct SettingsView: View {
    @Environment(AppModel.self) private var app
    @State private var account: AccountInfo?
    @State private var accountError: String?
    @State private var showLogin = false
    @State private var cleaning = false
    @State private var cleanResult: String?
    @State private var backupMsg: String?
    @State private var exporting: BackupFile?
    @State private var importing = false

    var body: some View {
        @Bindable var settings = app.settings
        Form {
            Section {
                providerRow(.webshare, name: "Webshare", note: webshareNote)
                if app.loggedIn {
                    Button("Odhlásit", role: .destructive) { app.logOut(); account = nil }
                } else {
                    Button("Přihlásit k Webshare") { showLogin = true }
                }
                providerRow(.prehrajTo, name: "Přehraj.to",
                            note: "Bez účtu. Převod do 1080p, obvykle jedna zvuková stopa, titulky.")
                providerRow(.hellspy, name: "Hellspy",
                            note: "Bez účtu. Převod do 1080p, titulky. Část souborů je stejná jako na Přehraj.to.")
                if activeProviders == 0 {
                    Text("Žádný zdroj není zapnutý — nic nepůjde přehrát.")
                        .font(.footnote).foregroundStyle(Theme.accent)
                }
            } header: { Text("Zdroje") }

            Section {
                ForEach(ContentKind.allCases) { c in
                    let on = !settings.hiddenContent.contains(c)
                    // Poslední zapnutý druh vypnout nejde.
                    let last = on && settings.hiddenContent.count == ContentKind.allCases.count - 1
                    Toggle(c.label, isOn: Binding(
                        get: { on },
                        set: { v in if v { settings.hiddenContent.remove(c) } else { settings.hiddenContent.insert(c) } }
                    ))
                    .disabled(last)
                }
            } header: { Text("Obsah") } footer: {
                Text("Co se má ukazovat na domovské stránce, v hledání a v doporučeních. Rozkoukané a oblíbené zůstanou v Knihovně.")
            }

            SyncSection()

            Section {
                Picker("Kolik titulů si Kuro pamatuje", selection: $settings.maxTitles) {
                    ForEach(KuroSettings.maxTitlesOptions, id: \.self) { n in
                        Text(n.formatted(.number.grouping(.automatic))).tag(n)
                    }
                }
                Button {
                    Task { await clean() }
                } label: {
                    HStack { Text("Pročistit paměť"); if cleaning { Spacer(); ProgressView() } }
                }
                .disabled(cleaning)
                if let cleanResult { Text(cleanResult).font(.footnote).foregroundStyle(Theme.muted) }
            } header: { Text("Paměť") } footer: {
                Text("Oblíbené a rozkoukané se nemažou nikdy. Ostatní tituly ubývají podle toho, jak dlouho tě nezajímaly.")
            }

            Section {
                Toggle(isOn: $settings.downloadWifiOnly) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Jen přes Wi-Fi")
                        Text("Na mobilních datech stahování počká.").font(.footnote).foregroundStyle(Theme.muted)
                    }
                }
            } header: { Text("Stahování") } footer: {
                Text("Stažené zabírají \(Format.size(app.downloads?.usedBytes ?? 0)). Smazat je jde v Knihovně. Stahování běží i na pozadí.")
            }

            Section {
                Button("Zálohovat") { export() }
                Button("Obnovit ze zálohy") { importing = true }
                if let backupMsg { Text(backupMsg).font(.footnote).foregroundStyle(Theme.muted) }
            } header: { Text("Záloha") } footer: {
                Text("Oblíbené, rozkoukané a zhlédnuté, vkus pro doporučení a nastavení v jednom souboru – stejný formát jako Kuro na Androidu a počítači. Účet v záloze není.")
            }

            Section {
                LabeledContent("Verze", value: Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "–")
            } footer: {
                Text("Kuro se samo nikam nehlásí. Data zůstávají v zařízení.")
            }
        }
        .kuroBackground()
        .navigationTitle("Nastavení")
        .sheet(isPresented: $showLogin) { LoginView() }
        .fileExporter(isPresented: Binding(get: { exporting != nil }, set: { if !$0 { exporting = nil } }),
                      document: exporting, contentType: .json,
                      defaultFilename: "kuro-zaloha-\(Date().formatted(.iso8601.year().month().day()))") { r in
            if case let .failure(e) = r { backupMsg = "Záloha se nepovedla: \(e.localizedDescription)" }
            else { backupMsg = "Záloha uložena." }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.json, .plainText, .data]) { r in
            restore(r)
        }
        .task(id: app.loggedIn) { await loadAccount() }
    }

    private var activeProviders: Int {
        KuroSettings.allProviders.filter {
            !app.settings.disabledProviders.contains($0) && ($0 != .webshare || app.loggedIn)
        }.count
    }

    private var webshareNote: String {
        guard app.loggedIn else { return "Potřebuje účet. Původní kvalita (4K, HDR), všechny zvukové stopy." }
        guard let a = account else { return accountError ?? "Přihlášen" }
        let who = "Přihlášen" + (a.username.map { " jako \($0)" } ?? "")
        return a.vip
            ? who + " · VIP" + (a.vipUntil.map { " do \($0.prefix(10))" } ?? "")
            : who + " · bez VIP, přehrávání bude pomalé"
    }

    private func providerRow(_ p: Provider, name: String, note: String) -> some View {
        Toggle(isOn: Binding(
            get: { !app.settings.disabledProviders.contains(p) },
            set: { app.setProvider(p, on: $0) }
        )) {
            VStack(alignment: .leading, spacing: 2) {
                Text(name)
                Text(note).font(.footnote).foregroundStyle(Theme.muted)
            }
        }
    }

    private func loadAccount() async {
        guard app.loggedIn, let core = app.core else { return }
        do {
            account = try await core.webshareAccount()
            accountError = nil
        } catch {
            if error.kuroFailure == .authExpired { app.logOut() }
            accountError = error.kuroMessage
        }
    }

    private func clean() async {
        guard let core = app.core else { return }
        cleaning = true
        let max = Int32(app.settings.maxTitles)
        let r = await Task.detached { try? core.deepClean(maxTitles: max) }.value
        URLCache.shared.removeAllCachedResponses()
        cleanResult = r.map { "Smazáno \($0.expired + $0.evicted) titulů. Zbývá \($0.titlesLeft)." }
            ?? "Pročištění se nepovedlo."
        cleaning = false
    }

    private func export() {
        do {
            let json = try app.core?.exportBackup(settings: app.settings.toBackup()) ?? ""
            exporting = BackupFile(text: json)
        } catch {
            backupMsg = "Záloha se nepovedla: \(error.kuroMessage)"
        }
    }

    private func restore(_ r: Result<URL, Error>) {
        do {
            let url = try r.get()
            let access = url.startAccessingSecurityScopedResource()
            defer { if access { url.stopAccessingSecurityScopedResource() } }
            let json = try String(contentsOf: url, encoding: .utf8)
            guard let res = try app.core?.importBackup(json: json) else { return }
            app.settings.applyBackup(res.settings)
            app.applyProviders()
            backupMsg = "Obnoveno: \(res.titles) titulů, \(res.watchlist) oblíbených, \(res.progress) pozic."
        } catch {
            backupMsg = "Obnova se nepovedla: \(error.kuroMessage)"
        }
    }
}

/// Záloha jako soubor pro "Uložit do Souborů".
struct BackupFile: FileDocument {
    static var readableContentTypes: [UTType] { [.json] }
    var text: String
    init(text: String) { self.text = text }
    init(configuration: ReadConfiguration) throws {
        text = String(data: configuration.file.regularFileContents ?? Data(), encoding: .utf8) ?? ""
    }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: Data(text.utf8))
    }
}

/// Přihlášení k Webshare: jménem a heslem, nebo přes spárovaný počítač.
struct LoginView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var user = ""
    @State private var pass = ""
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Uživatelské jméno nebo e-mail", text: $user)
                        .textContentType(.username)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    SecureField("Heslo", text: $pass)
                        .textContentType(.password)
                        .onSubmit { Task { await login() } }
                    Button {
                        Task { await login() }
                    } label: {
                        HStack { Text("Přihlásit"); if busy { Spacer(); ProgressView() } }
                    }
                    .disabled(busy || user.isEmpty || pass.isEmpty)
                    if let error { Text(error).font(.footnote).foregroundStyle(Theme.accent) }
                } footer: {
                    Text("Heslo se nikam neukládá. Kuro si od Webshare vezme jen přihlašovací token a ten zůstane v klíčence tohoto iPhonu.")
                }

                if let sync = app.sync, !sync.peers.isEmpty {
                    Section {
                        if sync.wantLogin {
                            HStack {
                                ProgressView()
                                Text("Čekám na počítač… Otevři na něm Kuro.").foregroundStyle(Theme.muted)
                            }
                            Button("Zrušit") { sync.requestLogin(false) }
                        } else {
                            Button("Přihlásit přes počítač") { sync.requestLogin(true) }
                        }
                        if let m = sync.loginMessage { Text(m).font(.footnote).foregroundStyle(Theme.accent) }
                    } footer: {
                        Text("Spárovaný počítač, který je přihlášený k Webshare, pošle přihlášení sem.")
                    }
                }
            }
            .kuroBackground()
            .navigationTitle("Webshare")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Zavřít") { app.sync?.requestLogin(false); dismiss() }
                }
            }
            .onChange(of: app.loggedIn) { _, on in if on { dismiss() } }
        }
    }

    private func login() async {
        guard let core = app.core else { return }
        busy = true
        defer { busy = false }
        do {
            let token = try await core.webshareLogin(username: user.trimmingCharacters(in: .whitespaces), password: pass)
            app.logIn(token: token)
            dismiss()
        } catch {
            self.error = error.kuroMessage
        }
    }
}

/// Párování a stav synchronizace s počítačem (Android: SyncSection.kt).
struct SyncSection: View {
    @Environment(AppModel.self) private var app
    @State private var scanning = false
    @State private var typing = false
    @State private var code = ""
    @State private var pairError: String?

    var body: some View {
        if let sync = app.sync {
            Section {
                ForEach(sync.peers, id: \.id) { p in
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(p.name).fontWeight(.semibold)
                            Text(Self.ago(p.lastSync)).font(.footnote).foregroundStyle(Theme.muted)
                        }
                        Spacer()
                        Button("Odebrat", role: .destructive) { sync.unpair(p.id) }
                            .buttonStyle(.borderless)
                    }
                }
                Button(sync.peers.isEmpty ? "Spárovat s počítačem (QR kód)" : "Spárovat další") { scanning = true }
                Button("Zadat kód") { code = ""; typing = true }
                if let s = sync.status { Text(s).font(.footnote).foregroundStyle(Theme.muted) }
                if let pairError { Text(pairError).font(.footnote).foregroundStyle(Theme.accent) }
            } header: { Text("Telefon a počítače") } footer: {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Na počítači: Kuro → Nastavení → Telefon a počítače → Spárovat zařízení. Ukáže QR kód.")
                    if !sync.peers.isEmpty {
                        let a = sync.addresses().joined(separator: ", ")
                        if !a.isEmpty {
                            Text("Kdyby tě počítač nenašel, zadej mu adresu iPhonu: \(a)")
                        }
                        Text("Synchronizuje se, jen když je Kuro na iPhonu otevřené a oba jsou ve stejné síti.")
                    }
                }
            }
            .sheet(isPresented: $scanning) {
                QRScannerSheet { text in
                    scanning = false
                    pair(text)
                }
            }
            .alert("Kód z počítače", isPresented: $typing) {
                TextField("Např. ABCD-EFGH-…", text: $code)
                    .textInputAutocapitalization(.characters)
                    .autocorrectionDisabled()
                Button("Spárovat") { pair(code) }
                Button("Zrušit", role: .cancel) {}
            }
        }
    }

    private func pair(_ text: String) {
        do {
            try app.sync?.pair(text)
            pairError = nil
        } catch {
            pairError = "Kód nejde použít: \(error.kuroMessage)"
        }
    }

    static func ago(_ ms: Int64) -> String {
        guard ms > 0 else { return "Zatím se nesynchronizovalo" }
        let secs = Int64(Date().timeIntervalSince1970) - ms / 1000
        switch secs {
        case ..<60: return "Synchronizováno před chvílí"
        case ..<3600: return "Synchronizováno před \(secs / 60) min"
        case ..<86400: return "Synchronizováno před \(secs / 3600) h"
        default:
            let d = secs / 86400
            return "Synchronizováno před \(d) \(d == 1 ? "dnem" : "dny")"
        }
    }
}
