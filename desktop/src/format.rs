//! Texty pro vzhled (stejné jako na Androidu v Format.kt).

use kuro_ffi::{KuroError, MediaKind, ProgressInfo, Provider, StreamInfo, TitleCard, TitleDetail};

use crate::mpv::Track;

pub fn kind_label(c: &TitleCard) -> &'static str {
    if c.anime {
        "Anime"
    } else {
        match c.kind {
            MediaKind::Movie => "Film",
            MediaKind::Series => "Seriál",
        }
    }
}

/// "2026 · Film · ★ 8.4"
pub fn card_subtitle(c: &TitleCard) -> String {
    let mut parts = Vec::new();
    if let Some(y) = c.year {
        parts.push(y.to_string());
    }
    parts.push(kind_label(c).to_owned());
    if let Some(r) = c.rating {
        parts.push(format!("★ {r:.1}"));
    }
    parts.join(" · ")
}

/// Řádek pod velkým názvem: rok, druh, hodnocení, žánry.
pub fn hero_meta(c: &TitleCard) -> String {
    let mut s = card_subtitle(c);
    if !c.genres.is_empty() {
        s.push_str("  ·  ");
        s.push_str(&c.genres.iter().take(3).cloned().collect::<Vec<_>>().join(" · "));
    }
    s
}

pub fn runtime(min: i32) -> String {
    if min >= 60 {
        format!("{} h {} min", min / 60, min % 60)
    } else {
        format!("{min} min")
    }
}

pub fn detail_meta(d: &TitleDetail) -> String {
    let c = &d.card;
    let mut parts = Vec::new();
    if let Some(y) = c.year {
        parts.push(y.to_string());
    }
    parts.push(kind_label(c).to_owned());
    if let Some(m) = d.runtime_min {
        parts.push(runtime(m));
    }
    if let Some(r) = c.rating {
        parts.push(format!("★ {r:.1}"));
    }
    parts.join(" · ")
}

/// "2026-07-17" → "17. 7. 2026"
pub fn date(iso: &str) -> String {
    let p: Vec<i32> = iso.get(..10).unwrap_or(iso).split('-').filter_map(|x| x.parse().ok()).collect();
    if p.len() == 3 {
        format!("{}. {}. {}", p[2], p[1], p[0])
    } else {
        iso.to_owned()
    }
}

/// 4_000_000 ms → "1:06:40"
pub fn position(ms: i64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn remaining(ms: i64) -> String {
    let min = ((ms + 59_999) / 60_000).max(1);
    if min >= 60 {
        format!("{} h {} min", min / 60, min % 60)
    } else {
        format!("{min} min")
    }
}

/// "S1 E2 · zbývá 21 min"
pub fn continue_caption(p: &ProgressInfo) -> String {
    let ep = (p.season > 0).then(|| format!("S{} E{}", p.season, p.episode));
    let detail = if p.season > 0 && p.position_ms == 0 {
        "další díl".to_owned()
    } else if p.duration_ms > 0 {
        format!("zbývá {}", remaining(p.duration_ms - p.position_ms))
    } else {
        position(p.position_ms)
    };
    match ep {
        Some(e) => format!("{e} · {detail}"),
        None => detail,
    }
}

/// Podrobnosti pod hlavičkou: jen to, co v ní není.
pub fn facts(d: &TitleDetail) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    if let Some(r) = &d.release_date {
        out.push(("Premiéra", date(r)));
    }
    if !d.countries.is_empty() {
        out.push(("Země", d.countries.join(", ")));
    }
    let mut seasons: Vec<i32> = d.episodes.iter().map(|e| e.season).filter(|s| *s > 0).collect();
    seasons.dedup();
    seasons.sort();
    seasons.dedup();
    if !seasons.is_empty() {
        out.push(("Sezóny", seasons.len().to_string()));
    }
    if !d.episodes.is_empty() {
        out.push(("Díly", d.episodes.len().to_string()));
    }
    if d.card.original_title != d.card.title {
        out.push(("Původní název", d.card.original_title.clone()));
    }
    out
}

pub fn provider(p: Provider) -> &'static str {
    match p {
        Provider::Webshare => "Webshare",
        Provider::PrehrajTo => "Přehraj.to",
        Provider::Hellspy => "Hellspy",
    }
}

fn lang_label(iso: &str) -> String {
    match iso {
        "cs" => "CZ".into(),
        "sk" => "SK".into(),
        "en" => "EN".into(),
        "ja" => "JP".into(),
        "ko" => "KR".into(),
        other => other.to_uppercase(),
    }
}

