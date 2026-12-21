import Foundation
import Libmpv
import UIKit

/// Zvuková stopa nebo titulky v přehrávaném souboru.
struct MpvTrack: Identifiable, Equatable {
    let id: Int
    let type: String // "audio" | "sub"
    let label: String
    let selected: Bool
}

/// Obal nad libmpv (stejný přehrávač jako Android a desktop).
///
/// Video kreslí mpv přes Vulkan/MoltenVK do `layer`. Události z mpv se čtou
/// na vlastní frontě a stav se posílá na hlavní vlákno.
@Observable
final class Mpv {
    @ObservationIgnored let layer = MpvMetalLayer()
    @ObservationIgnored private var handle: OpaquePointer?
    @ObservationIgnored private let queue = DispatchQueue(label: "kuro.mpv", qos: .userInitiated)

    private(set) var position: Double = 0
    private(set) var duration: Double = 0
    private(set) var paused = false
    private(set) var buffering = true
    private(set) var loaded = false
    private(set) var ended = false
    private(set) var failure: String?
    private(set) var tracks: [MpvTrack] = []
    /// Do kdy je video načtené dopředu (s).
    private(set) var cachedUntil: Double = 0

    /// Volá se jednou po načtení souboru (titulky, záznam přehrání …).
    @ObservationIgnored var onLoaded: (() -> Void)?

    init() {
        layer.contentsScale = UIScreen.main.nativeScale
        layer.framebufferOnly = true
        layer.backgroundColor = UIColor.black.cgColor

        guard let mpv = mpv_create() else {
            failure = "Přehrávač se nepodařilo spustit."
            return
        }
        handle = mpv
        var layerRef = layer
        mpv_set_option(mpv, "wid", MPV_FORMAT_INT64, &layerRef)
        let options: [(String, String)] = [
            ("vo", "gpu-next"),
            ("gpu-api", "vulkan"),
            ("gpu-context", "moltenvk"),
            ("hwdec", "videotoolbox"),
            ("video-rotate", "no"),
            // síť a cache jako na Androidu
            ("network-timeout", "30"),
            ("cache", "yes"),
            ("demuxer-max-bytes", "\(128 * 1024 * 1024)"),
            ("demuxer-max-back-bytes", "\(32 * 1024 * 1024)"),
            ("cache-pause-wait", "5"),
            ("cache-pause-initial", "yes"),
            ("keep-open", "yes"),
            // čeština/slovenština napřed
            ("alang", "cze,cs,ces,slo,sk,slk,eng,en"),
            ("slang", "cze,cs,ces,slo,sk,slk"),
            ("subs-with-matching-audio", "no"),
            ("sub-auto", "no"),
            ("sub-scale-by-window", "yes"),
            ("sub-font-size", "44"),
            ("sub-border-size", "2.5"),
            ("msg-level", "all=warn"),
        ]
        for (k, v) in options { mpv_set_option_string(mpv, k, v) }
        guard mpv_initialize(mpv) >= 0 else {
            failure = "Přehrávač se nepodařilo spustit."
            mpv_terminate_destroy(mpv)
            handle = nil
            return
        }
        mpv_observe_property(mpv, 0, "time-pos", MPV_FORMAT_DOUBLE)
        mpv_observe_property(mpv, 0, "duration", MPV_FORMAT_DOUBLE)
        mpv_observe_property(mpv, 0, "pause", MPV_FORMAT_FLAG)
        mpv_observe_property(mpv, 0, "paused-for-cache", MPV_FORMAT_FLAG)
        mpv_observe_property(mpv, 0, "eof-reached", MPV_FORMAT_FLAG)
        mpv_observe_property(mpv, 0, "demuxer-cache-time", MPV_FORMAT_DOUBLE)
        mpv_observe_property(mpv, 0, "track-list/count", MPV_FORMAT_INT64)
        mpv_observe_property(mpv, 0, "aid", MPV_FORMAT_INT64)
        mpv_observe_property(mpv, 0, "sid", MPV_FORMAT_INT64)
        mpv_set_wakeup_callback(mpv, { ctx in
            guard let ctx else { return }
            Unmanaged<Mpv>.fromOpaque(ctx).takeUnretainedValue().readEvents()
        }, Unmanaged.passUnretained(self).toOpaque())
    }

