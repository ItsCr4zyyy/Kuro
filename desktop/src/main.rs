// Kuro pro Windows, Linux a macOS: jádro (kuro-core přes kuro-ffi) + Slint + mpv.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod format;
mod images;
mod instance;
mod mpv;
mod settings;
mod sync;
mod update;
mod window_state;

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use kuro_ffi::{
    AnimeCatalog, Catalog, Episode, KuroCore, LinkPurpose, MediaKind, ProgressInfo, Provider, StreamInfo, TitleCard,
    TitleDetail, UserEvent,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

slint::include_modules!();

/// Co právě hraje (kvůli ukládání pozice).
struct Playing {
    title_id: i64,
    season: i32,
    episode: i32,
    provider: Provider,
    ident: String,
    subtitles: Vec<(String, String, String)>,
    started_recorded: bool,
    position: f64,
    duration: f64,
}

/// Pro koho je otevřený výběr zdroje.
#[derive(Clone)]
struct StreamTarget {
    title_id: i64,
    season: i32,
    episode: i32,
    title: String,
    subtitle: String,
}

struct App {
    core: Arc<KuroCore>,
    rt: tokio::runtime::Handle,
    ui: slint::Weak<AppWindow>,
    mpv: Option<Rc<mpv::Mpv>>,
    detail: RefCell<Option<TitleDetail>>,
    hero: RefCell<Option<TitleCard>>,
    streams: RefCell<Vec<StreamInfo>>,
    stream_target: RefCell<Option<StreamTarget>>,
    playing: RefCell<Option<Playing>>,
    page_before_detail: Cell<Page>,
    search_gen: Cell<u64>,
    search_timer: slint::Timer,
    last_save: Cell<Instant>,
    mpv_events_scheduled: Arc<AtomicBool>,
    settings: RefCell<settings::Settings>,
    data_dir: PathBuf,
    pending_update: RefCell<Option<update::Release>>,
    /// Záložka domovské stránky (SECTION_…).
    section: Cell<i32>,
    /// Načtené řady pro záložky (do změny nastavení obsahu).
    home_cache: RefCell<std::collections::HashMap<i32, Rows>>,
    home_gen: Cell<u64>,
    /// Stav okna před celou obrazovkou (ukládá se místo ní).
    fullscreen_from: Cell<Option<window_state::WindowState>>,
    /// Synchronizace s telefonem (vlákno na pozadí).
    sync: Arc<sync::SyncCtl>,
    /// Uživatel chce přihlášení z telefonu.
    want_login: Cell<bool>,
}

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

fn app() -> Rc<App> {
    APP.with(|a| a.borrow().clone().expect("App"))
}

/// Spustí `fut` na pozadí a výsledek předá `then` ve vlákně UI.
fn spawn<T, F, C>(fut: F, then: C)
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
    C: FnOnce(&App, T) + Send + 'static,
{
    app().rt.spawn(async move {
        let v = fut.await;
        let _ = slint::invoke_from_event_loop(move || then(&app(), v));
    });
}

fn s(v: impl AsRef<str>) -> SharedString {
    SharedString::from(v.as_ref())
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

impl App {
    fn ui(&self) -> AppWindow {
        self.ui.upgrade().expect("okno")
    }
}

fn st(ui: &AppWindow) -> AppState<'_> {
    ui.global::<AppState>()
}

fn card(c: &TitleCard) -> Card {
    Card {
        id: c.id as i32,
        title: s(&c.title),
        subtitle: s(format::card_subtitle(c)),
        poster: s(c.poster.as_deref().unwrap_or("")),
        backdrop: s(c.background.as_deref().or(c.poster.as_deref()).unwrap_or("")),
    }
}

// --- domů ---------------------------------------------------------------------

#[derive(Clone, Copy)]
enum RowSrc {
    Catalog(MediaKind, Catalog),
    Anime(AnimeCatalog),
}

/// Záložky domovské stránky (jako na Androidu): vše, filmy, seriály, anime.
pub const SECTION_ALL: i32 = 0;
const SECTION_MOVIES: i32 = 1;
const SECTION_SERIES: i32 = 2;
const SECTION_ANIME: i32 = 3;

/// Řady pro záložku.
fn rows_for(section: i32) -> &'static [(&'static str, RowSrc)] {
    use RowSrc::{Anime, Catalog as C};
    match section {
        SECTION_MOVIES => &[
            ("Populární filmy", C(MediaKind::Movie, Catalog::Popular)),
            ("Novinky", C(MediaKind::Movie, Catalog::New)),
            ("Nejlépe hodnocené", C(MediaKind::Movie, Catalog::TopRated)),
        ],
        SECTION_SERIES => &[
            ("Populární seriály", C(MediaKind::Series, Catalog::Popular)),
            ("Novinky", C(MediaKind::Series, Catalog::New)),
            ("Nejlépe hodnocené", C(MediaKind::Series, Catalog::TopRated)),
        ],
        SECTION_ANIME => &[
            ("Teď populární", Anime(AnimeCatalog::Trending)),
            ("Tato sezóna", Anime(AnimeCatalog::Season)),
            ("Nejlépe hodnocené", Anime(AnimeCatalog::TopRated)),
            ("Nejoblíbenější", Anime(AnimeCatalog::Popular)),
            ("Anime filmy", Anime(AnimeCatalog::Movies)),
        ],
        _ => &[
            ("Populární filmy", C(MediaKind::Movie, Catalog::Popular)),
            ("Populární seriály", C(MediaKind::Series, Catalog::Popular)),
            ("Anime, které se teď sleduje", Anime(AnimeCatalog::Trending)),
            ("Nové filmy", C(MediaKind::Movie, Catalog::New)),
            ("Nové seriály", C(MediaKind::Series, Catalog::New)),
            ("Anime této sezóny", Anime(AnimeCatalog::Season)),
            ("Nejlépe hodnocené filmy", C(MediaKind::Movie, Catalog::TopRated)),
            ("Nejlépe hodnocené seriály", C(MediaKind::Series, Catalog::TopRated)),
            ("Nejlépe hodnocené anime", Anime(AnimeCatalog::TopRated)),
        ],
    }
}

/// Patří titul do záložky?
fn in_section(section: i32, kind: MediaKind, anime: bool) -> bool {
    match section {
        SECTION_MOVIES => kind == MediaKind::Movie && !anime,
        SECTION_SERIES => kind == MediaKind::Series && !anime,
        SECTION_ANIME => anime,
        _ => true,
    }
}

/// Druh obsahu záložky (kvůli vypnutí v nastavení).
fn section_content(section: i32) -> Option<settings::Content> {
    match section {
        SECTION_MOVIES => Some(settings::Content::Movies),
        SECTION_SERIES => Some(settings::Content::Series),
        SECTION_ANIME => Some(settings::Content::Anime),
        _ => None,
    }
}

/// Titul se ukáže v aktuální záložce (a není skrytý v nastavení).
fn shown_here(a: &App, kind: MediaKind, anime: bool) -> bool {
    in_section(a.section.get(), kind, anime) && a.settings.borrow().shows_title(kind, anime)
}

fn continue_item(c: &kuro_ffi::ContinueItem) -> ContinueItem {
    ContinueItem {
        id: c.title.id as i32,
        title: s(&c.title.title),
        caption: s(format::continue_caption(&c.progress)),
        image: s(c.title.background.as_deref().or(c.title.poster.as_deref()).unwrap_or("")),
        progress: if c.progress.duration_ms > 0 {
            c.progress.position_ms as f32 / c.progress.duration_ms as f32
        } else {
            0.0
        },
    }
}

/// Rozkoukané a oblíbené na domovské stránce (pro aktuální záložku).
fn refresh_continue(a: &App) {
    let items = a.core.continue_watching(20).unwrap_or_default();
    let list = items.iter().filter(|c| shown_here(a, c.title.kind, c.title.anime)).map(continue_item).collect();
    let favorites = a.core.watchlist().unwrap_or_default();
    let favorites = favorites.iter().filter(|c| shown_here(a, c.kind, c.anime)).map(card).collect();
    let ui = a.ui();
    st(&ui).set_continue_items(model(list));
    st(&ui).set_favorites(model(favorites));
}

