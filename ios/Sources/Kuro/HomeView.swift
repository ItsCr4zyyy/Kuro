import SwiftUI
import KuroCore

/// Plakát s názvem; klepnutí otevře detail.
struct PosterCard: View {
    let card: TitleCard
    var width: CGFloat = 116

    var body: some View {
        NavigationLink(value: card.id) {
            VStack(alignment: .leading, spacing: 4) {
                Poster(url: card.poster, title: card.title)
                    .frame(width: width, height: width * 1.5)
                Text(card.title)
                    .font(.caption.weight(.medium))
                    .lineLimit(1)
                    .foregroundStyle(Theme.onSurface)
                Text(Format.cardSubtitle(card))
                    .font(.caption2)
                    .lineLimit(1)
                    .foregroundStyle(Theme.muted)
            }
            .frame(width: width, alignment: .leading)
        }
        .buttonStyle(.plain)
    }
}

/// Nadpis řady.
struct SectionTitle: View {
    let text: String
    var body: some View {
        Text(text)
            .font(.title3.weight(.bold))
            .foregroundStyle(Theme.onSurface)
            .padding(.horizontal, 16)
    }
}

/// Vodorovná řada plakátů.
struct CardRow: View {
    let title: String
    let cards: [TitleCard]

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionTitle(text: title)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: 10) {
                    ForEach(cards, id: \.id) { PosterCard(card: $0) }
                }
                .padding(.horizontal, 16)
            }
        }
    }
}

/// Rozkoukaný titul: obrázek na šířku s ukazatelem, kde se skončilo.
struct ContinueCard: View {
    let item: ContinueItem

    var body: some View {
        NavigationLink(value: item.title.id) {
            VStack(alignment: .leading, spacing: 5) {
                ZStack(alignment: .bottomLeading) {
                    Poster(url: item.title.background ?? item.title.poster, title: item.title.title, corner: 8)
                        .frame(width: 220, height: 124)
                    GeometryReader { g in
                        let p = item.progress.durationMs > 0
                            ? min(Double(item.progress.positionMs) / Double(item.progress.durationMs), 1) : 0
                        ZStack(alignment: .leading) {
                            Rectangle().fill(.white.opacity(0.25))
                            Rectangle().fill(Theme.accent).frame(width: g.size.width * p)
                        }
                    }
                    .frame(height: 3)
                    .clipShape(Capsule())
                    .padding(8)
                }
                Text(item.title.title).font(.caption.weight(.medium)).lineLimit(1)
                    .foregroundStyle(Theme.onSurface)
                Text(subtitle).font(.caption2).foregroundStyle(Theme.muted).lineLimit(1)
            }
            .frame(width: 220, alignment: .leading)
        }
        .buttonStyle(.plain)
    }

    private var subtitle: String {
        let p = item.progress
        let left = max((p.durationMs - p.positionMs) / 60_000, 0)
        let ep = p.season > 0 ? Format.episodeLabel(season: p.season, episode: p.episode) + " · " : ""
        return ep + (left > 0 ? "zbývá \(left) min" : "dokoukáno")
    }
}

/// Sekce v přepínači nahoře (jako Android).
enum HomeSection: String, CaseIterable, Identifiable {
    case all = "Vše", movies = "Filmy", series = "Seriály", anime = "Anime"
    var id: String { rawValue }

    var content: ContentKind? {
        switch self {
        case .all: return nil
        case .movies: return .MOVIES
        case .series: return .SERIES
        case .anime: return .ANIME
        }
    }

    func accepts(_ c: TitleCard) -> Bool {
        switch self {
        case .all: return true
        case .movies: return c.kind == .movie && !c.anime
        case .series: return c.kind == .series && !c.anime
        case .anime: return c.anime
        }
    }
}

private struct RowSpec {
    let title: String
    let kind: MediaKind
    let catalog: Catalog
    var anime: AnimeCatalog?
    /// Druh obsahu, který řadu skryje.
    var content: ContentKind { anime != nil ? .ANIME : (kind == .movie ? .MOVIES : .SERIES) }
}

