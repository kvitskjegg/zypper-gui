#!/bin/sh
set -eu
cd "$(dirname "$0")"
# Explicit administrator installation; no policy or sudoers changes.
sudo install -d -o root -g root -m 0755 /usr/local/libexec
sudo install -o root -g root -m 0755 packaging/zypper-gui-admin-session /usr/local/libexec/zypper-gui-admin-session
