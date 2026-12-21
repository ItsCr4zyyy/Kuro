import SwiftUI
import KuroCore

/// Průběžné výsledky hledání zdrojů z Rustu → hlavní vlákno.
final class PartialStreams: StreamListener, @unchecked Sendable {
    private let onUpdate: @Sendable ([StreamInfo]) -> Void
    init(_ onUpdate: @escaping @Sendable ([StreamInfo]) -> Void) { self.onUpdate = onUpdate }
    func onPartial(streams: [StreamInfo]) { onUpdate(streams) }
}

struct StreamsView: View {
    let target: PlayTarget
    @Environment(\.kuro) private var core
    @State private var streams: [StreamInfo] = []
    @State private var searching = false
    @State private var error: String?
    @State private var resolving: String?
    @State private var playing: PlayerItem?

    var body: some View {
        List {
            if let error { Text(error).foregroundStyle(Theme.accent).listRowBackground(Theme.surface) }
            ForEach(streams, id: \.ident) { s in
                Button { Task { await play(s) } } label: { row(s) }
                    .disabled(resolving != nil)
                    .listRowBackground(Theme.surface)
            }
            if searching {
                HStack { ProgressView(); Text("Hledám zdroje…").foregroundStyle(Theme.muted) }
                    .listRowBackground(Theme.surface)
            }
        }
        .kuroBackground()
        .navigationTitle(target.season > 0
            ? "\(target.title) \(Format.episodeLabel(season: target.season, episode: target.episode))"
            : target.title)
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
        .fullScreenCover(item: $playing) { PlayerView(item: $0) }
    }

    private func row(_ s: StreamInfo) -> some View {
        let czech = s.audioLangs.contains("cs") || s.audioLangs.contains("sk")
        let broken = s.failCount >= 2 && s.okCount == 0
        return HStack {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 8) {
                    Text(Format.quality(s)).font(.caption.bold())
                    Text(Format.provider(s.provider)).font(.caption).foregroundStyle(Theme.muted)
                    Text(Format.size(s.sizeBytes)).font(.caption).foregroundStyle(Theme.muted)
                }
                Text(Format.languageLine(s))
                    .font(.body.weight(czech ? .semibold : .regular))
                    .foregroundStyle(czech ? Theme.accent : Theme.onSurface)
                Text(s.filename).font(.caption2).foregroundStyle(Theme.muted).lineLimit(2)
                if s.maybeTrailer {
                    Text("Možná jen trailer ve smyčce, ne film").font(.caption2).foregroundStyle(Theme.accent)
                }
                if broken { Text("Opakovaně nešel přehrát").font(.caption2).foregroundStyle(Theme.accent) }
            }
            Spacer()
            if resolving == s.ident { ProgressView() } else { Image(systemName: "play.fill").foregroundStyle(.tint) }
        }
        .opacity(s.maybeTrailer || broken ? 0.5 : 1)
    }

    private func load() async {
        guard let core else { return }
        if let cached = try? core.cachedStreams(titleId: target.titleId, season: target.season, episode: target.episode) {
            streams = cached.streams
            if cached.isFresh { return }
        }
        searching = true
        defer { searching = false }
        let listener = PartialStreams { partial in
            Task { @MainActor in if streams.isEmpty || partial.count > streams.count { streams = partial } }
        }
        do {
            streams = try await core.findStreams(titleId: target.titleId, season: target.season,
                                                 episode: target.episode, listener: listener)
            error = streams.isEmpty ? "Žádný zdroj nenalezen." : nil
        } catch {
            if streams.isEmpty { self.error = error.kuroMessage }
        }
    }

    private func play(_ s: StreamInfo) async {
        guard let core else { return }
        resolving = s.ident
        defer { resolving = nil }
        do {
            let link = try await core.resolveStream(provider: s.provider, ident: s.ident, purpose: .stream)
            playing = PlayerItem(target: target, stream: s, link: link)
        } catch {
            try? core.reportStream(provider: s.provider, ident: s.ident, ok: false)
            self.error = error.kuroMessage
        }
    }
}
