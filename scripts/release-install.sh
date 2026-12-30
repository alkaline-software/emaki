#!/bin/zsh
# Put the release in dist/ into /Applications, beside the old copy and by a
# rename, since the old one may be running.
#
# While it runs its files are kept, out of Spotlight's and Launchpad's
# sight, and deleted at the next install. With them gone the system no
# longer knows the running copy and refuses every question about its
# windows: Mado could not move Sekai's, and took it for a permission of its
# own withdrawn (v0.2.0, December 30, 2026).
#
#   scripts/release-install.sh 0.1.6
set -euo pipefail
cd "$(dirname "$0")/.."
v="${1:?version, e.g. 0.1.6}"
fail() { print -u2 "release-install: $1"; exit 1; }
name=Emaki
app="/Applications/$name.app"
kept="$HOME/Library/Caches/$name-replaced.noindex"
img=$(print -l dist/*-mac-$([[ $(uname -m) == arm64 ]] && print arm64 || print x64).dmg(N))
[[ -f "$img" ]] || fail "dist/ has no image for this Mac (docs/release.md, step 5)"
# ps, not pgrep, which leaves out its own ancestors: an agent's session may
# run in the app. A command begins with the path: one that only names it (a
# shell's, a search's) is no copy running.
running() { local all; all=$(ps -axo command=); [[ $'\n'"$all" == *$'\n'"$1/Contents/MacOS/"* ]]; }

vol=$(mktemp -d)
hdiutil attach -nobrowse -readonly -quiet -mountpoint "$vol" "$img"
rm -rf "$app.new"
ditto "$vol/$name.app" "$app.new"
hdiutil detach -quiet "$vol"
[[ "$(defaults read "$app.new/Contents/Info" CFBundleShortVersionString)" == "$v" ]] || { rm -rf "$app.new"; fail "the image holds another version than $v"; }
spctl -a "$app.new" 2> /dev/null || { rm -rf "$app.new"; fail "the image's $name.app is not notarized"; }

if [[ -d "$app" ]]; then
  # A running copy may be from before the last install as well: what is kept
  # goes only once none runs.
  running "$app" || rm -rf "$kept"
  mkdir -p "$kept"
  mv "$app" "$kept/$(date +%Y%m%d%H%M%S).app"
fi
mv "$app.new" "$app"
if running "$app"; then
  print "release-install: $name $v is installed; the copy that is running is the old one until it is quit and opened again"
else
  rm -rf "$kept"
  print "release-install: $name $v is installed"
fi
