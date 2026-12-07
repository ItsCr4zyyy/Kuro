#!/usr/bin/env bash
# Kuro pro Linux: instalace, aktualizace a odinstalace.
#
#   curl -fsSL https://raw.githubusercontent.com/ItsCr4zyyy/Kuro/main/desktop/install/linux.sh | bash
#   … | bash -s -- --uninstall      odinstalovat
#   bash linux.sh --zip kuro-linux-x64.zip   instalace z vlastního balíčku
#
# Program jde do ~/.local/share/kuro-app (bez roota). Root (sudo) je potřeba
# jen na knihovnu mpv ze správce balíčků, a jen když ještě chybí.
set -euo pipefail

REPO="ItsCr4zyyy/Kuro"
ASSET="kuro-linux-x64.zip"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
APP_DIR="$DATA_HOME/kuro-app"
BIN_LINK="$HOME/.local/bin/kuro"
DESKTOP_FILE="$DATA_HOME/applications/kuro.desktop"
ICON_FILE="$DATA_HOME/icons/hicolor/scalable/apps/kuro.svg"
USER_DATA="$DATA_HOME/Kuro"

say() { printf '\033[1;31m▶\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m✖ %s\033[0m\n' "$*" >&2; exit 1; }
ask() { # ask "otázka" → 0 = ano
    local a
    [ -n "${KURO_NONINTERACTIVE:-}" ] && return 1   # testy, CI: vždy "ne"
    if [ -r /dev/tty ]; then read -r -p "$1 [a/N] " a </dev/tty || a=""; else a=""; fi
    [[ "$a" =~ ^[aAyY] ]]
}

uninstall() {
    say "Odinstalovávám Kuro…"
    rm -rf "$APP_DIR"
    rm -f "$BIN_LINK" "$DESKTOP_FILE" "$ICON_FILE"
    command -v update-desktop-database >/dev/null && update-desktop-database "$DATA_HOME/applications" 2>/dev/null || true
    if [ -d "$USER_DATA" ] && ask "Smazat i tvoje data (historie, oblíbené, nastavení v $USER_DATA)?"; then
        rm -rf "$USER_DATA" "${XDG_CACHE_HOME:-$HOME/.cache}/Kuro"
        say "Data smazána."
    fi
    say "Hotovo. Knihovnu mpv jsem nechal, může ji používat i něco jiného."
    exit 0
}

ZIP=""
while [ $# -gt 0 ]; do
    case "$1" in
        --uninstall) uninstall ;;
        --zip) ZIP="$(realpath "$2")"; shift ;;
        *) die "Neznámý přepínač: $1" ;;
    esac
    shift
done

[ "$(uname -m)" = "x86_64" ] || die "Zatím jen pro 64bitové procesory Intel/AMD (x86_64)."

SUDO=""
if [ "$(id -u)" -ne 0 ]; then
    command -v sudo >/dev/null && SUDO="sudo" || SUDO=""
fi

