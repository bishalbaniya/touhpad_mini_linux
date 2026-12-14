# Barepad

A Linux touchpad server for a separately developed Android client. A paired phone sends snapshots of up to five fingers over local TLS. The daemon creates one kernel input device for the active connection. The native backend lets libinput and the desktop handle gestures. The mouse backend implements movement, tapping, dragging and two-axis scrolling.

## Install on Linux

Run one command from this directory as your normal desktop user. No separate Cargo build is needed.

```sh
./install.sh
```

To install and immediately start the server with automatic startup at login, use `./install.sh --enable` instead.

The installer checks native build tools, GTK4 headers and runtime packages. If needed, it requests sudo for pacman, apt, dnf or zypper and lets the package manager show the transaction. If Rust 1.92 or newer and Cargo are unavailable, it installs stable Rust with rustup, downloading the official installer over HTTPS if necessary. These steps and uncached Cargo dependencies require internet access during installation. The build itself runs as your user.

It builds all three release binaries from Cargo.lock, installs them in ~/.local/bin, and registers the desktop launcher and systemd user unit. If uinput is inaccessible, an interactive install offers to load the kernel module and, if necessary, install a udev rule. Read the [permission implications](docs/compatibility.md) before accepting. No firewall rules change. Use `./install.sh --check` to check prerequisites without installing anything. After starting the server, verify it with `~/.local/bin/barepadctl doctor`.

Open **Barepad** in your app launcher or run `~/.local/bin/barepad`. Choose **Pair new device**. For the phone side, follow the [Android client development guide](docs/android-integration.md). If the phone app is still being built, try the simulator below.

- `./install.sh` installs for your account without enabling login startup. Start the service with `systemctl --user start barepadd.service`. Use `restart` after updating an existing installation. Stop any foreground daemon first.
- `./install.sh --enable` also enables and restarts the user service. An active phone will disconnect. Repeat to update. If uinput access is missing, follow the [permission instructions](docs/compatibility.md).
- `./uninstall.sh` disables the per-user service and removes the installed files. Configuration, identity, trusted devices, shared build dependencies and any approved system udev rule remain.
- `./install.sh --system` builds as your user and uses sudo for installation under /usr/local. Each desktop user can then run `systemctl --user daemon-reload` and `systemctl --user enable --now barepadd.service`. To remove, disable and stop the service in each account, then run `./uninstall.sh --system`. Avoid mixing user and system installs.
- Package builders can use `DESTDIR` and `PREFIX=/usr` with prebuilt binaries. Running the installer directly as root also selects system-wide, copy-only mode.

The per-user scripts use ~/.local/bin, the XDG data directory for launcher and docs, and the XDG config directory for systemd user units. Add ~/.local/bin to PATH to use the short command names. On other package managers, install the prerequisites below manually and rerun the installer. Linux with uinput, an active local logind desktop and GTK4 is required for the complete app.

## Build

Use recent stable Rust with Cargo, a C/C++ build toolchain, CMake and pkg-config. This checkout was built with Rust 1.100.1. GTK4 development headers are needed only for the window. For example, install `base-devel cmake gtk4` on Arch or `build-essential cmake pkg-config libgtk-4-dev` on Debian-family systems plus a current Rust toolchain. Runtime requires Linux uinput, udev, libinput, systemd-logind with loginctl, and pgrep from procps. The application has no cloud dependencies.

```sh
cargo build --locked --release --bin barepadd --bin barepadctl
cargo build --locked --release --features gui
cargo test --locked --all-features
cargo build --locked --examples
```

## Try without installing

From a local, unlocked graphical session check `test -w /dev/uinput`. See [host checks](docs/compatibility.md) if it fails. Run the daemon as your normal user, never root.

```sh
./target/release/barepadd
```

In another terminal run the window or CLI. Closing the window leaves the daemon running. Ctrl+C stops a foreground daemon. The start, stop, restart and login controls manage an installed systemd user unit.

```sh
export PATH="$PWD/target/release:$PATH"
barepadctl doctor
barepad
```

