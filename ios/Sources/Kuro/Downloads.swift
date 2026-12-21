import Foundation
import KuroCore

/// Stahování pro offline sledování (Android: download/DownloadWorker.kt).
///
/// Stahuje systémová úloha na pozadí (`URLSession` background), takže
/// stahování běží dál i po odchodu z Kuro nebo se zamčeným iPhonem.
/// Odkaz se pokaždé vyžádá znovu (Webshare odkazy vyprší a jsou vázané
/// na IP); přerušené stahování pokračuje z `resumeData`.
@Observable
final class DownloadManager: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
    static let sessionId = "app.kuro.downloads"
    /// Dokončení událostí na pozadí od systému (AppDelegate).
    nonisolated(unsafe) static var backgroundCompletion: (() -> Void)?

    @ObservationIgnored private weak var app: AppModel?
    @ObservationIgnored private var session: URLSession!
    @ObservationIgnored private var lastReport: [Int64: Date] = [:]
    @ObservationIgnored private var retries: [Int64: Int] = [:]
    @ObservationIgnored private var pausing: Set<Int64> = []

    /// Všechna stažení (pro Knihovnu a detail).
    private(set) var items: [DownloadInfo] = []
    /// Průběh právě stahovaných: id → (staženo, celkem).
    private(set) var live: [Int64: (Int64, Int64)] = [:]
    /// Stav "Stáhnout sérii" (hledání zdrojů), nil = neběží.
    private(set) var seasonStatus: String?

    init(app: AppModel) {
        self.app = app
        super.init()
        let cfg = URLSessionConfiguration.background(withIdentifier: Self.sessionId)
        cfg.isDiscretionary = false
        cfg.sessionSendsLaunchEvents = true
        session = URLSession(configuration: cfg, delegate: self, delegateQueue: .main)
        reload()
        resumePending()
    }

    // MARK: soubory

    static var directory: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        var dir = base.appendingPathComponent("downloads", isDirectory: true)
        if !FileManager.default.fileExists(atPath: dir.path) {
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            // Videa nepatří do zálohy na iCloud.
            var v = URLResourceValues()
            v.isExcludedFromBackup = true
            try? dir.setResourceValues(v)
        }
        return dir
    }

    /// Soubor stažení. Počítá se vždy znovu: cesta ke kontejneru aplikace
    /// se po přeinstalaci mění, uložená `localPath` by pak neplatila.
    static func file(for d: DownloadInfo) -> URL {
        let ext = String((d.filename as NSString).pathExtension.lowercased().prefix(5))
        let ep = d.season > 0 ? "_S\(d.season)E\(d.episode)" : ""
        let safe = String(d.ident.map { $0.isLetter || $0.isNumber || $0 == "_" || $0 == "-" ? $0 : "_" }.suffix(40))
        return directory.appendingPathComponent("\(d.titleId)\(ep)_\(safe).\(ext.isEmpty ? "mkv" : ext)")
    }

    private static func resumeFile(_ id: Int64) -> URL {
        directory.appendingPathComponent(".resume-\(id)")
    }

    /// Hotové stažení s existujícím souborem.
    func playable(titleId: Int64, season: Int32, episode: Int32) -> (DownloadInfo, URL)? {
        guard let d = (try? app?.core?.downloadFor(titleId: titleId, season: season, episode: episode)) ?? nil,
              d.status == .done else { return nil }
        let url = Self.file(for: d)
        return FileManager.default.fileExists(atPath: url.path) ? (d, url) : nil
    }

    func download(titleId: Int64, season: Int32, episode: Int32) -> DownloadInfo? {
        items.first { $0.titleId == titleId && $0.season == season && $0.episode == episode }
    }

    /// Titulky stažené vedle videa ("<video>.<jazyk>.<n>.<přípona>").
    static func localSubtitles(for video: URL) -> [SubtitleInfo] {
        let base = video.deletingPathExtension().lastPathComponent
        let files = (try? FileManager.default.contentsOfDirectory(atPath: video.deletingLastPathComponent().path)) ?? []
        return files.filter { $0.hasPrefix(base + ".") && ["vtt", "srt", "ass"].contains(($0 as NSString).pathExtension) }
            .sorted()
            .map { name in
                let lang = String(name.dropFirst(base.count + 1).prefix { $0 != "." })
                return SubtitleInfo(lang: lang, label: Format.lang(lang),
                                    url: video.deletingLastPathComponent().appendingPathComponent(name).path)
            }
    }

    /// Místo zabrané staženými soubory.
    var usedBytes: Int64 {
        items.filter { $0.status == .done }.reduce(0) { $0 + $1.bytesTotal }
    }

    // MARK: ovládání

    /// Stáhnout zdroj pro film/díl.
    func enqueue(_ target: PlayTarget, _ s: StreamInfo) {
        guard let core = app?.core else { return }
        do {
            let r = try core.enqueueDownload(titleId: target.titleId, season: target.season, episode: target.episode,
                                             provider: s.provider, ident: s.ident, filename: s.filename,
                                             sizeBytes: s.sizeBytes)
            if let stale = r.staleFile { try? FileManager.default.removeItem(atPath: stale) }
            reload()
            start(r.id)
        } catch {
            seasonStatus = nil
        }
    }

    func pause(_ d: DownloadInfo) {
        pausing.insert(d.id)
        let done = live[d.id]?.0 ?? d.bytesDone
        try? app?.core?.updateDownload(id: d.id, status: .paused, bytesDone: done, bytesTotal: nil, localPath: nil, error: nil)
        task(for: d.id) { task in
            guard let task = task as? URLSessionDownloadTask else { return }
            task.cancel { data in
                if let data { try? data.write(to: Self.resumeFile(d.id)) }
            }
        }
        live[d.id] = nil
        reload()
    }

    func resume(_ d: DownloadInfo) {
        retries[d.id] = 0
        try? app?.core?.updateDownload(id: d.id, status: .queued, bytesDone: d.bytesDone, bytesTotal: nil, localPath: nil, error: nil)
        reload()
        start(d.id)
    }

    func delete(_ d: DownloadInfo) {
        pausing.insert(d.id)
        task(for: d.id) { $0?.cancel() }
        _ = try? app?.core?.deleteDownload(id: d.id)
        let video = Self.file(for: d)
        let base = video.deletingPathExtension().lastPathComponent
        let fm = FileManager.default
        for name in (try? fm.contentsOfDirectory(atPath: Self.directory.path)) ?? [] where name.hasPrefix(base + ".") {
            try? fm.removeItem(at: Self.directory.appendingPathComponent(name))
        }
        try? fm.removeItem(at: Self.resumeFile(d.id))
        live[d.id] = nil
        reload()
    }

    /// Celá série: ke každému dílu nejlepší zdroj, který nevypadá podezřele (jako Android).
    func downloadSeason(titleId: Int64, title: String, episodes: [Episode]) {
        guard let core = app?.core, seasonStatus == nil else { return }
        seasonStatus = "Hledám zdroje…"
        Task { @MainActor in
            var queued = 0, missing = 0
            for e in episodes {
                if let d = download(titleId: titleId, season: e.season, episode: e.episode), d.status != .failed { continue }
                seasonStatus = "Hledám zdroje… \(Format.episodeLabel(season: e.season, episode: e.episode))"
                var streams = (try? core.cachedStreams(titleId: titleId, season: e.season, episode: e.episode))?.streams ?? []
                if streams.isEmpty {
                    streams = (try? await core.findStreams(titleId: titleId, season: e.season, episode: e.episode,
                                                           listener: PartialStreams { _ in })) ?? []
                }
                if let best = streams.first(where: { !($0.failCount >= 2 && $0.okCount == 0) && !$0.maybeTrailer }) {
                    enqueue(PlayTarget(titleId: titleId, title: title, season: e.season, episode: e.episode), best)
                    queued += 1
                } else {
                    missing += 1
                }
            }
            seasonStatus = nil
            if missing > 0 { lastMessage = "Staženo bude \(queued) dílů, pro \(missing) se nenašel zdroj." }
        }
    }

    /// Krátká zpráva pro UI (např. výsledek "Stáhnout sérii").
    var lastMessage: String?

    // MARK: běh

    func reload() {
        items = (try? app?.core?.downloads()) ?? []
    }

    /// Po startu: rozjet, co mělo běžet a systém už nestahuje.
    private func resumePending() {
        guard let pending = try? app?.core?.pendingDownloads() else { return }
        session.getAllTasks { tasks in
            let running = Set(tasks.compactMap { $0.taskDescription.flatMap(Int64.init) })
            DispatchQueue.main.async {
                for d in pending where !running.contains(d.id) { self.start(d.id) }
            }
        }
    }

    private func task(for id: Int64, _ body: @escaping (URLSessionTask?) -> Void) {
        session.getAllTasks { tasks in
            let t = tasks.first { $0.taskDescription == String(id) }
            DispatchQueue.main.async { body(t) }
        }
    }

    func start(_ id: Int64) {
        pausing.remove(id)
        task(for: id) { existing in
            guard existing == nil else { return }
            Task { @MainActor in await self.run(id) }
        }
    }

    @MainActor
    private func run(_ id: Int64) async {
        guard let core = app?.core, let d = (try? core.download(id: id)) ?? nil,
              d.status != .done, d.status != .paused else { return }
        let wifiOnly = app?.settings.downloadWifiOnly ?? true

        // Navázat na přerušené (stejný odkaz, dokud platí).
        if let data = try? Data(contentsOf: Self.resumeFile(id)) {
            try? FileManager.default.removeItem(at: Self.resumeFile(id))
            let t = session.downloadTask(withResumeData: data)
            t.taskDescription = String(id)
            t.resume()
            try? core.updateDownload(id: id, status: .running, bytesDone: d.bytesDone, bytesTotal: nil, localPath: nil, error: nil)
            reload()
            return
        }

        guard let provider = d.provider else { return fail(id, "Neznámý zdroj") }
        do {
            let link = try await core.resolveStream(provider: provider, ident: d.ident, purpose: .download)
            guard let url = URL(string: link.url) else { return fail(id, "Neplatný odkaz") }
            var req = URLRequest(url: url)
            for (k, v) in link.headers { req.setValue(v, forHTTPHeaderField: k) }
            req.allowsCellularAccess = !wifiOnly
            req.allowsExpensiveNetworkAccess = !wifiOnly
            let t = session.downloadTask(with: req)
            t.taskDescription = String(id)
            if d.bytesTotal > 0 { t.countOfBytesClientExpectsToReceive = d.bytesTotal }
            t.resume()
            try? core.updateDownload(id: id, status: .running, bytesDone: 0,
                                     bytesTotal: d.bytesTotal > 0 ? d.bytesTotal : nil,
                                     localPath: Self.file(for: d).path, error: nil)
            reload()
            // Titulky od zdroje hned vedle videa (malé, stáhnou se rovnou).
            let video = Self.file(for: d)
            for (i, s) in link.subtitles.enumerated() {
                guard let su = URL(string: s.url),
                      let (data, resp) = try? await URLSession.shared.data(from: su),
                      (resp as? HTTPURLResponse)?.statusCode ?? 200 < 300 else { continue }
                let ext = su.pathExtension.isEmpty ? "vtt" : String(su.pathExtension.prefix(4))
                let out = video.deletingPathExtension().appendingPathExtension("\(s.lang).\(i).\(ext)")
                try? data.write(to: out)
            }
        } catch {
            switch error.kuroFailure {
            case .authExpired, .notLoggedIn: fail(id, "Přihlášení k Webshare vypršelo")
            default: retryLater(id, error.kuroMessage)
            }
        }
    }

    private func fail(_ id: Int64, _ msg: String) {
        let done = live[id]?.0 ?? 0
        try? app?.core?.updateDownload(id: id, status: .failed, bytesDone: done, bytesTotal: nil, localPath: nil, error: msg)
        live[id] = nil
        reload()
    }

    /// Výpadek: pár pokusů s odstupem, pak chyba (jde znovu spustit ručně).
    private func retryLater(_ id: Int64, _ msg: String) {
        let n = (retries[id] ?? 0) + 1
        retries[id] = n
        guard n <= 5 else { return fail(id, "Opakovaně přerušeno: \(msg)") }
        try? app?.core?.updateDownload(id: id, status: .queued, bytesDone: live[id]?.0 ?? 0, bytesTotal: nil,
                                       localPath: nil, error: "Přerušeno: \(msg)")
        reload()
        DispatchQueue.main.asyncAfter(deadline: .now() + Double(10 * n)) { [weak self] in self?.start(id) }
    }

    // MARK: URLSessionDownloadDelegate (fronta = hlavní vlákno)

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData bytesWritten: Int64,
                    totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
        guard let id = downloadTask.taskDescription.flatMap(Int64.init), !pausing.contains(id) else { return }
        let total = totalBytesExpectedToWrite > 0 ? totalBytesExpectedToWrite : 0
        live[id] = (totalBytesWritten, total)
        if Date().timeIntervalSince(lastReport[id] ?? .distantPast) > 2 {
            lastReport[id] = Date()
            try? app?.core?.updateDownload(id: id, status: .running, bytesDone: totalBytesWritten,
                                           bytesTotal: total > 0 ? total : nil, localPath: nil, error: nil)
        }
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
        guard let id = downloadTask.taskDescription.flatMap(Int64.init),
              let d = (try? app?.core?.download(id: id)) ?? nil else { return }
        let code = (downloadTask.response as? HTTPURLResponse)?.statusCode ?? 200
        guard (200..<300).contains(code) else {
            // Odkaz odmítnut (vypršel, Webshare dočasně odmítl) → nový odkaz.
            retryLater(id, "HTTP \(code)")
            return
        }
        let dest = Self.file(for: d)
        let fm = FileManager.default
        try? fm.removeItem(at: dest)
        do {
            try fm.moveItem(at: location, to: dest)
        } catch {
            return fail(id, "Soubor nejde uložit: \(error.localizedDescription)")
        }
        let size = (try? fm.attributesOfItem(atPath: dest.path)[.size] as? Int64) ?? d.bytesTotal
        try? app?.core?.updateDownload(id: id, status: .done, bytesDone: size, bytesTotal: size,
                                       localPath: dest.path, error: nil)
        live[id] = nil
        retries[id] = nil
        reload()
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let error, let id = task.taskDescription.flatMap(Int64.init) else { return }
        if pausing.contains(id) { return } // pozastaveno nebo smazáno uživatelem
        let ns = error as NSError
        if let data = ns.userInfo[NSURLSessionDownloadTaskResumeData] as? Data {
            try? data.write(to: Self.resumeFile(id))
        }
        retryLater(id, error.localizedDescription)
    }

    func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
        DispatchQueue.main.async {
            Self.backgroundCompletion?()
            Self.backgroundCompletion = nil
        }
    }
}
