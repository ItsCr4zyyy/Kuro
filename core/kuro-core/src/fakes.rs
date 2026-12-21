//! Falešné filmy: trailer (nebo pár traileru) ve smyčce natažený na délku
//! filmu. Délkou i názvem projde, prozradí ho až obraz.
//!
//! Provideři dávají náhledové snímky rozložené po celé délce videa. U filmu
//! je skoro každý jiný; u smyčky se stejné záběry vracejí. Snímky se porovnají
//! percepčním otiskem (dHash 16×16 = 256 bitů) a když se část opakuje *téměř
//! pixel po pixelu*, jde nejspíš o smyčku.
//!
//! Filmy, kde se děj opakuje (časové smyčky – Mistrovská úroveň, Na hraně
//! zítřka, Na Hromnice o den více), tím neprojdou: opakované scény jsou
//! natočené znovu (jiný úhel, světlo, střih), takže otisky se liší. Hrubší
//! otisk 8×8 nestačil – záznam z kina (Wicked TS) s mnoha podobnými detaily
//! tváří měl 7 "opakování". Naměřeno s 16×16: skutečné filmy včetně záznamů
//! z kina a Mistrovské úrovně 0–2 opakované snímky z 25, smyčky traileru 4–6.
//! Podezřelý zdroj se navíc neskrývá, jen se odsune na konec seznamu.

use futures_util::future::join_all;
use image::imageops::FilterType;

use crate::matcher::MediaKind;
use crate::meta::TitleMeta;
use crate::providers::Preview;
use crate::storage::DAY_MS;

/// Nejvýš tolik snímků z jednoho souboru.
const MAX_FRAMES: usize = 25;
/// Snímky blíž než tohle (bitů z 256) jsou "tentýž záběr".
const SAME_FRAME_BITS: u32 = 45;
/// Snímek s menším rozsahem jasu (z 255) je tma/prolínačka – nepočítá se.
const MIN_CONTRAST: u8 = 40;
/// Pod tolik použitelných snímků se nerozhoduje.
const MIN_FRAMES: usize = 8;
/// Smyčka: aspoň tolik opakovaných snímků …
const MIN_REPEATS: usize = 4;
/// … z aspoň tolika *různých* vracejících se záběrů. Smyčka traileru vrací
/// víc scén (město, postava u okna, skupina…); skutečný film má nanejvýš jednu
/// skupinu podobných snímků – typicky tmavé záběry se světlem uprostřed,
/// které otisk hůř rozliší (naměřeno: filmy 0–1 skupina, smyčky 2–3).
const MIN_REPEAT_GROUPS: usize = 2;
/// Kontrolovat filmy vydané nejvýš před tolika dny (nebo ještě nevydané).
const RECENT_DAYS: i64 = 150;

/// Otisk jednoho snímku.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub hash: [u64; 4],
    pub contrast: u8,
}

impl Frame {
    fn distance(&self, other: &Frame) -> u32 {
        self.hash.iter().zip(other.hash).map(|(a, b)| (a ^ b).count_ones()).sum()
    }
}

/// dHash: obraz 17×16 ve stupních šedi, bit = jestli je pixel jasnější než
/// soused vpravo. Kontrast z hrubého 9×8 (drobné detaily ho nezvednou).
pub fn frame_of(img: &image::DynamicImage) -> Frame {
    let px: Vec<u8> = img.resize_exact(17, 16, FilterType::Triangle).to_luma8().into_raw();
    let mut hash = [0u64; 4];
    for r in 0..16 {
        for c in 0..16 {
            let bit = r * 16 + c;
            hash[bit / 64] |= u64::from(px[r * 17 + c] > px[r * 17 + c + 1]) << (bit % 64);
        }
    }
    let coarse: Vec<u8> = img.resize_exact(9, 8, FilterType::Triangle).to_luma8().into_raw();
    let (lo, hi) = coarse.iter().fold((u8::MAX, 0u8), |(lo, hi), &p| (lo.min(p), hi.max(p)));
    Frame { hash, contrast: hi - lo }
}

