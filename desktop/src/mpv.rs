//! libmpv načtená za běhu (Windows `libmpv-2.dll`, Linux `libmpv.so.2`,
//! macOS `libmpv.2.dylib`). Aplikace se tak přeloží bez vývojových souborů
//! mpv a bez mpv jen řekne, že přehrávač chybí.
//!
//! Video se kreslí přes render API (OpenGL) do okna Slintu pod vzhled
//! aplikace — ovládání přehrávače je obyčejný Slint nad videem.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;
use std::ptr;
use std::sync::Arc;

use libloading::Library;

// --- konstanty z client.h / render.h / render_gl.h ---------------------------
const MPV_FORMAT_NONE: c_int = 0;
const MPV_FORMAT_STRING: c_int = 1;
const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_DOUBLE: c_int = 5;

const MPV_EVENT_NONE: c_int = 0;
const MPV_EVENT_SHUTDOWN: c_int = 1;
const MPV_EVENT_END_FILE: c_int = 7;
const MPV_EVENT_FILE_LOADED: c_int = 8;
const MPV_EVENT_PROPERTY_CHANGE: c_int = 22;

const MPV_RENDER_PARAM_INVALID: c_int = 0;
const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;
const MPV_RENDER_PARAM_ADVANCED_CONTROL: c_int = 10;

const MPV_END_FILE_REASON_EOF: c_int = 0;
const MPV_END_FILE_REASON_ERROR: c_int = 4;

#[repr(C)]
struct MpvEvent {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEventProperty {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEventEndFile {
    reason: c_int,
    error: c_int,
}

#[repr(C)]
struct MpvRenderParam {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvOpenglInitParams {
    get_proc_address: Option<unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void>,
    get_proc_address_ctx: *mut c_void,
    /// Jen v mpv < 0.35 (Ubuntu 22.04 má 0.34). Novější verze pole nečtou,
    /// starší ano — bez něj by četly náhodnou paměť a spadly.
    extra_exts: *const c_char,
}

#[repr(C)]
struct MpvOpenglFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

type Handle = *mut c_void;
type RenderCtx = *mut c_void;
type Callback = unsafe extern "C" fn(*mut c_void);

/// Ukazatele na funkce libmpv (knihovna zůstává načtená, dokud žije `Api`).
struct Api {
    _lib: Library,
    create: unsafe extern "C" fn() -> Handle,
    initialize: unsafe extern "C" fn(Handle) -> c_int,
    terminate_destroy: unsafe extern "C" fn(Handle),
    set_option_string: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    set_property_string: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    set_property: unsafe extern "C" fn(Handle, *const c_char, c_int, *mut c_void) -> c_int,
    get_property: unsafe extern "C" fn(Handle, *const c_char, c_int, *mut c_void) -> c_int,
    command: unsafe extern "C" fn(Handle, *mut *const c_char) -> c_int,
    observe_property: unsafe extern "C" fn(Handle, u64, *const c_char, c_int) -> c_int,
    wait_event: unsafe extern "C" fn(Handle, f64) -> *mut MpvEvent,
    set_wakeup_callback: unsafe extern "C" fn(Handle, Option<Callback>, *mut c_void),
    free: unsafe extern "C" fn(*mut c_void),
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    render_create: unsafe extern "C" fn(*mut RenderCtx, Handle, *mut MpvRenderParam) -> c_int,
    render_set_update_callback: unsafe extern "C" fn(RenderCtx, Option<Callback>, *mut c_void),
    render_update: unsafe extern "C" fn(RenderCtx) -> u64,
    render_render: unsafe extern "C" fn(RenderCtx, *mut MpvRenderParam) -> c_int,
    render_report_swap: unsafe extern "C" fn(RenderCtx),
    render_free: unsafe extern "C" fn(RenderCtx),
}

/// Kde hledat libmpv: vedle programu, pak systémové cesty.
fn library_candidates() -> Vec<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["libmpv-2.dll", "mpv-2.dll", "mpv-1.dll"]
    } else if cfg!(target_os = "macos") {
        &["libmpv.2.dylib", "libmpv.dylib"]
    } else {
        &["libmpv.so.2", "libmpv.so.1", "libmpv.so"]
    };
    let mut out = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        for n in names {
            out.push(dir.join(n));
            // macOS .app: Contents/MacOS/kuro → Contents/Frameworks
            out.push(dir.join("../Frameworks").join(n));
        }
    }
    if cfg!(target_os = "macos") {
        for base in ["/opt/homebrew/lib", "/usr/local/lib", "/opt/local/lib"] {
            for n in names {
                out.push(PathBuf::from(base).join(n));
            }
        }
    }
    // Holé jméno → systémový zavaděč (LD_LIBRARY_PATH, PATH…).
    for n in names {
        out.push(PathBuf::from(n));
    }
    out
}

