#!/usr/bin/env bash
# Sestaví Kuro a nainstaluje ho na připojený iPhone (místo `xtool dev`).
#
# MPVKit dodává knihovny jako statické archivy zabalené do .framework.
# Ty jsou už uvnitř binárky Kuro, ale xtool je navíc kopíruje do
# Kuro.app/Frameworks a při podepisování na nich spadne
# (apple-codesign: "index out of bounds"). Proto: build → smazat
# Frameworks → `xtool install` (ten aplikaci podepíše sám).
#
#   bash scripts/install.sh            # debug, rychlejší překlad
#   bash scripts/install.sh release    # menší a rychlejší aplikace
set -euo pipefail

IOS_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "$IOS_DIR"
CONFIG="${1:-debug}"

xtool dev build -c "$CONFIG"

APP="$IOS_DIR/xtool/Kuro.app"
if [[ -d "$APP/Frameworks" ]]; then
    for f in "$APP"/Frameworks/*.framework; do
        n="$(basename "$f" .framework)"
        # Jen statické archivy ("!<arch>" / fat s archivem); skutečné dylib nechat.
        if file -b "$f/$n" | grep -q "ar archive"; then rm -rf "$f"; fi
    done
    rmdir "$APP/Frameworks" 2>/dev/null || true
fi

xtool install ${KURO_UDID:+--udid "$KURO_UDID"} "$APP"