/// Rozhodnutí z otisků: `None` = málo použitelných snímků.
pub fn looks_looped(frames: &[Frame]) -> Option<bool> {
    let good: Vec<&Frame> = frames.iter().filter(|f| f.contrast > MIN_CONTRAST).collect();
    if good.len() < MIN_FRAMES {
        return None;
    }
    // Sousedé = "tentýž záběr"; skupiny = souvislé komponenty.
    let near: Vec<Vec<usize>> = (0..good.len())
        .map(|i| (0..good.len()).filter(|&j| j != i && good[i].distance(good[j]) <= SAME_FRAME_BITS).collect())
        .collect();
    let repeats = near.iter().filter(|n| !n.is_empty()).count();
    let mut group = vec![usize::MAX; good.len()];
    let mut groups = 0;
    for start in 0..good.len() {
        if near[start].is_empty() || group[start] != usize::MAX {
            continue;
        }
        let mut stack = vec![start];
        while let Some(i) = stack.pop() {
            if group[i] == usize::MAX {
                group[i] = groups;
                stack.extend(&near[i]);
            }
        }
        groups += 1;
    }
    Some(repeats >= MIN_REPEATS && groups >= MIN_REPEAT_GROUPS)
}

/// Má smysl kontrolovat? Falešné soubory se objevují kolem premiéry v kinech,
/// kdy skutečný film ještě nikde není. Starší tituly ani seriály ne.
pub fn worth_checking(meta: &TitleMeta, now_ms: i64) -> bool {
    if meta.kind != MediaKind::Movie {
        return false;
    }
    let today = now_ms.div_euclid(DAY_MS);
    match meta.release_date.as_deref().and_then(crate::storage::days_since_epoch) {
        Some(day) => today - day <= RECENT_DAYS,
        // Bez data: podle roku (letošní a loňské).
        None => meta.year.is_some_and(|y| i64::from(y) >= 1970 + (today * 10_000 / 3_652_425) - 1),
    }
}

async fn image(http: &reqwest::Client, url: &str) -> Option<image::DynamicImage> {
    let res = http.get(url).timeout(std::time::Duration::from_secs(10)).send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let bytes = res.bytes().await.ok()?;
    image::load_from_memory(&bytes).ok()
}

/// Stáhne náhledy a rozhodne. `None`: nejde rozhodnout (žádné/málo snímků,
/// chyba sítě) – takový výsledek se neukládá a zkusí se příště.
pub async fn check(http: &reqwest::Client, preview: &Preview) -> Option<bool> {
    let frames: Vec<Frame> = match preview {
        Preview::None => return None,
        Preview::Frames(urls) => join_all(urls.iter().take(MAX_FRAMES).map(|u| image(http, u)))
            .await
            .iter()
            .flatten()
            .map(frame_of)
            .collect(),
        Preview::Stripe { url, count } => {
            let img = image(http, url).await?;
            split_stripe(&img, *count).iter().map(frame_of).collect()
        }
    };
    looks_looped(&frames)
}

/// Kontrola zdrojů z hledání: použije uložené výsledky, zbytek dohledá.
pub struct PreviewCheck {
    http: reqwest::Client,
}

impl PreviewCheck {
    pub fn new(http: reqwest::Client) -> Self {
        Self { http }
    }

    /// Označí `looped` u nejlepších `top` zdrojů (s náhledy). Hotové výsledky
    /// vezme z `known`, nové vrátí k uložení. Nejvýš `budget` na všechno.
    pub async fn mark(
        &self,
        streams: &mut [crate::finder::FoundStream],
        top: usize,
        budget: std::time::Duration,
        known: impl Fn(&crate::finder::FoundStream) -> Option<bool>,
    ) -> Vec<(crate::providers::ProviderId, String, bool)> {
        crate::finder::sort_streams(streams);
        let mut todo = vec![];
        for (i, s) in streams.iter_mut().enumerate().filter(|(_, s)| s.preview != Preview::None).take(top) {
            match known(s) {
                Some(v) => s.looped = v,
                None => todo.push((i, s.preview.clone())),
            }
        }
        // Po třech souborech (každý až 25 obrázků naráz), dokud vystačí čas.
        let mut found: Vec<(usize, bool)> = vec![];
        let deadline = tokio::time::Instant::now() + budget;
        for chunk in todo.chunks(3) {
            let batch = join_all(chunk.iter().map(|(_, p)| check(&self.http, p)));
            let Ok(res) = tokio::time::timeout_at(deadline, batch).await else { break };
            found.extend(chunk.iter().zip(res).filter_map(|((i, _), v)| Some((*i, v?))));
        }
        found
            .into_iter()
            .map(|(i, v)| {
                streams[i].looped = v;
                (streams[i].provider, streams[i].ident.clone(), v)
            })
            .collect()
    }
}

