# Kuro pro počítač

Kuro pro Windows, Linux a macOS. Stejné jádro jako aplikace pro Android (Rust, `core/`), okno je ve
[Slintu](https://slint.dev) a video přehrává [mpv](https://mpv.io). Bez Electronu a bez Chromia.

- [Instalace](#instalace)
- [Aktualizace](#aktualizace)
- [Odinstalace](#odinstalace)
- [Nastavení](#nastavení)
- [Kde jsou data](#kde-jsou-data)
- [Ovládání přehrávače](#ovládání-přehrávače)
- [Když něco nejde](#když-něco-nejde)
- [Pro vývojáře](#pro-vývojáře)

## Instalace

Každý systém má jeden příkaz. Skript stáhne poslední vydání z GitHubu, doinstaluje, co chybí,
a přidá Kuro mezi aplikace. Stejný příkaz později slouží i k aktualizaci.

### Windows 10 a 11

Stáhni **`kuro-windows-setup.exe`** z [vydání](https://github.com/ItsCr4zyyy/Kuro/releases)
(hledej `desktop-v…`) a spusť ho.

- Kuro se nainstaluje do `%LOCALAPPDATA%\Programs\Kuro`, bez práv správce.
- Zástupce přibude v nabídce Start a na ploše (jde odškrtnout).
- Knihovna mpv je přímo v balíčku, nic dalšího se neinstaluje.
- Odinstalace je v Nastavení Windows → Aplikace → Kuro.
- Instalátor není podepsaný u Microsoftu. Windows proto může napoprvé ukázat
  „Systém Windows ochránil počítač“. Klikni na *Další informace* → *Přesto spustit*.

Totéž jedním příkazem v PowerShellu (nabídka Start → „PowerShell“). Stáhne poslední instalátor
a spustí ho, hláška Windows se přitom neobjeví:

```powershell
irm https://raw.githubusercontent.com/ItsCr4zyyy/Kuro/main/desktop/install/windows.ps1 | iex
```

Bez instalace: stáhni `kuro-windows-x64.zip`, rozbal a spusť `kuro.exe`.

### Linux

```bash
curl -fsSL https://raw.githubusercontent.com/ItsCr4zyyy/Kuro/main/desktop/install/linux.sh | bash
```

- Podporuje Ubuntu a Debian, Fedoru, Arch a openSUSE na 64bitových procesorech Intel/AMD.
- Skript doinstaluje knihovnu mpv a pár knihoven pro okno.
  - Na heslo (sudo) se zeptá jen tehdy, když něco chybí.
  - Fedora bez [RPM Fusion](https://rpmfusion.org/Howto/Multimedia) a openSUSE bez Packmanu
    neumí některé video formáty (H.264/H.265). Když video nejde pustit, doinstaluj je.
- Kuro jde do `~/.local/share/kuro-app`. Objeví se v nabídce aplikací a jako příkaz `kuro`.

### macOS 11 a novější (Intel i Apple Silicon)

V Terminálu:

```bash
curl -fsSL https://raw.githubusercontent.com/ItsCr4zyyy/Kuro/main/desktop/install/macos.sh | bash
```

Přehrávač mpv je přibalený přímo v `Kuro.app` (`Contents/Frameworks`, Intel i Apple Silicon),
takže se nic dalšího neinstaluje: žádné MacPorts, Homebrew ani Xcode. Funguje to i na starších
Macích s macOS 11 a 12.

- Kuro se nainstaluje do `/Applications` (nebo do `~/Applications`) a najdeš ho v Launchpadu.
- Aplikace není podepsaná u Applu. Skript ale odstraní karanténu, takže ji Gatekeeper nezablokuje.
- Když stáhneš `kuro-macos.zip` ručně v prohlížeči, karanténu odstraň sám:
  `xattr -dr com.apple.quarantine /Applications/Kuro.app`.

## Aktualizace

**Kuro nikdy nic nekontroluje samo.** Postup:
1. Nastavení → Aktualizace → **Zkontrolovat aktualizace** (jeden dotaz na GitHub, bez přihlášení).
2. Když je novější verze, **Stáhnout a nainstalovat** ji stáhne.
3. **Restartovat Kuro** spustí novou verzi.
   - Windows s instalátorem: Kuro se zavře, nová verze se nainstaluje sama (jen okno s průběhem)
     a Kuro se zase spustí.
   - Jinak se rovnou vymění soubory programu.

Druhá možnost je spustit instalační příkaz znovu.

**Proč se verze pro počítač a pro Android nepletou:**
- Verze pro počítač mají na GitHubu tag `desktop-v0.1.0` a jsou označené jako *pre-release*.
- Android si vybírá jen vydání s tagem `v1.0.6` a pre-release přeskakuje.
- Počítač si zase vybírá jen `desktop-v…`.
- Žádná z aplikací tak nenabídne aktualizaci, která pro ni neexistuje. Testy to ověřují.

## Odinstalace

| Systém | Příkaz |
|---|---|
| Windows | Nastavení → Aplikace → Kuro, nebo `$env:KURO_UNINSTALL=1; irm https://raw.githubusercontent.com/ItsCr4zyyy/Kuro/main/desktop/install/windows.ps1 \| iex` |
| Linux | `curl -fsSL https://raw.githubusercontent.com/ItsCr4zyyy/Kuro/main/desktop/install/linux.sh \| bash -s -- --uninstall` |
| macOS | `curl -fsSL https://raw.githubusercontent.com/ItsCr4zyyy/Kuro/main/desktop/install/macos.sh \| bash -s -- --uninstall` |

- Skript se zeptá, jestli smazat i tvoje data. Bez potvrzení je nechá.
- Knihovnu mpv na Linuxu nechává, může ji používat i jiný program.

## Okno a záložky

- **Záložky nahoře:** Domů (všechno), Filmy, Seriály a Anime, Knihovna a Hledat.
  Záložka druhu obsahu, který je v nastavení vypnutý, zmizí. Nastavení je pod ozubeným kolečkem vpravo.
- **Knihovna:** rozkoukané a oblíbené. Oblíbené z dané záložky jsou i na domovské stránce.
- **Jedno okno:** když Kuro spustíš znovu, ukáže se už otevřené okno a druhé se neotevře.
- **Okno se pamatuje:** velikost, pozice i maximalizace se uloží při zavření a obnoví při dalším spuštění.
  Okno, které by se otevřelo mimo obrazovku (třeba po odpojení monitoru), se přesune na hlavní monitor.

## Synchronizace s telefonem

Kuro na počítači a v telefonu si můžou vyměňovat oblíbené, rozkoukané (i s pozicí, kde jsi skončil)
a to, co se má ukazovat (Filmy / Seriály / Anime). Bez serveru a bez internetu: data jdou šifrovaně
přímo mezi zařízeními v domácí síti.

**Spárování (jednou):**
1. Na počítači: Nastavení → Telefon a počítače → **Spárovat zařízení**. Ukáže se QR kód a pod ním kód k opsání.
2. V telefonu: Nastavení → Počítač → **Spárovat s počítačem** a naskenuj QR kód
   (nebo **Zadat kód** a opiš ho).
3. Do pár sekund se zařízení najdou a proběhne první synchronizace.

**Potom už samo:** když je Kuro otevřené na počítači i v telefonu ve stejné Wi-Fi, počítač telefon
najde (hledá každých 30 s) a vymění si s ním data. Znovu nejdřív za 2 minuty, po zavření přehrávače
hned. **Synchronizovat teď** to spustí ručně.

- **Kdo vyhrává:** u pozice novější záznam, oblíbené se sčítají, odebrání z oblíbených se přenese
  (a starší přidání ho nevrátí). Zobrazení obsahu podle toho, kde se měnilo naposledy.
- **Zapomenutá synchronizace:** když se od poslední výměny díváš na stejný titul na obou zařízeních,
  zůstane pozice, která je dál (dokoukané před rozkoukaným). U seriálu zůstanou oba díly v historii
  a v Pokračovat se nabídne ten vzdálenější. Když se po synchronizaci pustíš do filmu znovu od začátku,
  platí normálně novější pozice.
- **Dvakrát spárované zařízení:** každé Kuro má trvalé id pro synchronizaci. Když stejný telefon
  nebo počítač spáruješ znovu, staré párování po první výměně zmizí samo (na obou stranách).
  Spárovat zařízení samo se sebou nejde.
- **Počítač s počítačem:** na jednom **Spárovat zařízení**, na druhém **Zadat kód z jiného počítače**.
  Počítač, který kód zadal, pak v síti čeká (jako telefon) a první ho najde. Windows se na něm jednou
  zeptá na přístup k síti — povol ho pro soukromé sítě.
- **Přihlášení k Webshare:** na zařízení, kde přihlášený nejsi, klikni na **Přihlásit přes telefon**
  (v telefonu **Přihlásit přes počítač**). Token se pošle jen na tuhle žádost, heslo nikdy.
- **Když se telefon nenajde:** některé routery (hlavně sítě pro hosty) zařízení v síti oddělují.
  Pod chybou jde zadat adresu telefonu, ukazuje ji telefon v Nastavení → Počítač.
- **Firewall:** spojení začíná počítač, který ukázal kód, takže na něm Windows nic nehlásí. Telefon
  (a počítač, který zadal kód jiného počítače) odpovídá na UDP portu 47321 jen tehdy, když je Kuro otevřené.
- **Bezpečnost:** klíč (120 bitů) je jen v QR kódu a v obou zařízeních. Bez něj se nikdo nepřipojí
  a nic nepřečte (ChaCha20-Poly1305, nové klíče pro každé spojení). Zrušení: **Odebrat** u zařízení.

## Nastavení

Stejné jako na Androidu a všechno jde vypnout:

- **Zdroje:**
  - Webshare (potřebuje účet, při přihlášení se zapne sám), Přehraj.to a Hellspy.
  - Když je všechno vypnuté, Kuro na to upozorní.
- **Obsah:**
  - Filmy, seriály a anime na domovské stránce a v hledání.
  - Anime je ve výchozím stavu skryté, po zapnutí přibudou anime řady.
  - Všechno vypnout nejde.
- **Paměť:** kolik titulů si Kuro pamatuje (1 000 / 3 000 / 10 000) a tlačítko pročištění.
  Oblíbené a rozkoukané se nemažou nikdy.
- **Záloha:**
  - Oblíbené, rozkoukané a nastavení do jednoho souboru `.json`.
  - Formát je stejný jako na Androidu, zálohu jde přenést oběma směry.
  - Nejsou v ní žádná hesla.
- **Telefon:** spárované telefony a synchronizace (viz výše).
- **Aktualizace:** viz výše.

**Webshare:** heslo se nikdy neukládá. Kuro si pamatuje jen přihlašovací token v souboru `webshare_token`
v datové složce. Na Androidu je token navíc zašifrovaný, na počítači ho chrání oprávnění tvého
uživatelského účtu.

## Kde jsou data

Všechno zůstává v počítači. Kuro nemá server ani cloud.

| | Data (historie, oblíbené, nastavení) | Obrázky (cache) |
|---|---|---|
| Windows | `%APPDATA%\Kuro` | `%LOCALAPPDATA%\Kuro` |
| Linux | `~/.local/share/Kuro` | `~/.cache/Kuro` |
| macOS | `~/Library/Application Support/Kuro` | `~/Library/Caches/Kuro` |

Soubory: `kuro.db` (databáze), `settings.json`, `window.json` (velikost a pozice okna),
`webshare_token` (jen po přihlášení), `device_id` a `instance.lock` / `instance.port` (hlídání jednoho okna).

## Ovládání přehrávače

| Klávesa / myš | Akce |
|---|---|
| mezerník, `K`, klik do videa | pauza / přehrát |
| ← / → | −10 s / +10 s |
| ↑ / ↓, kolečko myši | hlasitost +5 % / −5 % |
| `M`, ikona reproduktoru | ztlumit / zrušit ztlumení |
| `F`, F11, dvojklik | celá obrazovka |
| Esc | zavřít celou obrazovku / přehrávač |

Vedle ikony reproduktoru je posuvník hlasitosti. Hlasitost se pamatuje i po zavření Kuro.
Ikona titulků vpravo dole otevře výběr zvukové stopy a titulků. Pozice se ukládá každých 10 s
a při zavření. Rozkoukané (od 1 minuty) se objeví v „Pokračovat ve sledování“.

## Když něco nejde

| Problém | Řešení |
|---|---|
| „Přehrávač mpv chybí“ | Windows: `libmpv-2.dll` musí být vedle `kuro.exe` (spusť instalaci znovu). Linux: `sudo apt install libmpv2` (Ubuntu 22.04: `libmpv1`), `sudo dnf install mpv-libs`, `sudo pacman -S mpv`. macOS: přeinstaluj Kuro (mpv je v `Kuro.app/Contents/Frameworks`). |
| Kuro na Linuxu nenaběhne | Zkontroluj knihovny: `ldd ~/.local/share/kuro-app/kuro \| grep "not found"`. Kuro potřebuje OpenGL (ovladače grafiky). |
| Video se nepustí, jiné ano | Zkus jiný zdroj v seznamu. Na Fedoře/openSUSE doinstaluj kodeky (viz výše). |
| macOS: „aplikace je poškozená“ | `xattr -dr com.apple.quarantine /Applications/Kuro.app` |
| „Do … nemám právo zapisovat“ při aktualizaci | Kuro je ve složce bez práva zápisu. Spusť instalační příkaz znovu. |
| Žádné zdroje | Nastavení → Zdroje, zapni aspoň jeden. |

Diagnostika: `KURO_SMOKE=1 kuro` otevře okno, po 4 s ho zavře a vypíše, jestli se načetlo mpv.
`KURO_DATA_DIR=<složka>` spustí Kuro s jinou datovou složkou (zkušební profil).

---

## Pro vývojáře

### Struktura

```
desktop/
  src/main.rs       stav aplikace, propojení UI ↔ jádro, přehrávání
  src/mpv.rs        libmpv načtená za běhu (libloading) + render API do OpenGL okna
  src/settings.rs   nastavení (settings.json), záloha se stejnými klíči jako Android
  src/update.rs     ruční aktualizace z GitHub Releases (jen desktop-v…)
  src/sync.rs       synchronizace s telefonem: vlákno, které telefon hledá; QR kód (protokol je v core/kuro-core/src/sync.rs)
  src/instance.rs   jedno okno: zámek v datové složce + signál „ukaž se“ přes 127.0.0.1
  src/window_state.rs  velikost, pozice a maximalizace okna (window.json)
  src/images.rs     stahování a cache plakátů
  src/format.rs     texty (česky): metadata, jazyky, chyby
  ui/*.slint        obrazovky: domů (záložky), knihovna, hledání, detail, přehrávač, nastavení
  install/          instalační skripty, kuro.iss (instalátor pro Windows), test-linux.sh
  build.rs          Slint UI; na Windows ikona (z ui/icons/kuro.svg) a verze do kuro.exe
```

- Jádro (`core/kuro-ffi`) se používá přímo jako Rust knihovna, bez UniFFI.
- Video kreslí mpv přes render API do stejného OpenGL kontextu, ve kterém kreslí Slint (pod jeho vrstvu).
- libmpv se načítá až za běhu, takže build nepotřebuje vývojové soubory mpv.
- Bez libmpv Kuro naběhne a jen ohlásí, že přehrávač chybí.

### Sestavení a spuštění

```bash
cd desktop
cargo run                 # Windows: libmpv-2.dll do target/debug/
cargo test                # nastavení, záloha, výběr vydání, rozbalení aktualizace
KURO_SMOKE=1 cargo run    # kouřový test
```

Linux potřebuje na build `libfontconfig1-dev libxkbcommon-dev`, macOS Xcode Command Line Tools,
Windows Visual Studio Build Tools s Windows SDK (`rc.exe` vloží ikonu do `kuro.exe`).
Instalátor pro Windows sestaví [Inno Setup 6](https://jrsoftware.org/isinfo.php), příkaz je v hlavičce `desktop/install/kuro.iss`.
Windows `libmpv-2.dll` je v `mpv-dev-x86_64-*.7z` z
[shinchiro/mpv-winbuild-cmake](https://github.com/shinchiro/mpv-winbuild-cmake/releases).
macOS knihovny (`libmpv.dylib` + závislosti, universal, od macOS 10.9) jsou z
[media-kit/libmpv-darwin-build](https://github.com/media-kit/libmpv-darwin-build/releases)
(`macos-universal-video-full`). Workflow je stáhne s ověřeným SHA-256 a vloží do `Kuro.app/Contents/Frameworks`.
Najde je díky `@rpath`, ten nastavuje `build.rs`. Při `cargo run` na Macu se použije mpv ze systému (`brew install mpv`).
