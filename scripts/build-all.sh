#!/bin/sh
# Build Bifold for every platform this computer can build for, into dist/.
#   scripts/build-all.sh [--test]     --test runs the tests first
# A platform without an app yet is reported as skipped. Fails if any build fails.
cd "$(dirname "$0")/.." || exit 1
[ -d /opt/homebrew/opt/rustup/bin ] && PATH="/opt/homebrew/opt/rustup/bin:$PATH"
REPORT="" FAILED=0
note() { REPORT="$REPORT
  $1"; }
step() { # name, command…
    name=$1; shift
    printf '\n== %s\n' "$name"
    if "$@"; then note "done     $name"; else note "FAILED   $name"; FAILED=1; fi
}
command -v cargo >/dev/null || { echo "Rust is missing: https://rustup.rs" >&2; exit 1; }
OS=$(uname -s)

case ${1-} in
"") ;;
--test)
    step "engine tests" cargo test --workspace --locked --quiet
    [ "$OS" = Darwin ] && step "interface tests" scripts/test-ui.sh
    [ $FAILED = 0 ] || { printf '\nNothing was packaged, because tests failed.\n%s\n' "$REPORT"; exit 1; } ;;
*) sed -n '2,4s/^# //p' "$0"; exit 2 ;;
esac

# macOS
if [ "$OS" = Darwin ]; then step "macOS app and disk image ($(uname -m))" scripts/package-macos.sh
else note "skipped  macOS: needs a Mac"; fi

# Windows: the app, once there is one; until then, that its engine compiles.
if [ -f scripts/package-windows.ps1 ]; then
    case $OS in
    MINGW* | MSYS* | CYGWIN*) step "Windows app" powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package-windows.ps1 ;;
    *)
        if [ -n "$LLVM_MINGW" ]; then step "Windows app (portable; the installer needs Windows)" scripts/package-windows.sh
        else note "skipped  Windows app: set LLVM_MINGW, see docs/building.md"; fi
        ;;
    esac
else note "skipped  Windows app: not written yet"; fi
for t in x86_64-pc-windows-msvc aarch64-pc-windows-msvc; do
    if [ -d "$(rustc --print sysroot)/lib/rustlib/$t" ]; then step "Windows check ($t; compiles, no program)" cargo check --quiet --locked -p bifold --target "$t"
    else note "skipped  Windows check: rustup target add $t"; fi
done

# Linux
if [ "$OS" = Linux ]; then step "Linux app ($(uname -m))" scripts/package-linux.sh
else note "skipped  Linux: needs Linux"; fi

printf '\nSummary:%s\n' "$REPORT"
[ -d dist ] && ls -lh dist | awk 'NR > 1 { print "  dist/" $NF "  " $5 }'
exit $FAILED
