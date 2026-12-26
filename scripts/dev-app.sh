#!/bin/sh
# Start the build in target/debug as the system starts an app, not as a
# shell starts a program.
#
#   scripts/dev-app.sh [arguments for `open`]
#   scripts/dev-app.sh --bundle
#
# With --bundle the bundle is made and nothing is started: another app of
# the studio's starts it itself, as a panel (docs/beside.md).
#
# On a Mac a bare executable is nobody's app. Opened from the Dock or the
# Finder it is run inside the default terminal app, in a window of that
# app, and it and everything it starts (every Claude Code session) carry
# that terminal's marks from then on: its bundle identifier, its ssh
# agent's socket. Started from a session's shell it inherits the same from
# whatever started the app before it. So the build goes in a bundle of its
# own, target/debug/dev.noindex/Emaki.app, and is opened through the
# system with an environment that holds only what a Dock launch has.
#
# The folder's name ends in ".noindex", which Spotlight passes by: in
# target/debug itself the bundle was indexed, and Launchpad and Spotlight
# listed a second Emaki beside the installed one.
#
# The bundle is signed by the dev build's own signer, "Emaki Dev": a
# certificate made here the first time, in a keychain of its own
# (~/Library/Keychains/emaki-dev.keychain-db) that this script unlocks
# with the password kept beside it. macOS keeps what an app was allowed
# (the Documents folder, the Desktop) by who signed it, and a build
# signed by nobody is a new app each time it is built, asked again at
# every launch after a build. The developer's own identity is in the
# login keychain, which the system keeps locked to anything started over
# ssh, as a build sent from a remote computer is (scripts/remote-build.R):
# signed there, it fell back to nobody. EMAKI_SIGN_IDENTITY names another
# identity in the login keychain to sign with instead.
# The executable is a copy, since signing writes into the file.
#
# Elsewhere the build is simply run.

cd "$(dirname "$0")/.." || exit 1
only=""
[ "$1" = --bundle ] && { only=1; shift; }
bin=target/debug/Emaki
[ -x "$bin" ] || { echo "no $bin: cargo build -p emaki-app" >&2; exit 1; }
[ "$(uname)" = Darwin ] || exec "./$bin"

app=target/debug/dev.noindex/Emaki.app
# The bundle as it was before it had a folder of its own.
rm -rf target/debug/Emaki.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
rm -f "$app/Contents/MacOS/Emaki"
cp -c "$bin" "$app/Contents/MacOS/Emaki" 2>/dev/null || cp "$bin" "$app/Contents/MacOS/Emaki"
cp -f crates/emaki-app/assets/icon/icon.icns "$app/Contents/Resources/Emaki.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Emaki</string>
  <key>CFBundleDisplayName</key><string>Emaki</string>
  <key>CFBundleIdentifier</key><string>com.pingfanhu.emaki.dev</string>
  <key>CFBundleVersion</key><string>0</string>
  <key>CFBundleShortVersionString</key><string>dev</string>
  <key>CFBundleExecutable</key><string>Emaki</string>
  <key>CFBundleIconFile</key><string>Emaki</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Folder</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>LSItemContentTypes</key><array><string>public.folder</string></array>
    </dict>
  </array>
  <key>EmakiBeside</key><integer>1</integer>
  <key>CFBundleLocalizations</key><array><string>en</string><string>zh-Hans</string><string>zh-Hant</string><string>ja</string><string>ko</string><string>fr</string><string>de</string><string>es</string></array>
</dict>
</plist>
PLIST

kc="$HOME/Library/Keychains/emaki-dev.keychain-db"
pwf="$HOME/Library/Keychains/emaki-dev.password"
signer="Emaki Dev"
if [ -z "$EMAKI_SIGN_IDENTITY" ] && { [ ! -f "$kc" ] || [ ! -s "$pwf" ]; }; then
    # Made once: a self-signed certificate for signing code, by the
    # system's own openssl, whose bundle `security` reads (Homebrew's
    # writes one it cannot).
    t=$(mktemp -d)
    cat > "$t/req.cnf" <<CNF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $signer
[ext]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
CNF
    [ -f "$kc" ] && security delete-keychain "$kc" 2>/dev/null
    pw=$(/usr/bin/openssl rand -hex 24)
    if /usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 7300 -keyout "$t/key.pem" -out "$t/cert.pem" -config "$t/req.cnf" >/dev/null 2>&1 &&
        /usr/bin/openssl pkcs12 -export -inkey "$t/key.pem" -in "$t/cert.pem" -out "$t/id.p12" -passout pass:emaki >/dev/null 2>&1 &&
        security create-keychain -p "$pw" "$kc" &&
        security set-keychain-settings "$kc" &&
        security unlock-keychain -p "$pw" "$kc" &&
        security import "$t/id.p12" -k "$kc" -P emaki -T /usr/bin/codesign >/dev/null &&
        security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$pw" "$kc" >/dev/null 2>&1; then
        (umask 077; printf '%s' "$pw" > "$pwf")
    else
        echo "could not make the dev build's signer: it is signed by nobody" >&2
    fi
    rm -rf "$t"
fi
if [ -n "$EMAKI_SIGN_IDENTITY" ]; then
    codesign --force --sign "$EMAKI_SIGN_IDENTITY" "$app" >/dev/null 2>&1
elif [ -s "$pwf" ] && security unlock-keychain -p "$(cat "$pwf")" "$kc" 2>/dev/null; then
    codesign --force --keychain "$kc" --sign "$signer" "$app" >/dev/null 2>&1
else
    false
fi || codesign --force --sign - "$app" >/dev/null 2>&1

[ -n "$only" ] && { echo "$app"; exit 0; }

# `open` hands the app the opener's environment, so the opener's is made
# the one the Dock would give: no shell's PATH, no terminal's marks, the
# system's own ssh agent. EMAKI_* go through, for a probe copy.
set -- "$@" "$app"
exec env -i \
    HOME="$HOME" USER="$USER" LOGNAME="${LOGNAME:-$USER}" SHELL="${SHELL:-/bin/zsh}" \
    PATH=/usr/bin:/bin:/usr/sbin:/sbin \
    TMPDIR="$(getconf DARWIN_USER_TEMP_DIR)" \
    SSH_AUTH_SOCK="$(launchctl getenv SSH_AUTH_SOCK)" \
    $(env | grep -E '^(EMAKI_[A-Z_]+|CLAUDE_CONFIG_DIR|CODEX_HOME|ANTIGRAVITY_CLI_HOME|PI_CODING_AGENT_DIR|PI_CODING_AGENT_SESSION_DIR)=' | grep -v ' ' ) \
    /usr/bin/open -n "$@"
