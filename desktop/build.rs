fn main() {
    slint_build::compile("ui/app.slint").unwrap();
    #[cfg(windows)]
    windows::resources();
    // macOS: knihovny přibalené v Kuro.app/Contents/Frameworks (libmpv a její závislosti)
    // se navzájem odkazují přes @rpath — tohle jim řekne, kde hledat.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path/../Frameworks");
    }
}

/// Windows: ikona Kuro a údaje o verzi přímo v kuro.exe (Průzkumník, hlavní panel, Aplikace).
#[cfg(windows)]
mod windows {
    use resvg::{tiny_skia, usvg};

    pub fn resources() {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
            return;
        }
        println!("cargo:rerun-if-changed=ui/icons/kuro.svg");
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let ico = out.join("kuro.ico");
        std::fs::write(&ico, icon(&std::fs::read("ui/icons/kuro.svg").unwrap())).unwrap();

        let mut res = winresource::WindowsResource::new();
        res.set_icon(ico.to_str().unwrap())
            .set("ProductName", "Kuro")
            .set("FileDescription", "Kuro")
            .set("CompanyName", "Kuro")
            .set("LegalCopyright", "GPL-3.0");
        res.compile().expect("ikona do kuro.exe (rc.exe z Windows SDK)");
    }

    /// .ico ve velikostech, které Windows používá (16 px v seznamu … 256 px na ploše).
    fn icon(svg: &[u8]) -> Vec<u8> {
        let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).unwrap();
        let (w, h) = (tree.size().width(), tree.size().height());
        let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
        for size in [16u32, 20, 24, 32, 40, 48, 64, 128, 256] {
            let mut pixmap = tiny_skia::Pixmap::new(size, size).unwrap();
            let s = size as f32;
            let scale = s * 0.94 / w.max(h);
            let (tx, ty) = ((s - w * scale) / 2.0, (s - h * scale) / 2.0);
            resvg::render(&tree, tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, tx, ty), &mut pixmap.as_mut());
            let rgba: Vec<u8> = pixmap
                .pixels()
                .iter()
                .flat_map(|p| {
                    let c = p.demultiply();
                    [c.red(), c.green(), c.blue(), c.alpha()]
                })
                .collect();
            let image = ico::IconImage::from_rgba_data(size, size, rgba);
            dir.add_entry(ico::IconDirEntry::encode(&image).unwrap());
        }
        let mut data = Vec::new();
        dir.write(&mut data).unwrap();
        data
    }
}