impl Api {
    fn load() -> Result<Api, String> {
        let mut last_err = String::from("libmpv nenalezena");
        for path in library_candidates() {
            match unsafe { Library::new(&path) } {
                Ok(lib) => return unsafe { Self::from_lib(lib) }.map_err(|e| format!("{}: {e}", path.display())),
                Err(e) => last_err = format!("{}: {e}", path.display()),
            }
        }
        Err(last_err)
    }

    unsafe fn from_lib(lib: Library) -> Result<Api, libloading::Error> {
        macro_rules! sym {
            ($name:literal) => {
                *lib.get(concat!($name, "\0").as_bytes())?
            };
        }
        Ok(Api {
            create: sym!("mpv_create"),
            initialize: sym!("mpv_initialize"),
            terminate_destroy: sym!("mpv_terminate_destroy"),
            set_option_string: sym!("mpv_set_option_string"),
            set_property_string: sym!("mpv_set_property_string"),
            set_property: sym!("mpv_set_property"),
            get_property: sym!("mpv_get_property"),
            command: sym!("mpv_command"),
            observe_property: sym!("mpv_observe_property"),
            wait_event: sym!("mpv_wait_event"),
            set_wakeup_callback: sym!("mpv_set_wakeup_callback"),
            free: sym!("mpv_free"),
            error_string: sym!("mpv_error_string"),
            render_create: sym!("mpv_render_context_create"),
            render_set_update_callback: sym!("mpv_render_context_set_update_callback"),
            render_update: sym!("mpv_render_context_update"),
            render_render: sym!("mpv_render_context_render"),
            render_report_swap: sym!("mpv_render_context_report_swap"),
            render_free: sym!("mpv_render_context_free"),
            _lib: lib,
        })
    }
}

/// Událost přehrávače pro aplikaci.
#[derive(Debug, Clone)]
pub enum Event {
    FileLoaded,
    /// Soubor skončil: `eof` = dohrál do konce, `error` = nejde přehrát.
    EndFile { eof: bool, error: Option<String> },
    TimePos(f64),
    Duration(f64),
    Pause(bool),
    /// Načítání / bufferování.
    Buffering(bool),
    /// Seznam stop nebo vybraná stopa (aid/sid) se změnily.
    TrackList,
    /// Hlasitost 0–100.
    Volume(f64),
    Mute(bool),
    Shutdown,
}

/// Jedna stopa (zvuk/titulky) z `track-list`.
#[derive(Debug, Clone)]
pub struct Track {
    pub id: i64,
    pub kind: String,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub codec: Option<String>,
    pub selected: bool,
    pub external: bool,
}

/// Přehrávač. Volá se z vlákna UI (Slint); jen callbacky probuzení chodí
/// z vláken mpv.
pub struct Mpv {
    api: Arc<Api>,
    handle: Handle,
    render: std::cell::Cell<RenderCtx>,
}


fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}