has_libmpv() {
    ldconfig -p 2>/dev/null | grep -qE 'libmpv\.so\.(2|1)' && return 0
    ls /usr/lib*/libmpv.so.[12] /usr/lib/*/libmpv.so.[12] >/dev/null 2>&1
}

# --- knihovny ---------------------------------------------------------------
has_lib() { ldconfig -p 2>/dev/null | grep -q "$1"; }

# Všechno potřebné už je? Pak se nic neinstaluje (a není potřeba sudo).
deps_ok() {
    has_libmpv && has_lib 'libfontconfig\.so' && has_lib 'libxkbcommon\.so' \
        && has_lib 'libxkbcommon-x11\.so' && has_lib 'libEGL\.so' && has_lib 'libGL\.so' \
        && command -v unzip >/dev/null && command -v curl >/dev/null
}

install_deps() {
    # Jen pro testy bez sudo: knihovny neřešit.
    [ -n "${KURO_SKIP_DEPS:-}" ] && return
    if deps_ok; then
        say "Potřebné knihovny už jsou nainstalované."
        return
    fi
    local need_mpv=1
    has_libmpv && need_mpv=0
    if command -v apt-get >/dev/null; then
        local mpv=""
        if [ $need_mpv = 1 ]; then
            if apt-cache show libmpv2 >/dev/null 2>&1; then mpv=libmpv2; else mpv=libmpv1; fi
        fi
        say "Instaluji knihovny (apt): ${mpv:-} okno a grafika…"
        $SUDO apt-get update -qq
        $SUDO apt-get install -y $mpv libfontconfig1 libxkbcommon0 libxkbcommon-x11-0 libgl1 libegl1 unzip curl
    elif command -v dnf >/dev/null; then
        say "Instaluji knihovny (dnf)…"
        $SUDO dnf install -y $([ $need_mpv = 1 ] && echo mpv-libs) fontconfig libxkbcommon libxkbcommon-x11 mesa-libGL mesa-libEGL unzip curl
        say "Pozn.: Fedora bez RPM Fusion neumí některé video formáty (H.264/H.265)."
        say "       Kdyby video nešlo pustit: https://rpmfusion.org/Howto/Multimedia"
    elif command -v pacman >/dev/null; then
        say "Instaluji knihovny (pacman)…"
        $SUDO pacman -S --needed --noconfirm $([ $need_mpv = 1 ] && echo mpv) fontconfig libxkbcommon libxkbcommon-x11 libglvnd unzip curl
    elif command -v zypper >/dev/null; then
        say "Instaluji knihovny (zypper)…"
        $SUDO zypper --non-interactive install $([ $need_mpv = 1 ] && echo libmpv2) fontconfig libxkbcommon0 libxkbcommon-x11-0 Mesa-libGL1 Mesa-libEGL1 unzip curl
        say "Pozn.: openSUSE bez Packmanu neumí některé video formáty."
    else
        [ $need_mpv = 1 ] && die "Neznám tvého správce balíčků. Nainstaluj knihovnu mpv (libmpv) ručně a spusť skript znovu."
    fi
    has_libmpv || die "Knihovna mpv se nenainstalovala. Nainstaluj ji ručně (balíček libmpv2 / mpv-libs / mpv)."
}

# --- stažení ------------------------------------------------------------------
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

install_deps
[ -n "$ZIP" ] || download

say "Instaluji do $APP_DIR…"
unzip -q "$ZIP" -d "$TMP/x"
[ -x "$TMP/x/Kuro/kuro" ] || die "Balíček je poškozený."
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR" "$(dirname "$BIN_LINK")" "$(dirname "$DESKTOP_FILE")" "$(dirname "$ICON_FILE")"
cp -r "$TMP/x/Kuro/." "$APP_DIR/"
chmod +x "$APP_DIR/kuro"
ln -sf "$APP_DIR/kuro" "$BIN_LINK"
cp "$APP_DIR/kuro.svg" "$ICON_FILE" 2>/dev/null || true

cat > "$DESKTOP_FILE" <<EOF
[Desktop Entry]
Type=Application
Name=Kuro
Comment=Filmy, seriály a anime
Exec=$APP_DIR/kuro
Icon=kuro
Terminal=false
Categories=AudioVideo;Video;Player;
StartupWMClass=kuro
EOF
command -v update-desktop-database >/dev/null && update-desktop-database "$DATA_HOME/applications" 2>/dev/null || true

# Chybí ještě něco?
missing="$(ldd "$APP_DIR/kuro" 2>/dev/null | grep 'not found' || true)"
[ -z "$missing" ] || { say "Pozor, chybí knihovny:"; echo "$missing"; }

say "Hotovo. Kuro najdeš v nabídce aplikací, nebo spusť: kuro"
say "Aktualizace: v Kuro → Nastavení → Aktualizace (nebo spusť tenhle skript znovu)."
case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) say "(~/.local/bin není v PATH, příkaz 'kuro' z terminálu proto nepůjde; z nabídky ano.)" ;; esac
