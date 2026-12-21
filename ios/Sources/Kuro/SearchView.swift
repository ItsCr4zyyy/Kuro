import SwiftUI
import KuroCore

struct SearchView: View {
    @Environment(AppModel.self) private var app
    @State private var query = ""
    @State private var results: [TitleCard] = []
    @State private var recent: [String] = []
    @State private var searching = false
    @State private var error: String?
    @State private var searchTask: Task<Void, Never>?

    var body: some View {
        List {
            if query.isEmpty && results.isEmpty && !recent.isEmpty {
                Section {
                    ForEach(recent, id: \.self) { q in
                        Button {
                            query = q
                            runSearch()
                        } label: {
                            Label(q, systemImage: "clock.arrow.circlepath").foregroundStyle(Theme.onSurface)
                        }
                        .listRowBackground(Theme.surface)
                    }
                } header: {
                    HStack {
                        Text("Naposledy hledané")
                        Spacer()
                        Button("Smazat") {
                            try? app.core?.clearRecentSearches()
                            recent = []
                        }
                        .font(.caption)
                    }
                }
            }
            if let error {
                Text(error).foregroundStyle(Theme.muted).listRowBackground(Theme.surface)
            }
            ForEach(results.filter(app.settings.shows), id: \.id) { card in
                NavigationLink(value: card.id) {
                    HStack(spacing: 12) {
                        Poster(url: card.poster, title: card.title, corner: 6)
                            .frame(width: 52, height: 78)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(card.title).font(.headline).lineLimit(2)
                            if card.originalTitle != card.title && !card.originalTitle.isEmpty {
                                Text(card.originalTitle).font(.caption).foregroundStyle(Theme.muted).lineLimit(1)
                            }
                            Text(Format.cardSubtitle(card)).font(.caption).foregroundStyle(Theme.muted)
                        }
                    }
                }
                .listRowBackground(Theme.surface)
            }
        }
        .kuroBackground()
        .overlay { if searching && results.isEmpty { ProgressView() } }
        .navigationTitle("Hledat")
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always),
                    prompt: "Film, seriál, anime…")
        .onSubmit(of: .search) { runSearch() }
        .onChange(of: query) { _, q in
            // Hledat průběžně (s krátkou prodlevou), ne až po Enteru.
            searchTask?.cancel()
            if q.trimmingCharacters(in: .whitespaces).count < 2 {
                if q.isEmpty { results = []; error = nil }
                return
            }
            searchTask = Task {
                try? await Task.sleep(for: .milliseconds(450))
                if !Task.isCancelled { await search() }
            }
        }
        .navigationDestination(for: Int64.self) { DetailView(titleId: $0) }
        .onAppear { recent = (try? app.core?.recentSearches(limit: 8)) ?? [] }
    }

    private func runSearch() {
        searchTask?.cancel()
        searchTask = Task { await search() }
    }

    private func search() async {
        let q = query.trimmingCharacters(in: .whitespaces)
        guard let core = app.core, !q.isEmpty else { return }
        searching = true
        defer { searching = false }
        do {
            let r = try await core.search(query: q, kind: nil)
            guard !Task.isCancelled, q == query.trimmingCharacters(in: .whitespaces) else { return }
            results = r
            error = r.filter(app.settings.shows).isEmpty ? "Nic nenalezeno." : nil
        } catch {
            if !Task.isCancelled { self.error = error.kuroMessage }
        }
    }
}

struct LibraryView: View {
    @Environment(AppModel.self) private var app
    @State private var continueItems: [ContinueItem] = []
    @State private var watchlist: [TitleCard] = []

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 26) {
                if !continueItems.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        SectionTitle(text: "Rozkoukané")
                        ScrollView(.horizontal, showsIndicators: false) {
                            LazyHStack(alignment: .top, spacing: 10) {
                                ForEach(continueItems, id: \.title.id) { ContinueCard(item: $0) }
                            }
                            .padding(.horizontal, 16)
                        }
                    }
                }
                if !watchlist.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        SectionTitle(text: "Oblíbené")
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 104), spacing: 10, alignment: .top)],
                                  spacing: 14) {
                            ForEach(watchlist, id: \.id) { PosterCard(card: $0, width: 104) }
                        }
                        .padding(.horizontal, 16)
                    }
                }
                DownloadsList()
                if continueItems.isEmpty && watchlist.isEmpty && (app.downloads?.items.isEmpty ?? true) {
                    ContentUnavailableView("Zatím nic", systemImage: "books.vertical",
                                           description: Text("Rozkoukané, oblíbené a stažené se ukážou tady."))
                        .padding(.top, 80)
                }
            }
            .padding(.vertical)
        }
        .background(Theme.background.ignoresSafeArea())
        .navigationTitle("Knihovna")
        .navigationDestination(for: Int64.self) { DetailView(titleId: $0) }
        .onAppear(perform: reload)
        .onChange(of: app.sync?.version) { _, _ in reload() }
        .refreshable { reload() }
    }

    private func reload() {
        continueItems = (try? app.core?.continueWatching(limit: 50)) ?? []
        watchlist = (try? app.core?.watchlist()) ?? []
    }
}
