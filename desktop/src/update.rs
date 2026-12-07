//! Ruční aktualizace z GitHub Releases. Nic se nekontroluje samo, jen po
//! kliknutí v nastavení (jeden dotaz na GitHub, bez přihlášení).
//!
//! Desktop bere jen vydání s tagem `desktop-v…` (Android má `v…`), takže si
//! nikdy nevezme vydání druhé platformy. Desktopová vydání jsou "pre-release",
//! takže je Android (ptá se na "latest") neuvidí vůbec.

use std::io::Read;
use std::path::{Path, PathBuf};

const RELEASES: &str = "https://api.github.com/repos/ItsCr4zyyy/Kuro/releases?per_page=30";
pub const RELEASES_PAGE: &str = "https://github.com/ItsCr4zyyy/Kuro/releases";
const TAG_PREFIX: &str = "desktop-v";

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub asset_url: String,
    pub size: u64,
    pub page: String,
    /// Windows: instalátor (url, velikost), když ho vydání má.
    pub setup: Option<(String, u64)>,
}

/// Instalátor pro Windows (Inno Setup).
pub const SETUP_ASSET: &str = "kuro-windows-setup.exe";
/// Stažený instalátor čekající na restart (v datové složce).
const SETUP_FILE: &str = "kuro-setup.exe";

/// Balíček pro tenhle systém.
pub fn asset_name() -> &'static str {
    if cfg!(windows) {
        "kuro-windows-x64.zip"
    } else if cfg!(target_os = "macos") {
        "kuro-macos.zip"
    } else {
        "kuro-linux-x64.zip"
    }
}

/// "0.1.10" > "0.1.9"; neznámý formát se bere jako nenovější.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    fn parts(v: &str) -> Option<Vec<u32>> {
        v.split('-').next()?.split('.').map(|p| p.parse().ok()).collect()
    }
    let (Some(a), Some(b)) = (parts(candidate), parts(current)) else { return false };
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("Kuro-desktop/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())
}

/// Novější verze, nebo `None`, když je aplikace aktuální.
pub async fn check(current: &str) -> Result<Option<Release>, String> {
    let resp = client()?
        .get(RELEASES)
        .header("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|_| "GitHub teď není dostupný. Zkontroluj připojení.".to_owned())?;
    if !resp.status().is_success() {
        return Err(format!("GitHub neodpověděl (HTTP {}).", resp.status().as_u16()));
    }
    let list: Vec<serde_json::Value> = resp.json().await.map_err(|_| "GitHub vrátil nečekanou odpověď.".to_owned())?;

    pick(&list, current)
}

/// Z vydání na GitHubu vybere nejvyšší desktopovou verzi; `None` = aktuální.
fn pick(list: &[serde_json::Value], current: &str) -> Result<Option<Release>, String> {
    // Nejvyšší desktopová verze (pořadí od GitHubu nemusí odpovídat verzím).
    let mut best: Option<(String, &serde_json::Value)> = None;
    for r in list {
        if r["draft"].as_bool().unwrap_or(false) {
            continue;
        }
        let Some(version) = r["tag_name"].as_str().and_then(|t| t.strip_prefix(TAG_PREFIX)) else { continue };
        if best.as_ref().is_none_or(|(v, _)| is_newer(version, v)) {
            best = Some((version.to_owned(), r));
        }
    }
    let Some((version, r)) = best else {
        return Err("Na GitHubu zatím není žádné vydání pro počítač.".to_owned());
    };
    if !is_newer(&version, current) {
        return Ok(None);
    }
    let asset = r["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"].as_str() == Some(asset_name())))
        .ok_or_else(|| format!("Vydání {version} nemá balíček pro tenhle systém."))?;
    let setup = r["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"].as_str() == Some(SETUP_ASSET)))
        .map(|x| (x["browser_download_url"].as_str().unwrap_or("").to_owned(), x["size"].as_u64().unwrap_or(0)));
    Ok(Some(Release {
        version,
        notes: release_notes(r["body"].as_str().unwrap_or("")),
        asset_url: asset["browser_download_url"].as_str().unwrap_or("").to_owned(),
        size: asset["size"].as_u64().unwrap_or(0),
        page: r["html_url"].as_str().unwrap_or(RELEASES_PAGE).to_owned(),
        setup,
    }))
}

/// Co je nového: text vydání nad čarou `---` (pod ní je návod k instalaci),
/// bez markdownového tučného písma (aplikace ukazuje prostý text).
fn release_notes(body: &str) -> String {
    let notes = body.lines().take_while(|l| l.trim() != "---").collect::<Vec<_>>().join("\n");
    notes.replace("**", "").trim().to_owned()
}

/// Kam patří soubory z balíčku: složka s programem, na macOS celé `Kuro.app`.
fn install_root() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let dir = exe.parent().ok_or("Nevím, kde je program.")?.to_path_buf();
    if cfg!(target_os = "macos") {
        // Kuro.app/Contents/MacOS/kuro → Kuro.app
        if let Some(app) = dir.parent().and_then(|c| c.parent()).filter(|a| a.extension().is_some_and(|e| e == "app")) {
            return Ok(app.to_path_buf());
        }
    }
    Ok(dir)
}

