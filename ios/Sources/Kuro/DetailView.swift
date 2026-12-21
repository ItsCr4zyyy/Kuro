import SwiftUI
import KuroCore

/// Co se má přehrát: film (0, 0) nebo konkrétní díl.
struct PlayTarget: Hashable {
    let titleId: Int64
    let title: String
    let season: Int32
    let episode: Int32
}

struct DetailView: View {
    let titleId: Int64
    @Environment(\.kuro) private var core
    @Environment(AppModel.self) private var app
    @State private var detail: TitleDetail?
    @State private var error: String?
    @State private var season: Int32 = 1
    @State private var expanded = false
    /// Přehrávání staženého souboru (bez výběru zdroje).
    @State private var playing: PlayerItem?
    /// Zdroje i u staženého dílu (dlouhé podržení → "Vybrat zdroj").
    @State private var streamsTarget: PlayTarget?
    @State private var confirmSeason = false

    var body: some View {
        ScrollView {
            if let d = detail {
                content(d)
            } else if let error {
                VStack(spacing: 10) {
                    Text(error).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
                    Button("Zkusit znovu") { Task { await load() } }.buttonStyle(KuroButtonStyle(kind: .secondary))
                }
                .frame(maxWidth: .infinity).padding(.top, 120)
            } else {
                ProgressView().frame(maxWidth: .infinity).padding(.top, 160)
            }
        }
        .ignoresSafeArea(edges: .top)
        .background(Theme.background.ignoresSafeArea())
        .toolbarBackground(.hidden, for: .navigationBar)
        .navigationBarTitleDisplayMode(.inline)
        .navigationDestination(for: PlayTarget.self) { StreamsView(target: $0) }
        .navigationDestination(item: $streamsTarget) { StreamsView(target: $0) }
        .fullScreenCover(item: $playing) { PlayerView(item: $0) }
        .task(id: app.sync?.version ?? 0) { await load() }
        // Po návratu z přehrávače ukázat novou pozici.
        .onAppear { if detail != nil { Task { await load() } } }
    }

    @ViewBuilder
    private func content(_ d: TitleDetail) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            ZStack(alignment: .bottomLeading) {
                Poster(url: d.card.background ?? d.card.poster, title: "", corner: 0)
                    .frame(maxWidth: .infinity)
                    .frame(height: 300)
                LinearGradient(
                    stops: [
                        .init(color: .black.opacity(0.55), location: 0),
                        .init(color: .clear, location: 0.35),
                        .init(color: Theme.background, location: 1),
                    ],
                    startPoint: .top, endPoint: .bottom
                )
            }
            .frame(height: 300)

            VStack(alignment: .leading, spacing: 12) {
                Text(d.card.title).font(.largeTitle.weight(.bold)).lineLimit(3)
                if d.card.originalTitle != d.card.title && !d.card.originalTitle.isEmpty {
                    Text(d.card.originalTitle).font(.subheadline).foregroundStyle(Theme.muted)
                }
                Text(meta(d)).font(.subheadline).foregroundStyle(Theme.muted)

                HStack(spacing: 10) {
                    if let target = playTarget(d) {
                        if let local = localItem(target) {
                            // Stažené: rovnou ze souboru, bez internetu.
                            Button { playing = local } label: {
                                Label(playLabel(d, target), systemImage: "play.fill")
                            }
                            .buttonStyle(KuroButtonStyle(expand: true))
                            .contextMenu { Button("Vybrat zdroj") { streamsTarget = target } }
                        } else {
                            NavigationLink(value: target) {
                                Label(playLabel(d, target), systemImage: "play.fill")
                            }
                            .buttonStyle(KuroButtonStyle(expand: true))
                        }
                    }
                    Button {
                        try? core?.setWatchlist(titleId: titleId, on: !d.inWatchlist)
                        detail?.inWatchlist.toggle()
                    } label: {
                        Image(systemName: d.inWatchlist ? "checkmark" : "plus")
                    }
                    .buttonStyle(KuroButtonStyle(kind: .secondary))
                }

                if d.card.kind == .movie,
                   let dl = app.downloads?.download(titleId: titleId, season: 0, episode: 0) {
                    DownloadStatusRow(download: dl, target: PlayTarget(titleId: titleId, title: d.card.title,
                                                                       season: 0, episode: 0)) { playing = $0 }
                        .padding(12)
                        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
                }

                if let o = d.overview, !o.isEmpty {
                    Text(o)
                        .font(.callout)
                        .foregroundStyle(Theme.onSurface.opacity(0.9))
                        .lineLimit(expanded ? nil : 4)
                        .onTapGesture { withAnimation { expanded.toggle() } }
                }
            }
            .padding(.horizontal, 16)
            .padding(.top, -40)

