#!/usr/bin/env bash
# Test instalačního skriptu pro Linux: instalace → kontrola → (kouřový test) → odinstalace.
# Běží v izolované domovské složce, skutečný $HOME nemění.
#
#   bash test-linux.sh kuro-linux-x64.zip [--smoke]
#
# --smoke: spustí nainstalované Kuro (KURO_SMOKE=1); bez displeje přes xvfb-run.
set -euo pipefail

ZIP="$(realpath "$1")"
SMOKE="${2:-}"
HERE="$(cd "$(dirname "$0")" && pwd)"
FAKE_HOME="$(mktemp -d)"
trap 'rm -rf "$FAKE_HOME"' EXIT
export KURO_NONINTERACTIVE=1

ok() { printf '  ✔ %s\n' "$*"; }
fail() { printf '  ✖ %s\n' "$*" >&2; exit 1; }

echo "== instalace"
HOME="$FAKE_HOME" XDG_DATA_HOME="" bash "$HERE/linux.sh" --zip "$ZIP" </dev/null

D="$FAKE_HOME/.local/share"
[ -x "$D/kuro-app/kuro" ] && ok "program" || fail "program chybí"
[ -L "$FAKE_HOME/.local/bin/kuro" ] && ok "odkaz ~/.local/bin/kuro" || fail "odkaz chybí"
grep -q "^Exec=$D/kuro-app/kuro$" "$D/applications/kuro.desktop" && ok "položka v nabídce" || fail "kuro.desktop"
[ -f "$D/icons/hicolor/scalable/apps/kuro.svg" ] && ok "ikona" || fail "ikona chybí"

if [ "$SMOKE" = "--smoke" ]; then
    echo "== kouřový test"
    if [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then run=(); else run=(xvfb-run -a -s "-screen 0 1280x800x24"); fi
    if ! out="$(HOME="$FAKE_HOME" KURO_SMOKE=1 "${run[@]}" "$FAKE_HOME/.local/bin/kuro" 2>&1)"; then
        echo "$out"
        # Diagnostika: bez mpv, a backtrace z gdb.
        echo "-- bez mpv:"; HOME="$FAKE_HOME" KURO_SMOKE=1 KURO_NO_MPV=1 "${run[@]}" "$FAKE_HOME/.local/bin/kuro" 2>&1 || true
        echo "-- log mpv:"; HOME="$FAKE_HOME" KURO_SMOKE=1 KURO_MPV_LOG=1 "${run[@]}" "$FAKE_HOME/.local/bin/kuro" 2>&1 | tail -60 || true
        for opts in gpu-hwdec-interop=no hwdec=no,gpu-hwdec-interop=no; do
            echo "-- KURO_MPV_OPTS=$opts:"
            HOME="$FAKE_HOME" KURO_SMOKE=1 KURO_MPV_OPTS="$opts" "${run[@]}" "$FAKE_HOME/.local/bin/kuro" 2>&1 | tail -5 || true
        done
        if command -v gdb >/dev/null; then
            echo "-- gdb:"; HOME="$FAKE_HOME" KURO_SMOKE=1 "${run[@]}" gdb -q -batch -ex run -ex "thread apply all bt 25" "$D/kuro-app/kuro" 2>&1 | tail -120 || true
        fi
        fail "Kuro nenaběhlo"
    fi
    echo "$out" | grep -q "kuro smoke: okno ok, mpv ok" && ok "okno i mpv" || { echo "$out"; fail "kouřový test"; }
fi

echo "== znovu (aktualizace přes skript)"
HOME="$FAKE_HOME" XDG_DATA_HOME="" bash "$HERE/linux.sh" --zip "$ZIP" </dev/null >/dev/null
[ -x "$D/kuro-app/kuro" ] && ok "přeinstalováno" || fail "přeinstalace"

echo "== odinstalace"
mkdir -p "$D/Kuro" && echo x > "$D/Kuro/kuro.db"
HOME="$FAKE_HOME" XDG_DATA_HOME="" bash "$HERE/linux.sh" --uninstall </dev/null
[ ! -e "$D/kuro-app" ] && [ ! -e "$FAKE_HOME/.local/bin/kuro" ] && [ ! -e "$D/applications/kuro.desktop" ] \
    && ok "program pryč" || fail "něco zůstalo"
[ -f "$D/Kuro/kuro.db" ] && ok "data uživatele bez potvrzení zůstala" || fail "data smazána bez ptaní"

echo "Vše v pořádku."