/// "dabing CZ · titulky EN" / "zvuk neuveden" (+ "převod" u Přehraj.to/Hellspy).
pub fn language_line(x: &StreamInfo) -> String {
    let mut parts = Vec::new();
    if x.lang_explicit {
        if !x.audio_langs.is_empty() {
            let langs: Vec<String> = x.audio_langs.iter().map(|l| lang_label(l)).collect();
            parts.push(format!("{}{}", if x.dubbed { "dabing " } else { "zvuk " }, langs.join("+")));
        }
        if !x.sub_langs.is_empty() {
            let langs: Vec<String> = x.sub_langs.iter().map(|l| lang_label(l)).collect();
            parts.push(format!("titulky {}", langs.join("+")));
        }
        if x.dual_audio && x.audio_langs.len() < 2 {
            parts.push("více stop".into());
        }
    }
    if parts.is_empty() {
        parts.push("zvuk neuveden".into());
    }
    if x.provider != Provider::Webshare {
        parts.push("převod".into());
    }
    parts.join(" · ")
}

pub fn quality(x: &StreamInfo) -> String {
    let mut parts = Vec::new();
    if let Some(h) = x.height {
        parts.push(if h >= 2160 { "4K".to_owned() } else { format!("{h}p") });
    }
    if let Some(hdr) = &x.hdr {
        parts.push(hdr.clone());
    }
    if parts.is_empty() {
        "?".into()
    } else {
        parts.join(" ")
    }
}

/// Velikost původního souboru (u převodů nemá smysl).
pub fn size(x: &StreamInfo) -> String {
    if x.provider != Provider::Webshare || x.size_bytes <= 0 {
        return String::new();
    }
    let b = x.size_bytes as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else {
        format!("{:.0} MB", b / 1e6)
    }
}

pub fn error_text(e: &KuroError) -> String {
    match e {
        KuroError::Network { .. } => "bez připojení".into(),
        KuroError::Provider { provider, msg, .. } => format!("{provider}: {msg}"),
        other => other.to_string(),
    }
}

/// Srozumitelná hláška místo "provider=hellspy, code=NOT_FOUND, msg=…".
pub fn stream_error(e: &KuroError, p: Provider) -> String {
    let name = provider(p);
    let why = match e {
        KuroError::Provider { code, msg, .. } => match code.to_uppercase().as_str() {
            "NOT_FOUND" | "FILE_NOT_FOUND" => format!("Soubor už na {name} není (smazaný)."),
            _ => format!("{name}: {}.", msg.trim_end_matches('.')),
        },
        KuroError::Network { .. } => format!("{name} teď neodpovídá."),
        KuroError::NotFound => format!("Soubor už na {name} není."),
        _ => "Tenhle zdroj nejde přehrát.".into(),
    };
    format!("{why} Zkus jiný zdroj.")
}

fn lang_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "cs" | "cze" | "ces" => "Čeština",
        "sk" | "slo" | "slk" => "Slovenština",
        "en" | "eng" => "Angličtina",
        "de" | "ger" | "deu" => "Němčina",
        "fr" | "fre" | "fra" => "Francouzština",
        "es" | "spa" => "Španělština",
        "it" | "ita" => "Italština",
        "pl" | "pol" => "Polština",
        "ru" | "rus" => "Ruština",
        "ja" | "jpn" => "Japonština",
        "ko" | "kor" => "Korejština",
        "hu" | "hun" => "Maďarština",
        _ => return None,
    })
}

/// "Čeština · AC3 · Dabing"
pub fn track_label(t: &Track) -> String {
    let mut parts = Vec::new();
    match t.lang.as_deref() {
        Some(l) => parts.push(lang_name(l).map(str::to_owned).unwrap_or_else(|| l.to_uppercase())),
        None => parts.push(format!("Stopa {}", t.id)),
    }
    if let Some(title) = t.title.as_deref().filter(|x| !x.is_empty()) {
        parts.push(title.to_owned());
    }
    if t.kind == "audio" {
        if let Some(c) = &t.codec {
            parts.push(c.to_uppercase());
        }
    }
    if t.external {
        parts.push("ze zdroje".into());
    }
    parts.join(" · ")
}

/// Jak doinstalovat mpv na tomhle systému.
pub fn mpv_install_hint() -> &'static str {
    if cfg!(windows) {
        "Dej libmpv-2.dll vedle kuro.exe."
    } else if cfg!(target_os = "macos") {
        "Nainstaluj ho příkazem: brew install mpv"
    } else {
        "Nainstaluj balíček libmpv2 (Debian/Ubuntu: sudo apt install libmpv2)."
    }
}

/// Velikost souboru (aktualizace).
pub fn bytes(n: u64) -> String {
    let b = n as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else {
        format!("{:.0} MB", (b / 1e6).max(1.0))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn bytes() {
        assert_eq!(super::bytes(48_000_000), "48 MB");
        assert_eq!(super::bytes(1_250_000_000), "1.2 GB");
        assert_eq!(super::bytes(10), "1 MB");
    }
}