/// Knihovna: všechno rozkoukané a oblíbené (bez skrytých druhů obsahu).
fn refresh_library(a: &App) {
    let set = a.settings.borrow();
    let items = a.core.continue_watching(100).unwrap_or_default();
    let list = items.iter().filter(|c| set.shows_title(c.title.kind, c.title.anime)).map(continue_item).collect();
    let favorites = a.core.watchlist().unwrap_or_default();
    let favorites = favorites.iter().filter(|c| set.shows_title(c.kind, c.anime)).map(card).collect();
    let ui = a.ui();
    st(&ui).set_library_continue(model(list));
    st(&ui).set_library_favorites(model(favorites));
}

/// Přepne záložku domovské stránky.
fn go_section(a: &App, section: i32) {
    let ui = a.ui();
    let state = st(&ui);
    let changed = a.section.get() != section;
    a.section.set(section);
    state.set_section(section);
    state.set_nav_solid(false);
    state.set_page(Page::Home);
    if changed {
        state.set_rows(model(vec![]));
        state.set_hero(Hero::default());
        load_home(a);
    } else {
        refresh_continue(a);
    }
}

/// Řady jedné záložky (už s českými názvy).
type Rows = Vec<(String, Vec<TitleCard>)>;

fn load_home(a: &App) {
    let ui = a.ui();
    let section = a.section.get();
    st(&ui).set_home_error(s(""));
    refresh_continue(a);

    // Záložka už je načtená → hned z paměti.
    if let Some(rows) = a.home_cache.borrow().get(&section).cloned() {
        st(&ui).set_home_loading(false);
        show_rows(a, rows);
        return;
    }
    st(&ui).set_home_loading(true);
    let generation = a.home_gen.get() + 1;
    a.home_gen.set(generation);

    let core = a.core.clone();
    // Jen řady pro druhy obsahu zapnuté v nastavení.
    let specs: Vec<(&'static str, RowSrc)> = {
        let set = a.settings.borrow();
        rows_for(section)
            .iter()
            .copied()
            .filter(|(_, src)| match src {
                RowSrc::Catalog(MediaKind::Movie, _) => set.shows(settings::Content::Movies),
                RowSrc::Catalog(_, _) => set.shows(settings::Content::Series),
                RowSrc::Anime(_) => set.shows(settings::Content::Anime),
            })
            .collect()
    };
    spawn(
        async move {
            // Všechny řady najednou, pořadí podle rows_for.
            let mut tasks = Vec::new();
            for (title, src) in specs {
                let core = core.clone();
                tasks.push((
                    title.to_string(),
                    tokio::spawn(async move {
                        match src {
                            RowSrc::Catalog(kind, cat) => core.catalog(kind, cat, None, 0).await,
                            RowSrc::Anime(cat) => core.anime_catalog(cat, 1).await,
                        }
                    }),
                ));
            }
            let mut rows = Vec::new();
            let mut failed = 0;
            for (title, task) in tasks {
                match task.await {
                    Ok(Ok(cards)) if !cards.is_empty() => rows.push((title, cards)),
                    Ok(Ok(_)) => {}
                    _ => failed += 1,
                }
            }
            // České názvy z Wikidat (jako na Androidu).
            let ids: Vec<i64> = rows.iter().flat_map(|(_, c)| c.iter().map(|c| c.id)).collect();
            if let Ok(local) = core.localize(ids).await {
                let by_id: std::collections::HashMap<i64, TitleCard> = local.into_iter().map(|c| (c.id, c)).collect();
                for (_, cards) in rows.iter_mut() {
                    for c in cards.iter_mut() {
                        if let Some(l) = by_id.get(&c.id) {
                            *c = l.clone();
                        }
                    }
                }
            }
            (rows, failed)
        },
        move |a, (rows, failed): (Rows, i32)| {
            if a.home_gen.get() != generation {
                return; // mezitím jiná záložka
            }
            let ui = a.ui();
            let state = st(&ui);
            state.set_home_loading(false);
            if rows.is_empty() {
                state.set_home_error(s(if failed > 0 {
                    "Katalog teď nejde načíst. Zkontroluj připojení."
                } else {
                    "Nic tu není."
                }));
                return;
            }
            // Do paměti jen kompletní načtení (při chybě se zkusí znovu).
            if failed == 0 {
                a.home_cache.borrow_mut().insert(section, rows.clone());
            }
            show_rows(a, rows);
        },
    );
}

fn show_rows(a: &App, mut rows: Rows) {
    let ui = a.ui();
    let state = st(&ui);
    // Jen tituly pro záložku a bez skrytých druhů (třeba anime mezi seriály).
    for (_, cards) in rows.iter_mut() {
        cards.retain(|c| shown_here(a, c.kind, c.anime));
    }
    rows.retain(|(_, c)| !c.is_empty());
    if rows.is_empty() {
        state.set_home_error(s("Nic tu není."));
        state.set_rows(model(vec![]));
        return;
    }
    // Doporučený titul: náhodný z prvních řad, s obrázkem na pozadí.
    let candidates: Vec<&TitleCard> =
        rows.iter().take(2).flat_map(|(_, c)| c.iter().take(10)).filter(|c| c.background.is_some()).collect();
    if !candidates.is_empty() {
        let pick = candidates[(seed() as usize) % candidates.len()].clone();
        set_hero(a, pick);
    }
    let list: Vec<CardRow> =
        rows.iter().map(|(t, cards)| CardRow { title: s(t), cards: model(cards.iter().map(card).collect()) }).collect();
    state.set_rows(model(list));
}

fn set_hero(a: &App, c: TitleCard) {
    let in_watchlist = a.core.watchlist().map(|w| w.iter().any(|x| x.id == c.id)).unwrap_or(false);
    st(&a.ui()).set_hero(Hero {
        valid: true,
        id: c.id as i32,
        title: s(&c.title),
        meta: s(format::hero_meta(&c)),
        backdrop: s(c.background.as_deref().unwrap_or("")),
        in_watchlist,
    });
    *a.hero.borrow_mut() = Some(c);
}

fn seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
    h.finish()
}

// --- hledání ------------------------------------------------------------------

/// Karty bez druhů obsahu skrytých v nastavení.
fn visible_cards(a: &App, cards: &[TitleCard]) -> Vec<Card> {
    let set = a.settings.borrow();
    cards.iter().filter(|c| set.shows_title(c.kind, c.anime)).map(card).collect()
}

fn search(a: &App, query: String) {
    let q = query.trim().to_owned();
    let generation = a.search_gen.get() + 1;
    a.search_gen.set(generation);
    let ui = a.ui();
    let state = st(&ui);
    if q.chars().count() < 2 {
        state.set_results(model(vec![]));
        state.set_searching(false);
        state.set_search_message(s("Hledej podle českého i originálního názvu."));
        return;
    }
    // Hned to, co je v databázi; pak z internetu.
    if let Ok(local) = a.core.search_local(q.clone(), None, 30) {
        state.set_results(model(visible_cards(a, &local)));
    }
    state.set_searching(true);
    let core = a.core.clone();
    spawn(async move { core.search(q, None).await }, move |a, res| {
        if a.search_gen.get() != generation {
            return; // mezitím se psalo dál
        }
        let ui = a.ui();
        let state = st(&ui);
        state.set_searching(false);
        match res {
            Ok(cards) => {
                let list = visible_cards(a, &cards);
                state.set_search_message(s(if list.is_empty() { "Nic nenalezeno." } else { "" }));
                state.set_results(model(list));
            }
            Err(e) => {
                if state.get_results().row_count() == 0 {
                    state.set_search_message(s(format!("Hledání selhalo ({}).", format::error_text(&e))));
                }
            }
        }
    });
}

