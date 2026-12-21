#!/usr/bin/env bash
# Sestaví usbmuxd s opravou pro iPhone připojený do WSL přes usbipd.
#
# Ubuntu má usbmuxd 1.1.1, se kterým se přes usbipd velké přenosy
# (instalace aplikace) zaseknou: "message was too large (65536 bytes,
# max = 65535)". Opravu obsahuje zatím nesloučený pull request
# libimobiledevice/usbmuxd#292 (commit 4afca633), ověřený i s iOS 27.
#
# Všechno se staví do ~/src/usbmuxd-pr292 (nic se neinstaluje do systému).
# Ubuntu 24.04 má moc starý libplist, proto se staví i libplist,
# libimobiledevice-glue a libusb – staticky.
#
# Spuštění (pak viz README):
#   bash scripts/build-usbmuxd.sh
set -euo pipefail
B=$HOME/src/usbmuxd-pr292; P=$B/prefix
mkdir -p "$B"; cd "$B"
export PKG_CONFIG_PATH=$P/lib/pkgconfig CFLAGS="-O2"
[ -d libplist ] || git clone -q --depth 1 https://github.com/libimobiledevice/libplist.git
[ -d glue ] || git clone -q --depth 1 https://github.com/libimobiledevice/libimobiledevice-glue.git glue
[ -d libusb ] || git clone -q --depth 1 -b v1.0.29 https://github.com/libusb/libusb.git
[ -d usbmuxd ] || { git clone -q https://github.com/hamagharbi/usbmuxd.git \
    && git -C usbmuxd -c advice.detachedHead=false checkout -q 4afca633b8460416e39dab3fc0e8ae10123cfec6; }
b() {
    cd "$B/$1"; shift
    local log="../$(basename "$PWD").log"
    echo "### $(basename "$PWD")"
    { ./autogen.sh --prefix="$P" --disable-shared --enable-static "$@" && make -j"$(nproc)" && make install; } \
        > "$log" 2>&1 || { tail -30 "$log"; exit 1; }
}
b libplist --without-cython --without-tests
b glue
b libusb --disable-udev
b usbmuxd --without-preflight --without-systemd --with-udevrulesdir="$P/udev"
"$P/sbin/usbmuxd" --version
echo "Hotovo: $P/sbin/usbmuxd"
