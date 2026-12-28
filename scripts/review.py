#!/usr/bin/env python3
"""The architecture review: draw its diagrams, and make one file of it to hand in.

    scripts/review.py            draws docs/images/review/*.svg and checks the version
    scripts/review.py --pdf      also writes dist/Bifold-X.Y.Z-architecture-review.pdf
                                 (needs pandoc and Google Chrome)
"""
import html, pathlib, re, shutil, subprocess, sys, tempfile

root = pathlib.Path(__file__).resolve().parent.parent
out = root / "docs/images/review"
version = re.search(r'^version = "([\d.]+)"', (root / "Cargo.toml").read_text(), re.M)[1]
BLUE, INK, SOFT, LINE = "#2f5fd0", "#1b2333", "#5a667d", "#8794ad"
FILL = dict(ours="#e6eeff", system="#eef1f5", net="#fff1dd", store="#e7f6ec", plain="#ffffff")
EDGE = dict(ours="#5b83dd", system="#a9b3c4", net="#e0a04a", store="#5fae7c", plain="#a9b3c4")


class Drawing:
    def __init__(self, w, h, title):
        self.w, self.h, self.title, self.s = w, h, title, []

    def text(self, x, y, t, size=14, weight=400, colour=INK, anchor="middle"):
        self.s.append(f'<text x="{x}" y="{y}" font-size="{size}" font-weight="{weight}" fill="{colour}" text-anchor="{anchor}">{html.escape(t)}</text>')

    def box(self, x, y, w, h, head, lines=(), kind="ours"):
        self.s.append(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="8" fill="{FILL[kind]}" stroke="{EDGE[kind]}" stroke-width="1.5"/>')
        top = y + h / 2 - (len(lines) * 18) / 2 + 5
        self.text(x + w / 2, top, head, 15, 600)
        for i, t in enumerate(lines):
            self.text(x + w / 2, top + 18 * (i + 1), t, 12.5, colour=SOFT)

    def area(self, x, y, w, h, name):
        self.s.append(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="12" fill="none" stroke="{LINE}" stroke-width="1.5" stroke-dasharray="6 5"/>')
        self.text(x + 14, y + 22, name, 13, 600, SOFT, "start")

    def arrow(self, points, label="", at=None, anchor="middle", both=False):
        p = " ".join(f"{x},{y}" for x, y in points)
        start = ' marker-start="url(#b)"' if both else ""
        self.s.append(f'<polyline points="{p}" fill="none" stroke="{BLUE}" stroke-width="1.8" marker-end="url(#a)"{start}/>')
        if label:
            for i, t in enumerate(label.split("\n")):
                self.text(at[0], at[1] + i * 16, t, 12.5, colour=INK, anchor=anchor)

    def save(self, name):
        head = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {self.w} {self.h}" width="{self.w}" height="{self.h}" role="img" aria-label="{html.escape(self.title)}" '
                'font-family="-apple-system, Segoe UI, Helvetica, Arial, sans-serif">'
                f'<title>{html.escape(self.title)}</title><defs>'
                f'<marker id="a" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="8" markerHeight="8" orient="auto"><path d="M0 0L10 5L0 10z" fill="{BLUE}"/></marker>'
                f'<marker id="b" viewBox="0 0 10 10" refX="1" refY="5" markerWidth="8" markerHeight="8" orient="auto"><path d="M10 0L0 5L10 10z" fill="{BLUE}"/></marker>'
                '</defs><rect width="100%" height="100%" fill="#fff"/>')
        (out / name).write_text(head + "\n" + "\n".join(self.s) + "\n</svg>\n")


def context():
    d = Drawing(980, 500, "What Bifold talks to")
    d.area(20, 20, 560, 460, "The person's computer")
    d.box(210, 170, 190, 90, "Bifold", ["runs with the rights", "of the person using it"])
    d.box(45, 60, 200, 60, "Files and drives", ["also shares the system opened"], "store")
    d.box(355, 60, 200, 60, "Trash / Recycle Bin", [], "system")
    d.box(45, 320, 170, 62, "Settings, history", ["the person's own folder"], "store")
    d.box(45, 400, 170, 62, "Password store", ["of the system"], "system")
    d.box(330, 320, 225, 62, "rclone, only if wanted", ["a separate program"], "plain")
    d.arrow([(265, 170), (175, 122)], both=True)
    d.arrow([(345, 170), (430, 122)])
    d.arrow([(260, 260), (150, 318)], both=True)
    d.arrow([(285, 260), (285, 431), (217, 431)], "one key", (296, 420), "start")
    d.arrow([(350, 260), (430, 318)], "private socket", (408, 288), "start", True)
    d.box(720, 60, 240, 74, "github.com", ["new versions, after consent"], "net")
    d.box(720, 180, 240, 74, "downloads.rclone.org", ["once, when servers are set up"], "net")
    d.box(720, 310, 240, 92, "Servers the person adds", ["SFTP, FTP, WebDAV, S3,", "Google Drive, OneDrive, Dropbox"], "net")
    d.arrow([(400, 200), (650, 200), (650, 97), (718, 97)], "HTTPS", (684, 88))
    d.arrow([(400, 230), (640, 230), (640, 217), (718, 217)], "HTTPS", (684, 208))
    d.arrow([(555, 351), (718, 351)], "the protocol\nof the server", (640, 370), both=True)
    d.text(840, 440, "No other connections. No telemetry.", 13, 600, SOFT)
    d.save("context.svg")


def parts():
    d = Drawing(980, 560, "The parts of Bifold")
    d.area(20, 15, 940, 145, "Front ends: windows, keys, menus")
    d.box(45, 55, 270, 85, "macOS", ["Swift, AppKit", "Trash, Quick Look, keychain"])
    d.box(355, 55, 270, 85, "Windows", ["Rust, Win32", "Recycle Bin, Credential Manager"])
    d.box(665, 55, 270, 85, "Linux", ["Rust, GTK 4", "Trash, Secret Service"])
    d.box(45, 200, 270, 60, "C interface", ["engine/ffi: JSON, handles"])
    d.arrow([(180, 140), (180, 198)])
    d.area(20, 295, 940, 250, "Engine: engine/core, Rust, knows nothing about windows")
    d.arrow([(180, 260), (180, 293)])
    d.arrow([(490, 140), (490, 293)], "direct calls", (500, 225), "start")
    d.arrow([(800, 140), (800, 293)], "direct calls", (810, 225), "start")
    names = [("ops, history", "copy, move, undo"), ("archive", "ZIP, 7z, TAR"), ("listing, search", "folders, finding"), ("compare, tools", "sync, rename, sums"),
             ("remote", "servers, by rclone"), ("addons", "own commands"), ("disguise, view", "content, viewer"), ("update", "signed versions")]
    for i, (a, b) in enumerate(names):
        d.box(45 + (i % 4) * 226, 330 + (i // 4) * 72, 212, 60, a, [b], "plain")
    d.box(45, 478, 890, 50, "platform: the only place with system calls that differ", [], "system")
    d.save("parts.svg")


def steps(name, title, rows, other=None):
    h = 84
    d = Drawing(980, 30 + len(rows) * h, title)
    for i, (head, line, no) in enumerate(rows):
        y = 15 + i * h
        d.box(30, y, 470, 58, f"{i + 1}. {head}", [line])
        if i:
            d.arrow([(265, y - h + 58), (265, y - 2)])
        if no:
            d.box(640, y, 310, 58, no[1], [no[2]] if no[2] else [], no[3] if len(no) > 3 else "net")
            d.arrow([(500, y + 29), (638, y + 29)], no[0], (569, y + 21))
    d.save(name)


def servers():
    d = Drawing(980, 330, "Where the boundaries of trust are when a server is used")
    d.area(20, 20, 610, 290, "The person's account on this computer")
    d.box(45, 60, 170, 80, "Bifold", ["engine, module remote"])
    d.box(420, 60, 185, 80, "rclone", ["child process, ends", "together with Bifold"], "plain")
    d.arrow([(215, 100), (418, 100)], "socket as a file in a\nfolder only for this account", (317, 68), both=True)
    d.box(45, 215, 170, 70, "Password store", ["holds a random key"], "system")
    d.box(420, 215, 185, 70, "Sign-in details", ["encrypted by rclone", "with that key"], "store")
    d.arrow([(130, 213), (130, 142)], "key", (142, 182), "start")
    d.arrow([(512, 142), (512, 213)], both=True)
    d.arrow([(215, 130), (318, 130), (318, 172), (470, 172), (470, 142)], "key, in the environment of the process", (232, 192), "start")
    d.box(745, 60, 215, 80, "Server", ["host key or certificate", "is checked"], "net")
    d.arrow([(605, 100), (743, 100)], "encrypted", (684, 90), both=True)
    d.text(852, 166, "FTP, and WebDAV by http://,", 12.5, colour=SOFT)
    d.text(852, 183, "are not encrypted", 12.5, colour=SOFT)
    d.save("servers.svg")


out.mkdir(parents=True, exist_ok=True)
context()
parts()
servers()
steps("copy.svg", "How a file is copied over another one", [
    ("Settle conflicts", "before a single byte is written", ("exists", "Ask", "replace, keep both, skip, if newer")),
    ("Write to a temporary name", "beside the destination: .bifold-*.part", ("error or cancel", "Temporary file is removed", "the destination is as it was")),
    ("Flush to the disk, compare if wanted", "reading the copy back is a setting", None),
    ("Keep the old file aside", "for 30 days, up to 5 GB", ("later", "Undo brings it back", "also after a restart", "store")),
    ("Rename into place", "one step of the file system", None),
    ("Write the step into the history", "so it can be undone or continued", ("power cut", "Continue the rest", "what arrived is not copied again", "store")),
])
steps("update.svg", "How a new version is checked and installed", [
    ("Fetch update.txt from GitHub", "HTTPS only, at most 64 KB", None),
    ("Check the Ed25519 signature", "with the public key inside Bifold", ("wrong", "Refused", "nothing is used")),
    ("Compare version numbers", "", ("not newer", "Nothing happens", "never an older version", "store")),
    ("The person clicks Update", "nothing is installed without it", None),
    ("Download, check size and SHA-256", "against the signed list", ("different", "Refused", "the file is deleted")),
    ("Put it in the old one's place", "no administrator; settings stay", None),
])

doc = root / "docs/architecture-review.md"
text = doc.read_text()
if f"Bifold {version}" not in text.split("\n## ")[0]:
    sys.exit(f"docs/architecture-review.md does not say that it is about Bifold {version}")
for p in re.findall(r"\]\((?!https?:|#)([^)#]+)", text):
    if not (doc.parent / p).exists():
        sys.exit(f"docs/architecture-review.md: {p} does not exist")

if "--pdf" in sys.argv:
    chrome = next((p for p in ("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", shutil.which("google-chrome"), shutil.which("chromium")) if p and pathlib.Path(p).exists()), None)
    if not chrome or not shutil.which("pandoc"):
        sys.exit("The PDF needs pandoc and Google Chrome")
    style = """<style>@page{size:A4;margin:18mm 16mm} body{font:10.5pt/1.5 -apple-system,"Segoe UI",Helvetica,Arial,sans-serif;color:#1b2333;max-width:none;margin:0;padding:0}
h1{font-size:24pt;margin:0 0 4mm} h2{font-size:15pt;margin:9mm 0 2mm;border-bottom:1px solid #ccd3e0;padding-bottom:1mm;break-after:avoid} h3{font-size:12pt;break-after:avoid}
img{max-width:100%;max-height:205mm;display:block;margin:3mm auto} img[alt*="panels"],img[alt*="folders"],img[alt*="replacing"]{max-height:82mm} td:nth-child(2){min-width:28mm} table{border-collapse:collapse;width:100%;font-size:9pt;margin:3mm 0} td,th{border:1px solid #ccd3e0;padding:1.4mm 2mm;text-align:left;vertical-align:top;overflow-wrap:anywhere} th{background:#eef2fa}
tr,img,figure{break-inside:avoid} a{color:#2f5fd0;text-decoration:none} code{font-size:9pt} header,colgroup{display:none}</style>"""
    # Links to other files of the repository work from anywhere.
    def web(m):
        return m[0] if m[1] else f"[{m[2]}](https://github.com/egd-eduardo/bifold/blob/main/{(doc.parent / m[3].split('#')[0]).resolve().relative_to(root)})"
    # The last section is for the maintainer only.
    page_text = re.sub(r"(!?)\[([^\]]*)\]\((?!https?:|#)([^)]+)\)", web, text.split("\n## 13.")[0])
    to = root / f"dist/Bifold-{version}-architecture-review.pdf"
    to.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory() as t:
        page = pathlib.Path(t) / "review.html"
        (pathlib.Path(t) / "head.html").write_text(style)
        subprocess.run(["pandoc", "-f", "gfm", "-s", "--embed-resources", "--metadata", "title=Bifold architecture review", "--resource-path", str(doc.parent), "-H", f"{t}/head.html", "-o", str(page)], input=page_text, text=True, check=True)
        subprocess.run([chrome, "--headless", "--disable-gpu", f"--user-data-dir={t}/profile", "--no-pdf-header-footer", f"--print-to-pdf={to}", page.as_uri()], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    print(to)
