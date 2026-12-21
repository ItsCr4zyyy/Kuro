//! Doplňkové české/slovenské titulky z OpenSubtitles (REST API v1).
//!
//! Hledání je zdarma, ale každé `/download` ubírá z denní kvóty (bez přihlášení
//! 5 za den z jedné IP). Proto se titulky shání jen tam, kde chybí: zdroj nemá
//! český/slovenský zvuk ani titulky. Odkaz platí 3 hodiny a ukládá se, takže
//! opakované puštění ve stejném večeru kvótu nebere. Klíč aplikace se zadává
//! při sestavení (`KURO_OPENSUBTITLES_KEY`), bez něj je tahle část vypnutá.

use serde::Deserialize;

use crate::error::{Error, Result};
use crate::providers::SubtitleLink;
use crate::storage::{Db, StreamContext};
use crate::time::now_ms;

const API: &str = "https://api.opensubtitles.com/api/v1";
const UA: &str = concat!("Kuro v", env!("CARGO_PKG_VERSION"));
/// Odkaz z `/download` platí 3 h; necháme si rezervu.
const LINK_TTL_MS: i64 = 150 * 60 * 1000;
/// Když nic není, zkusit to znovu až za pár dní (mezitím může někdo nahrát).
const NONE_TTL_MS: i64 = 3 * 24 * 60 * 60 * 1000;
/// Jazyky v pořadí přednosti (OpenSubtitles kódy = ISO 639-1).
const LANGS: [&str; 2] = ["cs", "sk"];

pub struct OpenSubtitles {
    http: reqwest::Client,
    key: String,
    api: String,
}

/// Jeden výsledek hledání.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub file_id: i64,
    pub lang: String,
    pub release: String,
    pub downloads: u64,
    pub trusted: bool,
    pub ai: bool,
}

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default)]
    data: Vec<SearchItem>,
}

#[derive(Deserialize)]
struct SearchItem {
    attributes: Attributes,
}

#[derive(Deserialize)]
struct Attributes {
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    download_count: u64,
    #[serde(default)]
    from_trusted: Option<bool>,
    #[serde(default)]
    ai_translated: Option<bool>,
    #[serde(default)]
    machine_translated: Option<bool>,
    #[serde(default)]
    release: Option<String>,
    #[serde(default)]
    files: Vec<FileRef>,
}

#[derive(Deserialize)]
struct FileRef {
    file_id: i64,
}

#[derive(Deserialize)]
struct DownloadResponse {
    #[serde(default)]
    link: Option<String>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    reset_time_utc: Option<String>,
}

#[derive(serde::Serialize, Deserialize)]
struct CachedLink {
    url: String,
    lang: String,
    at: i64,
}

impl OpenSubtitles {
    pub fn new(http: reqwest::Client, key: impl Into<String>) -> Self {
        Self { http, key: key.into(), api: API.into() }
    }

    fn req(&self, b: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        b.header("Api-Key", &self.key).header("User-Agent", UA).header("Accept", "application/json")
    }

    /// České a slovenské titulky k filmu nebo epizodě.
    pub async fn search(&self, ctx: &StreamContext) -> Result<Vec<Candidate>> {
        let imdb = imdb_number(&ctx.imdb_id).ok_or_else(|| Error::BadResponse(format!("imdb {}", ctx.imdb_id)))?;
        let langs = LANGS.join(",");
        // Parametry abecedně a malými písmeny – jinak API přesměrovává.
        let query: Vec<(&str, String)> = if ctx.series {
            vec![
                ("episode_number", ctx.episode.to_string()),
                ("languages", langs),
                ("parent_imdb_id", imdb.to_string()),
                ("season_number", ctx.season.to_string()),
            ]
        } else {
            vec![("imdb_id", imdb.to_string()), ("languages", langs)]
        };
        let res = self.req(self.http.get(format!("{}/subtitles", self.api)).query(&query)).send().await?;
        if !res.status().is_success() {
            return Err(Error::Http { status: res.status().as_u16(), context: "opensubtitles search".into() });
        }
        parse_search(&res.text().await?)
    }

