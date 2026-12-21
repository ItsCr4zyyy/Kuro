//! Nastavení aplikace (lokálně v `settings.json`, nikam se nesynchronizuje).
//! Klíče a hodnoty jsou stejné jako na Androidu, takže záloha jde přenášet.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use kuro_ffi::{MediaKind, Provider};
use serde::{Deserialize, Serialize};

pub const MAX_TITLES_OPTIONS: [i32; 3] = [1000, 3000, 10000];

/// Druhy obsahu, které jde skrýt (domov, hledání).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Content {
    Movies,
    Series,
    Anime,
}

impl Content {
    pub const ALL: [Content; 3] = [Content::Movies, Content::Series, Content::Anime];

    fn key(self) -> &'static str {
        match self {
            Content::Movies => "MOVIES",
            Content::Series => "SERIES",
            Content::Anime => "ANIME",
        }
    }

    fn from_key(k: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == k.trim())
    }
}

pub fn provider_key(p: Provider) -> &'static str {
    match p {
        Provider::Webshare => "WEBSHARE",
        Provider::PrehrajTo => "PREHRAJ_TO",
        Provider::Hellspy => "HELLSPY",
    }
}

fn provider_from_key(k: &str) -> Option<Provider> {
    [Provider::Webshare, Provider::PrehrajTo, Provider::Hellspy].into_iter().find(|p| provider_key(*p) == k.trim())
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    max_titles: i32,
    disabled_providers: Vec<String>,
    hidden_content: Vec<String>,
    /// Kdy se naposledy změnilo, co se ukazuje (ms) — při synchronizaci s telefonem vyhrává novější.
    content_at: i64,
    /// Hlasitost přehrávače 0–100.
    volume: i32,
}

impl Default for Stored {
    fn default() -> Self {
        Self {
            max_titles: 3000,
            // Webshare potřebuje účet; anime je ve výchozím stavu skryté (jako na Androidu).
            disabled_providers: vec!["WEBSHARE".into()],
            hidden_content: vec!["ANIME".into()],
            content_at: 0,
            volume: 100,
        }
    }
}

pub struct Settings {
    path: PathBuf,
    token_path: PathBuf,
    pub max_titles: i32,
    pub disabled: Vec<Provider>,
    pub hidden: Vec<Content>,
    pub content_at: i64,
    pub volume: i32,
}

