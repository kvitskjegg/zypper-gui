#!/bin/sh
set -eu
cd "$(dirname "$0")"
base="${XDG_DATA_HOME:-$HOME/.local/share}"
mkdir -p "$HOME/.local/bin" "$base/applications" "$base/icons/hicolor/scalable/apps"
install -m755 target/release/zypper-gui-slint "$HOME/.local/bin/zypper-gui-slint"
install -m644 assets/zypper-gui.svg "$base/icons/hicolor/scalable/apps/io.github.bjarte_k.zypper_gui.svg"
# Absolute executable path; escape desktop Exec quoting characters.
python3 - "$HOME/.local/bin/zypper-gui-slint" "$base/applications/io.github.bjarte_k.zypper_gui.desktop" <<'PY'
import sys
from pathlib import Path
exe = sys.argv[1].replace('\\','\\\\').replace('"','\\"').replace('`','\\`').replace('$','\\$').replace('%','%%')
Path(sys.argv[2]).write_text(Path('packaging/io.github.bjarte_k.zypper_gui.desktop').read_text().replace('Exec=zypper-gui-slint', 'Exec="'+exe+'"'))
PY
