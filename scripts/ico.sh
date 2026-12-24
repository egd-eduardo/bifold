#!/bin/sh
# Make the Windows icon from the drawing in icon.swift, with every size that
# Windows asks for at its scaling steps. Usage: scripts/ico.sh
set -e
cd "$(dirname "$0")/.."
PATH="$(dirname "$(xcrun --find swift)"):$PATH" && export PATH
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
swift scripts/icon.swift "$WORK" 16 20 24 28 32 36 40 48 60 64 72 80 96 128 256
python3 -I - "$WORK" windows/assets/bifold.ico <<'PY'
import glob, re, struct, sys
found = sorted((int(re.search(r'size_(\d+)', p)[1]), open(p, 'rb').read()) for p in glob.glob(sys.argv[1] + '/size_*.png'))
at = 6 + 16 * len(found)
head, body = struct.pack('<HHH', 0, 1, len(found)), b''
for size, data in found:
    head += struct.pack('<BBBBHHII', size % 256, size % 256, 0, 0, 1, 32, len(data), at + len(body))
    body += data
open(sys.argv[2], 'wb').write(head + body)
print(len(found), 'sizes,', len(head + body), 'bytes')
PY