/// Kuro nainstalované instalátorem (Windows): vedle programu je jeho odinstalátor.
fn installed_by_setup(root: &Path) -> bool {
    cfg!(windows) && root.join("unins000.exe").exists()
}

/// Stáhne novou verzi. Nová verze naběhne po restartu.
///
/// - Windows s instalátorem: stáhne instalátor, po restartu se spustí potichu
///   (tak sedí i verze v Nastavení → Aplikace).
/// - Jinak vymění soubory programu. Běžící soubory se jen přejmenují na `.old`
///   (jde to na všech systémech) a smažou se při dalším spuštění.
pub async fn install(release: Release, data_dir: PathBuf, progress: impl Fn(f32) + Send + 'static) -> Result<(), String> {
    let root = install_root()?;
    if let (true, Some((url, size))) = (installed_by_setup(&root), release.setup.clone()) {
        let data = download(&url, size, &progress).await?;
        std::fs::write(data_dir.join(SETUP_FILE), data).map_err(|e| format!("Aktualizace se nepovedla ({e})."))?;
        return Ok(());
    }
    let data = download(&release.asset_url, release.size, &progress).await?;
    let old = tokio::task::spawn_blocking(move || unpack(&data, &root)).await.map_err(|e| e.to_string())??;
    // Seznam odložených souborů; smažou se při dalším spuštění (a nic jiného).
    let list: Vec<String> = old.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let _ = std::fs::write(data_dir.join(CLEANUP_FILE), list.join("\n"));
    Ok(())
}

async fn download(url: &str, size: u64, progress: &impl Fn(f32)) -> Result<Vec<u8>, String> {
    let mut resp = client()?
        .get(url)
        .send()
        .await
        .map_err(|_| "Stažení se nepovedlo. Zkontroluj připojení.".to_owned())?;
    if !resp.status().is_success() {
        return Err(format!("Stažení selhalo (HTTP {}).", resp.status().as_u16()));
    }
    let total = resp.content_length().unwrap_or(size).max(1);
    let mut data = Vec::with_capacity(total as usize);
    while let Some(chunk) = resp.chunk().await.map_err(|_| "Stahování se přerušilo.".to_owned())? {
        data.extend_from_slice(&chunk);
        progress((data.len() as f32 / total as f32).min(1.0));
    }
    if size > 0 && data.len() as u64 != size {
        return Err("Stažený balíček je neúplný. Zkus to znovu.".to_owned());
    }
    Ok(data)
}

const CLEANUP_FILE: &str = "update_cleanup.txt";

fn unpack(data: &[u8], root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| "Balíček je poškozený.".to_owned())?;
    // Nejdřív vše rozbalit vedle (`.new`), teprve pak přehodit — při chybě zůstane stará verze celá.
    let mut placed: Vec<(PathBuf, PathBuf)> = Vec::new();
    let fail = |placed: &[(PathBuf, PathBuf)], msg: String| {
        for (tmp, _) in placed {
            let _ = std::fs::remove_file(tmp);
        }
        msg
    };
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|_| fail(&placed, "Balíček je poškozený.".to_owned()))?;
        if f.is_dir() {
            continue;
        }
        let Some(name) = f.enclosed_name() else { continue };
        // Balíček má nahoře složku (`Kuro/` nebo `Kuro.app/`), ta odpovídá `root`.
        let rel: PathBuf = name.components().skip(1).collect();
        if rel.as_os_str().is_empty() {
            continue;
        }
        let dest = root.join(&rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| fail(&placed, no_access(root, &e)))?;
        }
        let tmp = with_suffix(&dest, "new");
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).map_err(|_| fail(&placed, "Balíček je poškozený.".to_owned()))?;
        std::fs::write(&tmp, &buf).map_err(|e| fail(&placed, no_access(root, &e)))?;
        #[cfg(unix)]
        if let Some(mode) = f.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode & 0o777));
        }
        placed.push((tmp, dest));
    }
    if placed.is_empty() {
        return Err("Balíček je prázdný.".to_owned());
    }
    let mut old_files = Vec::new();
    for (tmp, dest) in &placed {
        if dest.exists() {
            let old = with_suffix(dest, "old");
            let _ = std::fs::remove_file(&old);
            std::fs::rename(dest, &old).map_err(|e| no_access(root, &e))?;
            old_files.push(old);
        }
        std::fs::rename(tmp, dest).map_err(|e| no_access(root, &e))?;
    }
    Ok(old_files)
}

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".");
    s.push(suffix);
    PathBuf::from(s)
}

fn no_access(root: &Path, e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        format!("Do {} nemám právo zapisovat. Stáhni novou verzi ručně.", root.display())
    } else {
        format!("Aktualizace se nepovedla ({e}).")
    }
}

