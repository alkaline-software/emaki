#!/bin/zsh
# Everything a tag will be held to, checked here before it is pushed: the
# version in Cargo.toml and Cargo.lock, the changelog section, a clean
# tree, the tests, the build, and a Windows type check. Each of these has
# failed a release after its tag was out (v0.1.5: a line that did not
# compile on Windows), and a tag that fails is a tag redone.
#
#   scripts/release-check.sh 0.1.6
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
v="${1:?version, e.g. 0.1.6}"
fail() { print -u2 "release-check: $1"; exit 1; }

grep -q "^version = \"$v\"$" Cargo.toml || fail "Cargo.toml does not say version = \"$v\""
scripts/release-notes.sh "$v" > /dev/null || fail "CHANGELOG.md has no section for v$v"
lines=$(scripts/release-notes.sh "$v" | grep -c '^[0-9][0-9]*\. ' || true)
(( lines >= 1 )) || fail "the v$v changelog section has no numbered item"
(( lines <= 10 )) || fail "the v$v changelog section has $lines items; ten at most"
# With the five signing secrets in the repository, CI signs and notarizes
# the Mac images (docs/release.md, Signing in CI) and nothing here is asked
# of the notary service: from a session over ssh this Mac's keychain is
# out of reach (docs/remote.md). Otherwise the notary service is asked now,
# with what release-mac.sh will use: a credential it cannot reach is found
# here, not after the tag is out.
ci_signs=1
secrets=$(gh secret list --repo alkaline-software/emaki --json name -q '.[].name' 2>/dev/null || true)
for s in MACOS_CERTIFICATE_P12 MACOS_CERTIFICATE_PASSWORD APPLE_ID APPLE_APP_PASSWORD APPLE_TEAM_ID; do
  print -r -- "$secrets" | grep -qx "$s" || ci_signs=0
done
if (( ci_signs )); then
  print "release-check: CI signs and notarizes the Mac images (the five secrets are set)"
elif [[ "$(uname)" == Darwin ]]; then
  if [[ -n "${APPLE_ID:-}" ]]; then
    notary=(--apple-id "$APPLE_ID" --password "${APPLE_APP_PASSWORD:-}" --team-id "${APPLE_TEAM_ID:-}")
  else
    notary=(--keychain-profile "${NOTARY_PROFILE:-notarytool-profile}")
  fi
  said=$(xcrun notarytool history $notary 2>&1) \
    || fail "the notary service cannot be reached with the saved credential (docs/release.md, When something fails):
${said##*Error: }"
fi

# What is kept over time is in its columns (docs/docs.md of the standards, Records).
Rscript scripts/records.R --check || fail "a record is not as it should be (Rscript scripts/records.R --check)"

# It thanks those whose work the app is built on (docs/docs.md of the standards, The README).
grep -q "^## Acknowledgments" README.md || fail "README.md has no Acknowledgments"

# Everything linked in is named with its license in what the app shows.
Rscript scripts/licenses.R --check || fail "the notices are not up to date (Rscript scripts/licenses.R)"

# --locked is how CI builds: a lock that was not refreshed fails here.
cargo check --locked -p emaki-app -p emaki-core 2>&1 | tail -1
[[ -z "$(git status --porcelain)" ]] || fail "uncommitted changes; the tag would not hold them"
git rev-parse -q --verify "refs/tags/v$v" > /dev/null && fail "the tag v$v exists already (docs/release.md, redoing a release)"

# Every test there is: no other machine runs the app's after this. With
# homes of their own, so none can reach the person's.
export EMAKI_HOME=$(mktemp -d) ALKALINE_YOU=$(mktemp -d) CLAUDE_CONFIG_DIR=$(mktemp -d) CODEX_HOME=$(mktemp -d)
said=$(cargo test --locked --workspace --no-fail-fast 2>&1) || { print -r -- "$said" | grep -E "^test .*FAILED|panicked|^error" | head -20; fail "the tests fail"; }
print -r -- "$said" | awk '/^test result/ { p += $4 } END { print p " tests passed" }'
# Again with the stack Windows gives a thread, a megabyte: a reader that
# recurses as deep as a document is nested passed here and overflowed in
# CI's Windows jobs (v0.3.2). The tests' own binaries only, as cargo's
# compiler needs more than that.
tests=$(cargo test --locked -p emaki-core --no-run --message-format=json 2>/dev/null | python3 -c '
import sys, json
for line in sys.stdin:
    try: m = json.loads(line)
    except ValueError: continue
    if m.get("profile", {}).get("test") and m.get("executable"): print(m["executable"])')
for t in ${(f)tests}; do
  RUST_MIN_STACK=1048576 "$t" > /dev/null 2>&1 || fail "the core tests fail on a thread with the stack Windows gives (RUST_MIN_STACK=1048576 $t)"
done
cargo build --locked -p emaki-app 2>&1 | tail -1

# The Windows job is the one that cannot be run here; the MinGW type check
# catches what breaks it most, a line gated for the wrong platform.
if rustup target list --installed | grep -q x86_64-pc-windows-gnu && command -v x86_64-w64-mingw32-gcc > /dev/null; then
  CARGO_TARGET_DIR=target/xwingnu CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc \
    cargo check --locked -p emaki-app -p emaki-core --tests --target x86_64-pc-windows-gnu 2>&1 | tail -1 \
    || fail "the Windows type check fails"
else
  fail "no Windows type check: brew install mingw-w64 && rustup target add x86_64-pc-windows-gnu"
fi
# release-publish.sh asks for this: the commit that passed.
mkdir -p target && git rev-parse HEAD > target/release-checked
print "release-check: v$v is ready to tag at $(git rev-parse --short HEAD)"