impl Mpv {
    /// Načte libmpv a připraví přehrávač (bez okna — kreslí se přes render API).
    pub fn new() -> Result<Mpv, String> {
        let api = Arc::new(Api::load()?);
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err("mpv_create selhalo".into());
        }
        let mpv = Mpv { api, handle, render: std::cell::Cell::new(ptr::null_mut()) };
        for (k, v) in [
            ("vo", "libmpv"),
            ("hwdec", "auto-safe"),
            ("idle", "yes"),
            ("keep-open", "yes"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("osc", "no"),
            ("osd-level", "0"),
            ("network-timeout", "30"),
            ("cache", "yes"),
            ("demuxer-max-bytes", "256MiB"),
            ("demuxer-max-back-bytes", "64MiB"),
            ("cache-pause-wait", "5"),
            ("alang", "cze,cs,ces,slo,sk,slk,eng,en"),
            ("slang", "cze,cs,ces,slo,sk,slk"),
            ("subs-with-matching-audio", "no"),
            ("sub-auto", "no"),
            ("sub-font-size", "44"),
            ("sub-border-size", "2.5"),
            ("msg-level", "all=warn"),
            ("ytdl", "no"),
        ] {
            mpv.set_option(k, v);
        }
        // Diagnostika: KURO_MPV_LOG=1 → log mpv na stderr; KURO_MPV_OPTS="a=b,c=d" → další volby.
        if std::env::var_os("KURO_MPV_LOG").is_some() {
            mpv.set_option("terminal", "yes");
            mpv.set_option("msg-level", "all=v");
        }
        if let Ok(extra) = std::env::var("KURO_MPV_OPTS") {
            for kv in extra.split(',').filter(|s| !s.is_empty()) {
                if let Some((k, v)) = kv.split_once('=') {
                    mpv.set_option(k.trim(), v.trim());
                }
            }
        }
        let rc = unsafe { (mpv.api.initialize)(mpv.handle) };
        if rc < 0 {
            return Err(format!("mpv_initialize: {}", mpv.error(rc)));
        }
        for (i, (name, fmt)) in [
            ("time-pos", MPV_FORMAT_DOUBLE),
            ("duration", MPV_FORMAT_DOUBLE),
            ("pause", MPV_FORMAT_FLAG),
            ("paused-for-cache", MPV_FORMAT_FLAG),
            ("seeking", MPV_FORMAT_FLAG),
            ("track-list/count", MPV_FORMAT_DOUBLE),
            // Výběr stopy: bez toho by UI po přepnutí titulků ukazovalo starý stav.
            ("aid", MPV_FORMAT_NONE),
            ("sid", MPV_FORMAT_NONE),
            ("volume", MPV_FORMAT_DOUBLE),
            ("mute", MPV_FORMAT_FLAG),
        ]
        .iter()
        .enumerate()
        {
            let n = cstr(name);
            unsafe { (mpv.api.observe_property)(mpv.handle, i as u64 + 1, n.as_ptr(), *fmt) };
        }
        Ok(mpv)
    }

    fn error(&self, rc: c_int) -> String {
        unsafe { CStr::from_ptr((self.api.error_string)(rc)) }.to_string_lossy().into_owned()
    }

    pub fn set_option(&self, name: &str, value: &str) {
        let (n, v) = (cstr(name), cstr(value));
        unsafe { (self.api.set_option_string)(self.handle, n.as_ptr(), v.as_ptr()) };
    }

    pub fn set_property(&self, name: &str, value: &str) {
        let (n, v) = (cstr(name), cstr(value));
        unsafe { (self.api.set_property_string)(self.handle, n.as_ptr(), v.as_ptr()) };
    }

    pub fn set_flag(&self, name: &str, on: bool) {
        let n = cstr(name);
        let mut v: c_int = on as c_int;
        unsafe { (self.api.set_property)(self.handle, n.as_ptr(), MPV_FORMAT_FLAG, &mut v as *mut c_int as *mut c_void) };
    }

    pub fn get_double(&self, name: &str) -> Option<f64> {
        let n = cstr(name);
        let mut v: f64 = 0.0;
        let rc = unsafe { (self.api.get_property)(self.handle, n.as_ptr(), MPV_FORMAT_DOUBLE, &mut v as *mut f64 as *mut c_void) };
        (rc >= 0).then_some(v)
    }

    pub fn get_flag(&self, name: &str) -> Option<bool> {
        let n = cstr(name);
        let mut v: c_int = 0;
        let rc = unsafe { (self.api.get_property)(self.handle, n.as_ptr(), MPV_FORMAT_FLAG, &mut v as *mut c_int as *mut c_void) };
        (rc >= 0).then_some(v != 0)
    }

    pub fn get_string(&self, name: &str) -> Option<String> {
        let n = cstr(name);
        let mut p: *mut c_char = ptr::null_mut();
        let rc = unsafe { (self.api.get_property)(self.handle, n.as_ptr(), MPV_FORMAT_STRING, &mut p as *mut *mut c_char as *mut c_void) };
        if rc < 0 || p.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        unsafe { (self.api.free)(p as *mut c_void) };
        Some(s)
    }