            if d.card.kind == .series { episodes(d).padding(.top, 20) }
        }
        .padding(.bottom, 30)
    }

    @ViewBuilder
    private func episodes(_ d: TitleDetail) -> some View {
        // Speciály (série 0) až na konec, ať "1. série" je první.
        let seasons = Array(Set(d.episodes.map(\.season))).sorted { ($0 == 0 ? Int32.max : $0) < ($1 == 0 ? Int32.max : $1) }
        // Díl jednou (zdroj metadat občas pošle stejný díl dvakrát).
        var seen = Set<String>()
        let eps = d.episodes.filter { $0.season == season && seen.insert("\($0.season)-\($0.episode)").inserted }
        VStack(alignment: .leading, spacing: 12) {
            if seasons.count > 1 {
                ScrollViewReader { proxy in
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 8) {
                            ForEach(seasons, id: \.self) { s in
                                Chip(text: s == 0 ? "Speciály" : "\(s). série", selected: season == s) {
                                    season = s
                                    withAnimation { proxy.scrollTo(s, anchor: .center) }
                                }
                                .id(s)
                            }
                        }
                        .padding(.horizontal, 16)
                    }
                    // Vybraná série musí být vidět (rozkoukaná může být až vpravo).
                    .onAppear { proxy.scrollTo(season, anchor: .center) }
                }
            } else {
                SectionTitle(text: "Díly")
            }
            seasonDownload(d, eps)
            LazyVStack(spacing: 2) {
                // Klíč série+díl: jen číslo dílu se v sériích opakuje a iOS pak
                // při přepnutí série ukazoval staré řádky.
                ForEach(eps, id: \.key) { e in
                    let target = PlayTarget(titleId: titleId, title: d.card.title, season: e.season, episode: e.episode)
                    if let local = localItem(target) {
                        Button { playing = local } label: { episodeRow(d, e) }
                            .buttonStyle(.plain)
                            .contextMenu {
                                Button("Vybrat zdroj") { streamsTarget = target }
                                if let dl = app.downloads?.download(titleId: titleId, season: e.season, episode: e.episode) {
                                    Button("Smazat stažené", role: .destructive) { app.downloads?.delete(dl) }
                                }
                            }
                    } else {
                        NavigationLink(value: target) { episodeRow(d, e) }
                            .buttonStyle(.plain)
                    }
                }
            }
            .id(season)
        }
    }

    /// Stažený a přehratelný film/díl.
    private func localItem(_ t: PlayTarget) -> PlayerItem? {
        guard let p = app.downloads?.playable(titleId: t.titleId, season: t.season, episode: t.episode) else { return nil }
        return PlayerItem(target: t, download: p.0, file: p.1)
    }

    /// "Stáhnout sérii" – ke každému dílu nejlepší zdroj.
    @ViewBuilder
    private func seasonDownload(_ d: TitleDetail, _ eps: [Episode]) -> some View {
        if let dm = app.downloads {
            HStack(spacing: 10) {
                if let st = dm.seasonStatus {
                    ProgressView().controlSize(.small)
                    Text(st).font(.footnote).foregroundStyle(Theme.muted).lineLimit(1)
                } else if let msg = dm.lastMessage {
                    Text(msg).font(.footnote).foregroundStyle(Theme.muted).lineLimit(2)
                }
                Spacer()
                Button {
                    confirmSeason = true
                } label: {
                    Label(season == 0 ? "Stáhnout speciály" : "Stáhnout sérii", systemImage: "arrow.down.circle")
                }
                .buttonStyle(KuroButtonStyle(kind: .secondary))
                .disabled(dm.seasonStatus != nil)
            }
            .padding(.horizontal, 16)
            .confirmationDialog("Stáhnout \(eps.count) dílů?", isPresented: $confirmSeason, titleVisibility: .visible) {
                Button("Stáhnout") { dm.downloadSeason(titleId: titleId, title: d.card.title, episodes: eps) }
                Button("Zrušit", role: .cancel) {}
            } message: {
                Text(app.settings.downloadWifiOnly
                     ? "Ke každému dílu se vybere nejlepší zdroj. Stahuje se jen přes Wi-Fi."
                     : "Ke každému dílu se vybere nejlepší zdroj. Stahuje se i přes mobilní data.")
            }
        }
    }

    private func episodeRow(_ d: TitleDetail, _ e: Episode) -> some View {
        let p = d.progress.first { $0.season == e.season && $0.episode == e.episode }
        return HStack(spacing: 12) {
            ZStack(alignment: .bottomLeading) {
                Poster(url: e.still ?? d.card.background, title: "", corner: 6)
                    .frame(width: 128, height: 72)
                if let p, p.durationMs > 0 {
                    GeometryReader { g in
                        Rectangle().fill(Theme.accent)
                            .frame(width: g.size.width * (p.finished ? 1 : min(Double(p.positionMs) / Double(p.durationMs), 1)))
                    }
                    .frame(height: 3)
                }
            }
            .frame(width: 128, height: 72)
            .clipShape(RoundedRectangle(cornerRadius: 6))
            VStack(alignment: .leading, spacing: 3) {
                Text("\(e.episode). \(e.name ?? "Díl \(e.episode)")")
                    .font(.subheadline.weight(.semibold))
                    .lineLimit(2)
                    .foregroundStyle(p?.finished == true ? Theme.muted : Theme.onSurface)
                if let w = watched(p) {
                    Text(w).font(.caption).foregroundStyle(Theme.muted)
                } else if let a = e.airDate {
                    Text(Format.date(a)).font(.caption).foregroundStyle(Theme.muted)
                }
            }
            Spacer(minLength: 0)
            if let dl = app.downloads?.download(titleId: titleId, season: e.season, episode: e.episode) {
                DownloadBadge(download: dl)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 6)
        .contentShape(Rectangle())
    }

    private func watched(_ p: ProgressInfo?) -> String? {
        guard let p else { return nil }
        if p.finished { return "Zhlédnuto" }
        return "Rozkoukáno · \(p.positionMs / 60_000) min"
    }

    /// Film, nebo díl, kde se má pokračovat (rozkoukaný / další po zhlédnutém / první).
    private func playTarget(_ d: TitleDetail) -> PlayTarget? {
        if d.card.kind == .movie { return PlayTarget(titleId: titleId, title: d.card.title, season: 0, episode: 0) }
        guard !d.episodes.isEmpty else { return nil }
        let regular = d.episodes.filter { $0.season > 0 }
        let eps = regular.isEmpty ? d.episodes : regular
        if let last = d.progress.max(by: { $0.updatedAtMs < $1.updatedAtMs }) {
            if !last.finished {
                return PlayTarget(titleId: titleId, title: d.card.title, season: last.season, episode: last.episode)
            }
            if let i = eps.firstIndex(where: { $0.season == last.season && $0.episode == last.episode }),
               i + 1 < eps.count {
                return PlayTarget(titleId: titleId, title: d.card.title, season: eps[i + 1].season, episode: eps[i + 1].episode)
            }
        }
        return eps.first.map { PlayTarget(titleId: titleId, title: d.card.title, season: $0.season, episode: $0.episode) }
    }

    private func playLabel(_ d: TitleDetail, _ t: PlayTarget) -> String {
        guard t.season > 0 || t.episode > 0 else {
            let p = d.progress.first { $0.season == 0 }
            return p.map { !$0.finished && $0.positionMs > 30_000 } == true ? "Pokračovat" : "Přehrát"
        }
        let started = d.progress.contains { $0.season == t.season && $0.episode == t.episode && !$0.finished }
        return (started ? "Pokračovat " : "Přehrát ") + Format.episodeLabel(season: t.season, episode: t.episode)
    }

    private func meta(_ d: TitleDetail) -> String {
        var parts: [String] = []
        if let y = d.card.year { parts.append(String(y)) }
        if let r = d.card.rating, r > 0 { parts.append("★ " + String(format: "%.1f", r)) }
        if let m = d.runtimeMin, m > 0 { parts.append(Format.runtime(m)) }
        let g = d.card.genres.prefix(3).joined(separator: ", ")
        if !g.isEmpty { parts.append(g) }
        return parts.joined(separator: " · ")
    }

    private func load() async {
        guard let core else { return }
        do {
            let d = try await core.titleDetail(titleId: titleId)
            let first = detail == nil
            detail = d
            if first {
                // Série, kde se naposledy koukalo, jinak první běžná.
                season = d.progress.max(by: { $0.updatedAtMs < $1.updatedAtMs }).map(\.season).flatMap { $0 > 0 ? $0 : nil }
                    ?? d.episodes.filter({ $0.season > 0 }).map(\.season).min()
                    ?? d.episodes.first?.season ?? 1
                try? core.recordEvent(titleId: titleId, event: .opened)
            }
            error = nil
        } catch {
            if detail == nil { self.error = error.kuroMessage }
        }
    }
}

private extension Episode {
    var key: String { "\(season)-\(episode)" }
}
