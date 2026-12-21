# Kuro – filmy, seriály a anime pro Android a počítač

> **Soukromý projekt.** Aplikace vzniká pro vlastní potřebu a pár kamarádů. Používání je na vlastní riziko.

Kuro najde k filmu, seriálu nebo anime soubory na úložištích, seřadí je podle jazyka a kvality a přehraje
je ve vestavěném přehrávači. Bez účtu hraje ze zdrojů **Přehraj.to** a **Hellspy**, s vlastním účtem
**Webshare** i v původní kvalitě (4K, HDR, všechny zvukové stopy).

**Všechno běží v zařízení.** Kuro nemá žádný vlastní server ani cloud. Historie, rozkoukané pozice,
oblíbené, cache i stažené soubory zůstávají jen v telefonu. Ven jdou jen dotazy, bez kterých to nejde:
katalog (Cinemeta, Wikidata, AniList) a hledání u zapnutých zdrojů. Heslo k Webshare se neukládá,
v zařízení zůstává jen přihlašovací token zašifrovaný přes Android Keystore.

## Stažení

APK je v [GitHub Releases](https://github.com/ItsCr4zyyy/Kuro/releases/latest) (`kuro.apk`, Android 8+).

### Kuro pro počítač (Windows, Linux, macOS)

Stejné jádro, okno ve [Slintu](https://slint.dev), video přes mpv. Vydání mají tag `desktop-v…`
(pre-release, aby se nepletla s Androidem).

**Windows:** stáhni a spusť `kuro-windows-setup.exe` z [vydání](https://github.com/ItsCr4zyyy/Kuro/releases)
(zástupce na ploše a v nabídce Start, odinstalace v Nastavení → Aplikace).

Instalace jedním příkazem, umí i aktualizaci a odinstalaci:

```bash
# Linux (Ubuntu/Debian, Fedora, Arch, openSUSE; x86_64) — doinstaluje knihovnu mpv
curl -fsSL https://raw.githubusercontent.com/ItsCr4zyyy/Kuro/main/desktop/install/linux.sh | bash

# macOS 11+ (Intel i Apple Silicon) — mpv je přibalené
curl -fsSL https://raw.githubusercontent.com/ItsCr4zyyy/Kuro/main/desktop/install/macos.sh | bash
```

```powershell
# Windows 10/11 (mpv je přímo v balíčku)
irm https://raw.githubusercontent.com/ItsCr4zyyy/Kuro/main/desktop/install/windows.ps1 | iex
```

Odinstalace: na Linuxu a macOS `… | bash -s -- --uninstall`, na Windows v Nastavení → Aplikace
(nebo `$env:KURO_UNINSTALL=1` před příkazem).
Aktualizace se nikdy nehledají samy, jen tlačítkem v Nastavení.
Podrobně (nastavení, data, ovládání, řešení problémů, vydávání): **[docs/desktop.md](docs/desktop.md)**.

### Kuro pro iPhone (zkušební)

Hotový balíček pro iPhone není. Aplikaci si sestavíš a nainstaluješ sám, bez Macu,
z Windows (WSL) nebo z Linuxu přes [xtool](https://github.com/xtool-org/xtool) s bezplatným Apple ID.
Podpis pak platí 7 dní. Stejné jádro, SwiftUI, přehrávač mpv, synchronizace s počítačem.
Návod: **[ios/README.md](ios/README.md)**.

## Co umí

**Katalog a hledání**
- Domovská stránka se sekcemi Vše, Filmy, Seriály a Anime; řady populárních, nových a nejlépe hodnocených titulů.
- Anime z AniListu: trendy, aktuální sezóna, nejlépe hodnocené, nejoblíbenější, filmy.
- Hledání s diakritikou i bez, filtr Filmy / Seriály / Anime, české názvy z Wikidat, anime i podle japonského názvu (romaji).
- Druhy obsahu jde v nastavení zapnout a skrýt; anime je ve výchozím stavu vypnuté.
- Rozvržení i pro ohebné telefony a tablety: na rozloženém displeji velký detail s logem titulu,
  díly ve dvou sloupcích a plovoucí lišta dole.

**Zdroje**
- Přehraj.to a Hellspy bez účtu (převody do 1080p, titulky od zdroje), Webshare s účtem.
- Každý zdroj jde v nastavení zapnout a vypnout. Webshare je ve výchozím stavu vypnutý, zapne se přihlášením.
- Párování souborů podle názvu, roku, sezóny a dílu (i české a romaji názvy), kontrola délky,
  detekce dabingu a titulků. Stejné soubory nahrané víckrát se slučují.
- Zdroje, které opakovaně nejdou pustit, klesají v pořadí.
- Když zdroj nemá český ani slovenský zvuk či titulky, dohledají se české (případně slovenské)
  titulky z [OpenSubtitles](https://www.opensubtitles.com).

**Přehrávač** ([mpv](https://mpv.io))
- MKV, MP4, AVI (Xvid/DivX), hardwarové dekódování, zvuk AC3/EAC3/DTS/TrueHD.
- Přepínání zvukových stop a titulků, plně stylované ASS titulky pro anime, titulky ze souboru.
- Gesta: jas, hlasitost, posun, dvojklepnutí ±10 s. Obraz v obraze.
- Rychlost přehrávání (0,75–2×) a časovač vypnutí (15 min – 1,5 h nebo na konci dílu).
- Další díl: na titulcích epizody nabídka s odpočtem, pustí podobný zdroj (dabing/titulky) jako předchozí díl.
- Ovládání v notifikaci, na zamčené obrazovce a tlačítky sluchátek / Bluetooth.
- Navázání tam, kde jsi skončil. Konec filmu se pozná podle titulků (kapitola titulků nebo posledních
  8 minut), takže dokoukaný film nezůstane v „Pokračovat“.

**Knihovna**
- Pokračovat ve sledování (u seriálů nabídne další díl), rozkoukané, oblíbené.
- Stahování filmů i celých sezón na pozadí, navázání po výpadku, přehrávání bez internetu,
  titulky se stáhnou s videem. Volitelně jen přes Wi-Fi.
- Doporučení podle vkusu počítaná v telefonu (žánry, období, dabing vs. titulky).
- Ruční aktualizace z GitHub Releases v nastavení (nic se nekontroluje samo).
- Záloha a obnova do JSON souboru (oblíbené, pozice, vkus, nastavení) — pro přechod na nový telefon.
- Synchronizace s Kuro na počítači ve stejné Wi-Fi (oblíbené, pozice, zobrazení obsahu, volitelně
  přihlášení): spárování QR kódem, šifrovaně přímo mezi zařízeními, bez serveru.
- Malá databáze, která se plní jen tím, co tě zajímá, a sama se uklízí; v nastavení „Pročistit paměť“.

**Televize**
- Přehrávání na TV v domácí síti: Google Cast (Chromecast, Google TV) a DLNA (LG, Samsung a další).
  Telefon slouží jako ovladač a ukládá pozici.

## Architektura

```
core/                   Rust – logika bez závislosti na Androidu (testuje se `cargo test`)
  kuro-core/
    src/matcher/          parser názvů souborů, detekce jazyků, párování a řazení zdrojů
    src/providers/        zdroje (Webshare, Přehraj.to, Hellspy)
    src/meta/             Cinemeta, Wikidata, AniList
    src/finder.rs         vyhledání zdrojů k titulu/epizodě
    src/recommend.rs      doporučení podle vkusu
    src/storage/          SQLite: katalog ve vrstvách, zájem, vkus, cache zdrojů, knihovna, záloha, úklid
    src/sync.rs           synchronizace telefon ↔ počítač v místní síti (párování, šifrování, hledání)
    examples/kuro.rs      CLI pro ruční ověření
  kuro-ffi/               UniFFI fasáda (`KuroCore`) → libkuro_ffi.so + Kotlin bindingy
android/                Kotlin – Jetpack Compose UI, přehrávač mpv, stahování, televize
ios/                    Swift – SwiftUI, přehrávač mpv (MPVKit), staví se přes xtool (návod v ios/README.md)
```

Gradle při buildu sám přeloží Rust přes `cargo-ndk` (`arm64-v8a`, `armeabi-v7a`, `x86_64`) a vygeneruje
Kotlin bindingy (`app.kuro.core`).

## Sestavení

Potřeba: Rust (`rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android`),
`cargo install cargo-ndk`, Android SDK s NDK 29.0.14206865, Android Studio.

```bash
cd core && cargo test                   # logika, offline
cd android && ./gradlew assembleRelease # APK do app/build/outputs/apk/release/
```

Nebo otevři složku `android/` v Android Studiu a dej **Run**.

Verze pro počítač: Rust a `cd desktop && cargo run`. Za běhu potřebuje knihovnu mpv
(Windows: `libmpv-2.dll` vedle `kuro.exe`, Linux: `libmpv2`, macOS: přibalená v `Kuro.app`).
Balíčky pro všechny tři systémy staví workflow `.github/workflows/desktop.yml`.

Titulky z OpenSubtitles potřebují klíč aplikace (zdarma, opensubtitles.com → profil → API consumers).
Zadává se při sestavení: proměnná `KURO_OPENSUBTITLES_KEY`, pro Android i `opensubtitles.key=…`
v `android/local.properties`, ve workflow tajemství repozitáře `OPENSUBTITLES_API_KEY`.
Bez klíče se vše sestaví, jen bez OpenSubtitles. Bez přihlášení dává klíč 5 stažení titulků
denně na jednu IP; Kuro je proto shání jen u zdrojů bez českých titulků a odkaz si pamatuje.

## Poznámky
- Přehrávač je [mpv](https://mpv.io) přes knihovnu [mpv-android-lib](https://github.com/abdallahmehiz/mpv-android) (MIT) s FFmpeg a libass.
- Přehrávání na TV přes Google Cast používá knihovnu Google Play služeb.
- Kuro není spojené s Webshare, Přehraj.to, Hellspy, Stremiem, Wikidaty, AniListem ani jinou službou
  a nic nehostuje. Logika párování souborů vychází z projektu NSC.

## Licence

[GPL-3.0](LICENSE)