    /// Ukončí mpv (volat při zavření přehrávače).
    func shutdown() {
        guard let mpv = handle else { return }
        handle = nil
        mpv_set_wakeup_callback(mpv, nil, nil)
        queue.async { mpv_terminate_destroy(mpv) }
    }

    deinit { shutdown() }

    // MARK: ovládání

    /// Otevře adresu; `start` v sekundách (navázání), hlavičky od zdroje.
    func load(url: String, headers: [String: String], start: Double?) {
        loaded = false
        ended = false
        failure = nil
        buffering = true
        position = 0
        duration = 0
        var fields: [String] = []
        for (k, v) in headers {
            switch k.lowercased() {
            case "user-agent": setString("user-agent", v)
            case "referer": setString("referrer", v)
            default: fields.append("\(k): \(v)")
            }
        }
        setString("http-header-fields", fields.joined(separator: ","))
        setString("start", start.map { String(Int($0)) } ?? "none")
        command(["loadfile", url, "replace"])
        setFlag("pause", false)
    }

    func togglePause() { setFlag("pause", !paused) }
    func play() { setFlag("pause", false) }
    func pause() { setFlag("pause", true) }
    func seek(to seconds: Double) { command(["seek", String(max(0, seconds)), "absolute"]) }
    func seek(by seconds: Double) { command(["seek", String(seconds), "relative"]) }
    func selectAudio(_ id: Int) { setString("aid", String(id)) }
    func selectSubtitle(_ id: Int?) { setString("sid", id.map(String.init) ?? "no") }

    /// Titulky z adresy (OpenSubtitles, zdroj): jen nabídnout, zapne je výběr jazyka.
    func addSubtitle(url: String, label: String, lang: String) {
        command(["sub-add", url, "auto", label, lang])
    }

    /// Kapitola s titulky na konci (pro "další díl"), nil = nenalezena.
    func creditsStart() -> Double? {
        let n = Int(getString("chapter-list/count") ?? "") ?? 0
        for i in 0..<n {
            let title = (getString("chapter-list/\(i)/title") ?? "").lowercased()
            if ["credits", "ending", "titulky", "end credits", "ed"].contains(where: { title.contains($0) }) {
                return Double(getString("chapter-list/\(i)/time") ?? "")
            }
        }
        return nil
    }

    // MARK: nízká úroveň

    private func command(_ args: [String]) {
        guard let mpv = handle else { return }
        var cargs: [UnsafePointer<CChar>?] = args.map { UnsafePointer(strdup($0)) }
        cargs.append(nil)
        defer { for p in cargs { free(UnsafeMutablePointer(mutating: p)) } }
        mpv_command(mpv, &cargs)
    }

    private func setString(_ name: String, _ value: String) {
        guard let mpv = handle else { return }
        mpv_set_property_string(mpv, name, value)
    }

    private func setFlag(_ name: String, _ on: Bool) {
        guard let mpv = handle else { return }
        var v: Int32 = on ? 1 : 0
        mpv_set_property(mpv, name, MPV_FORMAT_FLAG, &v)
    }

    private func getString(_ name: String) -> String? {
        guard let mpv = handle, let c = mpv_get_property_string(mpv, name) else { return nil }
        defer { mpv_free(c) }
        return String(cString: c)
    }

