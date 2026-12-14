#!/bin/sh
# Test user installation and packaging without touching the real service manager.
set -eu
cd "$(dirname "$0")/.."
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
export CARGO_HOME=${CARGO_HOME:-$HOME/.cargo} RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup}
export HOME="$t/test user" XDG_DATA_HOME="$t/data" XDG_CONFIG_HOME="$t/config"
export PATH="$t:$PATH"
unset DESTDIR PREFIX BIN_DIR
exec </dev/null
printf '#!/bin/sh\nexit 1\n' > "$t/sudo"
chmod +x "$t/sudo"
cat >"$t/systemctl" <<'MOCK'
#!/bin/sh
echo "$*" >> "$HOME/systemctl.log"
MOCK
chmod +x "$t/systemctl"
mkdir -p "$HOME/.local/bin"
touch "$HOME/.local/bin/keep"
./install.sh
test -x "$HOME/.local/bin/barepadctl"
test -x "$HOME/.local/bin/barepad"
for name in barepadd barepadctl barepad; do
    cmp "${CARGO_TARGET_DIR:-target}/release/$name" "$HOME/.local/bin/$name"
done
test -x "$HOME/.local/bin/barepadd"
unit="$XDG_CONFIG_HOME/systemd/user/barepadd.service"
entry="$XDG_DATA_HOME/applications/org.barepad.Barepad.desktop"
grep -Fx "ExecStart=\"$HOME/.local/bin/barepadd\"" "$unit"
grep -Fx "Exec=\"$HOME/.local/bin/barepad\"" "$entry"
if command -v desktop-file-validate >/dev/null; then desktop-file-validate "$entry"; fi
if command -v systemd-analyze >/dev/null; then systemd-analyze --user verify "$unit"; fi
if [ -w /dev/uinput ] && [ -w "${XDG_RUNTIME_DIR:-}" ]; then
    ./install.sh --enable
    grep -Fx -- '--user enable barepadd.service' "$HOME/systemctl.log"
    grep -Fx -- '--user restart barepadd.service' "$HOME/systemctl.log"
fi
./uninstall.sh
test -f "$HOME/.local/bin/keep"
test ! -e "$HOME/.local/bin/barepad"
test ! -e "$unit"
test ! -e "$entry"
# Simulate missing GTK headers and an old compiler without invoking real sudo,
# downloading software or changing the host toolchain.
(
    export REAL_PKG_CONFIG="$(command -v pkg-config)" REAL_RUSTC="$(command -v rustc)"
    export CARGO_HOME="$t/mock-cargo" RUSTUP_HOME="$t/mock-rustup"
    mkdir -p "$t/stable" "$CARGO_HOME/bin"
    ln -s "$REAL_RUSTC" "$t/stable/rustc"
    cat > "$t/pkg-config" <<'MOCK'
#!/bin/sh
if [ "$2" = gtk4 ] && [ ! -f "$HOME/packages" ]; then exit 1; fi
exec "$REAL_PKG_CONFIG" "$@"
MOCK
    cat > "$t/sudo" <<'MOCK'
#!/bin/sh
echo "$*" >> "$HOME/packages"
MOCK
    cat > "$t/rustc" <<'MOCK'
#!/bin/sh
echo "rustc 1.85.0"
MOCK
    cat > "$t/rustup" <<'MOCK'
#!/bin/sh
case "$1" in
    toolchain) echo "$*" > "$HOME/toolchain" ;;
    which) echo "$HOME/../stable/rustc" ;;
    *) exit 1 ;;
esac
MOCK
    cat > "$t/cargo" <<'MOCK'
#!/bin/sh
if [ "$1" = --version ]; then exit 0; fi
test "$RUSTUP_TOOLCHAIN" = stable || exit 1
echo "$*" > "$HOME/cargo-build"
MOCK
    # Use the pacman branch on every test host.
    printf '#!/bin/sh\nexit 1\n' > "$t/pacman"
    chmod +x "$t/pkg-config" "$t/sudo" "$t/rustc" "$t/rustup" "$t/cargo" "$t/pacman"
    if ./install.sh --check; then exit 1; fi
    test ! -e "$HOME/packages"
    test ! -e "$HOME/toolchain"
    ./install.sh
    grep -q 'pacman .*gtk4' "$HOME/packages"
    grep -q 'toolchain install stable' "$HOME/toolchain"
    grep -q 'build --locked --release --features gui --bins' "$HOME/cargo-build"
    ./uninstall.sh
)
export DESTDIR="$t/stage" PREFIX=/usr
./install.sh
grep -Fx 'ExecStart="/usr/bin/barepadd"' "$DESTDIR/usr/lib/systemd/user/barepadd.service"
./uninstall.sh
test -z "$(find "$DESTDIR" -type f -print)"
echo 'Installer tests passed'
