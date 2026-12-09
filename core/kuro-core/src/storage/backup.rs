//! Záloha a obnova knihovny (přechod na nový telefon) jako JSON soubor.
//!
//! Obsahuje: tituly, na které uživatel sáhl (oblíbené, rozkoukané,
//! otevírané), oblíbené, pozice přehrávání, vkus (doporučení) a poslední
//! hledání. Nikdy přihlašovací údaje ani odkazy na soubory.
//!
//! Tituly se párují podle (druh, IMDb ID), ne podle interních id.
//! Obnova jen doplňuje — nic nemaže, novější pozice vyhrává.

use std::collections::HashMap;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{from_json, to_json, Db};
use crate::error::{Error, Result};

pub const BACKUP_FORMAT: &str = "kuro-backup";
const BACKUP_VERSION: u32 = 1;
/// Kolik "jen otevřených" titulů (bez oblíbených/pozic) přibalit — kvůli
/// doporučením; víc nemá smysl, stejně by časem vyprchaly.
const MAX_INTEREST_TITLES: u32 = 500;

#[derive(Debug, Serialize, Deserialize)]
pub struct Backup {
    pub format: String,
    pub version: u32,
    pub created_at: i64,
    #[serde(default)]
    pub titles: Vec<BackupTitle>,
    #[serde(default)]
    pub watchlist: Vec<BackupWatch>,
    /// Odebrané z oblíbených (`added_at` = kdy). Synchronizace podle nich maže i na druhé straně.
    #[serde(default)]
    pub watchlist_removed: Vec<BackupWatch>,
    #[serde(default)]
    pub progress: Vec<BackupProgress>,
    #[serde(default)]
    pub taste: Vec<BackupTaste>,
    #[serde(default)]
    pub searches: Vec<BackupSearch>,
    /// Nastavení aplikace (doplňuje Android vrstva; nikdy token).
    #[serde(default)]
    pub settings: HashMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupTitle {
    pub kind: String,
    pub imdb_id: String,
    pub title_orig: String,
    #[serde(default)]
    pub title_cs: Option<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub year: Option<u16>,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub rating: Option<f32>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub anime: bool,
    #[serde(default)]
    pub tier: u8,
    #[serde(default)]
    pub score: f64,
    #[serde(default)]
    pub score_at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupWatch {
    pub kind: String,
    pub imdb_id: String,
    pub added_at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupProgress {
    pub kind: String,
    pub imdb_id: String,
    pub season: u16,
    pub episode: u16,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub finished: bool,
    pub updated_at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupTaste {
    pub feature: String,
    pub score: f64,
    pub score_at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupSearch {
    pub query: String,
    pub at: i64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RestoreReport {
    pub titles: u32,
    pub watchlist: u32,
    pub progress: u32,
    /// Kolik oblíbených se odebralo (jen synchronizace; záloha nic nemaže, dokud v ní není odebrání).
    pub watchlist_removed: u32,
}

fn valid_kind(k: &str) -> bool {
    k == "movie" || k == "series"
}

impl Db {
    /// Celá knihovna jako JSON.
    pub fn export_backup(&self, settings: HashMap<String, String>) -> Result<String> {
        let backup = self.export(settings, true)?;
        serde_json::to_string(&backup).map_err(|e| Error::BadResponse(format!("záloha: {e}")))
    }

    /// Knihovna pro synchronizaci: jako záloha, ale bez posledních hledání
    /// (ty patří k zařízení a smazané by se jinak vracely).
    pub(crate) fn export_for_sync(&self, settings: HashMap<String, String>) -> Result<Backup> {
        self.export(settings, false)
    }

    fn export(&self, settings: HashMap<String, String>, with_searches: bool) -> Result<Backup> {
        let now = self.now();
        self.with(|c| {
            // Oblíbené, rozkoukané, stažené + nejzajímavější otevírané.
            let mut stmt = c.prepare(&format!(
                "SELECT kind, imdb_id, title_orig, title_cs, aliases, year, poster, background, rating, genres,
                        anime, tier, score, score_at
                 FROM title t
                 WHERE EXISTS (SELECT 1 FROM watchlist w WHERE w.title_id = t.id)
                    OR EXISTS (SELECT 1 FROM progress p WHERE p.title_id = t.id)
                    OR EXISTS (SELECT 1 FROM download d WHERE d.title_id = t.id)
                    OR t.id IN (SELECT id FROM title WHERE tier >= 1 ORDER BY score DESC LIMIT {MAX_INTEREST_TITLES})"
            ))?;
            let titles = stmt
                .query_map([], |r| {
                    Ok(BackupTitle {
                        kind: r.get(0)?,
                        imdb_id: r.get(1)?,
                        title_orig: r.get(2)?,
                        title_cs: r.get(3)?,
                        aliases: from_json(&r.get::<_, String>(4)?),
                        year: r.get(5)?,
                        poster: r.get(6)?,
                        background: r.get(7)?,
                        rating: r.get(8)?,
                        genres: from_json(&r.get::<_, String>(9)?),
                        anime: r.get(10)?,
                        tier: r.get(11)?,
                        score: r.get(12)?,
                        score_at: r.get(13)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;

            let watchlist = c
                .prepare("SELECT t.kind, t.imdb_id, w.added_at FROM watchlist w JOIN title t ON t.id = w.title_id")?
                .query_map([], |r| Ok(BackupWatch { kind: r.get(0)?, imdb_id: r.get(1)?, added_at: r.get(2)? }))?
                .collect::<rusqlite::Result<Vec<_>>>()?;

            let progress = c
                .prepare(
                    "SELECT t.kind, t.imdb_id, p.season, p.episode, p.position_ms, p.duration_ms, p.finished, p.updated_at
                     FROM progress p JOIN title t ON t.id = p.title_id",
                )?
                .query_map([], |r| {
                    Ok(BackupProgress {
                        kind: r.get(0)?,
                        imdb_id: r.get(1)?,
                        season: r.get(2)?,
                        episode: r.get(3)?,
                        position_ms: r.get(4)?,
                        duration_ms: r.get(5)?,
                        finished: r.get(6)?,
                        updated_at: r.get(7)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;

            let taste = c
                .prepare("SELECT feature, score, score_at FROM taste")?
                .query_map([], |r| Ok(BackupTaste { feature: r.get(0)?, score: r.get(1)?, score_at: r.get(2)? }))?
                .collect::<rusqlite::Result<Vec<_>>>()?;

            let watchlist_removed = c
                .prepare("SELECT kind, imdb_id, removed_at FROM watchlist_removed")?
                .query_map([], |r| Ok(BackupWatch { kind: r.get(0)?, imdb_id: r.get(1)?, added_at: r.get(2)? }))?
                .collect::<rusqlite::Result<Vec<_>>>()?;

            let searches = if with_searches {
                c.prepare("SELECT query, at FROM search_recent ORDER BY at DESC LIMIT 50")?
                    .query_map([], |r| Ok(BackupSearch { query: r.get(0)?, at: r.get(1)? }))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            } else {
                Vec::new()
            };

            Ok(Backup {
                format: BACKUP_FORMAT.into(),
                version: BACKUP_VERSION,
                created_at: now,
                titles,
                watchlist,
                watchlist_removed,
                progress,
                taste,
                searches,
                settings,
            })
        })
    }

    /// Načte zálohu a doplní ji do knihovny. Vrací souhrn a nastavení ze zálohy.
    pub fn import_backup(&self, json: &str) -> Result<(RestoreReport, HashMap<String, String>)> {
        let b: Backup =
            serde_json::from_str(json).map_err(|e| Error::BadResponse(format!("tohle není záloha Kura ({e})")))?;
        if b.format != BACKUP_FORMAT {
            return Err(Error::BadResponse("tohle není záloha Kura".into()));
        }
        if b.version > BACKUP_VERSION {
            return Err(Error::BadResponse("záloha je z novější verze Kura — aktualizuj aplikaci".into()));
        }
        let settings = b.settings.clone();
        Ok((self.import(&b, None)?, settings))
    }

    /// Doplní knihovnu z cizí zálohy / druhého zařízení.
    ///
    /// `conflict_since` (synchronizace): čas poslední výměny s tím zařízením.
    /// Pozici, která se od té doby změnila na obou stranách (zapomenutá
    /// synchronizace), vyhrává ta, která je dál — dokoukané před rozkoukaným,
    /// pak delší pozice; u seriálu se v Pokračovat nabídne vzdálenější díl.
    /// Jinak (a u zálohy) vyhrává novější záznam.
    pub(crate) fn import(&self, b: &Backup, conflict_since: Option<i64>) -> Result<RestoreReport> {
        let now = self.now();
        self.with(|c| {
            let tx = c.transaction()?;
            // Tituly, u kterých se tady od poslední výměny něco dívalo (před importem).
            let touched_here: std::collections::HashSet<i64> = match conflict_since {
                Some(since) => tx
                    .prepare("SELECT DISTINCT title_id FROM progress WHERE updated_at > ?1")?
                    .query_map([since], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?,
                None => Default::default(),
            };
            let mut report = RestoreReport::default();
            let mut ids: HashMap<(String, String), i64> = HashMap::new();

            for t in b.titles.iter().filter(|t| valid_kind(&t.kind) && t.imdb_id.starts_with("tt")) {
                let existing: Option<i64> = tx
                    .query_row("SELECT id FROM title WHERE kind = ?1 AND imdb_id = ?2", params![t.kind, t.imdb_id], |r| {
                        r.get(0)
                    })
                    .optional()?;
                let id = match existing {
                    Some(id) => {
                        // Zájem ze zálohy přidat, nic nepřepsat.
                        tx.execute(
                            "UPDATE title SET tier = MAX(tier, ?2),
                                 score = CASE WHEN ?3 > score THEN ?3 ELSE score END,
                                 score_at = CASE WHEN ?3 > score THEN ?4 ELSE score_at END,
                                 anime = MAX(anime, ?5)
                             WHERE id = ?1",
                            params![id, t.tier, t.score, t.score_at, t.anime],
                        )?;
                        id
                    }
                    None => {
                        // Detail (epizody, popis) se dotáhne při otevření.
                        tx.execute(
                            "INSERT INTO title (kind, imdb_id, title_orig, title_cs, aliases, year, poster, background,
                                 rating, genres, anime, tier, score, score_at, seen_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                            params![
                                t.kind,
                                t.imdb_id,
                                t.title_orig,
                                t.title_cs,
                                to_json(&t.aliases),
                                t.year,
                                t.poster,
                                t.background,
                                t.rating,
                                to_json(&t.genres),
                                t.anime,
                                t.tier,
                                t.score,
                                t.score_at,
                                now
                            ],
                        )?;
                        report.titles += 1;
                        tx.last_insert_rowid()
                    }
                };
                ids.insert((t.kind.clone(), t.imdb_id.clone()), id);
            }

            for w in &b.watchlist {
                let Some(id) = ids.get(&(w.kind.clone(), w.imdb_id.clone())) else { continue };
                // Tady odebrané později, než ho tam přidali → nevracet.
                let removed_at: Option<i64> = tx
                    .query_row(
                        "SELECT removed_at FROM watchlist_removed WHERE kind = ?1 AND imdb_id = ?2",
                        params![w.kind, w.imdb_id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if removed_at.is_some_and(|at| at >= w.added_at) {
                    continue;
                }
                tx.execute("DELETE FROM watchlist_removed WHERE kind = ?1 AND imdb_id = ?2", params![w.kind, w.imdb_id])?;
                report.watchlist +=
                    tx.execute("INSERT OR IGNORE INTO watchlist (title_id, added_at) VALUES (?1, ?2)", params![id, w.added_at])?
                        as u32;
            }

            for r in b.watchlist_removed.iter().filter(|r| valid_kind(&r.kind)) {
                // Odebrané tam po přidání tady → odebrat i tady.
                report.watchlist_removed += tx.execute(
                    "DELETE FROM watchlist WHERE added_at <= ?3
                       AND title_id = (SELECT id FROM title WHERE kind = ?1 AND imdb_id = ?2)",
                    params![r.kind, r.imdb_id, r.added_at],
                )? as u32;
                tx.execute(
                    "INSERT INTO watchlist_removed (kind, imdb_id, removed_at) VALUES (?1, ?2, ?3)
                     ON CONFLICT (kind, imdb_id) DO UPDATE SET removed_at = MAX(removed_at, excluded.removed_at)",
                    params![r.kind, r.imdb_id, r.added_at],
                )?;
            }

            let mut conflict_series = std::collections::HashSet::new();
            for p in &b.progress {
                let Some(id) = ids.get(&(p.kind.clone(), p.imdb_id.clone())) else { continue };
                if p.kind == "series" && conflict_since.is_some_and(|s| p.updated_at > s) && touched_here.contains(id) {
                    conflict_series.insert(*id);
                }
                // Novější pozice vyhrává (záloha ze starého telefonu nepřepíše novou).
                // Změna na obou stranách od poslední výměny → vyhrává ta, co je dál.
                report.progress += tx.execute(
                    "INSERT INTO progress (title_id, season, episode, position_ms, duration_ms, finished, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT (title_id, season, episode) DO UPDATE SET
                         position_ms = excluded.position_ms, duration_ms = excluded.duration_ms,
                         finished = excluded.finished, updated_at = MAX(progress.updated_at, excluded.updated_at)
                     WHERE CASE
                         WHEN ?8 IS NOT NULL AND progress.updated_at > ?8 AND excluded.updated_at > ?8
                             THEN excluded.finished > progress.finished
                                  OR (excluded.finished = progress.finished AND excluded.position_ms > progress.position_ms)
                         ELSE excluded.updated_at > progress.updated_at
                     END",
                    params![id, p.season, p.episode, p.position_ms, p.duration_ms, p.finished, p.updated_at, conflict_since],
                )? as u32;
            }

            // Seriál sledovaný na obou zařízeních: v Pokračovat má být vzdálenější díl
            // (Pokračovat bere u titulu poslední pozici → vzdálenější díl dostane nejnovější čas).
            for id in conflict_series {
                let since = conflict_since.unwrap_or_default();
                let far: Option<(u16, u16, i64)> = tx
                    .query_row(
                        "SELECT season, episode, updated_at FROM progress
                         WHERE title_id = ?1 AND updated_at > ?2 ORDER BY season DESC, episode DESC LIMIT 1",
                        params![id, since],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                let latest: i64 =
                    tx.query_row("SELECT MAX(updated_at) FROM progress WHERE title_id = ?1", [id], |r| r.get(0))?;
                if let Some((season, episode, at)) = far {
                    if at < latest {
                        tx.execute(
                            "UPDATE progress SET updated_at = ?4 WHERE title_id = ?1 AND season = ?2 AND episode = ?3",
                            params![id, season, episode, latest + 1],
                        )?;
                    }
                }
            }

            for t in &b.taste {
                tx.execute(
                    "INSERT INTO taste (feature, score, score_at) VALUES (?1, ?2, ?3)
                     ON CONFLICT (feature) DO UPDATE SET score = excluded.score, score_at = excluded.score_at
                     WHERE excluded.score_at > taste.score_at",
                    params![t.feature, t.score, t.score_at],
                )?;
            }

            for s in &b.searches {
                tx.execute("INSERT OR IGNORE INTO search_recent (query, at) VALUES (?1, ?2)", params![s.query, s.at])?;
            }

            tx.commit()?;
            Ok(report)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matcher::MediaKind;
    use crate::meta::TitleMeta;
    use crate::storage::Target;

    fn meta(id: &str) -> TitleMeta {
        TitleMeta {
            imdb_id: id.into(),
            kind: MediaKind::Series,
            title_orig: format!("Titul {id}"),
            title_cs: Some("Český".into()),
            aliases: vec!["Alias".into()],
            year: Some(2020),
            overview: None,
            poster: Some("https://p".into()),
            background: None,
            logo: None,
            runtime_min: None,
            rating: Some(8.0),
            genres: vec!["Drama".into()],
            countries: vec![],
            anime: true,
            release_date: None,
            popularity: 0.0,
            episodes: vec![],
        }
    }

    #[test]
    fn roundtrip_into_empty_db() {
        let a = Db::in_memory_with_clock(|| 1_000).unwrap();
        let ids = a.upsert_cards(&[meta("tt1"), meta("tt2")]).unwrap();
        a.set_watchlist(ids[0], true).unwrap();
        a.save_progress(Target::episode(ids[1], 2, 3), 600_000, 1_400_000, None).unwrap();
        let mut settings = HashMap::new();
        settings.insert("max_titles".to_string(), "3000".to_string());
        let json = a.export_backup(settings).unwrap();
        assert!(json.contains("kuro-backup"));

        let b = Db::in_memory_with_clock(|| 2_000).unwrap();
        let (r, s) = b.import_backup(&json).unwrap();
        assert_eq!(r, RestoreReport { titles: 2, watchlist: 1, progress: 1, watchlist_removed: 0 });
        assert_eq!(s.get("max_titles").map(String::as_str), Some("3000"));
        let t = b.title_by_imdb(MediaKind::Series, "tt2").unwrap().unwrap();
        let p = b.progress(Target::episode(t.id, 2, 3)).unwrap().unwrap();
        assert_eq!(p.position_ms, 600_000);
        assert!(t.meta.anime);
        assert_eq!(t.meta.aliases, vec!["Alias"]);

        // Podruhé nic nového a starší pozice nepřepíše novější.
        b.save_progress(Target::episode(t.id, 2, 3), 900_000, 1_400_000, None).unwrap();
        let (r2, _) = b.import_backup(&json).unwrap();
        assert_eq!(r2, RestoreReport::default());
        assert_eq!(b.progress(Target::episode(t.id, 2, 3)).unwrap().unwrap().position_ms, 900_000);
    }

    #[test]
    fn removal_travels_and_wins_over_older_add() {
        let a = Db::in_memory_with_clock(|| 1_000).unwrap();
        let ida = a.upsert_cards(&[meta("tt1")]).unwrap()[0];
        a.set_watchlist(ida, true).unwrap();
        let b = Db::in_memory_with_clock(|| 2_000).unwrap();
        b.import(&a.export_for_sync(HashMap::new()).unwrap(), None).unwrap();
        let idb = b.title_by_imdb(MediaKind::Series, "tt1").unwrap().unwrap().id;
        assert!(b.in_watchlist(idb).unwrap());

        // B odebere (čas 2000) → A ho po synchronizaci taky nemá.
        b.set_watchlist(idb, false).unwrap();
        let r = a.import(&b.export_for_sync(HashMap::new()).unwrap(), None).unwrap();
        assert_eq!(r.watchlist_removed, 1);
        assert!(!a.in_watchlist(ida).unwrap());
        // A pošle starší přidání zpátky → B ho nevrátí.
        b.import(&a.export_for_sync(HashMap::new()).unwrap(), None).unwrap();
        assert!(!b.in_watchlist(idb).unwrap());

        // Nové přidání (po odebrání) zase projde.
        let c = Db::in_memory_with_clock(|| 3_000).unwrap();
        c.import(&b.export_for_sync(HashMap::new()).unwrap(), None).unwrap();
        let ids_c = c.upsert_cards(&[meta("tt1")]).unwrap();
        c.set_watchlist(ids_c[0], true).unwrap();
        b.import(&c.export_for_sync(HashMap::new()).unwrap(), None).unwrap();
        assert!(b.in_watchlist(idb).unwrap());
    }

    /// Zapomenutá synchronizace: obě zařízení se od poslední výměny dívala → vyhrává, co je dál.
    #[test]
    fn conflict_keeps_furthest_position() {
        use std::sync::atomic::{AtomicI64, Ordering};
        use std::sync::Arc;
        let clock_a = Arc::new(AtomicI64::new(1_000));
        let ca = clock_a.clone();
        let a = Db::in_memory_with_clock(move || ca.load(Ordering::SeqCst)).unwrap();
        let clock_b = Arc::new(AtomicI64::new(1_000));
        let cb = clock_b.clone();
        let b = Db::in_memory_with_clock(move || cb.load(Ordering::SeqCst)).unwrap();
        let film_a = a.upsert_cards(&[movie("tt5")]).unwrap()[0];
        let film_b = b.upsert_cards(&[movie("tt5")]).unwrap()[0];

        // Po poslední výměně (čas 500): na A daleko (dřív), na B kousek (později).
        a.save_progress(Target::movie(film_a), 90 * 60_000, 120 * 60_000, None).unwrap();
        clock_b.store(2_000, Ordering::SeqCst);
        b.save_progress(Target::movie(film_b), 10 * 60_000, 120 * 60_000, None).unwrap();

        // Bez konfliktu (záloha): novější vyhrává.
        let plain = Db::in_memory_with_clock(|| 0).unwrap();
        plain.import(&a.export_for_sync(HashMap::new()).unwrap(), None).unwrap();
        plain.import(&b.export_for_sync(HashMap::new()).unwrap(), None).unwrap();
        let t = plain.title_by_imdb(MediaKind::Movie, "tt5").unwrap().unwrap();
        assert_eq!(plain.progress(Target::movie(t.id)).unwrap().unwrap().position_ms, 10 * 60_000);

        // Synchronizace s poslední výměnou v 500: vyhrává pozice, která je dál.
        a.import(&b.export_for_sync(HashMap::new()).unwrap(), Some(500)).unwrap();
        assert_eq!(a.progress(Target::movie(film_a)).unwrap().unwrap().position_ms, 90 * 60_000);
        b.import(&a.export_for_sync(HashMap::new()).unwrap(), Some(500)).unwrap();
        assert_eq!(b.progress(Target::movie(film_b)).unwrap().unwrap().position_ms, 90 * 60_000);

        // Po výměně (čas 3000) B pustí film znovu od začátku → novější vyhrává (žádný konflikt).
        clock_b.store(4_000, Ordering::SeqCst);
        b.save_progress(Target::movie(film_b), 2 * 60_000, 120 * 60_000, None).unwrap();
        a.import(&b.export_for_sync(HashMap::new()).unwrap(), Some(3_000)).unwrap();
        assert_eq!(a.progress(Target::movie(film_a)).unwrap().unwrap().position_ms, 2 * 60_000);
    }

    /// Seriál na obou zařízeních: Pokračovat nabídne vzdálenější díl, i když se na něj dívalo dřív.
    #[test]
    fn conflict_series_continues_with_further_episode() {
        let a = Db::in_memory_with_clock(|| 1_000).unwrap();
        let b = Db::in_memory_with_clock(|| 2_000).unwrap();
        let sa = a.upsert_cards(&[meta("tt7")]).unwrap()[0];
        let sb = b.upsert_cards(&[meta("tt7")]).unwrap()[0];
        a.save_progress(Target::episode(sa, 1, 6), 20 * 60_000, 45 * 60_000, None).unwrap();
        b.save_progress(Target::episode(sb, 1, 2), 20 * 60_000, 45 * 60_000, None).unwrap();

        a.import(&b.export_for_sync(HashMap::new()).unwrap(), Some(0)).unwrap();
        let cw = a.continue_watching(10).unwrap();
        assert_eq!(cw.len(), 1);
        assert_eq!((cw[0].progress.target.season, cw[0].progress.target.episode), (1, 6));
        // Oba díly zůstanou v historii.
        assert_eq!(a.title_progress(sa).unwrap().len(), 2);
    }

    fn movie(id: &str) -> TitleMeta {
        TitleMeta { kind: MediaKind::Movie, ..meta(id) }
    }

    #[test]
    fn sync_export_skips_searches() {
        let a = Db::in_memory_with_clock(|| 1_000).unwrap();
        a.add_recent_search("duna").unwrap();
        assert!(a.export_for_sync(HashMap::new()).unwrap().searches.is_empty());
        assert!(a.export_backup(HashMap::new()).unwrap().contains("duna"));
    }

    #[test]
    fn rejects_foreign_json() {
        let db = Db::in_memory_with_clock(|| 0).unwrap();
        assert!(db.import_backup(r#"{"format":"vibe-backup","version":1,"created_at":0}"#).is_err());
        assert!(db.import_backup("nesmysl").is_err());
    }
}
