#!/bin/sh
# Run the cross-volume tests against small temporary disk images: one APFS and
# one exFAT, which has no links, no permissions and two-second timestamps.
set -eu
cd "$(dirname "$0")/.."
work=$(mktemp -d)
cleanup() {
    for v in APFS ExFAT; do hdiutil detach -quiet "$work/$v" 2>/dev/null || true; done
    rm -f "$work"/*.dmg
    rmdir "$work"/* "$work" 2>/dev/null || true
}
trap cleanup EXIT
for fs in APFS ExFAT; do
    hdiutil create -quiet -size 100m -fs "$fs" -volname "bf$fs" "$work/$fs.dmg"
    mkdir "$work/$fs"
    hdiutil attach -quiet -nobrowse -mountpoint "$work/$fs" "$work/$fs.dmg"
    BIFOLD_TEST_VOLUME="$work/$fs" cargo test -q -p bifold-core --test ops across_volumes 2>&1 | cut -c1-300 | head -40 >"$work/log.dmg"
    if grep -q 'test result: ok. 1 passed' "$work/log.dmg"; then echo "$fs: ok"; else cat "$work/log.dmg"; echo "$fs: FAILED"; exit 1; fi
done
