import SwiftUI
import KuroCore

extension DownloadManager {
    /// Staženo / celkem, i během stahování (živý průběh má přednost).
    func progress(_ d: DownloadInfo) -> (Int64, Int64) {
        if let l = live[d.id] { return (l.0, l.1 > 0 ? l.1 : d.bytesTotal) }
        return (d.bytesDone, d.bytesTotal)
    }

    func statusText(_ d: DownloadInfo) -> String {
        let (done, total) = progress(d)
        switch d.status {
        case .done: return "Staženo · \(Format.size(d.bytesTotal)) · přehraje se bez internetu"
        case .failed: return "Stažení selhalo" + (d.error.map { ": \($0)" } ?? "")
        case .paused: return "Pozastaveno" + (total > 0 ? " · \(done * 100 / total) %" : "")
        case .queued:
            return d.error.map { "Čeká · \($0)" } ?? "Čeká na stažení"
        case .running:
            return total > 0
                ? "Stahuji · \(done * 100 / total) % · \(Format.size(done)) z \(Format.size(total))"
                : "Stahuji · \(Format.size(done))"
        }
    }
}

/// Stav stažení s ovládáním (detail, seznam zdrojů, knihovna).
struct DownloadStatusRow: View {
    let download: DownloadInfo
    let target: PlayTarget
    /// Přehrát stažený soubor.
    let onPlay: (PlayerItem) -> Void
    @Environment(AppModel.self) private var app
    @State private var confirmDelete = false

    var body: some View {
        if let dm = app.downloads {
            let d = download
            let (done, total) = dm.progress(d)
            HStack(spacing: 10) {
                Image(systemName: icon(d))
                    .font(.title3)
                    .foregroundStyle(d.status == .failed ? Theme.accent : (d.status == .done ? Theme.accent : Theme.muted))
                VStack(alignment: .leading, spacing: 4) {
                    Text(dm.statusText(d))
                        .font(.footnote)
                        .foregroundStyle(d.status == .failed ? Theme.accent : Theme.onSurface)
                        .lineLimit(2)
                    if d.status != .done && total > 0 {
                        ProgressView(value: Double(done), total: Double(max(total, 1)))
                            .tint(Theme.accent)
                    }
                }
                Spacer(minLength: 4)
                if d.status == .done, let p = dm.playable(titleId: d.titleId, season: d.season, episode: d.episode) {
                    iconButton("play.fill") { onPlay(PlayerItem(target: target, download: p.0, file: p.1)) }
                }
                switch d.status {
                case .running, .queued: iconButton("pause.fill") { dm.pause(d) }
                case .paused, .failed: iconButton("arrow.clockwise") { dm.resume(d) }
                case .done: EmptyView()
                }
                iconButton("trash") { confirmDelete = true }
            }
            .confirmationDialog("Smazat stažené?", isPresented: $confirmDelete, titleVisibility: .visible) {
                Button("Smazat", role: .destructive) { dm.delete(d) }
                Button("Zrušit", role: .cancel) {}
            } message: {
                Text("Soubor se smaže z iPhonu.")
            }
        }
    }

    private func icon(_ d: DownloadInfo) -> String {
        switch d.status {
        case .done: return "checkmark.circle.fill"
        case .failed: return "exclamationmark.circle"
        case .paused: return "pause.circle"
        case .queued, .running: return "arrow.down.circle"
        }
    }

    private func iconButton(_ name: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: name)
                .font(.body.weight(.semibold))
                .foregroundStyle(Theme.onSurface)
                .frame(width: 38, height: 38)
                .background(Color.white.opacity(0.1), in: Circle())
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
    }
}

/// Malá ikona stavu stažení u dílu.
struct DownloadBadge: View {
    let download: DownloadInfo
    @Environment(AppModel.self) private var app

    var body: some View {
        switch download.status {
        case .done:
            Image(systemName: "arrow.down.circle.fill").foregroundStyle(Theme.accent)
        case .failed:
            Image(systemName: "exclamationmark.circle").foregroundStyle(Theme.accent)
        case .paused:
            Image(systemName: "pause.circle").foregroundStyle(Theme.muted)
        case .queued, .running:
            let (done, total) = app.downloads?.progress(download) ?? (0, 0)
            ZStack {
                Circle().stroke(Theme.muted.opacity(0.4), lineWidth: 2.5)
                Circle()
                    .trim(from: 0, to: total > 0 ? Double(done) / Double(total) : 0.05)
                    .stroke(Theme.accent, style: StrokeStyle(lineWidth: 2.5, lineCap: .round))
                    .rotationEffect(.degrees(-90))
            }
            .frame(width: 18, height: 18)
        }
    }
}

/// "Stažené" v Knihovně.
struct DownloadsList: View {
    @Environment(AppModel.self) private var app
    @State private var playing: PlayerItem?

    var body: some View {
        if let dm = app.downloads, !dm.items.isEmpty {
            VStack(alignment: .leading, spacing: 10) {
                HStack(alignment: .firstTextBaseline) {
                    SectionTitle(text: "Stažené")
                    Spacer()
                    Text(Format.size(dm.usedBytes)).font(.caption).foregroundStyle(Theme.muted).padding(.trailing, 16)
                }
                VStack(spacing: 8) {
                    ForEach(dm.items, id: \.id) { d in
                        let target = PlayTarget(titleId: d.titleId, title: d.title?.title ?? "Kuro",
                                                season: d.season, episode: d.episode)
                        VStack(alignment: .leading, spacing: 6) {
                            HStack(spacing: 10) {
                                Poster(url: d.title?.poster, title: d.title?.title ?? "", corner: 6)
                                    .frame(width: 40, height: 60)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(d.title?.title ?? "Neznámý titul").font(.subheadline.weight(.semibold)).lineLimit(1)
                                    if d.season > 0 {
                                        Text(Format.episodeLabel(season: d.season, episode: d.episode))
                                            .font(.caption).foregroundStyle(Theme.muted)
                                    }
                                }
                            }
                            DownloadStatusRow(download: d, target: target) { playing = $0 }
                        }
                        .padding(12)
                        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
                    }
                }
                .padding(.horizontal, 16)
            }
            .fullScreenCover(item: $playing) { PlayerView(item: $0) }
        }
    }
}