    /// Dočasný odkaz na soubor (UTF-8 WebVTT). Ubírá z kvóty.
    /// `Ok(Err(reset))`: kvóta došla, znovu až po `reset` (ms).
    async fn download(&self, file_id: i64) -> Result<std::result::Result<String, Option<i64>>> {
        let res = self
            .req(self.http.post(format!("{}/download", self.api)))
            // WebVTT: Chromecast jiný formát nenačte, mpv umí oba.
            .json(&serde_json::json!({ "file_id": file_id, "sub_format": "webvtt" }))
            .send()
            .await?;
        let status = res.status().as_u16();
        let body: DownloadResponse = res.json().await.unwrap_or(DownloadResponse { link: None, message: None, reset_time_utc: None });
        match (status, body.link) {
            (200, Some(link)) if !link.is_empty() => Ok(Ok(link)),
            // 406 = vyčerpaná denní kvóta.
            (406, _) | (429, _) => Ok(Err(body.reset_time_utc.as_deref().and_then(parse_utc_ms))),
            _ => Err(Error::Provider {
                provider: "opensubtitles".into(),
                code: status.to_string(),
                message: body.message.unwrap_or_else(|| "stažení titulků selhalo".into()),
            }),
        }
    }

    /// Titulky ke zdroji, pokud mu české/slovenské chybí. `existing`: jazyky
    /// titulků, které zdroj už přinesl (Přehraj.to/Hellspy).
    pub async fn for_stream(&self, db: &Db, ctx: &StreamContext, existing: &[String]) -> Result<Option<SubtitleLink>> {
        if !needs_subtitles(ctx, existing) {
            return Ok(None);
        }
        let key = format!("os:{}:{}:{}", ctx.imdb_id, ctx.season, ctx.episode);
        let now = now_ms();
        if let Some(c) = db.kv_get(&key)?.and_then(|v| serde_json::from_str::<CachedLink>(&v).ok()) {
            if c.url.is_empty() && now - c.at < NONE_TTL_MS {
                return Ok(None);
            }
            if !c.url.is_empty() && now - c.at < LINK_TTL_MS {
                return Ok(Some(link(c.url, &c.lang)));
            }
        }
        if db.kv_get("os:quota_reset")?.and_then(|v| v.parse::<i64>().ok()).is_some_and(|t| now < t) {
            return Ok(None);
        }
        let Some(best) = pick(self.search(ctx).await?, &ctx.filename) else {
            let none = CachedLink { url: String::new(), lang: String::new(), at: now };
            db.kv_set(&key, &serde_json::to_string(&none).unwrap_or_default())?;
            return Ok(None);
        };
        match self.download(best.file_id).await? {
            Ok(url) => {
                let c = CachedLink { url: url.clone(), lang: best.lang.clone(), at: now };
                db.kv_set(&key, &serde_json::to_string(&c).unwrap_or_default())?;
                Ok(Some(link(url, &best.lang)))
            }
            Err(reset) => {
                // Bez času obnovy zkusit zase za hodinu.
                db.kv_set("os:quota_reset", &reset.unwrap_or(now + 60 * 60 * 1000).to_string())?;
                Ok(None)
            }
        }
    }
}

fn link(url: String, lang: &str) -> SubtitleLink {
    let name = if lang == "sk" { "Slovensky" } else { "Česky" };
    SubtitleLink { lang: lang.to_owned(), label: format!("{name} (OpenSubtitles)"), url }
}

/// Má smysl titulky shánět? Ne, když je český/slovenský zvuk nebo titulky.
pub fn needs_subtitles(ctx: &StreamContext, existing: &[String]) -> bool {
    let has = |v: &[String]| v.iter().any(|l| LANGS.contains(&l.as_str()));
    !(has(&ctx.audio_langs) || has(&ctx.sub_langs) || has(existing))
}

/// "tt0816692" → 816692.
fn imdb_number(id: &str) -> Option<u64> {
    id.trim_start_matches("tt").parse().ok().filter(|n| *n > 0)
}

pub(crate) fn parse_search(json: &str) -> Result<Vec<Candidate>> {
    let r: SearchResponse = serde_json::from_str(json).map_err(|e| Error::BadResponse(format!("opensubtitles: {e}")))?;
    Ok(r.data
        .into_iter()
        .filter_map(|i| {
            let a = i.attributes;
            if a.machine_translated == Some(true) {
                return None;
            }
            let lang = a.language?.to_lowercase();
            Some(Candidate {
                file_id: a.files.first()?.file_id,
                lang,
                release: a.release.unwrap_or_default(),
                downloads: a.download_count,
                trusted: a.from_trusted.unwrap_or(false),
                ai: a.ai_translated.unwrap_or(false),
            })
        })
        .collect())
}

