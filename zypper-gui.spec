Name:           zypper-gui
Version:        1.0.0
Release:        0
Summary:        Lightweight graphical frontend for Zypper
License:        GPL-3.0-or-later
Group:          System/Packages
Source0:        zypper-gui
Source1:        zypper-gui.svg
Source2:        zypper-gui.desktop
Source3:        README.md
Source4:        LICENSE
BuildArch:      noarch

BuildRequires:  desktop-file-utils
BuildRequires:  hicolor-icon-theme
Requires:       hicolor-icon-theme
Requires:       bash
Requires:       yad
Requires:       zypper
Requires:       polkit
Requires:       util-linux
Requires:       coreutils
Requires:       gawk
Requires:       sed
Requires:       diffutils
Recommends:     konsole
Suggests:       myrlyn

%description
Zypper GUI is a lightweight graphical frontend for the
Zypper package manager, written in Bash using YAD.

Features include:
* System updates
* Package search, installation and removal
* Local RPM installation
* Repository management
* Package lock management
* Package verification
* Available updates
* Transaction logs
* Myrlyn integration

%prep

%build

%install
install -Dm755 %{SOURCE0} %{buildroot}%{_bindir}/zypper-gui
install -Dm644 %{SOURCE1} %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/zypper-gui.svg
install -Dm644 %{SOURCE2} %{buildroot}%{_datadir}/applications/zypper-gui.desktop
install -Dm644 %{SOURCE3} %{buildroot}%{_docdir}/%{name}/README.md
install -Dm644 %{SOURCE4} %{buildroot}%{_licensedir}/%{name}/LICENSE

%check
bash -n %{SOURCE0}
desktop-file-validate %{SOURCE2}

%files
%{_bindir}/zypper-gui
%{_datadir}/applications/zypper-gui.desktop
%{_datadir}/icons/hicolor/scalable/apps/zypper-gui.svg
%dir %{_docdir}/%{name}
%doc %{_docdir}/%{name}/README.md
%dir %{_licensedir}/%{name}
%license %{_licensedir}/%{name}/LICENSE

%changelog
