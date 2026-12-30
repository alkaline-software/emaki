#!/usr/bin/env bash
# Emaki's four Linux packages, built from a tag in VMPal's Ubuntu machine
# on this Mac, after the core's tests have passed there (docs/release.md).
#
#   scripts/release-linux.sh X.Y.Z            tests, both chips, dist/Emaki-linux-*
#   scripts/release-linux.sh X.Y.Z --clean    the same, and what was compiled deleted there after
#
# EMAKI_LINUX_VM names another machine. The work is release-linux-vm.sh's, in
# ~/build of that machine. The machine must be running.
set -euo pipefail

VERSION=${1:?usage: release-linux.sh X.Y.Z [--clean]}
VM=${EMAKI_LINUX_VM:-Ubuntu 26}
VMPAL='/Applications/VMPal.app/Contents/Helpers/VMPalMachine.app/Contents/MacOS/VMPalMachine'
cd "$(dirname "$0")/.."

vm() { "$VMPAL" --cli "$@"; }
build() { vm exec "$VM" --admin --timeout 6h -- /bin/bash "$THERE/release-linux-vm.sh" "$@"; }

THERE=$(vm exec "$VM" -- /bin/sh -c 'mkdir -p "$HOME/build" && cd "$HOME/build" && pwd')
SRC=$(mktemp -d)
trap 'rm -rf "$SRC"' EXIT
git archive --format=tar.gz -o "$SRC/emaki.tar.gz" "v$VERSION"

vm cp scripts/release-linux-vm.sh "$VM:$THERE/release-linux-vm.sh"
vm cp "$SRC/emaki.tar.gz" "$VM:$THERE/emaki.tar.gz"

build source "$THERE/emaki.tar.gz"
build roots
build test
mkdir -p dist
for arch in arm64 x64; do
  build build "$arch"
  build package "$arch"
  for kind in AppImage deb; do
    vm cp "$VM:$THERE/work/out/Emaki-linux-$arch.$kind" "dist/Emaki-linux-$arch.$kind"
  done
done
[ "${2:-}" = --clean ] && build clean
ls -l dist/Emaki-linux-*
