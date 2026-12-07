#!/usr/bin/env bash
# Kuro pro macOS (Intel i Apple Silicon, od macOS 11): instalace, aktualizace, odinstalace.
#
#   curl -fsSL https://raw.githubusercontent.com/ItsCr4zyyy/Kuro/main/desktop/install/macos.sh | bash
#   … | bash -s -- --uninstall      odinstalovat
#   bash macos.sh --zip kuro-macos.zip   instalace z vlastního balíčku
#
# Kuro potřebuje knihovnu mpv. Když chybí, skript ji nainstaluje:
#  - přes MacPorts (na starších macOS, třeba 12, spolehlivější; když MacPorts
#    chybí, nainstaluje ho; jednou je potřeba vývojové nástroje Xcode),
#  - nebo přes Homebrew (macOS 13 a novější, když už ho máš).
set -euo pipefail

REPO="ItsCr4zyyy/Kuro"
ASSET="kuro-macos.zip"
USER_DATA="$HOME/Library/Application Support/Kuro"

say() { printf '\033[1;31m▶\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m✖ %s\033[0m\n' "$*" >&2; exit 1; }
ask() {
    local a
    [ -n "${KURO_NONINTERACTIVE:-}" ] && return 1   # testy, CI: vždy "ne"
    if [ -r /dev/tty ]; then read -r -p "$1 [a/N] " a </dev/tty || a=""; else a=""; fi
    [[ "$a" =~ ^[aAyY] ]]
}

# Kam s aplikací: /Applications, když tam smím psát, jinak ~/Applications.
if [ -w /Applications ]; then APPS=/Applications; else APPS="$HOME/Applications"; fi

uninstall() {
    say "Odinstalovávám Kuro…"
    rm -rf "/Applications/Kuro.app" "$HOME/Applications/Kuro.app"
    if [ -d "$USER_DATA" ] && ask "Smazat i tvoje data (historie, oblíbené, nastavení)?"; then
        rm -rf "$USER_DATA" "$HOME/Library/Caches/Kuro"
        say "Data smazána."
    fi
    say "Hotovo. Knihovnu mpv jsem nechal (odebrání: sudo port uninstall mpv / brew uninstall mpv)."
    exit 0
}

ZIP=""
while [ $# -gt 0 ]; do
    case "$1" in
        --uninstall) uninstall ;;
        --zip) ZIP="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"; shift ;;
        *) die "Neznámý přepínač: $1" ;;
    esac
    shift
done

MAJOR="$(sw_vers -productVersion | cut -d. -f1)"
[ "$MAJOR" -ge 11 ] || die "Kuro potřebuje macOS 11 (Big Sur) nebo novější, tady je $(sw_vers -productVersion)."

has_libmpv() {
    for d in /opt/local/lib /usr/local/lib /opt/homebrew/lib; do
        [ -e "$d/libmpv.2.dylib" ] && return 0
    done
    return 1
}

# --- MacPorts ------------------------------------------------------------------
install_macports() {
    if ! xcode-select -p >/dev/null 2>&1; then
        say "MacPorts potřebuje vývojové nástroje Xcode (Command Line Tools)."
        say "Otevře se okno s instalací. Až doběhne, spusť tenhle skript znovu."
        xcode-select --install || true
        exit 1
    fi
    local name=""
    case "$MAJOR" in
        11) name=BigSur ;; 12) name=Monterey ;; 13) name=Ventura ;;
        14) name=Sonoma ;; 15) name=Sequoia ;; 26) name=Tahoe ;;
    esac
    [ -n "$name" ] || die "Pro macOS $MAJOR neznám balíček MacPorts. Nainstaluj ho ručně: https://www.macports.org/install.php"
    say "Hledám instalačku MacPorts pro macOS $MAJOR ($name)…"
    local url
    url="$(curl -fsSL https://api.github.com/repos/macports/macports-base/releases/latest \
        | grep -o "https://github.com/macports/macports-base/releases/download/[^\"]*-$MAJOR-$name\.pkg" | head -n1 || true)"
    [ -n "$url" ] || die "Instalačka MacPorts nenalezena. Nainstaluj ho ručně: https://www.macports.org/install.php"
    curl -fL --progress-bar "$url" -o "$TMP/macports.pkg"
    say "Instaluji MacPorts (zeptá se na heslo k Macu)…"
    sudo installer -pkg "$TMP/macports.pkg" -target /
}

install_mpv() {
    has_libmpv && { say "Knihovna mpv už je nainstalovaná."; return; }
    local use=""
    if command -v port >/dev/null || [ -x /opt/local/bin/port ]; then
        use=port
    elif command -v brew >/dev/null && [ "$MAJOR" -ge 13 ]; then
        use=brew
    elif command -v brew >/dev/null; then
        say "Máš Homebrew, ale na macOS $MAJOR už ho Homebrew nepodporuje: mpv by se kompiloval hodiny a nemusí to projít."
        if ask "Nainstalovat místo toho MacPorts (doporučeno)?"; then use=macports; else use=brew; fi
    else
        use=macports
    fi
    case "$use" in
        macports)
            install_macports
            say "Instaluji mpv přes MacPorts (může trvat i desítky minut)…"
            sudo /opt/local/bin/port -N install mpv ;;
        port)
            say "Instaluji mpv přes MacPorts (může trvat i desítky minut)…"
            sudo "$(command -v port || echo /opt/local/bin/port)" -N install mpv ;;
        brew)
            say "Instaluji mpv přes Homebrew…"
            brew install mpv ;;
    esac
    has_libmpv || die "Knihovna mpv se nenainstalovala. Zkus ručně: sudo port install mpv (nebo brew install mpv)."
}

# --- Kuro -------------------------------------------------------------------------
download() {
    say "Hledám poslední verzi Kuro pro počítač…"
    local url
    # Jen vydání pro počítač (tag desktop-v…); vydání pro Android se přeskočí.
    url="$(curl -fsSL "https://api.github.com/repos/$REPO/releases?per_page=30" \
        | grep -o "https://github.com/$REPO/releases/download/desktop-v[^\"]*/$ASSET" | head -n1 || true)"
    [ -n "$url" ] || die "Na GitHubu zatím není vydání pro počítač."
    say "Stahuji ${url#*download/}…"
    curl -fL --progress-bar "$url" -o "$TMP/$ASSET"
    ZIP="$TMP/$ASSET"
}

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

install_mpv
[ -n "$ZIP" ] || download

say "Instaluji do $APPS/Kuro.app…"
ditto -x -k "$ZIP" "$TMP/x"
[ -d "$TMP/x/Kuro.app" ] || die "Balíček je poškozený."
mkdir -p "$APPS"
rm -rf "$APPS/Kuro.app"
ditto "$TMP/x/Kuro.app" "$APPS/Kuro.app"
# Program není podepsaný u Applu; bez tohohle by ho Gatekeeper zablokoval.
xattr -dr com.apple.quarantine "$APPS/Kuro.app" 2>/dev/null || true

say "Hotovo. Kuro najdeš v Aplikacích (Launchpad / Spotlight: Kuro)."
say "Aktualizace: v Kuro → Nastavení → Aktualizace (nebo spusť tenhle skript znovu)."
