import AVFoundation
import SwiftUI
import KuroCore

/// Co přehrát: online odkaz ze zdroje, nebo stažený soubor.
struct PlayerItem: Identifiable {
    let target: PlayTarget
    let provider: Provider
    let ident: String
    let url: String
    let headers: [String: String]
    let subtitles: [SubtitleInfo]
    let local: Bool
    var id: String { ident + (local ? "#local" : "") }

    init(target: PlayTarget, stream: StreamInfo, link: PlayLink) {
        self.target = target
        provider = stream.provider
        ident = stream.ident
        url = link.url
        headers = link.headers
        subtitles = link.subtitles
        local = false
    }

    /// Stažené: bez internetu, titulky ze souborů vedle videa.
    init(target: PlayTarget, download d: DownloadInfo, file: URL) {
        self.target = target
        provider = d.provider ?? .webshare
        ident = d.ident
        url = file.path
        headers = [:]
        subtitles = DownloadManager.localSubtitles(for: file)
        local = true
    }
}

/// mpv vznikne až při prvním použití: SwiftUI si strukturu pohledu může
/// vytvořit víckrát a každá kopie by jinak spustila vlastní mpv.
private final class MpvBox {
    lazy var mpv = Mpv()
}

/// Obraz z mpv ve SwiftUI.
private struct MpvVideo: UIViewRepresentable {
    let mpv: Mpv
    func makeUIView(context: Context) -> MpvHostView { MpvHostView(layer: mpv.layer) }
    func updateUIView(_ view: MpvHostView, context: Context) {}
}

/// Přehrávač (mpv jako na Androidu a desktopu): MKV, víc zvukových stop,
/// titulky. Pozice se ukládá do core, takže funguje "Pokračovat" i synchronizace.
struct PlayerView: View {
    @Environment(\.kuro) private var core
    @Environment(\.dismiss) private var dismiss
    @Environment(AppModel.self) private var app
    private var downloads: DownloadManager? { app.downloads }
    @State private var item: PlayerItem
    @State private var box = MpvBox()
    @State private var controls = true
    @State private var hideTask: Task<Void, Never>?
    @State private var scrubbing: Double?
    @State private var started = false
    @State private var lastSave = Date.distantPast
    @State private var next: Episode?
    @State private var loadingNext = false
    @State private var nextError: String?
    @State private var creditsAt: Double?

    init(item: PlayerItem) { _item = State(initialValue: item) }

    private var t: PlayTarget { item.target }
    private var mpv: Mpv { box.mpv }

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            MpvVideo(mpv: mpv).ignoresSafeArea()
                .contentShape(Rectangle())
                .onTapGesture { toggleControls() }
                .gesture(doubleTapSeek)

