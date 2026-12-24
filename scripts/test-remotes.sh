#!/bin/sh
# Test connections against servers that run on this computer only for the test.
# Usage: scripts/test-remotes.sh [path to rclone]
set -eu
cd "$(dirname "$0")/.."
BIFOLD_RCLONE=${1:-$(command -v rclone)} && export BIFOLD_RCLONE
exec cargo test -q -p bifold-core --test remote
