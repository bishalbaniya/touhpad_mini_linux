#!/bin/sh
set -eu
prefix=${PREFIX:-/usr/local}
case "$prefix" in /usr|/usr/local) ;; *) exit 1 ;; esac
root=${DESTDIR:-}$prefix
rm -f "$root/lib/systemd/user/barepadd.service" "$root/share/applications/org.barepad.Barepad.desktop"
for bin in barepadd barepadctl barepad; do rm -f "$root/bin/$bin"; done
for name in LICENSE README.md 70-barepad.rules; do rm -f "$root/share/doc/barepad/$name"; done
rmdir "$root/share/doc/barepad" 2>/dev/null || true