// --- detail -------------------------------------------------------------------

fn open_detail(a: &App, id: i64) {
    let ui = a.ui();
    let state = st(&ui);
    let current = state.get_page();
    if current != Page::Detail {
        a.page_before_detail.set(current);
    }
    *a.detail.borrow_mut() = None;
    state.set_detail(DetailData::default());
    state.set_episodes(model(vec![]));
    state.set_seasons(model(vec![]));
    state.set_facts(model(vec![]));
    state.set_detail_error(s(""));
    state.set_detail_loading(true);
    state.set_streams_open(false);
    // Hned to, co víme z karty (ať stránka není prázdná).
    if let Ok(Some(c)) = a.core.title_card(id) {
        state.set_detail(DetailData {
            id: id as i32,
            title: s(&c.title),
            original: s(&c.original_title),
            meta: s(format::hero_meta(&c)),
            backdrop: s(c.background.as_deref().or(c.poster.as_deref()).unwrap_or("")),
            play_label: s("Přehrát"),
            ..Default::default()
        });
    }
    state.set_page(Page::Detail);
    let _ = a.core.record_event(id, UserEvent::Opened);

    let core = a.core.clone();
    spawn(async move { core.title_detail(id).await }, move |a, res| {
        let ui = a.ui();
        let state = st(&ui);
        if state.get_detail().id != id as i32 {
            return; // mezitím otevřený jiný titul
        }
        state.set_detail_loading(false);
        match res {
            Ok(d) => {
                *a.detail.borrow_mut() = Some(d);
                let season = default_season(a);
                show_detail(a, season);
            }
            Err(e) => state.set_detail_error(s(format!("Detail nejde načíst ({}).", format::error_text(&e)))),
        }
    });
}

/// Sezóna, ve které uživatel je (podle dalšího dílu), jinak první.
fn default_season(a: &App) -> i32 {
    let d = a.detail.borrow();
    let Some(d) = d.as_ref() else { return 0 };
    next_episode(d).map(|e| e.season).or_else(|| seasons(d).first().copied()).unwrap_or(0)
}

fn seasons(d: &TitleDetail) -> Vec<i32> {
    let mut v: Vec<i32> = d.episodes.iter().map(|e| e.season).collect();
    v.dedup();
    // Speciály (sezóna 0) až na konec.
    v.sort_by_key(|s| if *s == 0 { i32::MAX } else { *s });
    v.dedup();
    v
}

/// Díl, kterým pokračovat (jako na Androidu).
fn next_episode(d: &TitleDetail) -> Option<Episode> {
    let regular: Vec<&Episode> = d.episodes.iter().filter(|e| e.season > 0).collect();
    let Some(last) = d.progress.iter().max_by_key(|p| p.updated_at_ms) else {
        return regular.first().map(|e| (*e).clone());
    };
    let idx = regular.iter().position(|e| e.season == last.season && e.episode == last.episode);
    match idx {
        Some(i) if !last.finished => Some(regular[i].clone()),
        Some(i) => regular.get(i + 1).or(regular.get(i)).map(|e| (*e).clone()),
        None => regular.first().map(|e| (*e).clone()),
    }
}

fn progress_for<'a>(d: &'a TitleDetail, season: i32, episode: i32) -> Option<&'a ProgressInfo> {
    d.progress.iter().find(|p| p.season == season && p.episode == episode)
}

fn show_detail(a: &App, season: i32) {
    let ui = a.ui();
    let state = st(&ui);
    let d = a.detail.borrow();
    let Some(d) = d.as_ref() else { return };
    let c = &d.card;
    let is_series = c.kind == MediaKind::Series;
    let (play_label, can_play) = if is_series {
        match next_episode(d) {
            Some(e) => (format!("S{} E{}", e.season, e.episode), true),
            None => ("Přehrát".to_owned(), false),
        }
    } else {
        match progress_for(d, 0, 0).filter(|p| !p.finished && p.position_ms > 60_000) {
            Some(p) => (format!("Pokračovat {}", format::position(p.position_ms)), true),
            None => ("Přehrát".to_owned(), true),
        }
    };
    state.set_detail(DetailData {
        id: c.id as i32,
        title: s(&c.title),
        original: s(&c.original_title),
        meta: s(format::detail_meta(d)),
        genres: s(c.genres.join(" · ")),
        overview: s(d.overview.as_deref().unwrap_or("")),
        backdrop: s(c.background.as_deref().or(c.poster.as_deref()).unwrap_or("")),
        logo: s(d.logo.as_deref().unwrap_or("")),
        is_series,
        in_watchlist: d.in_watchlist,
        play_label: s(play_label),
        can_play,
    });
    let seasons = seasons(d);
    state.set_seasons(model(seasons));
    state.set_season(season);
    let eps: Vec<EpisodeItem> = d
        .episodes
        .iter()
        .filter(|e| e.season == season)
        .map(|e| {
            let p = progress_for(d, e.season, e.episode);
            EpisodeItem {
                season: e.season,
                episode: e.episode,
                title: s(match &e.name {
                    Some(n) => format!("{}. {}", e.episode, n),
                    None => format!("Díl {}", e.episode),
                }),
                date: s(e.air_date.as_deref().map(format::date).unwrap_or_default()),
                still: s(e.still.as_deref().or(c.background.as_deref()).unwrap_or("")),
                progress: p.filter(|p| p.duration_ms > 0).map(|p| p.position_ms as f32 / p.duration_ms as f32).unwrap_or(0.0),
                finished: p.is_some_and(|p| p.finished),
            }
        })
        .collect();
    state.set_episodes(model(eps));
    state.set_facts(model(
        format::facts(d).into_iter().map(|(l, v)| Fact { label: s(l), value: s(v) }).collect(),
    ));
}

// --- zdroje -------------------------------------------------------------------

fn open_streams(a: &App, season: i32, episode: i32) {
    let (title_id, title, subtitle) = {
        let d = a.detail.borrow();
        let Some(d) = d.as_ref() else { return };
        let ep_name = d.episodes.iter().find(|e| e.season == season && e.episode == episode).and_then(|e| e.name.clone());
        let subtitle = if season > 0 || episode > 0 {
            format!("S{season} E{episode}") + &ep_name.map(|n| format!(" · {n}")).unwrap_or_default()
        } else {
            String::new()
        };
        (d.card.id, d.card.title.clone(), subtitle)
    };
    *a.stream_target.borrow_mut() = Some(StreamTarget { title_id, season, episode, title: title.clone(), subtitle: subtitle.clone() });
    let ui = a.ui();
    let state = st(&ui);
    state.set_streams_title(s(if subtitle.is_empty() { title } else { subtitle }));
    state.set_streams_error(s(""));
    state.set_resolving(-1);
    state.set_streams_open(true);

    let cached = a.core.cached_streams(title_id, season, episode).ok();
    let fresh = cached.as_ref().is_some_and(|c| c.is_fresh && !c.streams.is_empty());
    set_streams(a, cached.map(|c| c.streams).unwrap_or_default());
    if fresh {
        state.set_streams_loading(false);
        return;
    }
    state.set_streams_loading(true);
    let core = a.core.clone();
    spawn(async move { core.find_streams(title_id, season, episode, None).await }, move |a, res| {
        let same = a.stream_target.borrow().as_ref().is_some_and(|t| t.title_id == title_id && t.season == season && t.episode == episode);
        if !same {
            return;
        }
        let ui = a.ui();
        let state = st(&ui);
        state.set_streams_loading(false);
        match res {
            Ok(list) => {
                if list.is_empty() {
                    state.set_streams_error(s("Žádný zdroj nenalezen. Zkus to později nebo zapni další zdroje."));
                }
                set_streams(a, list);
            }
            Err(e) => state.set_streams_error(s(format!("Hledání zdrojů selhalo ({}).", format::error_text(&e)))),
        }
    });
}

