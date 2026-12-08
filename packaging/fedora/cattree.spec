%global debug_package %{nil}
Name:           cattree
Version:        2026.12.0
Release:        1%{?dist}
Summary:        Controller-first homescreen and Gamescope session for Kyty
License:        GPL-3.0-or-later AND Bitstream-Vera
Source0:        %{name}-%{version}.tar.gz
ExclusiveArch:  x86_64 aarch64

BuildRequires:  cargo >= 1.90
BuildRequires:  rust >= 1.90
BuildRequires:  gcc
BuildRequires:  pkgconfig(sdl3) >= 3.2
Recommends:     gamescope
Recommends:     xorg-x11-server-Xwayland
Suggests:       ffmpeg-free

%description
A Rust/SDL3 homescreen for a separately installed Kyty emulator. Provides a
Wayland login-session entry for running under standalone Gamescope.

%prep
%autosetup

%build
sh packaging/cargo.sh build

%install
sh packaging/install.sh "%{buildroot}" target/release/cattree

%check
sh packaging/cargo.sh test
sh packaging/session/check.sh

%files
%license LICENSE assets/DejaVu-LICENSE.txt
%doc README.md
%{_bindir}/cattree
%{_bindir}/cattree-session
%{_datadir}/wayland-sessions/cattree.desktop
%{_datadir}/applications/cattree.desktop
%{_datadir}/icons/hicolor/scalable/apps/cattree.svg
%doc %{_datadir}/doc/cattree/third-party

%changelog
* Tue Dec 08 2026 fonix232 <fonix232@gmail.com> - 2026.12.0-1
- Package the launcher and the standalone Gamescope session.
