# Compatibility and host checks

## Evidence

| Environment or feature | Status | Evidence |
|---|---|---|
| Omarchy 4.6, kernel 7.3.6, Hyprland on Wayland, libinput 1.32 | Partially verified | Real uinput creation, 150 × 70 mm udev touchpad classification, Hyprland device listing and native auto selection. GTK 4.24 window launched under Wayland. |
| Local transport and management on that host | Verified for tested paths | mDNS discovery, manual IPv4 and IPv6, TLS enrollment and approval, persistent authentication across restart, mouse activation, disconnect, simulated lock, revocation and rejection. |
| Input events and desktop gestures | Partially verified | Automated slot and gesture tests. Raw event-node reads denied for evtest and libinput debug-events. No real gesture results claimed. |
| Arch Linux, Ubuntu, Debian, Fedora, Linux Mint, openSUSE | Untested | Omarchy is Arch-derived. No clean distribution install tested. |
| GNOME, KDE Plasma, Sway, XFCE, Cinnamon, i3, all X11 sessions | Untested | Require local graphical logind session, compatible input stack and working lock detection. |
| Remote, text-only, root or unknown session, missing logind or missing pgrep | Unsupported | No input activation. |
| Android hardware, actual Wi-Fi, real suspend and screen lock, installed service, package upgrades | Untested | Use the checks below before deployment. |

A 31-second release idle sample on this host, bound to IPv4 loopback with no GUI, showed 7,032 KiB RSS and 0.1% daemon CPU via ps. Including completed helper processes, /proc/PID/stat fields 14–17 totaled 14 ticks at 100 Hz, about 0.45% of one core. One development loopback heartbeat was 0.36 ms. These are short local samples. The 120 Hz test sends 260 synthetic frames through a Tokio duplex stream to a mock sink. It does not measure end-to-end latency, actual Wi-Fi RTT, sustained hardware rate or reconnection time.

## Input permissions

Check `ls -l /dev/uinput`, `getfacl /dev/uinput` and `barepadctl doctor`. If the node is missing, check the kernel configuration and try `sudo modprobe uinput`. If the active local user can already write uinput, leave the rules alone.

The optional rule grants the **active local seat** permission to open uinput. This is powerful. Any process with that permission can create arbitrary virtual devices, including keyboards. Apply it only on a trusted single-user workstation after reviewing existing ACL policy. It does not grant access to physical event nodes. Never chmod uinput 0666, add the daemon to a broad input group or run it as root.

```sh
sudo install -m644 packaging/70-barepad.rules /etc/udev/rules.d/70-barepad.rules
sudo udevadm control --reload-rules
sudo udevadm trigger --action=change --subsystem-match=misc --sysname-match=uinput
getfacl /dev/uinput
```

If necessary log out and back in. To undo an installed rule, stop Barepad, remove only that rule and reload udev rules, then reboot to clear stale access. A distribution's existing rules may also grant access.

## Classification and events

Run `cargo run --locked --example probe` as your normal user. It prints the temporary event node and keeps it alive for 20 seconds with no finger input. In another terminal substitute the node it printed. Verify the device name each time because event numbers are reused. Use administrative permission only for the diagnostic readers if needed.

```sh
node=/dev/input/eventNN
cat /sys/class/input/${node##*/}/device/name
udevadm info --query=property --name="$node" | grep ID_INPUT
sudo libinput list-devices | grep -A20 'Barepad Touchpad'
sudo evtest "$node"
sudo libinput debug-events --device "$node"
```

Expect ID_INPUT_TOUCHPAD=1, width 150 mm, height 70 mm, pointer capability and five slots numbered 0–4. On Hyprland also check `hyprctl devices`. The probe is static. For live checks pair the simulator, set backend native and run `target/debug/examples/client --gesture five --seconds 30` in a disposable desktop session. Find the new event node under /sys/class/input/event*/device/name and repeat the readers. Expect tracking IDs to stay stable, movement under ABS_MT_POSITION_X/Y, release with tracking ID −1 and synchronized SYN_REPORT boundaries. Run move, scroll, stationary, stall and cancel separately. Confirm the device disappears on loss. For mouse mode repeat with drag and disconnect mid-drag, checking the button releases. These tests can control the current desktop.

Auto mode checks udev's touchpad tag after device creation. It cannot determine whether a compositor has enabled tapping or gestures. If configured incorrectly or ignored, inspect desktop settings and test `barepadctl config set backend mouse`. Both modes require uinput. With native input the compositor decides what a short release means, including when a session ends. Disable tap-to-click if this causes unwanted actions. No separate native click stream is emitted.

## Desktop guard

The daemon checks `loginctl show-session auto -p User -p Active -p Remote -p Type -p LockedHint` before activation and monitors it while connected. It requires the daemon UID, Active=yes, Remote=no, Type=x11 or wayland and LockedHint=no. It also checks for same-user hyprlock, swaylock, i3lock and xsecurelock processes. Missing or timed-out checks deny access. The idle display status can lag by ten seconds. Pairing and activation wake the monitor. Active polls sleep 100 ms between checks with a 350 ms check timeout. Polling introduces a window around lock transitions. The guard cannot reliably detect lockers that never update logind and have an unrecognized process name. Multiple graphical seats for a single UID are outside the tested model.

Before trusting any locker, connect an idle client and verify that locking, switching virtual terminals and suspending each terminate the old session. On resume check the logs and ensure a fresh connection is required. If locking is invisible to logind and process checks, **stop the service before locking** or integrate `systemctl --user stop barepadd` into the lock hook. Test a real lock separately from the simulated lock in the smoke script.

## Reproduction and diagnostics

- Run `cargo test --locked --all-features` and `cargo clippy --locked --all-features --all-targets -- -D warnings`. For the real device smoke test run `cargo build --locked --all-features --all-targets` then `scripts/smoke.sh` with Bash and jq installed. It uses temporary XDG paths, loopback port 48761, an idle simulator and a test-only loginctl wrapper to simulate a locked session. Set PORT to override. No real screen locking occurs.
- For failed discovery check the local network, client isolation, multicast UDP 5353 and TCP 47600. Try manual IPv4. The default IPv6 wildcard also accepts IPv4 on Linux when bindv6only is zero. On IPv6-only wildcard systems choose an explicit IPv4 bind if needed. Changes to a bound IP require restarting. Directly connected subnets only.
- Check `journalctl --user -u barepadd.service -b` for connection and activation failures. Run `barepadctl doctor` for the certificate fingerprint, session, addresses, active backend, RTT and device permissions. Diagnostics contain LAN addresses and device IDs. Review before sharing.
- If systemd cannot find a newly installed unit run `systemctl --user daemon-reload`. In a foreground-only setup systemd buttons are unavailable. A GTK launch against an isolated runtime directory was smoke-tested without a user bus. Interactive service controls and QR scanning on a phone were not exercised.
- Losing identity.json changes the server pin. Re-enroll explicitly on the phone. To remove a trusted phone use `barepadctl forget DEVICE_ID`. Protect the whole data directory, including backups.
