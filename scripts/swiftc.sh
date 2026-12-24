#!/bin/sh
# Apple's own Swift, also when another one comes first in the PATH: only it fits the system's libraries.
PATH="$(dirname "$(xcrun --find swift)"):$PATH" && export PATH
cd "$(dirname "$0")/../macos" && NO_COLOR=1 swift build "$@" 2>&1 | sed $'s/\x1b\\[[0-9;]*m//g' | grep -E '\.swift:[0-9]+:[0-9]+: (error|warning)|Compiling|Build|error: ' | grep -vE 'SwiftCompile|SwiftDriver|`-' | awk '!s[$0]++' | cut -c1-300 | sed 's#.*/Sources/##' | head -80
