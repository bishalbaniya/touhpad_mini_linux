# Local distribution builds

Build on each target distribution with the development prerequisites in the root README. Use the locked Cargo dependency set. These definitions expect network access to crates.io at build time or a populated cache. They do not enable the service, run the daemon or grant privileges on installation.

- Debian or Ubuntu with dpkg-dev installed, run `./packaging/deb/build.sh` from the source tree. Build on the oldest target release with suitable dependencies.
- RPM with rpmbuild installed, put barepad-0.1.0.tar.gz in the RPM source directory and run `rpmbuild -ba packaging/rpm/barepad.spec`. The spec targets Fedora package names. Other distributions may require adjusted dependency names.
- Arch with base-devel, put the source archive next to PKGBUILD and run `makepkg -s` there as an unprivileged user. The recipe assumes a locally created archive. Pin its SHA-256 before redistribution.

Create the local tarball from the workspace root, explicitly excluding build output and VCS metadata.

```sh
tar --transform='s,^,barepad-0.1.0/,' -czf /tmp/barepad-0.1.0.tar.gz \
  Cargo.toml Cargo.lock src examples tests scripts docs protocol packaging \
  README.md LICENSE install.sh uninstall.sh
```

To stage a source install, run `DESTDIR="$(mktemp -d)" PREFIX=/usr ./install.sh` after a release build. The optional udev rule is shipped under share/doc/barepad. Follow the host checks before activating it.
