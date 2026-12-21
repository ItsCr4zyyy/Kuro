#!/usr/bin/env bash
# Přeloží Rust core (kuro-ffi) pro iOS a vygeneruje Swift vrstvu (UniFFI).
#
#   ios/scripts/build-rust.sh            # iPhone (aarch64-apple-ios)
#   ios/scripts/build-rust.sh --sim      # simulátor na Macu s Apple Silicon
#
# Potřeba: rustup s cílem aarch64-apple-ios, Swift toolchain (clang, llvm-ar)
# a iOS SDK – na Linuxu/WSL ho nainstaluje `xtool setup` (z Xcode.xip),
# na Macu stačí Xcode. Výstup:
#   ios/rust/<cíl>/libkuro_ffi.a
#   ios/Sources/KuroCore/kuro_ffi.swift
#   ios/Sources/kuro_ffiFFI/include/{kuro_ffiFFI.h, module.modulemap}
set -euo pipefail

IOS_DIR="$(cd "$(dirname "$0")/.." && pwd)"
CORE_DIR="$IOS_DIR/../core"
TARGET=aarch64-apple-ios
SDK_NAME=iPhoneOS
CLANG_TARGET=arm64-apple-ios17.0
if [[ "${1:-}" == "--sim" ]]; then
    TARGET=aarch64-apple-ios-sim
    SDK_NAME=iPhoneSimulator
    CLANG_TARGET=arm64-apple-ios17.0-simulator
fi

# Na WSL je zdroják na /mnt/d – překlad do linuxového disku je mnohem rychlejší
# a nebije se s windowsovým core/target.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/kuro-ios-target}"
export IPHONEOS_DEPLOYMENT_TARGET=17.0

if [[ "$(uname)" == "Darwin" ]]; then
    SDK="$(xcrun --sdk "$(echo "$SDK_NAME" | tr '[:upper:]' '[:lower:]')" --show-sdk-path)"
else
    # SDK z `xtool setup` (Swift SDK "darwin"); hledá se nejnovější.
    SDK="$(find "$HOME/.swiftpm" "$HOME/.local/share" "$HOME/.config" -maxdepth 12 -type d \
        -name "${SDK_NAME}*.sdk" 2>/dev/null | sort -V | tail -1 || true)"
    if [[ -z "$SDK" ]]; then
        echo "Nenašel jsem ${SDK_NAME}.sdk. Spusť nejdřív 'xtool setup' (potřebuje Xcode.xip)." >&2
        exit 1
    fi
    CLANG="$(command -v clang || true)"
    AR="$(command -v llvm-ar || true)"
    if [[ -z "$CLANG" || -z "$AR" ]]; then
        echo "Chybí clang/llvm-ar ze Swift toolchainu (swiftly). Je ~/.local/share/swiftly/bin v PATH?" >&2
        exit 1
    fi
    target_env="$(echo "$TARGET" | tr '-' '_')"
    export "CC_${target_env}=$CLANG"
    export "AR_${target_env}=$AR"
    export "CFLAGS_${target_env}=--target=$CLANG_TARGET -isysroot $SDK"
fi
export SDKROOT="$SDK"
echo "· SDK: $SDK"

cd "$CORE_DIR"
# Statická knihovna jen pro iOS (Android a desktop chtějí cdylib).
cargo rustc --release -p kuro-ffi --target "$TARGET" --crate-type staticlib
LIB="$CARGO_TARGET_DIR/$TARGET/release/libkuro_ffi.a"
mkdir -p "$IOS_DIR/rust/$TARGET"
# MPVKit (Libdovi) je taky z Rustu a má vlastní rust_eh_personality; dvě
# silné definice linker odmítne. Naši přejmenujeme a odkazy z našeho kódu
# pak vedou na tu z Libdovi (stejná funkce ze standardní knihovny Rustu).
OBJCOPY="$(command -v llvm-objcopy || true)"
if [[ -n "$OBJCOPY" ]]; then
    "$OBJCOPY" --redefine-sym _rust_eh_personality=_kuro_rust_eh_personality \
        "$LIB" "$IOS_DIR/rust/$TARGET/libkuro_ffi.a"
else
    echo "Chybí llvm-objcopy (swiftly) – s MPVKit se aplikace neslinkuje." >&2
    exit 1
fi
echo "· $(du -h "$LIB" | cut -f1) $IOS_DIR/rust/$TARGET/libkuro_ffi.a"

# Swift vrstva z metadat v knihovně (stejně jako Kotlin pro Android).
GEN="$(mktemp -d)"
trap 'rm -rf "$GEN"' EXIT
CARGO_TARGET_DIR="$CARGO_TARGET_DIR/host" \
    cargo run --release -q -p uniffi-bindgen -- generate --library "$LIB" --language swift --out-dir "$GEN" --no-format
cp "$GEN/kuro_ffi.swift" "$IOS_DIR/Sources/KuroCore/"
cp "$GEN/kuro_ffiFFI.h" "$IOS_DIR/Sources/kuro_ffiFFI/include/"
cp "$GEN/kuro_ffiFFI.modulemap" "$IOS_DIR/Sources/kuro_ffiFFI/include/module.modulemap"
echo "· Swift vrstva: Sources/KuroCore/kuro_ffi.swift"
