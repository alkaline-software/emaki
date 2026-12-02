#!/bin/sh
# Quit the dev build of Emaki and start the build in target/debug again,
# a few seconds after the turn that ran this is over, and return at once.
# For an agent working inside Emaki: the session is a child of the app, so the app cannot be quit
# while the turn is still being written. The installed Emaki is left
# running: the person works in it beside the dev build.
#
#   scripts/relaunch.sh [seconds]     default 15
#   scripts/relaunch.sh --installed [seconds]
#   scripts/relaunch.sh --record <file> [seconds]
#
# --record names the session's registry record to wait on, for a turn
# this computer did not start: one on a remote computer, whose record the
# window here keeps a copy of (scripts/remote-build.R finds it).
#
# With --installed what is started is /Applications/Emaki.app, not the
# build: the end of a release, when target/ has been deleted
# (scripts/release-clean.sh).
#
# The wait is a state and then the countdown: Claude Code's registry
# record for this session (~/.claude/sessions/<pid>.json) says `busy` for
# as long as the turn runs, and the countdown starts once it no longer
# does. The person reads the reply and types the next message in those
# seconds; counted from when the script ran, they had passed by the time
# a long reply was written, and the app quit under the person's typing.

cd "$(dirname "$0")/.." || exit 1
installed=""
[ "$1" = --installed ] && { installed=1; shift; }
given=""
[ "$1" = --record ] && { given="$2"; shift 2; }
delay="${1:-15}"

# The session this was run from: the nearest ancestor with a registry
# record. Found now, while the ancestors are still there to walk.
rec="$given"
p=$$
[ -n "$rec" ] && p=1
while [ "${p:-1}" -gt 1 ]; do
    if [ -f "$HOME/.claude/sessions/$p.json" ]; then
        rec="$HOME/.claude/sessions/$p.json"
        break
    fi
    p=$(ps -o ppid= -p "$p" 2>/dev/null | tr -d ' ')
done

# One relaunch waits at a time: a newer one takes the place of any still
# waiting. Three builds in one long turn each left one waiting, and at the
# turn's end all three started a dev build in the same second.
PIDF="${TMPDIR:-/tmp}/emaki-relaunch.pid"
old=$(cat "$PIDF" 2>/dev/null)
[ -n "$old" ] && kill "$old" 2>/dev/null

# The dev build is found by a pattern handed in a variable: written in
# this text, `pkill -f` found this shell by it too, and ended it before
# it started the new build.
DEVPAT="dev.noindex/Emaki.app/Contents/MacOS/Emaki" \
PIDF="$PIDF" REC="$rec" DELAY="$delay" INSTALLED="$installed" nohup sh -c '
    if [ -n "$REC" ]; then
        n=0
        while grep -q "\"status\":\"busy\"" "$REC" 2>/dev/null && [ "$n" -lt 1800 ]; do
            sleep 1
            n=$((n + 1))
        done
    fi
    sleep "$DELAY"
    # Taken over by a newer relaunch while it waited.
    [ "$(cat "$PIDF" 2>/dev/null)" = "$$" ] || exit 0
    if [ -z "$INSTALLED" ]; then
        # Any dev build, wherever it was built: one from the checkout and
        # one from a folder of its own (scripts/remote-build.R) are the
        # same app twice.
        pkill -a -f "$DEVPAT"
        sleep 2
        exec scripts/dev-app.sh
    fi
    pkill -x Emaki
    sleep 2
    # As dev-app.sh opens the build: the environment a Dock launch has,
    # and none of the CLAUDE* variables of this session.
    exec env -i \
        HOME="$HOME" USER="$USER" LOGNAME="${LOGNAME:-$USER}" SHELL="${SHELL:-/bin/zsh}" \
        PATH=/usr/bin:/bin:/usr/sbin:/sbin \
        TMPDIR="$(getconf DARWIN_USER_TEMP_DIR)" \
        SSH_AUTH_SOCK="$(launchctl getenv SSH_AUTH_SOCK)" \
        /usr/bin/open -n /Applications/Emaki.app
' >/dev/null 2>&1 &
echo $! > "$PIDF"
if [ -n "$installed" ]; then
    echo "The installed Emaki opens ${delay}s after this turn ends"
    exit 0
fi
echo "Emaki relaunches ${delay}s after this turn ends"
