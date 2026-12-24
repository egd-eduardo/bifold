#!/bin/sh
# Build and run the user interface tests. Usage: scripts/test-ui.sh [folder for pictures]
set -e
cd "$(dirname "$0")/../macos"
[ -z "$1" ] || mkdir -p "$1"
swift build --product UITest >/dev/null
exec "$(swift build --show-bin-path)/UITest" ${1:+"$1"}