            if mpv.buffering && mpv.failure == nil {
                ProgressView().controlSize(.large).tint(.white)
            }
            if controls { controlsOverlay.transition(.opacity) }
            if showNextCard { nextCard }
            if let f = mpv.failure { failureCard(f) }
        }
        .statusBarHidden(!controls)
        .persistentSystemOverlays(.hidden)
        .onAppear(perform: start)
        .onDisappear(perform: stop)
        .onChange(of: mpv.position) { _, _ in tick() }
        .onChange(of: mpv.ended) { _, ended in if ended { finished() } }
    }

    // MARK: ovládání

    private var controlsOverlay: some View {
        ZStack {
            LinearGradient(colors: [.black.opacity(0.7), .clear, .clear, .black.opacity(0.75)],
                           startPoint: .top, endPoint: .bottom)
                .ignoresSafeArea()
                .allowsHitTesting(false)

            VStack {
                HStack(spacing: 16) {
                    Button { close() } label: {
                        Image(systemName: "chevron.down").font(.title2.weight(.semibold))
                            .frame(width: 44, height: 44).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(t.title).font(.headline).lineLimit(1)
                        let sub = [t.season > 0 ? Format.episodeLabel(season: t.season, episode: t.episode) : nil,
                                   item.local ? "staženo" : nil].compactMap { $0 }.joined(separator: " · ")
                        if !sub.isEmpty {
                            Text(sub).font(.caption).foregroundStyle(.white.opacity(0.7))
                        }
                    }
                    Spacer()
                    trackMenus
                }
                .padding(.horizontal, 20)
                .padding(.top, 8)

                Spacer()

                HStack(spacing: 56) {
                    roundButton("gobackward.10", size: 30) { mpv.seek(by: -10); keepControls() }
                    roundButton(mpv.paused ? "play.fill" : "pause.fill", size: 44) { mpv.togglePause(); keepControls() }
                    roundButton("goforward.10", size: 30) { mpv.seek(by: 10); keepControls() }
                }

                Spacer()

                VStack(spacing: 6) {
                    Slider(
                        value: Binding(
                            get: { scrubbing ?? mpv.position },
                            set: { scrubbing = $0; keepControls() }
                        ),
                        in: 0...max(mpv.duration, 1),
                        onEditingChanged: { editing in
                            if !editing, let s = scrubbing { mpv.seek(to: s); scrubbing = nil }
                        }
                    )
                    .tint(Theme.accent)
                    HStack {
                        Text(Self.time(scrubbing ?? mpv.position))
                        Spacer()
                        if next != nil {
                            Button { Task { await playNext() } } label: {
                                Label("Další díl", systemImage: "forward.end.fill").font(.caption.weight(.semibold))
                                    .padding(.vertical, 6).contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .disabled(loadingNext)
                            Spacer()
                        }
                        Text("-" + Self.time(max(mpv.duration - (scrubbing ?? mpv.position), 0)))
                    }
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.white.opacity(0.8))
                }
                .padding(.horizontal, 20)
                .padding(.bottom, 8)
            }
        }
        .foregroundStyle(.white)
    }

    @ViewBuilder
    private var trackMenus: some View {
        let audio = mpv.tracks.filter { $0.type == "audio" }
        let subs = mpv.tracks.filter { $0.type == "sub" }
        if audio.count > 1 {
            Menu {
                ForEach(audio) { a in
                    Button { mpv.selectAudio(a.id) } label: {
                        if a.selected { Label(a.label, systemImage: "checkmark") } else { Text(a.label) }
                    }
                }
            } label: {
                Image(systemName: "waveform").font(.title3)
                    .frame(width: 44, height: 44).contentShape(Rectangle())
            }
            .menuStyle(.button)
            .buttonStyle(.plain)
        }
        Menu {
            Button { mpv.selectSubtitle(nil) } label: {
                if !subs.contains(where: \.selected) { Label("Vypnuté", systemImage: "checkmark") } else { Text("Vypnuté") }
            }
            ForEach(subs) { s in
                Button { mpv.selectSubtitle(s.id) } label: {
                    if s.selected { Label(s.label, systemImage: "checkmark") } else { Text(s.label) }
                }
            }
        } label: {
            Image(systemName: subs.contains(where: \.selected) ? "captions.bubble.fill" : "captions.bubble")
                .font(.title3)
                .frame(width: 44, height: 44).contentShape(Rectangle())
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .disabled(subs.isEmpty)
        .opacity(subs.isEmpty ? 0.4 : 1)
    }

    private func roundButton(_ icon: String, size: CGFloat, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: size, weight: .semibold))
                .frame(width: size * 1.8, height: size * 1.8)
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
    }

    /// Dvojklep vlevo/vpravo = -10/+10 s.
    private var doubleTapSeek: some Gesture {
        SpatialTapGesture(count: 2).onEnded { v in
            let w = UIScreen.main.bounds.width
            mpv.seek(by: v.location.x < w / 2 ? -10 : 10)
        }
    }

    private var showNextCard: Bool {
        guard next != nil, mpv.duration > 0 else { return false }
        let left = mpv.duration - mpv.position
        let credits = creditsAt.map { mpv.position >= $0 } ?? false
        return credits || (left > 0 && left < 40) || mpv.ended
    }

    private var nextCard: some View {
        VStack {
            Spacer()
            HStack {
                Spacer()
                Button { Task { await playNext() } } label: {
                    HStack(spacing: 8) {
                        if loadingNext { ProgressView().tint(.white) } else { Image(systemName: "forward.end.fill") }
                        VStack(alignment: .leading, spacing: 1) {
                            Text("Další díl").font(.subheadline.weight(.semibold))
                            if let n = next {
                                Text(Format.episodeLabel(season: n.season, episode: n.episode) + (n.name.map { " · \($0)" } ?? ""))
                                    .font(.caption).lineLimit(1)
                            }
                            if let nextError { Text(nextError).font(.caption2).foregroundStyle(Theme.accent) }
                        }
                    }
                    .padding(.horizontal, 16).padding(.vertical, 10)
                    .background(Theme.surfaceHigh.opacity(0.95), in: RoundedRectangle(cornerRadius: 12))
                }
                .buttonStyle(.plain)
                .foregroundStyle(.white)
                .disabled(loadingNext)
            }
            .padding(.horizontal, 24)
            .padding(.bottom, controls ? 90 : 28)
        }
    }

    private func failureCard(_ text: String) -> some View {
        VStack(spacing: 12) {
            Text("Nejde přehrát").font(.headline)
            Text(text).font(.caption).multilineTextAlignment(.center)
            Text("Zkus jiný zdroj.").font(.caption).foregroundStyle(Theme.muted)
            Button("Zavřít") { close() }.buttonStyle(KuroButtonStyle())
        }
        .foregroundStyle(.white)
        .padding(20)
        .background(Theme.surfaceHigh, in: RoundedRectangle(cornerRadius: 14))
        .padding(40)
    }

    private func toggleControls() {
        withAnimation(.easeInOut(duration: 0.2)) { controls.toggle() }
        if controls { keepControls() }
    }

    /// Ovládání zmizí po 4 s bez doteku (ne při pauze).
    private func keepControls() {
        hideTask?.cancel()
        hideTask = Task { @MainActor in
            try? await Task.sleep(for: .seconds(4))
            guard !Task.isCancelled, !mpv.paused, scrubbing == nil else { return }
            withAnimation(.easeInOut(duration: 0.3)) { controls = false }
        }
    }

    // MARK: přehrávání

    private func start() {
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        try? AVAudioSession.sharedInstance().setActive(true)
        UIApplication.shared.isIdleTimerDisabled = true
        rotate(landscape: true)
        load(item)
        keepControls()
    }

    private func load(_ it: PlayerItem) {
        started = false
        creditsAt = nil
        next = nil
        nextError = nil
        let resume: Double? = {
            guard let p = try? core?.progress(titleId: it.target.titleId, season: it.target.season, episode: it.target.episode),
                  !p.finished, p.positionMs > 30_000 else { return nil }
            return Double(p.positionMs) / 1000
        }()
        mpv.onLoaded = { [mpv] in
            // Titulky od zdroje nebo z OpenSubtitles – nabídnout, vybere slang.
            for s in it.subtitles { mpv.addSubtitle(url: s.url, label: s.label, lang: s.lang) }
            creditsAt = mpv.creditsStart()
            if !started {
                started = true
                try? core?.playbackStarted(titleId: it.target.titleId, season: it.target.season,
                                           episode: it.target.episode, provider: it.provider,
                                           ident: it.ident)
            }
            if it.target.season > 0 {
                next = try? core?.nextEpisode(titleId: it.target.titleId, season: it.target.season,
                                              episode: it.target.episode)
            }
        }
        mpv.load(url: it.url, headers: it.headers, start: resume)
    }

    /// Pozice každých 10 s.
    private func tick() {
        guard Date().timeIntervalSince(lastSave) > 10 else { return }
        save()
    }

    private func save() {
        guard started, mpv.duration > 0 else { return }
        lastSave = Date()
        try? core?.saveProgress(titleId: t.titleId, season: t.season, episode: t.episode,
                                positionMs: Int64(mpv.position * 1000), durationMs: Int64(mpv.duration * 1000),
                                provider: item.provider, ident: item.ident)
    }

    private func finished() {
        save()
        if next != nil { Task { await playNext() } }
    }

    /// Další díl: nejlepší zdroj, který nevypadá podezřele (jako Android).
    private func playNext() async {
        guard let core, let n = next, !loadingNext else { return }
        loadingNext = true
        nextError = nil
        defer { loadingNext = false }
        save()
        let target = PlayTarget(titleId: t.titleId, title: t.title, season: n.season, episode: n.episode)
        // Stažený další díl: rovnou ze souboru.
        if let p = downloads?.playable(titleId: target.titleId, season: target.season, episode: target.episode) {
            let it = PlayerItem(target: target, download: p.0, file: p.1)
            item = it
            load(it)
            return
        }
        do {
            var streams = (try? core.cachedStreams(titleId: target.titleId, season: target.season, episode: target.episode))?.streams ?? []
            if streams.isEmpty {
                streams = try await core.findStreams(titleId: target.titleId, season: target.season,
                                                     episode: target.episode, listener: PartialStreams { _ in })
            }
            let ok = streams.filter { !($0.failCount >= 2 && $0.okCount == 0) && !$0.maybeTrailer }
            for s in ok.prefix(3) {
                if let link = try? await core.resolveStream(provider: s.provider, ident: s.ident, purpose: .stream) {
                    let it = PlayerItem(target: target, stream: s, link: link)
                    item = it
                    load(it)
                    return
                }
            }
            nextError = "Pro další díl se nenašel zdroj."
        } catch {
            nextError = error.kuroMessage
        }
    }

    private func close() {
        save()
        dismiss()
    }

    private func stop() {
        save()
        hideTask?.cancel()
        mpv.shutdown()
        UIApplication.shared.isIdleTimerDisabled = false
        rotate(landscape: false)
    }

    private func rotate(landscape: Bool) { AppDelegate.rotate(landscape: landscape) }

    static func time(_ s: Double) -> String {
        guard s.isFinite else { return "0:00" }
        let v = Int(s)
        return v >= 3600
            ? String(format: "%d:%02d:%02d", v / 3600, v / 60 % 60, v % 60)
            : String(format: "%d:%02d", v / 60, v % 60)
    }
}
