#!/bin/sh
set -eu
cd "$(dirname "$0")"
prefix=${PREFIX:-/usr/local}
dest=${DESTDIR:-}
case "$prefix" in /usr|/usr/local) ;; *) echo 'Use PREFIX=/usr or /usr/local' >&2; exit 1 ;; esac
for bin in barepadd barepadctl barepad; do
    install -Dm755 "${BIN_DIR:-target/release}/$bin" "$dest$prefix/bin/$bin"
done
unit=$dest$prefix/lib/systemd/user/barepadd.service
install -Dm644 packaging/barepadd.service "$unit"
sed -i "s|^ExecStart=.*|ExecStart=$prefix/bin/barepadd|" "$unit"
install -Dm644 packaging/org.barepad.Barepad.desktop "$dest$prefix/share/applications/org.barepad.Barepad.desktop"
for file in LICENSE README.md packaging/70-barepad.rules; do
    install -Dm644 "$file" "$dest$prefix/share/doc/barepad/${file##*/}"
done
