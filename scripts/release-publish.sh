#!/bin/zsh
# The last step of a release: put what this Mac built on a GitHub Release
# and publish it. No build on GitHub is waited for. Refuses unless
# release-check.sh passed on the tag's own commit, every installer is in
# dist/, and both Mac images are notarized, stapled and newer than that
# commit. Everything goes up to
# a draft, each file is held to the checksum GitHub has for it, and only
# then is the draft made public.
#
#   scripts/release-publish.sh 0.1.6
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="/opt/homebrew/bin:$PATH"
REPO="${EMAKI_REPO:-alkaline-software/emaki}"
v="${1:?version, e.g. 0.1.6}"
fail() { print -u2 "release-publish: $1"; exit 1; }
# What the release must hold: the Mac's images built here, Windows' and
# Linux's installers built in the virtual machines, all in dist/. Each is a
# first install and the update for one kind of copy (update.rs).
need=(Emaki-mac-{arm64,x64}.dmg Emaki-windows-{arm64,x64}-setup.exe AlkalineSoftware.Emaki-$v-win-{arm64,x64}-full.nupkg releases.win-{arm64,x64}.json Emaki-linux-{arm64,x64}.{AppImage,deb})

# A release cut with no signer's Mac at hand: release.yml, run by hand on
# the tag, made the draft and signed and notarized the images on its
# runner. They are checked as Gatekeeper will, then published as they are.
if [[ ! -f dist/Emaki-mac-arm64.dmg && ! -f dist/Emaki-mac-x64.dmg ]] && gh secret list --repo "$REPO" --json name -q '.[].name' 2>/dev/null | grep -qx MACOS_CERTIFICATE_P12; then
  check=$(mktemp -d)
  gh release download "v$v" --pattern 'Emaki-mac-*.dmg' --dir $check --repo "$REPO"
  for a in arm64 x64; do
    img="$check/Emaki-mac-$a.dmg"
    [[ -f $img ]] || fail "the draft has no Emaki-mac-$a.dmg"
    spctl -a -t open --context context:primary-signature -v $img 2>&1 | grep -q "Notarized Developer ID" || fail "CI's Emaki-mac-$a.dmg is not notarized (the APPLE_* secrets, docs/release.md, Signing in CI)"
    xcrun stapler validate $img > /dev/null || fail "CI's Emaki-mac-$a.dmg has no stapled ticket"
  done
  rm -rf $check
  gh release edit "v$v" --draft=false --latest --repo "$REPO" > /dev/null
  print "release-publish: v$v is published with notarized Mac images"
  gh release view "v$v" --repo "$REPO" --json url,isDraft -q '"\(.url) draft=\(.isDraft)"'
  exit 0
fi

sha=$(git rev-parse "v$v^{commit}" 2>/dev/null) || fail "there is no tag v$v here"
[[ "$(git ls-remote origin "refs/tags/v$v^{}" | cut -f1)" == "$sha" ]] || fail "v$v on GitHub is not the commit it is here, or was not pushed"
[[ "$(cat target/release-checked 2>/dev/null)" == "$sha" ]] || fail "release-check.sh has not passed on the commit v$v points at"
running=$(gh run list --repo "$REPO" --workflow release --branch "v$v" --json status -q '[.[]|select(.status!="completed")]|length')
[[ "$running" == 0 ]] || fail "a release workflow for v$v is running and would write over this; cancel it or let it end"

for f in $need; do [[ -f dist/$f ]] || fail "dist/$f is missing (docs/release.md, step 5)"; done
for img in dist/*-mac-*.dmg; do
  spctl -a -t open --context context:primary-signature -v "$img" 2>&1 | grep -q "Notarized Developer ID" || fail "$img is not notarized"
  xcrun stapler validate "$img" > /dev/null || fail "$img has no stapled ticket"
  # Built before the tag's commit was made: an image of other code.
  (( $(stat -f %m "$img") >= $(git log -1 --format=%ct "v$v") )) || fail "$img is older than the commit v$v points at; rebuild it"
done

state=$(gh release view "v$v" --repo "$REPO" --json isDraft -q .isDraft 2>/dev/null || true)
[[ "$state" == false ]] && fail "v$v is published already"
if [[ -z "$state" ]]; then
  notes=$(mktemp); scripts/release-notes.sh "$v" > "$notes"
  gh release create "v$v" --repo "$REPO" --verify-tag --draft --title "Emaki v$v" --notes-file "$notes" > /dev/null
  rm -f "$notes"
fi
# Those and nothing else dist/ holds, such as what the signing read.
files=(dist/${^need})
gh release upload "v$v" $files --clobber --repo "$REPO"

# GitHub's own checksum of each file against the one here.
held=$(gh release view "v$v" --repo "$REPO" --json assets -q '.assets[]|"\(.name) \(.digest)"')
for f in $files; do
  print -r -- "$held" | grep -qxF "${f:t} sha256:$(shasum -a 256 "$f" | cut -d' ' -f1)" || fail "${f:t} on the release is not the one in dist/"
done
gh release edit "v$v" --draft=false --latest --repo "$REPO" > /dev/null
print "release-publish: v$v is published with notarized Mac images"
gh release view "v$v" --repo "$REPO" --json url,isDraft -q '"\(.url) draft=\(.isDraft)"'
