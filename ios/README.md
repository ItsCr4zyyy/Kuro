# Kuro pro iPhone

Kuro pro iOS se staví a instaluje bez Macu: přes [xtool](https://github.com/xtool-org/xtool)
na Linuxu nebo ve WSL na Windows. Stačí bezplatné Apple ID.
Návod níže je pro **Windows + WSL (Ubuntu 24.04)**. Na čistém Linuxu se kroky
s usbipd vynechají.

## Co v aplikaci je

- **Stejný core jako Android a počítač.** Rust knihovna `kuro-ffi` je přeložená pro iOS
  jako statická knihovna. Swift vrstvu nad ní generuje UniFFI
  (`Sources/KuroCore/kuro_ffi.swift`), stejně jako Kotlin pro Android.
- **Aplikace ve SwiftUI** (`Sources/Kuro`) obsahuje tyhle obrazovky:
  - domů a hledání,
  - knihovnu a detail s díly,
  - seznam zdrojů,
  - nastavení: Webshare, zdroje, obsah, paměť, záloha,
  - synchronizaci s počítačem (QR kód nebo kód).
- **Přehrávač je mpv**, stejný jako na Androidu a počítači. Pochází z [MPVKit](https://github.com/mpvkit/MPVKit).
  - Přehraje MKV z Webshare a umí víc zvukových stop i titulky.
  - Pamatuje si pozici a nabízí další díl.
- **Stahování pro offline sledování.** Film i díl, nebo celá série naráz.
  - Stahuje se na pozadí, i se zamčeným iPhonem, a po přerušení pokračuje.
  - Stažené se pustí bez internetu, i s titulky.
- **Zatím chybí** posílání do TV a hledání aktualizací.

## Jednorázová příprava

### 1. Nástroje ve WSL

V terminálu Ubuntu:

```bash
# překladače a nástroje pro usbmuxd (krok 4)
sudo apt-get install -y git curl clang autoconf automake libtool pkg-config make \
    libimobiledevice-utils

# Swift (swiftly)
curl -O https://download.swift.org/swiftly/linux/swiftly-$(uname -m).tar.gz
tar zxf swiftly-$(uname -m).tar.gz && ./swiftly init --quiet-shell-followup
source ~/.local/share/swiftly/env.sh

# Rust s cílem pro iPhone
curl https://sh.rustup.rs -sSf | sh -s -- -y
source ~/.cargo/env
rustup target add aarch64-apple-ios
```

**xtool** musí být ve verzi **1.26.0 nebo novější**. Starší verze kvůli chybě
nepřihlásí Apple ID (HTTP 503). AppImage se ve WSL spouští bez FUSE:

```bash
mkdir -p ~/.local/bin && cd ~/.local/bin
curl -fsSLo xtool.AppImage https://github.com/xtool-org/xtool/releases/latest/download/xtool-x86_64.AppImage
chmod +x xtool.AppImage
printf '#!/bin/sh\nAPPIMAGE_EXTRACT_AND_RUN=1 exec "$HOME/.local/bin/xtool.AppImage" "$@"\n' > xtool
chmod +x xtool
export PATH="$HOME/.local/bin:$PATH"
```

### 2. Xcode a iOS SDK

1. Stáhni **Xcode jako `.xip`** (ne `.aea`) z <https://developer.apple.com/download/all/?q=Xcode>.
   Potřebuješ k tomu přihlášení Apple ID.
2. Ve WSL spusť `xtool setup`. Zvol přihlášení **heslem** (funguje i s bezplatným Apple ID)
   a zadej cestu k souboru, třeba `/mnt/c/Users/<ty>/Downloads/Xcode_27.3.xip`.
   Z něj se vytvoří iOS SDK.
3. Kontrola: `swift sdk list` vypíše `darwin` a `xtool auth status` ukáže tvoje Apple ID.

Xcode.xip pak můžeš smazat, SDK zůstane v `~/.swiftpm/swift-sdks`.

Kdyby přihlášení hlásilo `Key 'X-Apple-I-MD-M' not found`, smaž
`~/.config/xtool/data` (stav ze starší verze xtool) a přihlas se znovu přes `xtool auth login`.

### 3. iPhone do WSL (usbipd)

WSL samo USB zařízení nevidí. Na Windows v PowerShellu **jako správce**:

```powershell
winget install usbipd
# nový PowerShell (zase jako správce):
usbipd list                          # najdi "Apple Mobile Device USB Composite Device"
usbipd bind --busid <BUSID>          # jednou
usbipd attach --wsl --busid <BUSID>  # po každém připojení kabelu nebo restartu
```

Dokud je iPhone předaný do WSL, Windows ho nevidí. To je v pořádku.

### 4. Opravený usbmuxd

`usbmuxd` z Ubuntu má chybu: přes usbipd se instalace aplikace zasekne
(`message was too large (65536 bytes, max = 65535)`). Oprava je zatím jen
v nesloučeném [pull requestu #292](https://github.com/libimobiledevice/usbmuxd/pull/292).
Skript ji sestaví do `~/src/usbmuxd-pr292`, do systému nic neinstaluje:

```bash
cd /mnt/d/android_player/ios      # cesta k repozitáři
bash scripts/build-usbmuxd.sh
```

Spuštění (místo systémového usbmuxd). Je potřeba **po každém restartu WSL**
a znovu i po `usbipd attach`, protože opravený usbmuxd nepozná připojení zařízení:

```bash
sudo systemctl stop usbmuxd
sudo systemctl mask --runtime usbmuxd
sudo pkill -f usbmuxd-pr292 ; sudo ~/src/usbmuxd-pr292/prefix/sbin/usbmuxd -U usbmux
idevice_id -l                     # vypíše UDID iPhonu
```

Při prvním spojení iPhone ukáže **„Důvěřovat tomuto počítači?“**. Potvrď to.
Kontrola: `idevicepair validate` vypíše `SUCCESS`.

### 5. Na iPhonu

**Nastavení → Soukromí a zabezpečení → Režim pro vývojáře** zapni (iPhone se restartuje).

## Sestavení a instalace

```bash
cd /mnt/d/android_player/ios
bash scripts/build-rust.sh     # Rust core + Swift vrstva (poprvé pár minut, pak jen po změně core)
bash scripts/install.sh        # sestaví aplikaci, podepíše a nainstaluje na iPhone
```

Při prvním sestavení se stáhne MPVKit (stovky MB). Překlad trvá zhruba 2–3 minuty.

Používej `scripts/install.sh`, ne `xtool dev`. Knihovny z MPVKit jsou statické
archivy zabalené jako `.framework` a `xtool dev` na nich při podepisování spadne
(`apple-codesign panicked: index out of bounds`). Skript je z aplikace odebere,
protože už jsou uvnitř binárky, a nainstaluje ji přes `xtool install`.
Menší a rychlejší verzi dostaneš přes `bash scripts/install.sh release`.

Po první instalaci na iPhonu otevři **Nastavení → Obecné → Správa VPN a zařízení**,
vyber svoje Apple ID a dej **Důvěřovat**.

## Omezení bezplatného Apple ID

- **Podpis platí 7 dní.** Pak se aplikace nespustí a je potřeba znovu `bash scripts/install.sh`.
  Data v aplikaci zůstanou.
- Najednou můžou být takhle nainstalované nejvýš **3 aplikace**.
- Kdyby Apple odmítl `bundleID` z `xtool.yml` (`app.kuro.ios`), změň ho na něco jedinečného,
  třeba `app.kuro.ios.jmeno`.

## Řešení problémů

| Co se děje | Co s tím |
|---|---|
| `idevice_id -l` nic nevypíše | `usbipd attach --wsl --busid <BUSID>` na Windows, pak restartuj opravený usbmuxd (krok 4) |
| `Could not connect to lockdownd` | odemkni iPhone, potvrď *Důvěřovat*, restartuj usbmuxd |
| instalace stojí na *Connecting* nebo hlásí `noDevice` | běží systémový usbmuxd místo opraveného (krok 4) |
| přihlášení k Apple ID: HTTP 503 | starý xtool, aktualizuj na 1.26.0+ |
| `duplicate symbol: rust_eh_personality` | spusť znovu `scripts/build-rust.sh` (přejmenuje symbol kvůli MPVKit) |

## Jak to funguje

- `scripts/build-rust.sh` přeloží `core/kuro-ffi` pro `aarch64-apple-ios` clangem ze Swift
  toolchainu proti iOS SDK. Výsledek je `rust/aarch64-apple-ios/libkuro_ffi.a`.
  - Ve výsledku přejmenuje `rust_eh_personality`, protože stejný symbol má Libdovi z MPVKit.
  - Pak vygeneruje Swift vrstvu přes UniFFI.
- `Package.swift` má tři části: C rozhraní `kuro_ffiFFI`, Swift vrstvu `KuroCore` a aplikaci `Kuro`.
  MPVKit je v něm jako závislost.
- `xtool.yml` určuje bundle ID, ikonu (`Resources/AppIcon.png`) a doplňky Info.plist
  (`Resources/Info.plist`). Info.plist povoluje orientaci na šířku pro přehrávač
  a obsahuje texty k povolení kamery a místní sítě.