fn set_streams(a: &App, list: Vec<StreamInfo>) {
    let items: Vec<StreamItem> = list
        .iter()
        .enumerate()
        .map(|(i, x)| StreamItem {
            index: i as i32,
            quality: s(format::quality(x)),
            provider: s(format::provider(x.provider)),
            lang: s(format::language_line(x)),
            filename: s(&x.filename),
            size: s(format::size(x)),
            suspicious: (x.fail_count >= 2 && x.ok_count == 0) || x.maybe_trailer,
            note: s(if x.maybe_trailer {
                "Možná jen trailer ve smyčce, ne film"
            } else if x.fail_count >= 2 && x.ok_count == 0 {
                "Opakovaně nešel přehrát"
            } else {
                ""
            }),
        })
        .collect();
    st(&a.ui()).set_streams(model(items));
    *a.streams.borrow_mut() = list;
}

fn pick_stream(a: &App, index: i32) {
    let Some(stream) = a.streams.borrow().get(index as usize).cloned() else { return };
    let Some(target) = a.stream_target.borrow().clone() else { return };
    let ui = a.ui();
    if a.mpv.is_none() {
        st(&ui).set_streams_error(s(format!(
            "Přehrávač mpv chybí, video nejde pustit. {}",
            format::mpv_install_hint()
        )));
        return;
    }
    st(&ui).set_resolving(index);
    st(&ui).set_streams_error(s(""));
    let core = a.core.clone();
    let (provider, ident) = (stream.provider, stream.ident.clone());
    spawn(async move { core.resolve_stream(provider, ident, LinkPurpose::Stream).await }, move |a, res| {
        let ui = a.ui();
        let state = st(&ui);
        state.set_resolving(-1);
        match res {
            Ok(link) => {
                state.set_streams_open(false);
                start_playback(a, &target, &stream, &link.url, link.headers.into_iter().collect(), link.subtitles);
            }
            Err(e) => {
                let _ = a.core.report_stream(stream.provider, stream.ident.clone(), false);
                state.set_streams_error(s(format::stream_error(&e, stream.provider)));
                // Nefunkční zdroj spadl v pořadí níž.
                if let Ok(c) = a.core.cached_streams(target.title_id, target.season, target.episode) {
                    set_streams(a, c.streams);
                }
            }
        }
    });
}

// --- přehrávač ----------------------------------------------------------------

fn start_playback(
    a: &App,
    t: &StreamTarget,
    stream: &StreamInfo,
    url: &str,
    headers: Vec<(String, String)>,
    subs: Vec<kuro_ffi::SubtitleInfo>,
) {
    let Some(mpv) = a.mpv.as_ref() else { return };
    save_progress(a);
    let resume = a
        .core
        .progress(t.title_id, t.season, t.episode)
        .ok()
        .flatten()
        .filter(|p| !p.finished && p.position_ms > 30_000)
        .map(|p| p.position_ms as f64 / 1000.0);
    *a.playing.borrow_mut() = Some(Playing {
        title_id: t.title_id,
        season: t.season,
        episode: t.episode,
        provider: stream.provider,
        ident: stream.ident.clone(),
        subtitles: subs.into_iter().map(|x| (x.url, x.label, x.lang)).collect(),
        started_recorded: false,
        position: resume.unwrap_or(0.0),
        duration: 0.0,
    });
    let ui = a.ui();
    let state = st(&ui);
    state.set_player_title(s(&t.title));
    state.set_player_subtitle(s(&t.subtitle));
    state.set_player_error(s(""));
    state.set_buffering(true);
    state.set_position(resume.unwrap_or(0.0) as f32);
    state.set_duration(0.0);
    state.set_paused(false);
    state.set_audio_tracks(model(vec![]));
    state.set_sub_tracks(model(vec![]));
    state.set_page(Page::Player);
    mpv.load(url, resume, &headers);
}

fn handle_mpv_events(a: &App) {
    a.mpv_events_scheduled.store(false, Ordering::SeqCst);
    let Some(mpv) = a.mpv.clone() else { return };
    let ui = a.ui();
    let state = st(&ui);
    for ev in mpv.drain_events() {
        match ev {
            mpv::Event::TimePos(t) => {
                state.set_position(t as f32);
                if let Some(p) = a.playing.borrow_mut().as_mut() {
                    p.position = t;
                }
                if a.last_save.get().elapsed() > Duration::from_secs(10) {
                    save_progress(a);
                }
            }
            mpv::Event::Duration(d) => {
                state.set_duration(d as f32);
                if let Some(p) = a.playing.borrow_mut().as_mut() {
                    p.duration = d;
                }
            }
            mpv::Event::Pause(p) => state.set_paused(p),
            mpv::Event::Volume(v) => state.set_volume(v as f32),
            mpv::Event::Mute(m) => state.set_muted(m),
            mpv::Event::Buffering(b) => state.set_buffering(b),
            mpv::Event::FileLoaded => {
                state.set_buffering(false);
                let mut playing = a.playing.borrow_mut();
                if let Some(p) = playing.as_mut() {
                    if !p.started_recorded {
                        p.started_recorded = true;
                        let _ = a.core.playback_started(p.title_id, p.season, p.episode, p.provider, p.ident.clone());
                        let _ = a.core.report_stream(p.provider, p.ident.clone(), true);
                    }
                    for (url, label, lang) in &p.subtitles {
                        mpv.command(&["sub-add", url, "auto", label, lang]);
                    }
                }
                drop(playing);
                refresh_tracks(a);
            }
            mpv::Event::TrackList => refresh_tracks(a),
            mpv::Event::EndFile { eof, error } => {
                if let Some(err) = error {
                    if state.get_page() == Page::Player {
                        state.set_buffering(false);
                        state.set_player_error(s(format!("Zdroj se nepodařilo otevřít ({err}). Zkus jiný.")));
                        let playing = a.playing.borrow();
                        if let Some(p) = playing.as_ref() {
                            let _ = a.core.report_stream(p.provider, p.ident.clone(), false);
                        }
                    }
                } else if eof {
                    // Dohráno: uložit jako dokoukané.
                    if let Some(p) = a.playing.borrow_mut().as_mut() {
                        p.position = p.duration;
                    }
                    save_progress(a);
                }
            }
            mpv::Event::Shutdown => {}
        }
    }
}

fn refresh_tracks(a: &App) {
    let Some(mpv) = a.mpv.as_ref() else { return };
    let tracks = mpv.tracks();
    let item = |t: &mpv::Track| TrackItem { id: t.id as i32, label: s(format::track_label(t)), selected: t.selected };
    let ui = a.ui();
    let state = st(&ui);
    state.set_audio_tracks(model(tracks.iter().filter(|t| t.kind == "audio").map(item).collect()));
    let subs: Vec<TrackItem> = tracks.iter().filter(|t| t.kind == "sub").map(item).collect();
    state.set_sub_off(!subs.iter().any(|t| t.selected));
    state.set_sub_tracks(model(subs));
}

fn save_progress(a: &App) {
    a.last_save.set(Instant::now());
    let playing = a.playing.borrow();
    let Some(p) = playing.as_ref() else { return };
    if p.duration <= 0.0 || p.position <= 0.0 {
        return;
    }
    let _ = a.core.save_progress(
        p.title_id,
        p.season,
        p.episode,
        (p.position * 1000.0) as i64,
        (p.duration * 1000.0) as i64,
        Some(p.provider),
        Some(p.ident.clone()),
    );
}