For a phone, choose Pair new device or run `barepadctl pair`. Scan the QR privately within two minutes. Check the full pending ID against the phone before approving. A QR can enroll one key. Opening pairing again replaces it. Never forward a QR or raw pairing string.

To try the included simulator with no phone, first build the examples, then run the following. Its default idle mode sends no finger downs.

```sh
barepadctl pair --raw | ./target/debug/examples/client --pair --addr 127.0.0.1:47600
```

In another terminal run `barepadctl status`, compare pending.id to the simulator output, then `barepadctl approve DEVICE_ID`. The client retries pending requests automatically. After approval use `./target/debug/examples/client --seconds 10` for discovery or specify an address. The simulator uses the first resolved service and one saved server pin. Select an explicit address when multiple servers are visible.

**Gesture simulations affect the real desktop.** Use a disposable session with a safe target. Add `--gesture move`, `tap`, `drag`, `scroll`, `five`, `stationary`, `cancel`, `stall` or `stress`. Stall intentionally loses its connection. Stop the simulator before touching sensitive applications.

## Management

```sh
barepadctl devices
barepadctl disconnect DEVICE_ID
barepadctl forget DEVICE_ID
barepadctl cancel-pair
barepadctl config get
barepadctl config set backend mouse
barepadctl config set natural true
barepadctl config set pointer 10.5
barepadctl config set scroll 0.4
barepadctl config set port 47600
barepadctl restart
```

The daemon writes `$XDG_CONFIG_HOME/barepad/config.toml` (default ~/.config/barepad). Editing externally requires restarting. Applying through the daemon ends the session to release input. Network changes take effect on restart. Use `bind` with the local IP of the desired network interface. Choose a stable address. If binding fails, edit the file before starting again.

| Key | Default | Accepted values |
|---|---|---|
| bind | :: | local IP, :: for system IPv6 dual-stack default or 0.0.0.0 for IPv4 |
| port | 47600 | 1024–65535 |
| backend | auto | auto, native, mouse |
| pointer | 12 | 0.1–100 relative counts/mm |
| scroll | 0.3 | 0.01–10 wheel steps/mm |
| natural | false | true or false |
| threshold_mm | 0.8 | 0.1–5 mm |
| tap_ms | 200 | 50–600 ms |
| double_ms | 280 | 50–800 ms from tap to drag touch |

Motion settings apply only to mouse mode. Enable tap-to-click and tap dragging in desktop settings for native mode. In mouse mode completed one-, two- and three-finger taps produce left, right and middle clicks. Two successive one-finger taps give a double click. Hold and move after a tap for dragging. The engine locks movement or scrolling until release and suppresses ambiguous finger changes. Pinch, rotation and desktop swipes require native support. Configure four-finger actions in the desktop. There are no keyboard macros or special five-finger commands.

## Trust and scope

Persistent server identity, approved key digests and simulator files live under `$XDG_DATA_HOME/barepad` (default ~/.local/share/barepad). The local control endpoint is `$XDG_RUNTIME_DIR/barepad/control.sock`. It accepts one JSON string array per connection, followed by a write half-close, and replies with JSON. Directories are mode 0700, credential files and socket 0600. Peer UID must match. Other processes running as you share that authority.

Discovery uses local multicast. TCP is limited to loopback and directly connected IP prefixes, which can include bridges or VPNs. Bind to the intended interface IP and restrict the firewall to your local network. Do not forward the port. One paired device can control the desktop at a time. Disconnect ends that session. Forget revokes the key. A compromised approved phone can interact with unlocked applications. Read the [lock detection limitations and verification matrix](docs/compatibility.md) before relying on the lock guard.

## Development and packaging

The workspace uses one shared Rust package with three binary targets. GTK is optional. The input engines, security and codec live under src, management and connection handling under src/bin/barepadd. The standalone client and kernel probe are Cargo examples.

- [Wire specification](protocol/specification.md), [fixtures](protocol/test-vectors/vectors.json) and [Android implementation notes](docs/android-integration.md)
- [Verification, troubleshooting and performance](docs/compatibility.md)
- [Packaging](packaging/README.md)

MIT licensed. No Android app is included.
