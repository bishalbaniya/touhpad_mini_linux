Name: barepad
Version: 0.1.0
Release: 1%{?dist}
Summary: Wireless touchpad server
License: MIT
Source0: %{name}-%{version}.tar.gz
BuildRequires: cargo rust gcc gcc-c++ cmake pkgconfig(gtk4)
Requires: systemd procps-ng libinput
%description
Native Linux server for a paired multitouch phone.
%prep
%autosetup
%build
cargo build --release --locked --features gui
%install
DESTDIR=%{buildroot} PREFIX=/usr ./install.sh
%files
%license LICENSE
/usr/bin/barepad
/usr/bin/barepadd
/usr/bin/barepadctl
/usr/lib/systemd/user/barepadd.service
/usr/share/applications/org.barepad.Barepad.desktop
/usr/share/doc/barepad/
