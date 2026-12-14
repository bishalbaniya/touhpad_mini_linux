#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
cargo build --locked --release --features gui
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
DESTDIR="$stage" PREFIX=/usr ./install.sh
mkdir "$stage/DEBIAN"
arch=$(dpkg --print-architecture)
cat > "$stage/DEBIAN/control" <<CONTROL
Package: barepad
Version: 0.1.0
Architecture: $arch
Maintainer: Barepad contributors <barepad@localhost>
Depends: libgtk-4-1, libinput10, libc6, libgcc-s1, systemd, procps
Description: Wireless multitouch phone input server
CONTROL
dpkg-deb --root-owner-group --build "$stage" "barepad_0.1.0_$arch.deb"
