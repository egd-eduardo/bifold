#!/bin/bash
# Drive the finished Linux app with a real keyboard, in a temporary folder and
# on a screen of its own. Finds what the self-test cannot: lost focus, and keys
# that a control keeps for itself. Needs xvfb, openbox, xdotool, dbus-run-session.
#   scripts/test-linux-keys.sh [target/release/bifold-gtk]
set -u
APP=$(realpath "${1:-target/release/bifold-gtk}")
if [ -z "${BIFOLD_KEYS:-}" ]; then
    BIFOLD_KEYS=1 exec xvfb-run -a -s "-screen 0 1300x820x24" dbus-run-session -- bash "$0" "$APP"
fi
mkdir -p ~/.cache
T=$(mktemp -d ~/.cache/bifold-keys-XXXXXX)
trap 'kill $(jobs -p) 2>/dev/null; rm -rf "$T"' EXIT
mkdir -p "$T"/{l/Music,r,set,cache}
echo new >"$T/l/plan.txt"; echo old >"$T/r/plan.txt"
export XDG_CACHE_HOME=$T/cache BIFOLD_SETTINGS=$T/set/settings.json BIFOLD_LANGUAGE=en GDK_BACKEND=x11
tab() { printf '{"tabs":[{"path":"%s","inner":null}]}' "$1"; }
echo "{\"left\":$(tab "$T/l"),\"right\":$(tab "$T/r"),\"workspaces\":[{\"name\":\"Music\",\"left\":$(tab "$T/l/Music"),\"right\":$(tab "$T/r"),\"split\":0.3}]}" >"$BIFOLD_SETTINGS"
failed=0
keys() { for k; do xdotool key --clearmodifiers "$k"; sleep 0.7; done; sleep 0.5; }
check() { if [ "$2" = "$3" ]; then echo "ok    $1"; else echo "FAIL  $1: $2, not $3"; failed=1; fi; }
workspace() { sed -n 's/.*"workspace": *"\([^"]*\)".*/\1/p' "$BIFOLD_SETTINGS"; }
start() { "$APP" 2>/dev/null & P=$!; sleep 3; }

openbox 2>/dev/null &
sleep 1
start
keys ctrl+shift+o Return
check "a workspace is chosen from the menu" "$(workspace)" Music
keys ctrl+shift+o Up Return
check "and left again" "$(workspace)" ""
keys p F5 Return Return
check "Return answers, and Keep Both keeps both" "$(ls "$T/r" | tr '\n' ' ')" "plan copy.txt plan.txt "
keys p F5 Return shift+Tab shift+Tab Return
check "Replace is reached with Tab" "$(cat "$T/r/plan.txt")" new
keys ctrl+q
check "Ctrl+Q ends the program" "$(kill -0 $P 2>/dev/null && echo running)" ""
start
keys ctrl+z Return
check "Undo works after a restart" "$(cat "$T/r/plan.txt")" old
keys ctrl+y Return
check "and Redo" "$(cat "$T/r/plan.txt")" new
exit $failed