/// Nejlepší titulky: čeština před slovenštinou, pak shoda vydání s názvem
/// souboru (stejné časování), ne AI překlad, důvěryhodný autor, oblíbenost.
pub fn pick(cands: Vec<Candidate>, filename: &str) -> Option<Candidate> {
    let words = tokens(filename);
    let lang = LANGS.iter().find(|l| cands.iter().any(|c| c.lang == **l))?;
    cands.into_iter().filter(|c| c.lang == *lang).max_by_key(|c| {
        let overlap = tokens(&c.release).iter().filter(|t| words.contains(t)).count();
        (overlap, !c.ai, c.trusted, c.downloads)
    })
}

fn tokens(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|t| t.len() >= 3)
        .map(str::to_owned)
        .collect()
}

/// "2026-12-10T00:00:00.000Z" → ms.
fn parse_utc_ms(s: &str) -> Option<i64> {
    let d = s.get(..19)?;
    let n = |a: usize, b: usize| d.get(a..b)?.parse::<i64>().ok();
    let (y, mo, da, h, mi, se) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    // Dny od 1970-01-01 (algoritmus "days from civil").
    let (y2, m2) = if mo <= 2 { (y - 1, mo + 9) } else { (y, mo - 3) };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + da - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(((days * 24 + h) * 60 + mi) * 60_000 + se * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(audio: &[&str], subs: &[&str]) -> StreamContext {
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        StreamContext {
            imdb_id: "tt0816692".into(),
            series: false,
            season: 0,
            episode: 0,
            filename: "Interstellar.2014.1080p.BluRay.x264-SPARKS.mkv".into(),
            audio_langs: v(audio),
            sub_langs: v(subs),
        }
    }

    #[test]
    fn only_when_czech_is_missing() {
        assert!(needs_subtitles(&ctx(&["en"], &[]), &[]));
        assert!(needs_subtitles(&ctx(&["ja"], &["en"]), &["en".into()]));
        assert!(!needs_subtitles(&ctx(&["cs", "en"], &[]), &[]));
        assert!(!needs_subtitles(&ctx(&["en"], &["sk"]), &[]));
        assert!(!needs_subtitles(&ctx(&["en"], &[]), &["cs".into()]));
    }

    #[test]
    fn parses_and_picks_matching_release() {
        let json = r#"{"total_count":4,"data":[
          {"id":"1","type":"subtitle","attributes":{"language":"cs","download_count":9000,"from_trusted":false,"ai_translated":false,"machine_translated":false,"release":"Interstellar.2014.720p.WEB-DL","files":[{"file_id":11,"file_name":"a.srt"}]}},
          {"id":"2","type":"subtitle","attributes":{"language":"cs","download_count":100,"from_trusted":true,"ai_translated":false,"machine_translated":false,"release":"Interstellar.2014.1080p.BluRay.x264-SPARKS","files":[{"file_id":22}]}},
          {"id":"3","type":"subtitle","attributes":{"language":"cs","download_count":99999,"machine_translated":true,"release":"Interstellar.2014.1080p.BluRay.x264-SPARKS","files":[{"file_id":33}]}},
          {"id":"4","type":"subtitle","attributes":{"language":"sk","download_count":50000,"release":"x","files":[{"file_id":44}]}},
          {"id":"5","type":"subtitle","attributes":{"language":"cs","download_count":1,"files":[]}}
        ]}"#;
        let c = parse_search(json).unwrap();
        assert_eq!(c.iter().map(|x| x.file_id).collect::<Vec<_>>(), vec![11, 22, 44], "bez strojového překladu a prázdných");
        let best = pick(c.clone(), "Interstellar.2014.1080p.BluRay.x264-SPARKS.mkv").unwrap();
        assert_eq!(best.file_id, 22, "shoda vydání vyhrává nad oblíbeností");
        let sk_only: Vec<_> = c.into_iter().filter(|x| x.lang == "sk").collect();
        assert_eq!(pick(sk_only, "x.mkv").unwrap().lang, "sk");
        assert!(pick(vec![], "x").is_none());
    }

    #[test]
    fn imdb_and_reset_time() {
        assert_eq!(imdb_number("tt0816692"), Some(816692));
        assert_eq!(imdb_number("nonsense"), None);
        assert_eq!(parse_utc_ms("1970-01-02T00:00:01.000Z"), Some(86_401_000));
        assert_eq!(parse_utc_ms("2024-03-01T00:00:00Z"), Some(1_709_251_200_000));
    }
}