    private func readTracks() -> [MpvTrack] {
        let n = Int(getString("track-list/count") ?? "") ?? 0
        var out: [MpvTrack] = []
        for i in 0..<n {
            let p = "track-list/\(i)/"
            guard let type = getString(p + "type"), type == "audio" || type == "sub",
                  let id = Int(getString(p + "id") ?? "") else { continue }
            let lang = getString(p + "lang") ?? ""
            let title = getString(p + "title") ?? ""
            let codec = getString(p + "codec") ?? ""
            let channels = getString(p + "demux-channel-count").flatMap(Int.init)
            var label = [Format.trackLang(lang), title].filter { !$0.isEmpty }.joined(separator: " – ")
            if label.isEmpty { label = type == "audio" ? "Stopa \(id)" : "Titulky \(id)" }
            if type == "audio" {
                let extra = [codec.uppercased(), channels.map { $0 > 2 ? "\($0 - 1).1" : "stereo" }]
                    .compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " ")
                if !extra.isEmpty { label += " (\(extra))" }
            }
            out.append(MpvTrack(id: id, type: type, label: label, selected: getString(p + "selected") == "yes"))
        }
        return out
    }

    private func readEvents() {
        queue.async { [weak self] in
            guard let self else { return }
            while let mpv = self.handle {
                guard let ev = mpv_wait_event(mpv, 0)?.pointee, ev.event_id != MPV_EVENT_NONE else { break }
                switch ev.event_id {
                case MPV_EVENT_PROPERTY_CHANGE:
                    guard let prop = ev.data?.assumingMemoryBound(to: mpv_event_property.self).pointee else { break }
                    self.property(String(cString: prop.name), prop)
                case MPV_EVENT_FILE_LOADED:
                    let tracks = self.readTracks()
                    DispatchQueue.main.async {
                        self.loaded = true
                        self.tracks = tracks
                        self.onLoaded?()
                    }
                case MPV_EVENT_END_FILE:
                    guard let ef = ev.data?.assumingMemoryBound(to: mpv_event_end_file.self).pointee else { break }
                    if ef.reason == MPV_END_FILE_REASON_ERROR {
                        let msg = String(cString: mpv_error_string(ef.error))
                        DispatchQueue.main.async {
                            self.failure = "Video nejde přehrát (\(msg))."
                            self.buffering = false
                        }
                    }
                case MPV_EVENT_SHUTDOWN:
                    return
                default:
                    break
                }
            }
        }
    }

    private func property(_ name: String, _ p: mpv_event_property) {
        func double() -> Double? {
            p.format == MPV_FORMAT_DOUBLE ? p.data?.assumingMemoryBound(to: Double.self).pointee : nil
        }
        func flag() -> Bool? {
            p.format == MPV_FORMAT_FLAG ? p.data.map { $0.assumingMemoryBound(to: Int32.self).pointee != 0 } : nil
        }
        switch name {
        case "time-pos":
            if let v = double() { DispatchQueue.main.async { self.position = v } }
        case "duration":
            if let v = double() { DispatchQueue.main.async { self.duration = v } }
        case "demuxer-cache-time":
            if let v = double() { DispatchQueue.main.async { self.cachedUntil = v } }
        case "pause":
            if let v = flag() { DispatchQueue.main.async { self.paused = v } }
        case "paused-for-cache":
            if let v = flag() { DispatchQueue.main.async { self.buffering = v } }
        case "eof-reached":
            if let v = flag() { DispatchQueue.main.async { self.ended = v } }
        case "track-list/count", "aid", "sid":
            let t = readTracks()
            DispatchQueue.main.async { self.tracks = t }
        default:
            break
        }
    }
}

/// Vrstva pro MoltenVK (z ukázky MPVKit): nedovolí velikost 1×1, která bliká.
final class MpvMetalLayer: CAMetalLayer {
    override var drawableSize: CGSize {
        get { super.drawableSize }
        set { if Int(newValue.width) > 1 && Int(newValue.height) > 1 { super.drawableSize = newValue } }
    }

    override var wantsExtendedDynamicRangeContent: Bool {
        get { super.wantsExtendedDynamicRangeContent }
        set {
            if Thread.isMainThread { super.wantsExtendedDynamicRangeContent = newValue }
            else { DispatchQueue.main.sync { super.wantsExtendedDynamicRangeContent = newValue } }
        }
    }
}

/// UIView s vrstvou mpv; vrstva sleduje velikost pohledu.
final class MpvHostView: UIView {
    let mpvLayer: CAMetalLayer
    init(layer: CAMetalLayer) {
        mpvLayer = layer
        super.init(frame: .zero)
        backgroundColor = .black
        self.layer.addSublayer(layer)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func layoutSubviews() {
        super.layoutSubviews()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        mpvLayer.frame = bounds
        CATransaction.commit()
    }
}
