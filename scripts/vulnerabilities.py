#!/usr/bin/env python3
"""Ask osv.dev for known vulnerabilities in every library of sbom.cdx.json, and in rclone.

Sends only names and versions of public packages. Ends with 1 if there is a finding.
"""
import json, pathlib, re, sys, urllib.request

root = pathlib.Path(__file__).resolve().parent.parent
bom = json.loads((root / "sbom.cdx.json").read_text())
rclone = re.search(r'VERSION: &str = "([\d.]+)"', (root / "linux/src/servers.rs").read_text())[1]
what = [("crates.io", c["name"], c["version"]) for c in bom["components"]] + [("Go", "github.com/rclone/rclone", rclone)]


def ask(url, body=None):
    r = urllib.request.Request(url, json.dumps(body).encode() if body else None, {"Content-Type": "application/json"})
    with urllib.request.urlopen(r, timeout=40) as f:
        return json.load(f)


found = ask("https://api.osv.dev/v1/querybatch", {"queries": [{"package": {"ecosystem": e, "name": n}, "version": v} for e, n, v in what]})["results"]
assert len(found) == len(what)
bad = 0
for (_, name, version), r in zip(what, found):
    for v in r.get("vulns", []):
        bad += 1
        print(f"{name} {version}: {v['id']} {ask('https://api.osv.dev/v1/vulns/' + v['id']).get('summary', '')}")
print(f"{len(what)} packages checked, {bad} findings")
sys.exit(bad > 0)
