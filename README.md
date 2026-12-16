# Zypper GUI

**The power of Zypper, without the complexity of the command line.**

Zypper GUI is a graphical frontend for the openSUSE Zypper package manager, designed to make everyday package and system management simple and accessible.

Part of the [Linux Desktop Tools](https://linuxdesktoptools.rf.gd) project.

## Screenshots

### System Overview

![System Overview](https://raw.githubusercontent.com/kvitskjegg/zypper-gui/rust-slint/assets/overview.png)

### Package Management

![Package Management](https://raw.githubusercontent.com/kvitskjegg/zypper-gui/rust-slint/assets/packages.png)

### Settings and Themes

![Settings and Themes](https://raw.githubusercontent.com/kvitskjegg/zypper-gui/rust-slint/assets/settings.png)

## Download & Installation

Two versions of Zypper GUI are currently available.

| | Stable | Beta |
|---|---|---|
| Version | 1.0.0 | 2.0.0 Beta 2 |
| Technology | Bash / YAD | Rust / Slint |
| Package | `zypper-gui` | `zypper-gui-beta` |
| Status | Stable | Active development |
| Download | [Stable RPM](https://software.opensuse.org/package/zypper-gui) | [Beta RPM](https://build.opensuse.org/package/show/home:bjarte_k/zypper-gui-beta) |

If the Linux Desktop Tools repository (`home:bjarte_k`) is already configured, install your preferred version using:

**Stable version:**

```bash
sudo zypper install zypper-gui
```

**Beta version:**

```bash
sudo zypper install zypper-gui-beta
```

Both versions can be installed alongside each other.

## Zypper GUI 2.0 — The Next Generation

Zypper GUI 2.0 is a complete rewrite of the original application using Rust and the Slint UI framework.

The new version introduces a modern interface, improved responsiveness, multiple colour themes and a more integrated package management experience.

### Features

- System overview dashboard
- System updates
- Package search, installation and removal
- Local RPM installation
- System verification and dependency checking
- Repository management
- Package lock management
- Package history
- Interactive graphical package transactions
- Transaction progress and logs
- Polkit-based administrator authentication
- Konsole integration
- Multiple colour themes

### Available themes

- Midnight Black
- SUSE Green
- Plasma Purple
- Light

[View Rust/Slint source code](https://github.com/kvitskjegg/zypper-gui/tree/rust-slint) · [GitHub Releases](https://github.com/kvitskjegg/zypper-gui/releases)

### Beta notice

Version 2.0 is currently in beta and intended for testing and feedback. Interactive graphical package transactions are experimental. The privileged administrator helper has not yet undergone a formal security audit.

Traditional package operations through Konsole remain available.

## Zypper GUI 1.0 — Stable

The original lightweight Zypper GUI, written in Bash using YAD, remains available for users who prefer a simple and established package management interface.

Version 1.0 includes system updates, package management, local RPM installation, repository management, package locks and transaction history.

## Supported distributions

| Distribution | Beta architectures | Build status |
|---|---|---|
| openSUSE Tumbleweed | x86_64, i586 | Passed |
| openSUSE Slowroll | x86_64, i586 | Passed |
| openSUSE Leap 16.0 | x86_64, aarch64 | Passed |
| openSUSE Leap 16.1 | x86_64, aarch64 | Passed |

All eight build targets passed on the Open Build Service for version 2.0.0 Beta 2.

## Launching the application

Both versions are available from the desktop application menu.

Alternatively, launch them from the terminal:

Stable:

```bash
zypper-gui
```

Beta:

```bash
zypper-gui-slint
```

## Source code

| Branch | Description |
|---|---|
| [main](https://github.com/kvitskjegg/zypper-gui/tree/main) | Stable Bash/YAD version |
| [rust-slint](https://github.com/kvitskjegg/zypper-gui/tree/rust-slint) | Next-generation Rust/Slint version |

## Feedback & Contributions

Bug reports, suggestions and feedback are welcome.

[Report an issue](https://github.com/kvitskjegg/zypper-gui/issues)

## Project links

- [Linux Desktop Tools](https://linuxdesktoptools.rf.gd)
- [Open Build Service — Stable](https://build.opensuse.org/package/show/home:bjarte_k/zypper-gui)
- [Open Build Service — Beta](https://build.opensuse.org/package/show/home:bjarte_k/zypper-gui-beta)
- [GitHub Releases](https://github.com/kvitskjegg/zypper-gui/releases)

## License

GPL-3.0-or-later

Developed by Bjarte Kaldestad.
