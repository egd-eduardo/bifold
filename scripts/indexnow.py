#!/usr/bin/env python3
"""Tell Bing, Yandex and others (indexnow.org) that the pages in docs/sitemap.xml changed.

Run it once the changed pages are online. It sends only their public addresses.
The file in docs/ with 32 letters and digits as its name proves whose pages they
are; it is public and no secret. Google does not take part.
"""
import json
import pathlib
import re
import urllib.error
import urllib.request

DOCS = pathlib.Path(__file__).resolve().parent.parent / "docs"
pages = re.findall(r"<loc>(.*?)</loc>", (DOCS / "sitemap.xml").read_text("utf-8"))
key = next(f.stem for f in DOCS.glob("*.txt") if re.fullmatch("[0-9a-f]{32}", f.stem))
body = json.dumps({"host": pages[0].split("/")[2], "key": key, "keyLocation": f"{pages[0]}{key}.txt", "urlList": pages}).encode()
for engine in ("www.bing.com", "yandex.com"):
    request = urllib.request.Request(f"https://{engine}/indexnow", body, {"Content-Type": "application/json; charset=utf-8"})
    try:
        with urllib.request.urlopen(request, timeout=30) as answer:
            print(engine, answer.status, answer.read(300).decode("utf-8", "replace"))
    except urllib.error.HTTPError as e:
        print(engine, e.code, e.read(300).decode("utf-8", "replace"))
