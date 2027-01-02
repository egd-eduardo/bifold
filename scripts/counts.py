#!/usr/bin/env python3
"""Show how often Bifold was downloaded and its videos were watched, and save the reading.

It reads public numbers only, from GitHub and YouTube, and needs no account. Each
run adds a line to counts.jsonl (not in git) and shows the change since the last one.
GitHub counts every download, also by programs: nearly every file, even of old
versions, had exactly 2. "Beyond 2" leaves these out and is only an estimate.
"""
import concurrent.futures
import datetime
import json
import pathlib
import re
import sys
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
SAVED = ROOT / "counts.jsonl"
RELEASES = "https://api.github.com/repos/egd-eduardo/bifold/releases?per_page=100&page="
SYSTEMS = {"macos-arm64": "Mac", "windows-x64": "Windows, Intel/AMD", "windows-arm64": "Windows, ARM", "linux-amd64": "Linux, Intel/AMD", "linux-arm64": "Linux, ARM"}
USUAL = 2


def read(address):
    headers = {"User-Agent": "Mozilla/5.0", "Accept-Language": "en", "Cookie": "SOCS=CAI"}  # declines optional cookies
    with urllib.request.urlopen(urllib.request.Request(address, headers=headers), timeout=30) as answer:
        return answer.read().decode("utf-8", "replace")


def views(video):
    try:
        return int(re.search(r'"viewCount":"(\d+)"', read("https://www.youtube.com/watch?v=" + video))[1])
    except (OSError, TypeError):  # not reachable, or no number on the page
        return None


def change(now, before):
    """What was added since the last reading; what that one did not have counts from 0."""
    return sum(n - before.get(k, 0) for k, n in now.items())


def table(title, rows):
    print(f"\n{title}")
    for name, *cells in rows:
        print(f"  {name:<22}" + "".join(f"{c:>12}" for c in cells))


def main():
    saved = [json.loads(line) for line in SAVED.read_text("utf-8").splitlines()] if SAVED.exists() else []
    last = saved[-1] if saved else None

    releases, page = [], 1
    while True:
        more = json.loads(read(RELEASES + str(page)))
        releases += more
        if len(more) < 100:
            break
        page += 1
    downloads, beyond = {}, dict.fromkeys(SYSTEMS, 0)
    for release in releases:
        for asset in release["assets"]:
            system = next((s for s in SYSTEMS if s in asset["name"]), None)
            if system and not asset["name"].endswith(".sha256"):
                key = f"{release['tag_name']} {system}"
                downloads[key] = downloads.get(key, 0) + asset["download_count"]
                beyond[system] += max(0, asset["download_count"] - USUAL)

    names = {"S0E-MdFAGB4": "0.4 (old)"}
    for code, v in json.loads((ROOT / "engine/core/help/videos.json").read_text("utf-8")).items():
        names[v["full"]], names[v["quick"]] = f"{code}, full", f"{code}, quick"
    with concurrent.futures.ThreadPoolExecutor(3) as pool:
        found = dict(zip(names, pool.map(views, names)))
    unread = [names[v] for v, n in found.items() if n is None]
    watched = {v: n for v, n in found.items() if n is not None}

    def added(now, kind):
        return f"{change(now, last[kind]):+}" if last else "-"

    print("Since the reading of " + last["at"] if last else "First reading; the next one shows the change")
    rows = [("", "total", "beyond 2", "change")]
    for system, name in SYSTEMS.items():
        mine = {k: n for k, n in downloads.items() if k.endswith(" " + system)}
        rows.append((name, sum(mine.values()), beyond[system], added(mine, "downloads")))
    rows.append(("All", sum(downloads.values()), sum(beyond.values()), added(downloads, "downloads")))
    table("Downloads", rows)

    rows = [("", "views", "change")]
    rows += [(names[v], n, added({v: n}, "views")) for v, n in sorted(watched.items(), key=lambda x: -x[1])]
    rows.append(("All", sum(watched.values()), added(watched, "views")))
    table("Videos", rows)
    if unread:
        print("  Could not be read, kept as they were last time: " + ", ".join(unread))

    if last:
        watched = {**{v: n for v, n in last["views"].items() if found.get(v) is None}, **watched}
    now = {"at": datetime.datetime.now().strftime("%Y-%m-%d %H:%M"), "downloads": downloads, "views": watched}
    with SAVED.open("a", encoding="utf-8") as file:
        file.write(json.dumps(now) + "\n")
    rows = [("", "downloads", "views")]
    rows += [(r["at"], sum(r["downloads"].values()), sum(r["views"].values())) for r in (saved + [now])[-12:]]
    table("Last readings", rows)


if __name__ == "__main__":
    try:
        main()
    except OSError as e:
        sys.exit(f"Nothing was saved: {e}")
