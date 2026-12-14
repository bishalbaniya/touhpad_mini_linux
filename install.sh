#!/bin/sh
set -eu
cd "$(dirname "$0")"

usage() {
    cat <<'HELP'
Usage: ./install.sh [--check | --enable | --system | --prebuilt]
  No flags  Install dependencies, build and install for the current user.
            Missing system packages require sudo.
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

# Check capabilities first so an already provisioned machine needs no sudo.
missing_native() {
    for tool in cc c++ cmake make pkg-config install loginctl systemctl pgrep udevadm; do
        command -v "$tool" >/dev/null 2>&1 || printf ' %s' "$tool"
    done
    pkg-config --exists gtk4 2>/dev/null || printf ' gtk4-dev'
    if ! pkg-config --exists libinput 2>/dev/null &&
       ! /sbin/ldconfig -p 2>/dev/null | grep -q 'libinput\.so'; then
        printf ' libinput'
    fi
    if ! rust_ready && ! command -v curl >/dev/null; then printf ' curl'; fi
}

rust_ready() {
    # gtk4 0.11 and the glib bindings in Cargo.lock require Rust 1.92.
    version=$(rustc --version 2>/dev/null) || return 1
    printf '%s\n' "$version" | awk -F '[ .]' '$2 > 1 || ($2 == 1 && $3 >= 92) { ok=1 } END { exit !ok }' &&
        cargo --version >/dev/null 2>&1
}

native_packages() {
    echo "Installing Barepad build and desktop dependencies with sudo."
    command -v sudo >/dev/null || fail "Install sudo or ask your administrator to install:$missing"
    # Keep package manager prompts and signature verification enabled.
    if command -v pacman >/dev/null; then
        sudo pacman -S --needed gcc make cmake pkgconf gtk4 procps-ng libinput systemd curl ca-certificates
    elif command -v apt-get >/dev/null; then
        sudo apt-get update
        sudo apt-get install build-essential cmake pkg-config libgtk-4-dev procps libinput10 systemd udev curl ca-certificates
    elif command -v dnf >/dev/null; then
        sudo dnf install gcc gcc-c++ make cmake pkgconf-pkg-config gtk4-devel procps-ng libinput systemd systemd-udev curl ca-certificates
    elif command -v zypper >/dev/null; then
        sudo zypper install gcc gcc-c++ make cmake pkg-config gtk4-devel procps libinput10 systemd udev curl ca-certificates
    else
        fail "Unrecognized package manager. Install these requirements and rerun:$missing"
    fi
}

prepare_build() {
    # Reuse an installed rustup even when its bin directory is outside PATH.
    if ! rust_ready && [ -x "${CARGO_HOME:-$HOME/.cargo}/bin/rustc" ]; then
        PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
        export PATH
    fi
    missing=$(missing_native)
    if [ "$action" = --check ]; then
        rust_ready || missing="$missing Rust>=1.92 Cargo"
        [ -z "$missing" ] || fail "Missing requirements:$missing. Run ./install.sh to install them."
    fi
    if [ -n "$missing" ]; then
        echo "Missing requirements:$missing"
        native_packages
        missing=$(missing_native)
        [ -z "$missing" ] || fail "Still missing after package installation:$missing"
    fi
    if ! rust_ready; then
        echo "Installing stable Rust for this build using rustup."
        if ! command -v rustup >/dev/null; then
            # Bootstrap as the desktop user. Leave shell profiles and default toolchains alone.
            setup=$(mktemp -d)
            trap 'rm -rf "$setup"' EXIT
            curl --proto '=https' --proto-redir '=https' --tlsv1.2 -fsSL https://sh.rustup.rs -o "$setup/rustup.sh"
            sh "$setup/rustup.sh" -y --no-modify-path --profile minimal --default-toolchain none
            rm -rf "$setup"
            trap - EXIT
            PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
            export PATH
        fi
        rustup toolchain install stable --profile minimal
        export RUSTUP_TOOLCHAIN=stable
        PATH="$(dirname "$(rustup which --toolchain stable rustc)"):$PATH"
        export PATH
        rust_ready || fail "The GTK build requires Rust 1.92 or newer and Cargo."
    fi
    echo "Found $(rustc --version) and GTK $(pkg-config --modversion gtk4)."
}
offer_uinput() {
    [ -w /dev/uinput ] && return 0
    [ -t 0 ] && command -v sudo >/dev/null || return 0
    echo "Barepad needs write access to /dev/uinput."
    echo "This can load uinput and grant the active local seat access."
    echo "Any program running as that user could then create virtual input devices."
    printf 'Set up uinput on this machine with sudo? [y/N] '
    read -r reply || return 0
    case "$reply" in y|Y|yes|YES) ;; *) return 0 ;; esac
    if [ ! -e /dev/uinput ]; then
        sudo modprobe uinput
        sudo udevadm settle
    fi
    [ -w /dev/uinput ] && return 0
    rule=/etc/udev/rules.d/70-barepad.rules
    if [ -e "$rule" ] || [ -L "$rule" ]; then
        cmp -s packaging/70-barepad.rules "$rule" || fail "Existing $rule differs. Leaving it untouched."
    else
        sudo install -Dm644 packaging/70-barepad.rules "$rule"
    fi
    sudo udevadm control --reload-rules
    sudo udevadm trigger --action=change --subsystem-match=misc --sysname-match=uinput
    sudo udevadm settle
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
    prepare_build
    if [ "$action" = --check ]; then
        check_runtime
        systemctl --user show-environment >/dev/null || fail "User systemd unavailable. Foreground mode is still possible."
        echo "User service manager available."
        exit 0
    fi
    echo "Building barepadd, barepadctl and barepad in release mode..."
    build_dir=${CARGO_TARGET_DIR:-target}/release
    cargo build --locked --release --features gui --bins --target-dir "${CARGO_TARGET_DIR:-target}"
    offer_uinput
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
echo "Installed barepadd, barepadctl and barepad in $bin"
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
