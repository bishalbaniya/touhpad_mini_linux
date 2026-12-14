#!/bin/sh
set -eu
cd "$(dirname "$0")"

usage() {
    cat <<'HELP'
Usage: ./install.sh [--check | --enable | --system]
  No flags  Build and install for the current user, without root.
  --check   Check build tools, desktop and device access without installing.
  --enable  Install for the current user, start now and enable at login.
  --system  Build as your user, then use sudo to install under /usr/local.
  --prebuilt  Copy an existing release build (also used by packaging).
HELP
}
fail() { echo "Barepad: $*" >&2; exit 1; }
[ "$#" -le 1 ] || { usage; exit 2; }
action=${1:-install}
case "$action" in
    -h|--help) usage; exit 0 ;;
    install|--check|--enable|--system|--prebuilt) ;;
    *) usage; exit 2 ;;
esac
[ "$(uname -s)" = Linux ] || fail "Linux with uinput is required."
dest=${DESTDIR:-}
prefix=${PREFIX:-/usr/local}
system=false
prebuilt=false
if [ -n "$dest" ] || [ "$(id -u)" = 0 ]; then
    case "$action" in --enable|--check) fail "Run this option as your desktop user without DESTDIR." ;; esac
    system=true
    prebuilt=true
elif [ "$action" = --system ]; then
    system=true
elif [ "$action" = --prebuilt ]; then
    prebuilt=true
fi
if "$system"; then
    case "$prefix" in /usr|/usr/local) ;; *) fail "Use PREFIX=/usr or /usr/local." ;; esac
    bin=$dest$prefix/bin
    share=$dest$prefix/share
    units=$dest$prefix/lib/systemd/user
    execdir=$prefix/bin
else
    bin=$HOME/.local/bin
    share=${XDG_DATA_HOME:-$HOME/.local/share}
    units=${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user
    execdir=$bin
fi

check_tools() {
    missing=
    for tool in cargo rustc cc c++ cmake make pkg-config install; do
        command -v "$tool" >/dev/null 2>&1 || missing="$missing $tool"
    done
    pkg-config --exists gtk4 2>/dev/null || missing="$missing gtk4-dev"
    if [ -n "$missing" ]; then
        echo "Missing build requirements:$missing" >&2
        echo "Install current stable Rust and development packages for your distribution." >&2
        if command -v pacman >/dev/null; then
            echo "sudo pacman -S --needed base-devel cmake pkgconf gtk4 procps-ng libinput" >&2
        elif command -v apt-get >/dev/null; then
            echo "sudo apt-get install build-essential cmake pkg-config libgtk-4-dev procps libinput10" >&2
        elif command -v dnf >/dev/null; then
            echo "sudo dnf install gcc gcc-c++ make cmake pkgconf-pkg-config gtk4-devel procps-ng libinput" >&2
        elif command -v zypper >/dev/null; then
            echo "sudo zypper install gcc gcc-c++ make cmake pkg-config gtk4-devel procps libinput10" >&2
        fi
        exit 1
    fi
    echo "Found $(rustc --version) and GTK $(pkg-config --modversion gtk4)."
}
check_runtime() {
    for tool in loginctl pgrep; do
        command -v "$tool" >/dev/null || { echo "Missing $tool. Install systemd-logind and procps." >&2; return 1; }
    done
    [ -n "${XDG_RUNTIME_DIR:-}" ] && [ -w "$XDG_RUNTIME_DIR" ] || { echo "Run from a local desktop session with XDG_RUNTIME_DIR." >&2; return 1; }
    [ -w /dev/uinput ] || { echo "No write access to /dev/uinput. See docs/compatibility.md." >&2; return 1; }
    echo "Your user can write /dev/uinput."
}
build_dir=${BIN_DIR:-${CARGO_TARGET_DIR:-target}/release}
if ! "$prebuilt"; then
    check_tools
    if [ "$action" = --check ]; then
        check_runtime
        systemctl --user show-environment >/dev/null || fail "User systemd unavailable. Foreground mode is still possible."
        echo "User service manager available."
        exit 0
    fi
    cargo build --locked --release --features gui --target-dir "${CARGO_TARGET_DIR:-target}"
    if "$system"; then
        exec sudo env PREFIX="$prefix" BIN_DIR="$build_dir" ./install.sh --prebuilt
    fi
fi
for name in barepadd barepadctl barepad; do
    [ -x "$build_dir/$name" ] || fail "Missing $build_dir/$name. Run ./install.sh as your desktop user to build first."
done
for name in barepadd barepadctl barepad; do
    install -Dm755 "$build_dir/$name" "$bin/$name"
done
unit=$units/barepadd.service
desktop=$share/applications/org.barepad.Barepad.desktop
install -Dm644 packaging/barepadd.service "$unit"
install -Dm644 packaging/org.barepad.Barepad.desktop "$desktop"
# Escape the executable path separately for the desktop and systemd parsers.
escaped=$(printf '%s' "$execdir" | sed 's/%/%%/g; s/[\\"]/\\&/g; s/[\\&|]/\\&/g')
sed -i "s|^ExecStart=.*|ExecStart=\"$escaped/barepadd\"|" "$unit"
sed -i "s|^Exec=.*|Exec=\"$escaped/barepad\"|" "$desktop"
for file in LICENSE README.md packaging/70-barepad.rules; do
    install -Dm644 "$file" "$share/doc/barepad/${file##*/}"
done
[ -z "$dest" ] || exit 0
echo "Barepad installed in $bin"
if "$system"; then
    echo "As your desktop user run systemctl --user daemon-reload and systemctl --user enable --now barepadd.service"
    exit 0
fi
if ! check_runtime; then
    echo "Installed, but remote input is unavailable until the issue above is resolved." >&2
    [ "$action" != --enable ] || exit 1
fi
if systemctl --user daemon-reload; then
    if [ "$action" = --enable ]; then
        systemctl --user enable barepadd.service
        systemctl --user restart barepadd.service
        echo "Started Barepad and enabled login startup."
    else
        echo "Run systemctl --user restart barepadd.service to start or load the new build."
    fi
else
    echo "User systemd unavailable. Run $bin/barepadd in the foreground." >&2
    [ "$action" != --enable ] || exit 1
fi
echo "Open Barepad from your app launcher or run $bin/barepad"
