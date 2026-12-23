
%global cargo_version 2.0.0-rc.3

Name:           zypper-gui-beta
Version:        2.0.0~rc.3
Release:        0
Summary:        Graphical frontend for Zypper
License:        GPL-3.0-or-later
URL:            https://github.com/kvitskjegg/zypper-gui
Source0:        zypper-gui-%{cargo_version}.tar.gz
Source1:        zypper-gui-%{cargo_version}-vendor.tar.gz

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  gcc
BuildRequires:  gcc-c++
BuildRequires:  pkgconfig
BuildRequires:  pkgconfig(fontconfig)
BuildRequires:  pkgconfig(freetype2)
BuildRequires:  pkgconfig(xkbcommon)
BuildRequires:  pkgconfig(wayland-client)
BuildRequires:  pkgconfig(xcb)
BuildRequires:  pkgconfig(gl)
BuildRequires:  desktop-file-utils
BuildRequires:  appstream-glib
BuildRequires:  hicolor-icon-theme
BuildRequires:  python3
BuildRequires:  polkit

Requires:       zypper
Requires:       rpm
Requires:       gpg2
Requires:       python3
Requires:       polkit
Requires:       konsole
Recommends:     wl-clipboard
Recommends:     flatpak

%description
Zypper GUI is a Rust and Slint graphical frontend for openSUSE
package management.

Features include:
- System updates
- Package search, installation and removal
- Local RPM installation
- Dependency checking and repair
- Repository management
- Package locks and history
- Interactive graphical package transactions
- Polkit-based administrator authentication
- Multiple colour themes

This release candidate retains Konsole as an alternative for package operations.

%prep
%setup -q -n zypper-gui-%{cargo_version}
tar -xf %{SOURCE1}

mkdir -p .cargo
cat > .cargo/config.toml <<'EOF'
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
EOF

%build
export ZYPPER_GUI_HELPER_PATH=%{_libexecdir}/zypper-gui-admin-session
cargo build --release --locked --offline

%install
install -D -m 0755 target/release/zypper-gui-slint \
    %{buildroot}%{_bindir}/zypper-gui-slint

install -D -m 0755 packaging/zypper-gui-admin-session \
    %{buildroot}%{_libexecdir}/zypper-gui-admin-session

install -D -m 0644 packaging/io.github.bjarte_k.zypper_gui.desktop \
    %{buildroot}%{_datadir}/applications/io.github.bjarte_k.zypper_gui.desktop

install -D -m 0644 assets/zypper-gui.svg \
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/io.github.bjarte_k.zypper_gui.svg

install -D -m 0644 packaging/io.github.bjarte_k.zypper_gui.metainfo.xml \
    %{buildroot}%{_datadir}/metainfo/io.github.bjarte_k.zypper_gui.metainfo.xml

install -D -m 0644 packaging/io.github.bjarte_k.zypper_gui.policy \
    %{buildroot}%{_datadir}/polkit-1/actions/io.github.bjarte_k.zypper_gui.policy

sed -i 's/^Name=.*/Name=Zypper GUI 2.0 RC3/' \
    %{buildroot}%{_datadir}/applications/io.github.bjarte_k.zypper_gui.desktop

%check
desktop-file-validate \
    %{buildroot}%{_datadir}/applications/io.github.bjarte_k.zypper_gui.desktop

appstream-util validate-relax --nonet \
    %{buildroot}%{_datadir}/metainfo/io.github.bjarte_k.zypper_gui.metainfo.xml

python3 -m unittest discover -s tests -v

export ZYPPER_GUI_HELPER_PATH=%{_libexecdir}/zypper-gui-admin-session
cargo test --locked --offline

%files
%license LICENSE
%doc README.md BETA-TESTING.md
%{_bindir}/zypper-gui-slint
%{_libexecdir}/zypper-gui-admin-session
%{_datadir}/applications/io.github.bjarte_k.zypper_gui.desktop
%{_datadir}/icons/hicolor/scalable/apps/io.github.bjarte_k.zypper_gui.svg
%{_datadir}/metainfo/io.github.bjarte_k.zypper_gui.metainfo.xml
%{_datadir}/polkit-1/actions/io.github.bjarte_k.zypper_gui.policy

%changelog
