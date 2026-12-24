#!/bin/sh
# Install Bifold for you alone, in ~/.local. No administrator needed.
#   ./install.sh            install or update
#   ./install.sh --remove   remove the program; your settings stay
set -eu
cd "$(dirname "$0")"
TO="$HOME/.local"
ID=io.github.egd_eduardo.Bifold
FILES="bin/bifold share/applications/$ID.desktop share/metainfo/$ID.metainfo.xml share/icons/hicolor/48x48/apps/$ID.png share/icons/hicolor/128x128/apps/$ID.png share/icons/hicolor/256x256/apps/$ID.png share/doc/bifold/copyright share/doc/bifold/THIRD-PARTY-NOTICES.md"
if [ "${1-}" = --remove ]; then
    for f in $FILES; do rm -f "$TO/$f"; done
    rmdir "$TO/share/doc/bifold" 2>/dev/null || true
    echo "Bifold was removed."
    exit
fi
for f in $FILES; do
    mkdir -p "$TO/$(dirname "$f")"
    # A running program is replaced, not written over.
    cp "$f" "$TO/$f.new"
    mv "$TO/$f.new" "$TO/$f"
done
# The menu may not know ~/.local/bin.
sed "s|^Exec=bifold|Exec=\"$TO/bin/bifold\"|" "share/applications/$ID.desktop" >"$TO/share/applications/$ID.desktop"
echo "Bifold is installed: $TO/bin/bifold"
"$TO/bin/bifold" --version || echo "It does not start. Bifold needs GTK 4.12 or newer (Ubuntu 24.04, Debian 13, Fedora 39 or later)."