fn close_player(a: &App) {
    save_progress(a);
    if let Some(mpv) = a.mpv.as_ref() {
        mpv.stop();
    }
    *a.playing.borrow_mut() = None;
    let ui = a.ui();
    if st(&ui).get_fullscreen() {
        ui.window().set_fullscreen(false);
        st(&ui).set_fullscreen(false);
        a.fullscreen_from.set(None);
    }
    set_cursor_visible(&ui, true);
    st(&ui).set_page(Page::Detail);
    // Nová pozice → poslat do telefonu (když je spárovaný a poblíž).
    if a.core.sync_peers().is_ok_and(|p| !p.is_empty()) {
        a.sync.run_now(false);
    }
    // Pozice a "další díl" v detailu podle toho, co se právě dívalo.
    let id = a.detail.borrow().as_ref().map(|d| d.card.id);
    if let Some(id) = id {
        if let Ok(progress) = a.core.title_progress(id) {
            if let Some(d) = a.detail.borrow_mut().as_mut() {
                d.progress = progress;
            }
        }
    }
    show_detail(a, st(&ui).get_season());
}

// --- nastavení ----------------------------------------------------------------

const PROVIDERS: [Provider; 3] = [Provider::Webshare, Provider::PrehrajTo, Provider::Hellspy];

/// Zapnuté zdroje → jádro. Webshare bez přihlášení nejde použít.
fn apply_providers(a: &App) {
    let set = a.settings.borrow();
    let logged = a.core.is_webshare_logged_in();
    let disabled: Vec<Provider> =
        PROVIDERS.into_iter().filter(|p| !set.enabled(*p) || (*p == Provider::Webshare && !logged)).collect();
    let _ = a.core.set_disabled_providers(disabled);
}

fn settings_ui(a: &App) {
    let ui = a.ui();
    let state = st(&ui);
    let set = a.settings.borrow();
    let logged = a.core.is_webshare_logged_in();
    state.set_prov_webshare(set.enabled(Provider::Webshare));
    state.set_prov_prehrajto(set.enabled(Provider::PrehrajTo));
    state.set_prov_hellspy(set.enabled(Provider::Hellspy));
    let active = PROVIDERS.iter().filter(|p| set.enabled(**p) && (**p != Provider::Webshare || logged)).count();
    state.set_no_provider(active == 0);
    state.set_ws_logged_in(logged);
    if !logged {
        state.set_ws_note(s("Potřebuje účet. Původní kvalita (4K, HDR), všechny zvukové stopy."));
    }
    state.set_show_movies(set.shows(settings::Content::Movies));
    state.set_show_series(set.shows(settings::Content::Series));
    state.set_show_anime(set.shows(settings::Content::Anime));
    state.set_max_titles(set.max_titles);
}

fn refresh_account(a: &App) {
    if !a.core.is_webshare_logged_in() {
        return;
    }
    st(&a.ui()).set_ws_note(s("Přihlášen"));
    let core = a.core.clone();
    spawn(async move { core.webshare_account().await }, |a, res| {
        let note = match res {
            Ok(acc) => {
                let who = acc.username.map(|u| format!(" jako {u}")).unwrap_or_default();
                if acc.vip {
                    let until = acc.vip_until.map(|d| format!(" do {}", format::date(&d[..d.len().min(10)]))).unwrap_or_default();
                    format!("Přihlášen{who} · VIP{until}")
                } else {
                    format!("Přihlášen{who} · bez VIP, přehrávání bude pomalé")
                }
            }
            Err(kuro_ffi::KuroError::AuthExpired) => {
                // Token vypršel: odhlásit, ať se dá přihlásit znovu.
                a.core.set_webshare_token(None);
                a.settings.borrow().set_token(None);
                apply_providers(a);
                settings_ui(a);
                return;
            }
            Err(_) => "Přihlášen · stav účtu teď nejde zjistit".to_owned(),
        };
        st(&a.ui()).set_ws_note(s(note));
    });
}

fn ws_login(a: &App, user: String, pass: String) {
    let ui = a.ui();
    st(&ui).set_ws_busy(true);
    st(&ui).set_ws_error(s(""));
    let core = a.core.clone();
    spawn(async move { core.webshare_login(user.trim().to_owned(), pass).await }, |a, res| {
        let ui = a.ui();
        st(&ui).set_ws_busy(false);
        match res {
            Ok(token) => {
                a.settings.borrow().set_token(Some(&token));
                a.core.set_webshare_token(Some(token));
                // Kdo se přihlásí, chce Webshare používat.
                a.settings.borrow_mut().set_provider(Provider::Webshare, true);
                apply_providers(a);
                settings_ui(a);
                refresh_account(a);
            }
            Err(kuro_ffi::KuroError::BadCredentials) => st(&ui).set_ws_error(s("Špatné jméno nebo heslo.")),
            Err(e) => st(&ui).set_ws_error(s(format!("Přihlášení se nepovedlo ({}).", format::error_text(&e))))
        }
    });
}

/// Po změně toho, co se ukazuje (Filmy/Seriály/Anime): nastavení a domov znovu.
fn content_changed(a: &App) {
    settings_ui(a);
    // Domov se načte znovu, ať odpovídá; skrytá záložka → "Domů".
    a.home_cache.borrow_mut().clear();
    if section_content(a.section.get()).is_some_and(|c| !a.settings.borrow().shows(c)) {
        a.section.set(SECTION_ALL);
        st(&a.ui()).set_section(SECTION_ALL);
    }
    st(&a.ui()).set_rows(model(vec![]));
    load_home(a);
}

// --- synchronizace s telefonem ---------------------------------------------------

/// Stav počítače pro vlákno synchronizace (po každé změně nastavení / žádosti o přihlášení).
fn sync_push_local(a: &App) {
    let (settings, settings_at) = a.settings.borrow().to_sync();
    a.sync.set_local(kuro_ffi::SyncLocal {
        name: sync::device_name(),
        settings,
        settings_at,
        want_login: a.want_login.get() && !a.core.is_webshare_logged_in(),
    });
}

fn sync_peers_ui(a: &App) {
    let peers = a.core.sync_peers().unwrap_or_default();
    let rows = peers
        .iter()
        .map(|p| {
            let note = if p.incoming && p.last_sync == 0 {
                "čeká, až se ozve (Kuro tam musí být otevřené ve stejné síti)".to_owned()
            } else {
                sync::ago(p.last_sync)
            };
            SyncPeerRow { id: s(&p.id), name: s(&p.name), note: s(note) }
        })
        .collect();
    st(&a.ui()).set_sync_peers(model(rows));
}

/// Poslouchat v síti, když je spárovaný počítač, který se má ozvat sem (tenhle zadal jeho kód).
fn sync_serve_update(a: &App) {
    let incoming = a.core.sync_peers().is_ok_and(|p| p.iter().any(|p| p.incoming));
    if !incoming {
        a.core.sync_serve_stop();
        return;
    }
    let host = sync::Host {
        ctl: a.sync.clone(),
        done: Box::new(|res| {
            let _ = slint::invoke_from_event_loop(move || {
                let a = app();
                match res {
                    Ok(r) => {
                        let round = kuro_ffi::SyncRound { results: vec![r], errors: vec![], paired: None, found: vec![] };
                        sync_round(&a, sync::RoundOutcome { round, user: false });
                    }
                    Err(e) => st(&a.ui()).set_sync_status(s(format!("Synchronizace se nepovedla: {e}"))),
                }
            });
        }),
    };
    if let Err(e) = a.core.clone().sync_serve_start(Arc::new(host)) {
        st(&a.ui()).set_sync_status(s(format!("Čekání na druhý počítač nejde spustit: {}", format::error_text(&e))));
    }
}

fn sync_pair(a: &App) {
    let ui = a.ui();
    let Ok(offer) = a.core.sync_offer_new(sync::device_name()) else { return };
    let Some(qr) = sync::qr_image(&offer.qr) else { return };
    st(&ui).set_sync_qr(qr);
    st(&ui).set_sync_code(s(&offer.code));
    st(&ui).set_sync_status(s(""));
    st(&ui).set_sync_pairing(true);
    a.sync.set_pairing(true);
}