impl Settings {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("settings.json");
        let stored: Stored =
            std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let mut s = Self {
            path,
            token_path: dir.join("webshare_token"),
            max_titles: stored.max_titles,
            disabled: stored.disabled_providers.iter().filter_map(|k| provider_from_key(k)).collect(),
            hidden: stored.hidden_content.iter().filter_map(|k| Content::from_key(k)).collect(),
            content_at: stored.content_at,
            volume: stored.volume.clamp(0, 100),
        };
        if !MAX_TITLES_OPTIONS.contains(&s.max_titles) {
            s.max_titles = 3000;
        }
        if s.hidden.len() >= Content::ALL.len() {
            s.hidden.clear();
        }
        s
    }

    pub fn save(&self) {
        let stored = Stored {
            max_titles: self.max_titles,
            disabled_providers: self.disabled.iter().map(|p| provider_key(*p).to_owned()).collect(),
            hidden_content: self.hidden.iter().map(|c| c.key().to_owned()).collect(),
            content_at: self.content_at,
            volume: self.volume,
        };
        if let Ok(json) = serde_json::to_string_pretty(&stored) {
            let _ = std::fs::write(&self.path, json);
        }
    }

    pub fn shows(&self, c: Content) -> bool {
        !self.hidden.contains(&c)
    }

    /// Ukázat titul? Anime se řídí přepínačem Anime, ne Filmy/Seriály.
    pub fn shows_title(&self, kind: MediaKind, anime: bool) -> bool {
        self.shows(if anime {
            Content::Anime
        } else if kind == MediaKind::Movie {
            Content::Movies
        } else {
            Content::Series
        })
    }

    pub fn set_shown(&mut self, c: Content, on: bool) {
        self.hidden.retain(|x| *x != c);
        if !on {
            self.hidden.push(c);
        }
        // Všechno skryté nedává smysl.
        if self.hidden.len() >= Content::ALL.len() {
            self.hidden.retain(|x| *x != c);
        }
        self.content_at = kuro_core::time::now_ms();
        self.save();
    }

    /// Nastavení sdílená s telefonem (stejné klíče jako na Androidu) a kdy se změnila.
    pub fn to_sync(&self) -> (HashMap<String, String>, i64) {
        let hidden = self.hidden.iter().map(|c| c.key()).collect::<Vec<_>>().join(",");
        ([("hidden_content".to_owned(), hidden)].into(), self.content_at)
    }

    /// Novější nastavení z telefonu.
    pub fn apply_sync(&mut self, map: &HashMap<String, String>, at: i64) {
        if let Some(raw) = map.get("hidden_content") {
            let hidden: Vec<Content> = raw.split(',').filter_map(Content::from_key).collect();
            if hidden.len() < Content::ALL.len() {
                self.hidden = hidden;
                self.content_at = at;
                self.save();
            }
        }
    }

    pub fn set_provider(&mut self, p: Provider, on: bool) {
        self.disabled.retain(|x| *x != p);
        if !on {
            self.disabled.push(p);
        }
        self.save();
    }

    pub fn enabled(&self, p: Provider) -> bool {
        !self.disabled.contains(&p)
    }

    /* ---- Webshare token (heslo se nikdy neukládá) ---- */

    pub fn token(&self) -> Option<String> {
        std::fs::read_to_string(&self.token_path).ok().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
    }

    pub fn set_token(&self, token: Option<&str>) {
        match token {
            Some(t) => {
                let _ = std::fs::write(&self.token_path, t);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&self.token_path, std::fs::Permissions::from_mode(0o600));
                }
            }
            None => {
                let _ = std::fs::remove_file(&self.token_path);
            }
        }
    }

    /* ---- záloha (stejné klíče jako Android) ---- */

    pub fn to_backup(&self) -> HashMap<String, String> {
        HashMap::from([
            ("max_titles".to_owned(), self.max_titles.to_string()),
            (
                "disabled_providers".to_owned(),
                self.disabled.iter().map(|p| provider_key(*p)).collect::<Vec<_>>().join(","),
            ),
            ("hidden_content".to_owned(), self.hidden.iter().map(|c| c.key()).collect::<Vec<_>>().join(",")),
        ])
    }

    pub fn apply_backup(&mut self, map: &HashMap<String, String>) {
        if let Some(n) = map.get("max_titles").and_then(|v| v.parse().ok()).filter(|n| MAX_TITLES_OPTIONS.contains(n)) {
            self.max_titles = n;
        }
        if let Some(raw) = map.get("hidden_content") {
            let hidden: Vec<Content> = raw.split(',').filter_map(Content::from_key).collect();
            if hidden.len() < Content::ALL.len() {
                self.hidden = hidden;
            }
        }
        if let Some(raw) = map.get("disabled_providers") {
            self.disabled = raw.split(',').filter_map(provider_from_key).collect();
        }
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kuro-set-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn defaults_like_android() {
        let d = tmp("def");
        let s = Settings::load(&d);
        assert_eq!(s.max_titles, 3000);
        assert!(!s.enabled(Provider::Webshare), "Webshare bez účtu vypnutý");
        assert!(s.enabled(Provider::PrehrajTo) && s.enabled(Provider::Hellspy));
        assert!(s.shows(Content::Movies) && s.shows(Content::Series));
        assert!(!s.shows(Content::Anime), "anime ve výchozím stavu skryté");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn saves_and_loads() {
        let d = tmp("save");
        let mut s = Settings::load(&d);
        s.set_provider(Provider::Hellspy, false);
        s.set_provider(Provider::Webshare, true);
        s.set_shown(Content::Anime, true);
        s.max_titles = 10000;
        s.save();
        let s = Settings::load(&d);
        assert!(!s.enabled(Provider::Hellspy));
        assert!(s.enabled(Provider::Webshare));
        assert!(s.shows(Content::Anime));
        assert_eq!(s.max_titles, 10000);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn cannot_hide_everything() {
        let d = tmp("hide");
        let mut s = Settings::load(&d); // anime skryté
        s.set_shown(Content::Movies, false);
        s.set_shown(Content::Series, false); // poslední viditelný → zůstane
        assert!(s.shows(Content::Series));
        assert!(!s.shows(Content::Movies));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn broken_file_falls_back_to_defaults() {
        let d = tmp("broken");
        std::fs::write(d.join("settings.json"), "{nesmysl").unwrap();
        let s = Settings::load(&d);
        assert_eq!(s.max_titles, 3000);
        std::fs::write(d.join("settings.json"), r#"{"max_titles": 5, "hidden_content": ["MOVIES","SERIES","ANIME"]}"#).unwrap();
        let s = Settings::load(&d);
        assert_eq!(s.max_titles, 3000, "neplatný limit");
        assert!(s.shows(Content::Movies), "všechno skryté se ignoruje");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn backup_roundtrip_with_android_keys() {
        let d = tmp("bak");
        let mut s = Settings::load(&d);
        s.set_provider(Provider::PrehrajTo, false);
        s.set_shown(Content::Anime, true);
        let map = s.to_backup();
        assert_eq!(map["disabled_providers"], "WEBSHARE,PREHRAJ_TO");
        assert_eq!(map["hidden_content"], "");
        assert_eq!(map["max_titles"], "3000");

        // Záloha z Androidu (stejné klíče, navíc klíč, který desktop nezná).
        let d2 = tmp("bak2");
        let mut t = Settings::load(&d2);
        let android = HashMap::from([
            ("max_titles".to_owned(), "1000".to_owned()),
            ("disabled_providers".to_owned(), "HELLSPY".to_owned()),
            ("hidden_content".to_owned(), "MOVIES, ANIME".to_owned()),
            ("download_wifi_only".to_owned(), "true".to_owned()),
        ]);
        t.apply_backup(&android);
        assert_eq!(t.max_titles, 1000);
        assert!(t.enabled(Provider::Webshare) && !t.enabled(Provider::Hellspy));
        assert!(!t.shows(Content::Movies) && t.shows(Content::Series) && !t.shows(Content::Anime));
        let _ = std::fs::remove_dir_all(d);
        let _ = std::fs::remove_dir_all(d2);
    }

    #[test]
    fn token_file() {
        let d = tmp("tok");
        let s = Settings::load(&d);
        assert_eq!(s.token(), None);
        s.set_token(Some("abc"));
        assert_eq!(s.token().as_deref(), Some("abc"));
        s.set_token(None);
        assert_eq!(s.token(), None);
        let _ = std::fs::remove_dir_all(d);
    }
}
