#!/usr/bin/env bash
# A command run while one of VMPal's machines has the memory a release's
# build wants, the machine started for it and shut down after, and its own
# memory given back whatever came of the command.
#
#   scripts/release-vm.sh "Ubuntu 26" 48 scripts/release-linux.sh X.Y.Z --clean
#
# One machine at a time, and none left running: this Mac has 64 GB, the
# person uses it for their day, and a machine takes what it is given for as
# long as it runs. So their setting stays 16 GB. The machines are there for
# this work alone, so one that is running is shut down first, as its own
# Shut Down does; never while another build of ours is in it.
set -euo pipefail
name=${1:?usage: release-vm.sh <machine> <GB> <command...>}; gb=${2:?how many GB}; shift 2
[ $# -gt 0 ] || { echo "release-vm: no command to run" >&2; exit 2; }
VMPAL='/Applications/VMPal.app/Contents/Helpers/VMPalMachine.app/Contents/MacOS/VMPalMachine'
vm() { "$VMPAL" --cli "$@"; }
fail() { echo "release-vm: $1" >&2; exit 1; }

on=$(vm list --json | python3 -c 'import json, sys
d = json.load(sys.stdin)
print("\n".join(v["name"] for v in (d if isinstance(d, list) else d["vms"]) if v.get("kind") != "computer" and v["state"] not in ("stopped", "suspended")))')
while IFS= read -r one; do
  [ -z "$one" ] || { echo "release-vm: shutting $one down"; vm stop "$one" > /dev/null || fail "$one did not shut down"; }
done <<< "$on"
read -r state had < <(vm info "$name" --json | python3 -c 'import json, sys; d = json.load(sys.stdin); print(d["state"], d["memoryGB"])')
[ "$state" = stopped ] || fail "$name is $state, and takes other memory only when it is shut down"

back() {
  vm stop "$name" > /dev/null || echo "release-vm: $name did not shut down; it takes its $had GB once it does" >&2
  vm set "$name" --memory "$had" > /dev/null && echo "release-vm: $name has its $had GB again"
}
trap back EXIT
vm set "$name" --memory "$gb" > /dev/null
vm start "$name" --background --wait > /dev/null
echo "release-vm: $name runs with $gb GB"
"$@"