/// Výsledek kola synchronizace (ve vlákně UI).
fn sync_round(a: &App, out: sync::RoundOutcome) {
    let ui = a.ui();
    let state = st(&ui);
    state.set_sync_busy(false);
    let r = &out.round;
    if r.paired.is_some() {
        a.sync.set_pairing(false);
        state.set_sync_pairing(false);
    }
    let mut changed = false;
    let mut got_login = false;
    let mut lines = Vec::new();
    for res in &r.results {
        if let Some(map) = &res.settings {
            a.settings.borrow_mut().apply_sync(map, res.settings_at);
            content_changed(a);
        }
        if let Some(token) = &res.login {
            got_login = true;
            a.settings.borrow().set_token(Some(token));
            a.core.set_webshare_token(Some(token.clone()));
            a.settings.borrow_mut().set_provider(Provider::Webshare, true);
            apply_providers(a);
            settings_ui(a);
            refresh_account(a);
        }
        let n = res.titles + res.watchlist + res.watchlist_removed + res.progress;
        changed |= n > 0;
        let mut what = Vec::new();
        if res.watchlist > 0 {
            what.push(sync::count(res.watchlist, "oblíbený", "oblíbené", "oblíbených"));
        }
        if res.watchlist_removed > 0 {
            let n = res.watchlist_removed;
            what.push(sync::count(n, "odebraný z oblíbených", "odebrané z oblíbených", "odebraných z oblíbených"));
        }
        if res.progress > 0 {
            what.push(sync::count(res.progress, "pozice", "pozice", "pozic"));
        }
        lines.push(if what.is_empty() {
            format!("Synchronizováno s {} (nic nového).", res.peer_name)
        } else {
            format!("Synchronizováno s {}: nově {}.", res.peer_name, what.join(", "))
        });
    }
    if a.want_login.get() && (got_login || !r.results.is_empty()) {
        a.want_login.set(false);
        state.set_ws_phone_waiting(false);
        if !got_login {
            state.set_ws_error(s("Telefon není přihlášený k Webshare. Přihlas se v něm, nebo tady jménem a heslem."));
        }
    }
    for e in &r.errors {
        lines.push(format!("Synchronizace se nepovedla: {e}"));
    }
    if lines.is_empty() && out.user && r.found.is_empty() {
        lines.push("Telefon se nenašel. Je v něm Kuro otevřené a ve stejné Wi-Fi?".to_owned());
        state.set_sync_ask_address(true);
    }
    if !r.results.is_empty() {
        state.set_sync_ask_address(false);
    }
    if let Some(p) = &r.paired {
        lines.insert(0, format!("Spárováno s {}.", p.name));
    }
    if !lines.is_empty() {
        state.set_sync_status(s(lines.join(" ")));
    }
    if changed {
        refresh_continue(a);
        if state.get_page() == Page::Library {
            refresh_library(a);
        }
    }
    sync_peers_ui(a);
    sync_push_local(a);
}

fn clean_memory(a: &App) {
    let ui = a.ui();
    st(&ui).set_cleaning(true);
    st(&ui).set_clean_result(s(""));
    let core = a.core.clone();
    let max = a.settings.borrow().max_titles;
    let cache = images::cache_dir();
    spawn(
        async move {
            let r = core.deep_clean(max);
            if let Some(dir) = cache {
                let _ = tokio::fs::remove_dir_all(&dir).await;
            }
            r
        },
        |a, r| {
            images::clear_memory();
            let ui = a.ui();
            st(&ui).set_cleaning(false);
            st(&ui).set_clean_result(s(match r {
                Ok(r) => format!(
                    "Smazáno {} titulů a obrázky z cache. Zbývá {}.",
                    r.expired + r.evicted,
                    r.titles_left
                ),
                Err(_) => "Pročištění se nepovedlo.".to_owned(),
            }));
        },
    );
}

fn backup_export(a: &App) {
    let ui = a.ui();
    let name = format!("kuro-zaloha-{}.json", kuro_core::time::today_iso());
    let Some(path) = rfd::FileDialog::new().set_file_name(&name).add_filter("Záloha Kuro", &["json"]).save_file() else {
        return;
    };
    let json = a.core.export_backup(a.settings.borrow().to_backup());
    st(&ui).set_backup_result(s(match json.map(|j| std::fs::write(&path, j)) {
        Ok(Ok(())) => format!("Uloženo do {}.", path.display()),
        _ => "Zálohu se nepovedlo uložit.".to_owned(),
    }));
}

fn backup_import(a: &App) {
    let ui = a.ui();
    let Some(path) = rfd::FileDialog::new().add_filter("Záloha Kuro", &["json"]).pick_file() else { return };
    let Ok(json) = std::fs::read_to_string(&path) else {
        st(&ui).set_backup_result(s("Soubor nejde přečíst."));
        return;
    };
    match a.core.import_backup(json) {
        Ok(r) => {
            a.settings.borrow_mut().apply_backup(&r.settings);
            apply_providers(a);
            settings_ui(a);
            st(&ui).set_backup_result(s(format!(
                "Obnoveno: {} titulů, {} oblíbených, {} pozic.",
                r.titles, r.watchlist, r.progress
            )));
            load_home(a);
        }
        Err(_) => st(&ui).set_backup_result(s("Tohle není záloha Kuro, nebo je poškozená.")),
    }
}

fn update_check(a: &App) {
    let ui = a.ui();
    st(&ui).set_update_busy(true);
    st(&ui).set_update_message(s(""));
    spawn(update::check(env!("CARGO_PKG_VERSION")), |a, res| {
        let ui = a.ui();
        let state = st(&ui);
        state.set_update_busy(false);
        match res {
            Ok(None) => state.set_update_message(s("Máš nejnovější verzi.")),
            Ok(Some(r)) => {
                state.set_update_version(s(&r.version));
                state.set_update_notes(s(&r.notes));
                state.set_update_size(s(format::bytes(r.size)));
                *a.pending_update.borrow_mut() = Some(r);
            }
            Err(e) => state.set_update_message(s(e)),
        }
    });
}

fn update_install(a: &App) {
    let Some(release) = a.pending_update.borrow().clone() else { return };
    let ui = a.ui();
    st(&ui).set_update_busy(true);
    st(&ui).set_update_progress(0.0);
    st(&ui).set_update_message(s(""));
    let weak = ui.as_weak();
    let progress = move |p: f32| {
        let _ = weak.upgrade_in_event_loop(move |ui| st(&ui).set_update_progress(p));
    };
    spawn(update::install(release, a.data_dir.clone(), progress), |a, res| {
        let ui = a.ui();
        st(&ui).set_update_busy(false);
        match res {
            Ok(()) => {
                st(&ui).set_update_done(true);
                st(&ui).set_update_message(s("Hotovo. Nová verze naběhne po restartu."));
            }
            Err(e) => st(&ui).set_update_message(s(e)),
        }
    });
}

// --- start --------------------------------------------------------------------

/// Okno do popředí (druhé spuštění Kuro).
fn show_window(ui: &AppWindow) {
    use slint::winit_030::WinitWindowAccessor;
    let _ = ui.show();
    ui.window().set_minimized(false);
    ui.window().with_winit_window(|w| {
        w.set_minimized(false);
        w.focus_window();
    });
}

fn set_cursor_visible(ui: &AppWindow, on: bool) {
    use slint::winit_030::WinitWindowAccessor;
    ui.window().with_winit_window(|w| w.set_cursor_visible(on));
}

fn save_window(a: &App) {
    window_state::store(&a.data_dir, a.ui().window(), a.fullscreen_from.get());
}

