#!/bin/bash
# Run as normal user on a development machine with Cargo and network access.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\([^"]*\)"$/\1/p' Cargo.toml)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+-(beta|rc)\.[0-9]+$ ]]
root=$PWD
out=${1:-"$root/rpm-sources"}
mkdir -p "$out"
out=$(realpath "$out")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
name="zypper-gui-$version"
mkdir -p "$work/$name"
# Explicit manifest: never include target, credentials, or the output directory.
cp -a Cargo.toml build.rs README.md LICENSE BETA-TESTING.md assets src ui tests packaging "$work/$name/"
if [[ -f Cargo.lock ]]; then cp Cargo.lock "$work/$name/"; fi
cd "$work/$name"
if [[ ! -f Cargo.lock ]]; then cargo generate-lockfile; fi
mkdir -p .cargo
cargo vendor --locked vendor > .cargo/config.toml
# Cargo's emitted source replacement config uses the relative vendor directory.
cargo metadata --offline --locked --format-version 1 >/dev/null
find . -type d -name __pycache__ -prune -exec rm -rf -- {} +
tar -czf "$out/$name-vendor.tar.gz" vendor .cargo/config.toml
cd "$work"
tar --exclude="$name/vendor" --exclude="$name/.cargo" -czf "$out/$name.tar.gz" "$name"
cp "$root/packaging/zypper-gui.spec" "$out/"
cp "$name/Cargo.lock" "$out/"
printf 'Sources created in %s\n' "$out"
