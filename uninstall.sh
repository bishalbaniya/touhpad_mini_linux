#!/bin/sh
set -eu
[ "$#" -le 1 ] || exit 2
case "${1:-}" in
    --system) if [ "$(id -u)" != 0 ]; then exec sudo env PREFIX="${PREFIX:-/usr/local}" "$0" --system; fi ;;
    '') ;;
    *) echo "Usage: ./uninstall.sh [--system]" >&2; exit 2 ;;
esac
user_install=false
if [ -n "${DESTDIR:-}" ] || [ "$(id -u)" = 0 ]; then
    prefix=${PREFIX:-/usr/local}
    case "$prefix" in /usr|/usr/local) ;; *) exit 1 ;; esac
    root=${DESTDIR:-}$prefix
    bin=$root/bin
    share=$root/share
    units=$root/lib/systemd/user
else
    user_install=true
    bin=$HOME/.local/bin
    share=${XDG_DATA_HOME:-$HOME/.local/share}
    units=${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user
    if [ -f "$units/barepadd.service" ] && systemctl --user show-environment >/dev/null 2>&1; then
        systemctl --user disable --now barepadd.service
    fi
fi
rm -f "$units/barepadd.service" "$share/applications/org.barepad.Barepad.desktop"
for name in barepadd barepadctl barepad; do rm -f "$bin/$name"; done
for name in LICENSE README.md 70-barepad.rules; do rm -f "$share/doc/barepad/$name"; done
rmdir "$share/doc/barepad" 2>/dev/null || true
if "$user_install"; then systemctl --user daemon-reload || true; fi
