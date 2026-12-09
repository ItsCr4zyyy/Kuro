//! Telefon na zkoušku: spáruje se kódem z Kuro na počítači a odpovídá na
//! synchronizaci (jako aplikace pro Android). Pro ruční test počítačové verze.
//!
//!   cargo run -p kuro-core --example sync_phone -- <databáze> <kód nebo text z QR> [token]
//!   cargo run -p kuro-core --example sync_phone -- <databáze> --pair-pc <databáze počítače> [token]
//!
//! `--pair-pc` spáruje rovnou i zkušební profil počítače (bez skenování QR kódu).
//! Do zkušební databáze dá jeden oblíbený film a jednu pozici. Když je zadaný
//! token, pošle ho počítači, který o přihlášení požádá. Skončí po 3 minutách.

use std::sync::Arc;
use std::time::Duration;

use kuro_core::matcher::MediaKind;
use kuro_core::meta::TitleMeta;
use kuro_core::storage::{Db, Target};
use kuro_core::sync::{self, Local, Server};

fn meta(id: &str, title: &str, kind: MediaKind) -> TitleMeta {
    TitleMeta {
        imdb_id: id.into(),
        kind,
        title_orig: title.into(),
        title_cs: None,
        aliases: vec![],
        year: Some(1999),
        overview: None,
        poster: Some(format!("https://images.metahub.space/poster/medium/{id}/img")),
        background: None,
        logo: None,
        runtime_min: Some(136),
        rating: None,
        genres: vec![],
        countries: vec![],
        anime: false,
        release_date: None,
        popularity: 0.0,
        episodes: vec![],
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [db_path, code, rest @ ..] = args.as_slice() else {
        eprintln!("použití: sync_phone <databáze> <kód> [token]");
        std::process::exit(2);
    };
    let mut token = rest.first().cloned();
    let db = Arc::new(Db::open(db_path).expect("databáze"));
    let ids = db
        .upsert_cards(&[meta("tt0133093", "The Matrix", MediaKind::Movie), meta("tt0816692", "Interstellar", MediaKind::Movie)])
        .unwrap();
    db.set_watchlist(ids[0], true).unwrap();
    db.save_progress(Target::movie(ids[1]), 40 * 60_000, 169 * 60_000, None).unwrap();

    let code = if code == "--pair-pc" {
        let [pc_db, more @ ..] = rest else {
            eprintln!("chybí databáze počítače");
            std::process::exit(2);
        };
        let pc = Db::open(pc_db).expect("databáze počítače");
        let offer = sync::Offer::new("Zkušební počítač").unwrap();
        sync::add_pairing(&pc, offer.pairing("Telefon", 0).unwrap()).unwrap();
        token = more.first().cloned();
        offer.qr
    } else {
        code.clone()
    };
    let p = sync::accept(&db, &code).expect("kód");
    println!("spárováno: id {} ({})", p.id, p.name);
    for a in sync::local_addresses() {
        println!("adresa: {a}");
    }

    let d1 = db.clone();
    let d2 = db.clone();
    let server = Server::start(
        move || sync::pairings(&d1).unwrap_or_default().into_iter().map(|p| p.id).collect(),
        move |s| {
            let local = || Local {
                name: "Testovací telefon".into(),
                settings: [("hidden_content".to_string(), "ANIME".to_string())].into(),
                settings_at: 1,
                want_login: false,
                login: token.clone(),
            };
            match sync::serve_one(&d2, s, local) {
                Ok(o) => println!(
                    "synchronizováno s {}: +{} titulů, +{} oblíbených, -{} oblíbených, +{} pozic, přihlášení {}",
                    o.peer_name,
                    o.report.titles,
                    o.report.watchlist,
                    o.report.watchlist_removed,
                    o.report.progress,
                    if o.login.is_some() { "přijato" } else { "ne" }
                ),
                Err(e) => println!("chyba: {e}"),
            }
        },
    )
    .expect("server");
    println!("poslouchám (port {})…", server.port);
    std::thread::sleep(Duration::from_secs(180));
    server.stop();
}
