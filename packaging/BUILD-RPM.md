# RPM packaging — 2.0.0 RC1

This RC1 spec still requires local and OBS build verification. Use an openSUSE development VM. The spec uses the separate zypper-gui-beta package name so the existing stable zypper-gui package is not replaced. Test coexistence and the Beta 3 to RC1 update before publishing. The app executable remains zypper-gui-slint; the helper is installed under /usr/libexec and its path is compiled in with ZYPPER_GUI_HELPER_PATH. The old manual installation uses /usr/local/libexec and should not be mixed with the RPM. No authentication retention is granted by the new PolicyKit action; it requires active administrator authentication. Validate its path and policy on every target distribution.

Run as normal user:

    ./packaging/prepare-rpm.sh

This creates a source archive, vendor archive, Cargo.lock and spec under rpm-sources. The first run resolves dependencies if no Cargo.lock is present; preserve the generated lockfile for reproducible future builds. Review dependency licenses and the AppStream metadata license before distribution. The vendor archive is built locally because the current environment has no Cargo toolchain. Test offline build and dependency availability on TW, Slowroll, Leap 16.0 and Leap 16.1; older Rust toolchains may not support resolved Slint dependencies. Do not run install-admin-helper.sh in the RPM build. Do not upload to the existing stable OBS package until tested; use a separate beta project/package first.