private func rows(for s: HomeSection) -> [RowSpec] {
    switch s {
    case .all: return [
        RowSpec(title: "Populární filmy", kind: .movie, catalog: .popular),
        RowSpec(title: "Populární seriály", kind: .series, catalog: .popular),
        RowSpec(title: "Anime teď", kind: .series, catalog: .popular, anime: .trending),
        RowSpec(title: "Nové filmy", kind: .movie, catalog: .new),
    ]
    case .movies: return [
        RowSpec(title: "Populární filmy", kind: .movie, catalog: .popular),
        RowSpec(title: "Novinky", kind: .movie, catalog: .new),
        RowSpec(title: "Doporučené", kind: .movie, catalog: .topRated),
    ]
    case .series: return [
        RowSpec(title: "Populární seriály", kind: .series, catalog: .popular),
        RowSpec(title: "Novinky", kind: .series, catalog: .new),
        RowSpec(title: "Doporučené", kind: .series, catalog: .topRated),
    ]
    case .anime: return [
        RowSpec(title: "Teď populární", kind: .series, catalog: .popular, anime: .trending),
        RowSpec(title: "Tato sezóna", kind: .series, catalog: .new, anime: .season),
        RowSpec(title: "Nejlépe hodnocené", kind: .series, catalog: .topRated, anime: .topRated),
        RowSpec(title: "Nejoblíbenější", kind: .series, catalog: .popular, anime: .popular),
        RowSpec(title: "Anime filmy", kind: .movie, catalog: .popular, anime: .movies),
    ]
    }
}

struct HomeView: View {
    @Environment(AppModel.self) private var app
    @State private var section = HomeSection.all
    @State private var rowData: [(String, [TitleCard])] = []
    @State private var continueItems: [ContinueItem] = []
    @State private var recs: [TitleCard] = []
    @State private var loading = false
    @State private var error: String?
    @State private var featuredSeed = Int.random(in: 0..<1000)

    private var settings: KuroSettings { app.settings }
    private var sections: [HomeSection] {
        HomeSection.allCases.filter { $0.content.map { !settings.hiddenContent.contains($0) } ?? true }
    }