    pub fn command(&self, args: &[&str]) {
        let owned: Vec<CString> = args.iter().map(|a| cstr(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(ptr::null());
        unsafe { (self.api.command)(self.handle, ptrs.as_mut_ptr()) };
    }

    /// Spustí soubor/URL. `headers` = hlavičky, které zdroj vyžaduje.
    pub fn load(&self, url: &str, start_sec: Option<f64>, headers: &[(String, String)]) {
        let fields: Vec<String> = headers.iter().map(|(k, v)| format!("{k}: {}", v.replace(',', "\\,"))).collect();
        self.set_property("http-header-fields", &fields.join(","));
        self.set_property("start", &start_sec.map(|s| format!("{s:.0}")).unwrap_or_else(|| "none".into()));
        self.set_flag("pause", false);
        self.command(&["loadfile", url, "replace"]);
    }

    pub fn stop(&self) {
        self.command(&["stop"]);
    }

    /// Stopy zvuku a titulků.
    pub fn tracks(&self) -> Vec<Track> {
        let n = self.get_double("track-list/count").unwrap_or(0.0) as i64;
        (0..n)
            .filter_map(|i| {
                let p = |k: &str| self.get_string(&format!("track-list/{i}/{k}"));
                Some(Track {
                    id: p("id")?.parse().ok()?,
                    kind: p("type")?,
                    title: p("title"),
                    lang: p("lang"),
                    codec: p("codec"),
                    selected: p("selected").as_deref() == Some("yes"),
                    external: p("external").as_deref() == Some("yes"),
                })
            })
            .collect()
    }

    /// Callback, když má mpv nové události (volá se z vlákna mpv — jen probudit UI).
    pub fn set_wakeup(&self, f: Box<dyn Fn() + Send + Sync>) {
        let raw = Box::into_raw(Box::new(f)) as *mut c_void; // žije do konce programu
        unsafe { (self.api.set_wakeup_callback)(self.handle, Some(trampoline), raw) };
    }

    /// Vybere všechny čekající události.
    pub fn drain_events(&self) -> Vec<Event> {
        let mut out = Vec::new();
        loop {
            let ev = unsafe { &*(self.api.wait_event)(self.handle, 0.0) };
            match ev.event_id {
                MPV_EVENT_NONE => break,
                MPV_EVENT_SHUTDOWN => out.push(Event::Shutdown),
                MPV_EVENT_FILE_LOADED => out.push(Event::FileLoaded),
                MPV_EVENT_END_FILE => {
                    let end = unsafe { &*(ev.data as *const MpvEventEndFile) };
                    out.push(Event::EndFile {
                        eof: end.reason == MPV_END_FILE_REASON_EOF,
                        error: (end.reason == MPV_END_FILE_REASON_ERROR).then(|| self.error(end.error)),
                    });
                }
                MPV_EVENT_PROPERTY_CHANGE => {
                    let p = unsafe { &*(ev.data as *const MpvEventProperty) };
                    let name = unsafe { CStr::from_ptr(p.name) }.to_string_lossy();
                    let double = || (p.format == MPV_FORMAT_DOUBLE && !p.data.is_null()).then(|| unsafe { *(p.data as *const f64) });
                    let flag = || (p.format == MPV_FORMAT_FLAG && !p.data.is_null()).then(|| unsafe { *(p.data as *const c_int) } != 0);
                    match name.as_ref() {
                        "time-pos" => out.extend(double().map(Event::TimePos)),
                        "duration" => out.extend(double().map(Event::Duration)),
                        "pause" => out.extend(flag().map(Event::Pause)),
                        "paused-for-cache" | "seeking" => out.extend(flag().map(Event::Buffering)),
                        "track-list/count" | "aid" | "sid" => out.push(Event::TrackList),
                        "volume" => out.extend(double().map(Event::Volume)),
                        "mute" => out.extend(flag().map(Event::Mute)),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        out
    }

    // --- vykreslování ---------------------------------------------------------

    /// Vytvoří render kontext. Volat jen během `RenderingSetup` Slintu —
    /// `get_proc_address` platí jen v tu chvíli (mpv si funkce načte hned).
    /// Je připravené vykreslování videa do okna?
    pub fn has_gl(&self) -> bool {
        !self.render.get().is_null()
    }

    pub fn init_gl(&self, get_proc_address: &dyn Fn(&CStr) -> *const c_void, on_frame: Box<dyn Fn() + Send + Sync>) -> Result<(), String> {
        unsafe extern "C" fn gpa(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
            let f = &*(ctx as *const &dyn Fn(&CStr) -> *const c_void);
            f(CStr::from_ptr(name)) as *mut c_void
        }
        let gpa_ref: &dyn Fn(&CStr) -> *const c_void = get_proc_address;
        // Bez platného OpenGL kontextu by mpv spadlo; ověřit dřív, než ho dostane.
        {
            type GetString = unsafe extern "C" fn(u32) -> *const c_char;
            let f = get_proc_address(c"glGetString");
            if f.is_null() {
                return Err("OpenGL: glGetString chybí".into());
            }
            let get: GetString = unsafe { std::mem::transmute(f) };
            let text = |id: u32| {
                let p = unsafe { get(id) };
                (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
            };
            let (Some(version), renderer) = (text(0x1F02), text(0x1F01)) else {
                return Err("OpenGL kontext není aktivní (glGetString vrátil NULL)".into());
            };
            if std::env::var_os("KURO_MPV_LOG").is_some() || std::env::var_os("KURO_SMOKE").is_some() {
                eprintln!("OpenGL: {version} · {}", renderer.unwrap_or_default());
            }
        }
        let mut init = MpvOpenglInitParams {
            get_proc_address: Some(gpa),
            get_proc_address_ctx: &gpa_ref as *const _ as *mut c_void,
            extra_exts: ptr::null(),
        };
        let api_type = cstr("opengl");
        let mut advanced: c_int = 1;
        let mut params = [
            MpvRenderParam { kind: MPV_RENDER_PARAM_API_TYPE, data: api_type.as_ptr() as *mut c_void },
            MpvRenderParam { kind: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, data: &mut init as *mut _ as *mut c_void },
            MpvRenderParam { kind: MPV_RENDER_PARAM_ADVANCED_CONTROL, data: &mut advanced as *mut _ as *mut c_void },
            MpvRenderParam { kind: MPV_RENDER_PARAM_INVALID, data: ptr::null_mut() },
        ];
        let mut ctx: RenderCtx = ptr::null_mut();
        let rc = unsafe { (self.api.render_create)(&mut ctx, self.handle, params.as_mut_ptr()) };
        if rc < 0 {
            return Err(format!("mpv_render_context_create: {}", self.error(rc)));
        }
        let raw = Box::into_raw(Box::new(on_frame)) as *mut c_void;
        unsafe { (self.api.render_set_update_callback)(ctx, Some(trampoline), raw) };
        self.render.set(ctx);
        Ok(())
    }

    /// Vykreslí aktuální snímek do výchozího framebufferu (pod vzhled aplikace).
    pub fn render(&self, width: u32, height: u32) {
        let ctx = self.render.get();
        if ctx.is_null() {
            return;
        }
        unsafe { (self.api.render_update)(ctx) };
        let mut fbo = MpvOpenglFbo { fbo: 0, w: width as c_int, h: height as c_int, internal_format: 0 };
        let mut flip: c_int = 1;
        let mut params = [
            MpvRenderParam { kind: MPV_RENDER_PARAM_OPENGL_FBO, data: &mut fbo as *mut _ as *mut c_void },
            MpvRenderParam { kind: MPV_RENDER_PARAM_FLIP_Y, data: &mut flip as *mut _ as *mut c_void },
            MpvRenderParam { kind: MPV_RENDER_PARAM_INVALID, data: ptr::null_mut() },
        ];
        unsafe { (self.api.render_render)(ctx, params.as_mut_ptr()) };
    }

    /// Po zobrazení snímku (pro časování videa).
    pub fn report_swap(&self) {
        let ctx = self.render.get();
        if !ctx.is_null() {
            unsafe { (self.api.render_report_swap)(ctx) };
        }
    }

    /// Uvolní render kontext (při `RenderingTeardown`, dokud je OpenGL kontext aktivní).
    pub fn free_gl(&self) {
        let ctx = self.render.replace(ptr::null_mut());
        if !ctx.is_null() {
            unsafe { (self.api.render_free)(ctx) };
        }
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        self.free_gl();
        unsafe { (self.api.terminate_destroy)(self.handle) };
    }
}

unsafe extern "C" fn trampoline(data: *mut c_void) {
    let f = &*(data as *const Box<dyn Fn() + Send + Sync>);
    f();
}
