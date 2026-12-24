#!/bin/sh
# Build and run the user interface tests. Usage: scripts/test-ui.sh [folder for pictures]
set -e
cd "$(dirname "$0")/../macos"
# Apple's own Swift, also when another one comes first in the PATH: only it fits the system's libraries.
PATH="$(dirname "$(xcrun --find swift)"):$PATH" && export PATH
[ -z "$1" ] || mkdir -p "$1"
swift build --product UITest >/dev/null
exec "$(swift build --show-bin-path)/UITest" ${1:+"$1"}