    private var featured: TitleCard? {
        let list = rowData.first?.1.filter { $0.background != nil }.prefix(6) ?? []
        return list.isEmpty ? nil : list[list.startIndex + featuredSeed % list.count]
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 26) {
                hero
                let cont = continueItems.filter { section.accepts($0.title) && settings.shows($0.title) }
                if !cont.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        SectionTitle(text: "Pokračovat ve sledování")
                        ScrollView(.horizontal, showsIndicators: false) {
                            LazyHStack(alignment: .top, spacing: 10) {
                                ForEach(cont, id: \.title.id) { ContinueCard(item: $0) }
                            }
                            .padding(.horizontal, 16)
                        }
                    }
                }
                let forYou = recs.filter { section.accepts($0) && settings.shows($0) }
                if !forYou.isEmpty { CardRow(title: "Pro tebe", cards: forYou) }
                ForEach(rowData, id: \.0) { row in CardRow(title: row.0, cards: row.1) }
                if loading && rowData.isEmpty {
                    ProgressView().frame(maxWidth: .infinity).padding(40)
                }
                if let error, rowData.isEmpty {
                    VStack(spacing: 10) {
                        Text(error).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
                        Button("Zkusit znovu") { Task { await load() } }.buttonStyle(KuroButtonStyle(kind: .secondary))
                    }
                    .frame(maxWidth: .infinity)
                    .padding(30)
                }
            }
            .padding(.bottom, 24)
        }
        .ignoresSafeArea(edges: .top)
        .background(Theme.background.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .navigationDestination(for: Int64.self) { DetailView(titleId: $0) }
        .task(id: LoadKey(section: section, hidden: settings.hiddenContent, sync: app.sync?.version ?? 0)) {
            await load()
        }
        .refreshable { await load() }
        .onAppear { reloadLocal() }
    }

    private struct LoadKey: Equatable {
        let section: HomeSection
        let hidden: Set<ContentKind>
        let sync: Int
    }

    // MARK: horní část

    private var hero: some View {
        ZStack(alignment: .bottomLeading) {
            if let card = featured {
                NavigationLink(value: card.id) {
                    Poster(url: card.background ?? card.poster, title: "", corner: 0)
                }
                .buttonStyle(.plain)
                LinearGradient(
                    stops: [
                        .init(color: .black.opacity(0.6), location: 0),
                        .init(color: .clear, location: 0.3),
                        .init(color: Theme.background.opacity(0.4), location: 0.6),
                        .init(color: Theme.background, location: 1),
                    ],
                    startPoint: .top, endPoint: .bottom
                )
                .allowsHitTesting(false)
                VStack(alignment: .leading, spacing: 6) {
                    Text(card.title).font(.title.weight(.bold)).lineLimit(2)
                    Text(([Format.cardSubtitle(card)] + [card.genres.prefix(3).joined(separator: " · ")])
                        .filter { !$0.isEmpty }.joined(separator: "  ·  "))
                        .font(.caption).foregroundStyle(Theme.muted).lineLimit(1)
                    HStack(spacing: 10) {
                        NavigationLink(value: card.id) {
                            Label("Sledovat", systemImage: "play.fill").fontWeight(.semibold)
                        }
                        .buttonStyle(KuroButtonStyle())
                        WatchlistButton(card: card)
                    }
                    .padding(.top, 6)
                }
                .padding(16)
            }
        }
        .frame(height: featured != nil ? 470 : 130)
        .frame(maxWidth: .infinity)
        .clipped()
        // Přepínač nad obrázkem jako samostatná vrstva (ne uvnitř ZStacku
        // s odkazem na detail), ať se klepnutí neztrácí.
        .overlay(alignment: .top) { sectionPicker }
    }

    private var sectionPicker: some View {
        // Bez vodorovného posouvání: 4 položky se vejdou a posouvání by
        // si část klepnutí bralo jako začátek tahu.
        HStack(spacing: 8) {
            ForEach(sections) { s in
                Chip(text: s.rawValue, selected: section == s, onDark: true) {
                    // Druhé klepnutí na vybranou sekci vrátí na "Vše".
                    section = (section == s && s != .all) ? .all : s
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 16)
        .padding(.top, Screen.topInset + 8)
    }

    // MARK: data

    private func reloadLocal() {
        guard let core = app.core else { return }
        continueItems = (try? core.continueWatching(limit: 20)) ?? []
        recs = (try? core.recommendations().items) ?? []
    }

    private func load() async {
        guard let core = app.core else { return }
        if !sections.contains(section) { section = .all }
        reloadLocal()
        loading = true
        defer { loading = false }
        let specs = rows(for: section).filter { !settings.hiddenContent.contains($0.content) }
        let fetched = await withTaskGroup(of: (Int, [TitleCard]?, Error?).self) { group in
            for (i, spec) in specs.enumerated() {
                group.addTask {
                    do {
                        let cards: [TitleCard]
                        if let a = spec.anime {
                            cards = try await core.animeCatalog(catalog: a, page: 1)
                        } else {
                            cards = try await core.catalog(kind: spec.kind, catalog: spec.catalog, genre: nil, skip: 0)
                        }
                        return (i, cards, nil)
                    } catch {
                        return (i, nil, error)
                    }
                }
            }
            var out: [(Int, [TitleCard]?, Error?)] = []
            for await r in group { out.append(r) }
            return out.sorted { $0.0 < $1.0 }
        }
        let loaded = fetched.compactMap { r -> (String, [TitleCard])? in
            guard let cards = r.1?.filter(settings.shows), !cards.isEmpty else { return nil }
            return (specs[r.0].title, cards)
        }
        if !loaded.isEmpty || rowData.isEmpty { rowData = loaded }
        error = loaded.isEmpty ? (fetched.compactMap(\.2).first?.kuroMessage ?? "Nic se nenačetlo.") : nil
        // Doporučení: když chybí nebo jsou starší než den, spočítat (bez ověřování dostupnosti).
        let row = try? core.recommendations()
        let stale = row.map { $0.items.isEmpty || ($0.computedAtMs.map { Date().timeIntervalSince1970 * 1000 - Double($0) > 86_400_000 } ?? true) } ?? true
        if stale, let fresh = try? await core.computeRecommendations(checkAvailability: false) {
            recs = (try? await core.localize(titleIds: fresh.items.map(\.id))) ?? fresh.items
        }
    }
}

/// Přidat/odebrat z oblíbených.
struct WatchlistButton: View {
    let card: TitleCard
    @Environment(\.kuro) private var core
    @State private var on: Bool?

    var body: some View {
        let isOn = on ?? ((try? core?.watchlist().contains { $0.id == card.id }) ?? false)
        Button {
            try? core?.setWatchlist(titleId: card.id, on: !isOn)
            on = !isOn
        } label: {
            Label(isOn ? "V oblíbených" : "Oblíbené", systemImage: isOn ? "checkmark" : "plus")
        }
        .buttonStyle(KuroButtonStyle(kind: .secondary))
    }
}
