//! Velikost, pozice a maximalizace okna: uloží se při zavření a obnoví při spuštění.
//! Celá obrazovka (z přehrávače) se neukládá; pamatuje se stav okna před ní.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use slint::winit_030::WinitWindowAccessor;
use slint::{PhysicalPosition, PhysicalSize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub width: u32,
    pub height: u32,
    pub x: i32,
    pub y: i32,
    pub maximized: bool,
}

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("window.json")
}

pub fn load(data_dir: &Path) -> Option<WindowState> {
    let s: WindowState = serde_json::from_str(&std::fs::read_to_string(path(data_dir)).ok()?).ok()?;
    (s.width >= 200 && s.height >= 150).then_some(s)
}

fn save(data_dir: &Path, s: &WindowState) {
    if let Ok(json) = serde_json::to_string(s) {
        let _ = std::fs::write(path(data_dir), json);
    }
}

/// Před zobrazením okna: velikost a pozice z minula.
pub fn restore_before_show(window: &slint::Window, s: &WindowState) {
    window.set_size(PhysicalSize::new(s.width, s.height));
    window.set_position(PhysicalPosition::new(s.x, s.y));
}

/// Po zobrazení: maximalizace, a okno mimo všechny monitory (odpojený monitor) zpátky na hlavní.
pub fn restore_after_show(window: &slint::Window, s: &WindowState) {
    if s.maximized {
        window.set_maximized(true);
    }
    window.with_winit_window(|w| {
        let monitors: Vec<_> = w.available_monitors().collect();
        if monitors.is_empty() {
            return;
        }
        // Stačí, když je na nějakém monitoru vidět aspoň kus horní lišty okna.
        let visible = monitors.iter().any(|m| {
            let (p, size) = (m.position(), m.size());
            let (mx, my, mw, mh) = (p.x, p.y, size.width as i32, size.height as i32);
            s.x + s.width as i32 - 100 > mx && s.x + 100 < mx + mw && s.y + 40 > my && s.y < my + mh - 40
        });
        if !visible {
            let m = w.primary_monitor().unwrap_or_else(|| monitors[0].clone());
            let p = m.position();
            w.set_outer_position(slint::winit_030::winit::dpi::PhysicalPosition::new(p.x + 60, p.y + 60));
        }
    });
}

/// Uloží stav okna. `fullscreen_from`: stav okna před celou obrazovkou (pokud je zapnutá).
pub fn store(data_dir: &Path, window: &slint::Window, fullscreen_from: Option<WindowState>) {
    if let Some(before) = fullscreen_from {
        save(data_dir, &before);
        return;
    }
    if window.is_minimized() {
        return; // velikost minimalizovaného okna nedává smysl
    }
    save(data_dir, &capture(window, load(data_dir)));
}

/// Aktuální stav okna. Maximalizované si nechá velikost z minula (ať se po odmaximalizování vrátí).
pub fn capture(window: &slint::Window, previous: Option<WindowState>) -> WindowState {
    let size = window.size();
    let pos = window.position();
    let maximized = window.is_maximized();
    match (maximized, previous) {
        (true, Some(prev)) => WindowState { maximized: true, ..prev },
        _ => WindowState { width: size.width, height: size.height, x: pos.x, y: pos.y, maximized },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_load() {
        let dir = std::env::temp_dir().join(format!("kuro-win-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(load(&dir), None);
        let s = WindowState { width: 1600, height: 900, x: -1800, y: 40, maximized: true };
        save(&dir, &s);
        assert_eq!(load(&dir), Some(s));
        // Nesmyslná velikost se nepoužije.
        save(&dir, &WindowState { width: 0, height: 0, x: 0, y: 0, maximized: false });
        assert_eq!(load(&dir), None);
        std::fs::write(path(&dir), "rozbité").unwrap();
        assert_eq!(load(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
