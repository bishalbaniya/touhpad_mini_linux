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
export DESTDIR="$t/stage" PREFIX=/usr
./install.sh
grep -Fx 'ExecStart="/usr/bin/barepadd"' "$DESTDIR/usr/lib/systemd/user/barepadd.service"
./uninstall.sh
test -z "$(find "$DESTDIR" -type f -print)"
echo 'Installer tests passed'
