#!/bin/sh
# Build Bifold for Windows on a Mac: portable ZIPs in dist/, and the folders
# that scripts/windows-installer.iss makes installers from (on Windows).
# Needs llvm-mingw (https://github.com/mstorsjo/llvm-mingw); LLVM_MINGW names
# its folder. On Windows itself, use scripts/package-windows.ps1.
set -e
cd "$(dirname "$0")/.."
: "${LLVM_MINGW:?Set LLVM_MINGW to the folder of llvm-mingw}"
PATH="$PATH:$LLVM_MINGW/bin"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
# The C runtime goes into the program, and folder names of this Mac stay out.
CARGO_ENCODED_RUSTFLAGS=$(printf '%s\037%s\037%s' -Ctarget-feature=+crt-static "--remap-path-prefix=$PWD=bifold" "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo")
export PATH CARGO_ENCODED_RUSTFLAGS AR_aarch64_pc_windows_gnullvm=llvm-ar AR_x86_64_pc_windows_gnullvm=llvm-ar
export CARGO_TARGET_AARCH64_PC_WINDOWS_GNULLVM_LINKER=aarch64-w64-mingw32-clang CC_aarch64_pc_windows_gnullvm=aarch64-w64-mingw32-clang
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang CC_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-clang
cargo build --release --locked -p bifold --target aarch64-pc-windows-gnullvm --target x86_64-pc-windows-gnullvm
for pair in arm64:aarch64 x64:x86_64; do
    name=${pair%%:*}
    out=dist/$name
    zip=Bifold-$VERSION-windows-$name-portable.zip
    rm -rf "$out" "dist/portable-$name" "dist/$zip"
    mkdir -p "$out" "dist/portable-$name/Bifold"
    cp "target/${pair#*:}-pc-windows-gnullvm/release/bifold.exe" "$out/Bifold.exe"
    llvm-strip "$out/Bifold.exe"
    cp LICENSE "$out/LICENSE.txt"
    cp THIRD-PARTY-NOTICES.md "$out/"
    cp "$out"/* "dist/portable-$name/Bifold/"
    echo 'While this file is here, Bifold keeps its settings in this folder.' > "dist/portable-$name/Bifold/portable.txt"
    (cd "dist/portable-$name" && zip -qrX "../$zip" Bifold)
    rm -rf "dist/portable-$name"
    (cd dist && shasum -a 256 "$zip" > "$zip.sha256")
    du -h "dist/$zip"
done
