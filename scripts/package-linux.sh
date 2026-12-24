#!/bin/sh
# Build the Linux app and pack it as a .deb and a .tar.gz, into dist/.
#   scripts/package-linux.sh [arm64|amd64]     without one: this computer's own
# Needs Rust, the GTK 4.12+ development files and dpkg-deb; for the other
# processor also its GTK files and compiler, see docs/building.md.
set -eu
cd "$(dirname "$0")/.."
OWN=$(dpkg --print-architecture)
ARCH=${1:-$OWN}
case $ARCH in
arm64) TARGET=aarch64-unknown-linux-gnu TRIPLE=aarch64-linux-gnu ;;
amd64) TARGET=x86_64-unknown-linux-gnu TRIPLE=x86_64-linux-gnu ;;
*) sed -n '2,5s/^# //p' "$0"; exit 2 ;;
esac
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [ "$ARCH" != "$OWN" ]; then
    export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_LIBDIR="/usr/lib/$TRIPLE/pkgconfig:/usr/share/pkgconfig"
    NAME=$(echo $TARGET | tr 'a-z-' 'A-Z_')
    export "CARGO_TARGET_${NAME}_LINKER=$TRIPLE-gcc" "CC_$(echo $TARGET | tr - _)=$TRIPLE-gcc"
fi
# The folders of whoever builds this are nobody's business.
export RUSTFLAGS="${RUSTFLAGS-} --remap-path-prefix=$HOME=/build -C strip=symbols -C link-arg=-Wl,-z,relro,-z,now"
cargo build --release --locked -p bifold-linux --target "$TARGET"

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
umask 022
chmod 755 "$WORK"
ID=io.github.egd_eduardo.Bifold
fill() { # the files, below a folder
    install -Dm755 "target/$TARGET/release/bifold-gtk" "$1/bin/bifold"
    install -Dm644 linux/assets/$ID.desktop "$1/share/applications/$ID.desktop"
    install -Dm644 linux/assets/$ID.metainfo.xml "$1/share/metainfo/$ID.metainfo.xml"
    for n in 48 128 256; do install -Dm644 linux/assets/bifold-$n.png "$1/share/icons/hicolor/${n}x$n/apps/$ID.png"; done
    { printf 'Bifold - https://github.com/egd-eduardo/bifold\nCopyright 2026 Eduardo Dias. Apache License 2.0, as follows.\n\n'; cat LICENSE; } >"$WORK/copyright"
    install -Dm644 "$WORK/copyright" "$1/share/doc/bifold/copyright"
    install -Dm644 THIRD-PARTY-NOTICES.md "$1/share/doc/bifold/THIRD-PARTY-NOTICES.md"
}
mkdir -p dist

fill "$WORK/deb/usr"
mkdir "$WORK/deb/DEBIAN"
# The oldest system library whose functions the program uses
GLIBC=$(objdump -T "$WORK/deb/usr/bin/bifold" | grep -v ' w ' | sed -n 's/.*(GLIBC_\([0-9.]*\)).*/\1/p' | sort -Vu | tail -1)
cat >"$WORK/deb/DEBIAN/control" <<EOF
Package: bifold
Version: $VERSION
Architecture: $ARCH
Maintainer: Eduardo Dias <223142607+egd-eduardo@users.noreply.github.com>
Installed-Size: $(du -sk "$WORK/deb/usr" | cut -f1)
Depends: libc6 (>= $GLIBC), libgcc-s1, libgtk-4-1 (>= 4.12), libglib2.0-0t64 (>= 2.80) | libglib2.0-0 (>= 2.76), libcairo2, libpango-1.0-0, libgdk-pixbuf-2.0-0, libgraphene-1.0-0
Recommends: libarchive-tools, openssh-client, curl, gvfs, gnome-keyring | kwalletmanager | keepassxc
Section: utils
Priority: optional
Homepage: https://github.com/egd-eduardo/bifold
Description: two-panel file manager
 Bifold shows two folders side by side, so that copying, moving and comparing
 files takes one key. It opens archives like folders, finds files by name and
 content, renames many at once, and connects to servers.
EOF
dpkg-deb --root-owner-group -Zxz --build "$WORK/deb" "dist/Bifold-$VERSION-linux-$ARCH.deb" >/dev/null

TOP="Bifold-$VERSION-linux-$ARCH"
fill "$WORK/$TOP"
install -m755 linux/assets/install.sh "$WORK/$TOP/install.sh"
tar -C "$WORK" --owner=0 --group=0 --sort=name -czf "dist/$TOP.tar.gz" "$TOP"
cd dist
for f in "$TOP.deb" "$TOP.tar.gz"; do sha256sum "$f" >"$f.sha256"; done
echo "needs glibc $GLIBC and GTK 4.12 or newer"
ls -l "$TOP".*