fn data_dir() -> PathBuf {
    // KURO_DATA_DIR: jiná složka s daty (testy, druhý profil).
    let dir = std::env::var_os("KURO_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("Kuro"));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn device_id(dir: &std::path::Path) -> String {
    let f = dir.join("device_id");
    if let Ok(id) = std::fs::read_to_string(&f) {
        if !id.trim().is_empty() {
            return id.trim().to_owned();
        }
    }
    let id = format!("{:016x}{:016x}", seed(), seed());
    let _ = std::fs::write(&f, &id);
    id
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Video se kreslí přes OpenGL pod vzhled aplikace → renderer s OpenGL.
    slint::BackendSelector::new().require_opengl().select()?;

    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build()?;
    let dir = data_dir();
    // Jen jedno okno: druhé spuštění ukáže to otevřené a skončí (kouřový test se nehlídá).
    let smoke = std::env::var_os("KURO_SMOKE").is_some();
    if !smoke {
        let on_show = || {
            let _ = slint::invoke_from_event_loop(|| show_window(&app().ui()));
        };
        if let instance::Start::AlreadyRunning = instance::start(&dir, on_show) {
            return Ok(());
        }
    }
    update::cleanup(&dir);
    let core = KuroCore::new(dir.join("kuro.db").to_string_lossy().into_owned(), device_id(&dir))?;
    let settings = settings::Settings::load(&dir);
    if let Some(token) = settings.token() {
        core.set_webshare_token(Some(token));
    }

    let ui = AppWindow::new()?;
    st(&ui).set_version(s(env!("CARGO_PKG_VERSION")));
    images::init(rt.handle().clone(), dirs::cache_dir().unwrap_or_else(|| dir.clone()).join("Kuro"), &ui);

    // KURO_NO_MPV=1: bez přehrávače (diagnostika, když mpv padá).
    let mpv_result = if std::env::var_os("KURO_NO_MPV").is_some() {
        Err("vypnuto přes KURO_NO_MPV".to_owned())
    } else {
        mpv::Mpv::new()
    };
    let mpv = match mpv_result {
        Ok(m) => Some(Rc::new(m)),
        Err(e) => {
            eprintln!("mpv: {e}");
            st(&ui).set_mpv_error(s(e));
            None
        }
    };
    st(&ui).set_mpv_available(mpv.is_some());
    // Hlasitost z minula.
    let volume = settings.volume;
    if let Some(m) = mpv.as_ref() {
        m.set_property("volume", &volume.to_string());
    }
    st(&ui).set_volume(volume as f32);

    let the_app = Rc::new(App {
        core,
        rt: rt.handle().clone(),
        ui: ui.as_weak(),
        mpv,
        detail: RefCell::new(None),
        hero: RefCell::new(None),
        streams: RefCell::new(Vec::new()),
        stream_target: RefCell::new(None),
        playing: RefCell::new(None),
        page_before_detail: Cell::new(Page::Home),
        search_gen: Cell::new(0),
        search_timer: slint::Timer::default(),
        last_save: Cell::new(Instant::now()),
        mpv_events_scheduled: Arc::new(AtomicBool::new(false)),
        settings: RefCell::new(settings),
        data_dir: dir.clone(),
        pending_update: RefCell::new(None),
        section: Cell::new(SECTION_ALL),
        home_cache: RefCell::new(Default::default()),
        home_gen: Cell::new(0),
        fullscreen_from: Cell::new(None),
        sync: sync::SyncCtl::new(),
        want_login: Cell::new(false),
    });
    APP.with(|a| *a.borrow_mut() = Some(the_app.clone()));

    if let Some(mpv) = the_app.mpv.as_ref() {
        // Události mpv → zpracovat ve vlákně UI (jednou, i když jich přijde víc).
        let flag = the_app.mpv_events_scheduled.clone();
        mpv.set_wakeup(Box::new(move || {
            if !flag.swap(true, Ordering::SeqCst) {
                let _ = slint::invoke_from_event_loop(|| handle_mpv_events(&app()));
            }
        }));
        // Vykreslování videa pod vzhled.
        let weak = ui.as_weak();
        let mpv = mpv.clone();
        ui.window().set_rendering_notifier(move |state, api| match state {
            slint::RenderingState::RenderingSetup => {
                if let slint::GraphicsAPI::NativeOpenGL { get_proc_address } = api {
                    let w = weak.clone();
                    let on_frame = Box::new(move || {
                        let _ = w.upgrade_in_event_loop(|ui| ui.window().request_redraw());
                    });
                    if let Err(e) = mpv.init_gl(get_proc_address, on_frame) {
                        eprintln!("{e}");
                    }
                }
            }
            slint::RenderingState::BeforeRendering => {
                if let Some(ui) = weak.upgrade() {
                    if st(&ui).get_page() == Page::Player {
                        let size = ui.window().size();
                        mpv.render(size.width, size.height);
                    }
                }
            }
            slint::RenderingState::AfterRendering => mpv.report_swap(),
            slint::RenderingState::RenderingTeardown => mpv.free_gl(),
            _ => {}
        })?;
    }

    apply_providers(&the_app);
    settings_ui(&the_app);
    wire_callbacks(&ui);
    load_home(&the_app);
    sync_push_local(&the_app);
    sync_peers_ui(&the_app);
    if !smoke {
        the_app.sync.start(the_app.core.clone(), |out| {
            let _ = slint::invoke_from_event_loop(move || sync_round(&app(), out));
        });
        sync_serve_update(&the_app);
    }

    // Kouřový test pro CI a instalační skripty: okno se otevře, vykreslí a po
    // pár sekundách zavře. Výsledek (hlavně jestli se načetlo mpv) jde na výstup.
    if smoke {
        slint::Timer::single_shot(Duration::from_secs(4), || {
            let _ = slint::quit_event_loop();
        });
    }

    // Okno jako při posledním zavření.
    let saved = window_state::load(&dir);
    if let Some(s) = &saved {
        window_state::restore_before_show(ui.window(), s);
    }
    ui.window().on_close_requested(|| {
        save_window(&app());
        slint::CloseRequestResponse::HideWindow
    });
    ui.show()?;
    if let Some(s) = &saved {
        window_state::restore_after_show(ui.window(), s);
    }
    slint::run_event_loop()?;
    let _ = ui.hide();
    if smoke {
        let mpv_ok = the_app.mpv.as_ref().is_some_and(|m| m.has_gl());
        println!(
            "kuro smoke: okno ok, mpv {}",
            match &the_app.mpv {
                Some(m) if m.has_gl() => "ok",
                Some(_) => "načtené, ale bez vykreslování (OpenGL)",
                None => "CHYBÍ",
            }
        );
        if !mpv_ok {
            return Err("mpv chybí".into());
        }
    }
    save_progress(&the_app);
    if let Some(mpv) = the_app.mpv.as_ref() {
        mpv.stop();
    }
    APP.with(|a| *a.borrow_mut() = None);
    drop(the_app);
    rt.shutdown_timeout(Duration::from_secs(2));
    Ok(())
}

fn wire_callbacks(ui: &AppWindow) {
    let state = st(ui);
    state.on_open(|id| open_detail(&app(), id as i64));
    state.on_reload_home(|| load_home(&app()));
    state.on_go_home(|| go_section(&app(), SECTION_ALL));
    state.on_go_section(|section| go_section(&app(), section));
    state.on_go_library(|| {
        let a = app();
        refresh_library(&a);
        st(&a.ui()).set_nav_solid(false);
        st(&a.ui()).set_page(Page::Library);
    });
    state.on_go_search(|| {
        let ui = app().ui();
        st(&ui).set_nav_solid(false);
        st(&ui).set_page(Page::Search);
    });
    state.on_go_settings(|| {
        let a = app();
        settings_ui(&a);
        refresh_account(&a);
        st(&a.ui()).set_nav_solid(false);
        st(&a.ui()).set_page(Page::Settings);
    });
    state.on_set_provider(|i, on| {
        let a = app();
        let Some(p) = PROVIDERS.get(i as usize).copied() else { return };
        a.settings.borrow_mut().set_provider(p, on);
        apply_providers(&a);
        settings_ui(&a);
    });
    state.on_ws_login(|user, pass| ws_login(&app(), user.to_string(), pass.to_string()));
    state.on_ws_logout(|| {
        let a = app();
        a.core.set_webshare_token(None);
        a.settings.borrow().set_token(None);
        apply_providers(&a);
        settings_ui(&a);
    });
    state.on_set_content(|i, on| {
        let a = app();
        let Some(c) = settings::Content::ALL.get(i as usize).copied() else { return };
        a.settings.borrow_mut().set_shown(c, on);
        content_changed(&a);
        sync_push_local(&a);
    });
    state.on_sync_pair(|| sync_pair(&app()));
    state.on_sync_cancel(|| {
        let a = app();
        a.core.sync_offer_cancel();
        a.sync.set_pairing(false);
        st(&a.ui()).set_sync_pairing(false);
    });
    state.on_sync_now(|| {
        let a = app();
        st(&a.ui()).set_sync_busy(true);
        st(&a.ui()).set_sync_status(s(""));
        a.sync.run_now(true);
    });
    state.on_sync_unpair(|id| {
        let a = app();
        let _ = a.core.sync_unpair(id.to_string());
        sync_peers_ui(&a);
        sync_serve_update(&a);
        st(&a.ui()).set_sync_status(s(""));
    });
    state.on_sync_accept(|code| {
        let a = app();
        let ui = a.ui();
        match a.core.sync_pair_accept(code.to_string()) {
            Ok(_) => {
                st(&ui).set_sync_entering(false);
                st(&ui).set_sync_status(s(
                    "Spárováno. Až bude Kuro na druhém počítači otevřené (ve stejné síti), synchronizuje se samo.",
                ));
                sync_peers_ui(&a);
                sync_serve_update(&a);
            }
            Err(e) => st(&ui).set_sync_status(s(format!("Kód nejde použít: {}", format::error_text(&e)))),
        }
    });
    state.on_sync_address(|addr| {
        let a = app();
        a.sync.set_address(Some(addr.trim().to_owned()));
        st(&a.ui()).set_sync_busy(true);
        a.sync.run_now(true);
    });
    state.on_ws_login_phone(|| {
        let a = app();
        a.want_login.set(true);
        st(&a.ui()).set_ws_error(s(""));
        st(&a.ui()).set_ws_phone_waiting(true);
        sync_push_local(&a);
        a.sync.run_now(false);
    });
    state.on_ws_login_phone_cancel(|| {
        let a = app();
        a.want_login.set(false);
        st(&a.ui()).set_ws_phone_waiting(false);
        sync_push_local(&a);
    });
    state.on_set_max_titles(|n| {
        let a = app();
        if settings::MAX_TITLES_OPTIONS.contains(&n) {
            a.settings.borrow_mut().max_titles = n;
            a.settings.borrow().save();
        }
        settings_ui(&a);
    });
    state.on_clean_memory(|| clean_memory(&app()));
    state.on_backup_export(|| backup_export(&app()));
    state.on_backup_import(|| backup_import(&app()));
    state.on_update_check(|| update_check(&app()));
    state.on_update_install(|| update_install(&app()));
    state.on_update_open_page(|| {
        let a = app();
        let url = a.pending_update.borrow().as_ref().map(|r| r.page.clone()).unwrap_or_else(|| update::RELEASES_PAGE.to_owned());
        update::open_url(&url);
    });
    state.on_update_restart(|| {
        let a = app();
        save_window(&a);
        // Nová verze se nesmí považovat za druhé okno.
        instance::release();
        if update::restart(&a.data_dir).is_ok() {
            let _ = slint::quit_event_loop();
        }
    });
    state.on_toggle_hero_watchlist(|| {
        let a = app();
        let ui = a.ui();
        let mut hero = st(&ui).get_hero();
        if a.core.set_watchlist(hero.id as i64, !hero.in_watchlist).is_ok() {
            hero.in_watchlist = !hero.in_watchlist;
            st(&ui).set_hero(hero);
            refresh_continue(&a);
        }
    });

    state.on_search_edited(|text| {
        let a = app();
        let q = text.to_string();
        a.search_timer.start(slint::TimerMode::SingleShot, Duration::from_millis(450), move || search(&app(), q.clone()));
    });
    state.on_search_submit(|text| {
        let a = app();
        a.search_timer.stop();
        search(&a, text.to_string());
    });

    state.on_back(|| {
        let a = app();
        let ui = a.ui();
        st(&ui).set_streams_open(false);
        let back = a.page_before_detail.get();
        st(&ui).set_nav_solid(false);
        let back = if back == Page::Detail || back == Page::Player { Page::Home } else { back };
        st(&ui).set_page(back);
        refresh_continue(&a);
        if back == Page::Library {
            refresh_library(&a);
        }
    });
    state.on_select_season(|season| show_detail(&app(), season));
    state.on_toggle_watchlist(|| {
        let a = app();
        let on = {
            let mut d = a.detail.borrow_mut();
            let Some(d) = d.as_mut() else { return };
            if a.core.set_watchlist(d.card.id, !d.in_watchlist).is_err() {
                return;
            }
            d.in_watchlist = !d.in_watchlist;
            d.in_watchlist
        };
        let ui = a.ui();
        let mut data = st(&ui).get_detail();
        data.in_watchlist = on;
        st(&ui).set_detail(data);
    });
    state.on_play_main(|| {
        let a = app();
        let target = {
            let d = a.detail.borrow();
            let Some(d) = d.as_ref() else { return };
            if d.card.kind == MediaKind::Series {
                next_episode(d).map(|e| (e.season, e.episode))
            } else {
                Some((0, 0))
            }
        };
        if let Some((season, episode)) = target {
            open_streams(&a, season, episode);
        }
    });
    state.on_play_episode(|season, episode| open_streams(&app(), season, episode));
    state.on_pick_stream(|i| pick_stream(&app(), i));
    state.on_close_streams(|| st(&app().ui()).set_streams_open(false));

    state.on_toggle_pause(|| {
        if let Some(m) = app().mpv.as_ref() {
            let paused = m.get_flag("pause").unwrap_or(false);
            m.set_flag("pause", !paused);
        }
    });
    state.on_seek(|sec| {
        if let Some(m) = app().mpv.as_ref() {
            m.command(&["seek", &format!("{sec:.2}"), "absolute"]);
        }
    });
    state.on_seek_by(|sec| {
        if let Some(m) = app().mpv.as_ref() {
            m.command(&["seek", &format!("{sec:.2}"), "relative"]);
        }
    });
    state.on_close_player(|| close_player(&app()));
    state.on_cursor_visible(|on| set_cursor_visible(&app().ui(), on));
    state.on_toggle_fullscreen(|| {
        let a = app();
        let ui = a.ui();
        let on = !st(&ui).get_fullscreen();
        a.fullscreen_from.set(on.then(|| window_state::capture(ui.window(), window_state::load(&a.data_dir))));
        ui.window().set_fullscreen(on);
        st(&ui).set_fullscreen(on);
    });
    state.on_set_volume(|v| {
        let a = app();
        let v = v.clamp(0.0, 100.0).round();
        if let Some(m) = a.mpv.as_ref() {
            m.set_property("volume", &format!("{v}"));
            // Posunout hlasitost = zrušit ztlumení.
            m.set_flag("mute", false);
        }
        st(&a.ui()).set_volume(v);
        let mut set = a.settings.borrow_mut();
        if set.volume != v as i32 {
            set.volume = v as i32;
            set.save();
        }
    });
    state.on_toggle_mute(|| {
        if let Some(m) = app().mpv.as_ref() {
            let muted = m.get_flag("mute").unwrap_or(false);
            m.set_flag("mute", !muted);
        }
    });
    state.on_select_audio(|id| {
        if let Some(m) = app().mpv.as_ref() {
            m.set_property("aid", &id.to_string());
        }
    });
    state.on_select_sub(|id| {
        if let Some(m) = app().mpv.as_ref() {
            m.set_property("sid", &if id < 0 { "no".to_owned() } else { id.to_string() });
        }
    });
}