/// Pruh se snímky vedle sebe → jednotlivé snímky.
fn split_stripe(img: &image::DynamicImage, count: u32) -> Vec<image::DynamicImage> {
    let count = count.clamp(1, MAX_FRAMES as u32);
    let w = img.width() / count;
    if w == 0 {
        return vec![];
    }
    (0..count).map(|i| img.crop_imm(i * w, 0, w, img.height())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pseudonáhodné, navzájem vzdálené otisky (každý jiný záběr).
    fn distinct(n: usize) -> Vec<Frame> {
        let mut x = 0x2545_F491_4F6C_DD1Du64;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        (0..n).map(|_| Frame { hash: [next(), next(), next(), next()], contrast: 200 }).collect()
    }

    /// Skoro stejný snímek (pár bitů jinak).
    fn near(f: &Frame, flip: u64) -> Frame {
        Frame { hash: [f.hash[0] ^ flip, f.hash[1], f.hash[2], f.hash[3]], contrast: 200 }
    }

    #[test]
    fn film_with_a_few_similar_shots_passes() {
        let mut v = distinct(25);
        // Časová smyčka: jedna scéna se vrátí skoro stejně (3 opakované snímky).
        v[10] = near(&v[2], 0b111);
        v[20] = near(&v[2], 0b1);
        assert_eq!(looks_looped(&v), Some(false));
    }

    #[test]
    fn trailer_loop_is_caught() {
        let mut v = distinct(21);
        // Jako Přehraj.to u smyčky: trefí se znovu jen dva záběry (4 z 21).
        v[9] = near(&v[2], 0b11);
        v[15] = near(&v[6], 0b101);
        assert_eq!(looks_looped(&v), Some(true));
    }

    #[test]
    fn one_group_of_similar_dark_shots_is_a_film() {
        // Wicked (záznam z kina): 4 tmavé záběry, které si otisk plete – ale
        // jde o jedinou skupinu, žádné jiné scény se nevracejí.
        let mut v = distinct(25);
        v[11] = near(&v[10], 0b1);
        v[19] = near(&v[10], 0b11);
        v[22] = near(&v[10], 0b111);
        assert_eq!(looks_looped(&v), Some(false));
    }

    #[test]
    fn dark_frames_and_too_few_frames() {
        // Černé snímky (titulky, prolínačky) jsou si podobné, ale nepočítají se.
        let mut v = distinct(10);
        v.extend((0..10).map(|_| Frame { hash: [0; 4], contrast: 5 }));
        assert_eq!(looks_looped(&v), Some(false));
        assert_eq!(looks_looped(&distinct(5)), None);
    }

    #[test]
    fn frame_hash_is_stable_under_rescaling() {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(320, 180, |x, y| {
            image::Rgb([(x * 255 / 320) as u8, (y * 255 / 180) as u8, ((x + y) % 256) as u8])
        }));
        let small = img.resize_exact(160, 90, FilterType::Triangle);
        let (a, b) = (frame_of(&img), frame_of(&small));
        assert!(a.distance(&b) <= SAME_FRAME_BITS);
        assert!(a.contrast > MIN_CONTRAST);
    }

    #[test]
    fn stripe_split() {
        let img = image::DynamicImage::new_rgb8(1000, 100);
        let parts = split_stripe(&img, 10);
        assert_eq!(parts.len(), 10);
        assert_eq!(parts[0].width(), 100);
    }

    #[test]
    fn only_recent_movies() {
        let day = |d: &str| crate::storage::days_since_epoch(d).unwrap() * DAY_MS;
        let mut m = TitleMeta {
            imdb_id: "tt1".into(),
            kind: MediaKind::Movie,
            title_orig: "X".into(),
            title_cs: None,
            aliases: vec![],
            year: Some(2026),
            overview: None,
            poster: None,
            background: None,
            logo: None,
            runtime_min: None,
            rating: None,
            genres: vec![],
            countries: vec![],
            anime: false,
            release_date: Some("2026-12-18".into()),
            popularity: 0.0,
            episodes: vec![],
        };
        assert!(worth_checking(&m, day("2026-12-20")));
        assert!(!worth_checking(&m, day("2027-08-01")));
        m.release_date = None;
        assert!(worth_checking(&m, day("2026-12-20")));
        m.year = Some(2020);
        assert!(!worth_checking(&m, day("2026-12-20")));
        m.kind = MediaKind::Series;
        m.year = Some(2026);
        assert!(!worth_checking(&m, day("2026-12-20")));
    }
}