/// Po aktualizaci: smazat odložené staré soubory a použitý instalátor.
pub fn cleanup(data_dir: &Path) {
    let _ = std::fs::remove_file(data_dir.join(SETUP_FILE));
    let list = data_dir.join(CLEANUP_FILE);
    let Ok(text) = std::fs::read_to_string(&list) else { return };
    for line in text.lines().map(str::trim).filter(|l| l.ends_with(".old")) {
        let _ = std::fs::remove_file(line);
    }
    let _ = std::fs::remove_file(list);
}

/// Spustí program znovu (po aktualizaci) — volající pak ukončí tenhle.
/// Čeká-li stažený instalátor, spustí ten: počká na zavření Kuro, nainstaluje
/// novou verzi (s průběhem, bez otázek) a Kuro zase spustí.
pub fn restart(data_dir: &Path) -> Result<(), String> {
    let setup = data_dir.join(SETUP_FILE);
    if setup.exists() {
        return std::process::Command::new(setup)
            .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS"])
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Otevře odkaz v prohlížeči.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    let r = std::process::Command::new("explorer").arg(url).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(url).spawn();
    let _ = r;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn rel(tag: &str, draft: bool, assets: &[&str]) -> serde_json::Value {
        serde_json::json!({
            "tag_name": tag, "draft": draft, "body": "", "html_url": "u",
            "assets": assets.iter().map(|n| serde_json::json!({"name": n, "browser_download_url": format!("https://x/{tag}/{n}"), "size": 5})).collect::<Vec<_>>(),
        })
    }

    #[test]
    fn picks_only_desktop_releases() {
        let a = asset_name();
        let list = vec![
            rel("v9.9.9", false, &["kuro.apk"]),          // Android, vyšší číslo → ignorovat
            rel("desktop-v0.3.0", true, &[a]),             // koncept → ignorovat
            rel("desktop-v0.1.0", false, &[a]),
            rel("desktop-v0.2.0", false, &[a]),
        ];
        let r = pick(&list, "0.1.0").unwrap().unwrap();
        assert_eq!(r.version, "0.2.0");
        assert!(r.asset_url.ends_with(&format!("desktop-v0.2.0/{a}")));
        assert!(pick(&list, "0.2.0").unwrap().is_none(), "aktuální");
        // Jen Android vydání → zpráva, žádná "aktualizace".
        assert!(pick(&[rel("v1.0.6", false, &["kuro.apk"])], "0.1.0").is_err());
        // Instalátor pro Windows: najde se, když ho vydání má.
        assert!(r.setup.is_none());
        let s = pick(&[rel("desktop-v0.4.0", false, &[a, SETUP_ASSET])], "0.1.0").unwrap().unwrap();
        assert_eq!(s.setup, Some((format!("https://x/desktop-v0.4.0/{SETUP_ASSET}"), 5)));
        // Vydání bez balíčku pro tenhle systém.
        assert!(pick(&[rel("desktop-v0.5.0", false, &["jiny.zip"])], "0.1.0").is_err());
    }

    #[test]
    fn notes_without_install_text() {
        let body = "- Nová **Knihovna**\n- Jedno okno\n\n---\n\n**Instalace.** irm …";
        assert_eq!(release_notes(body), "- Nová Knihovna\n- Jedno okno");
        // Starší vydání bez čáry: celý text.
        assert_eq!(release_notes("  jen text \n"), "jen text");
        // Čára i s mezerami okolo.
        assert_eq!(release_notes("a\n  ---  \nb"), "a");
    }

    #[test]
    fn versions() {
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(is_newer("0.2.0", "0.1.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.1.1"));
        assert!(!is_newer("abc", "0.1.0"));
        assert!(is_newer("0.2.0-beta", "0.1.0"));
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in files {
            w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn unpack_replaces_and_keeps_old() {
        let root = std::env::temp_dir().join(format!("kuro-upd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("kuro.exe"), b"stara").unwrap();
        std::fs::write(root.join("cizi.old"), b"nesahat").unwrap();

        let data = zip_of(&[("Kuro/kuro.exe", b"nova"), ("Kuro/lib/x.dll", b"knihovna"), ("Kuro/../../utek", b"zle")]);
        let old = unpack(&data, &root).unwrap();

        assert_eq!(std::fs::read(root.join("kuro.exe")).unwrap(), b"nova");
        assert_eq!(std::fs::read(root.join("kuro.exe.old")).unwrap(), b"stara");
        assert_eq!(std::fs::read(root.join("lib/x.dll")).unwrap(), b"knihovna");
        assert_eq!(old, vec![root.join("kuro.exe.old")]);
        // Cesta ven z balíčku se ignoruje.
        assert!(!root.parent().unwrap().join("utek").exists());

        // Úklid smaže jen zapsané soubory.
        let dd = root.join("data");
        std::fs::create_dir_all(&dd).unwrap();
        std::fs::write(dd.join(CLEANUP_FILE), root.join("kuro.exe.old").to_string_lossy().as_bytes()).unwrap();
        cleanup(&dd);
        assert!(!root.join("kuro.exe.old").exists());
        assert!(root.join("cizi.old").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
