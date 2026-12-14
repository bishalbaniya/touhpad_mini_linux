# Barepad

A Linux touchpad server for a separately developed Android client. A paired phone sends snapshots of up to five fingers over local TLS. The daemon creates one kernel input device for the active connection. The native backend lets libinput and the desktop handle gestures. The mouse backend implements movement, tapping, dragging and two-axis scrolling.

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

## Install and uninstall

After the GUI release build, install the three binaries, service, desktop entry and documentation under /usr/local. Installation neither enables the daemon nor changes input permissions.

```sh
sudo ./install.sh
systemctl --user daemon-reload
barepadctl enable
barepadctl start
barepadctl status
```

Remove the installed files with the following. User configuration, identities and trust remain private in XDG storage. Remove an optional rule separately only if you installed it.

```sh
systemctl --user disable --now barepadd.service
sudo ./uninstall.sh
systemctl --user daemon-reload
```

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
