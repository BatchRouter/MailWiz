"""Keep direct downloads on a published preview during main-to-tag promotion."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess

site = Path(os.environ["SITE"])
shutil.copyfile("assets/inbox.png", site / "assets/inbox.png")
page = site / "index.html"
source = page.read_text(encoding="utf-8")
base = "https://github.com/BatchRouter/MailWiz/releases"
versions = set(re.findall(re.escape(base) + r"/(?:download|tag)/(v\d+\.\d+\.\d+)", source))
if len(versions) != 1:
    raise ValueError("Keep the authored download links on one published preview")
fallback = versions.pop()
required = set(re.findall(re.escape(f"{base}/download/{fallback}/") + r'([^"]+)', source))
if len(required) < 7 or "SHA256SUMS" not in required:
    raise ValueError("Incomplete MailWiz download list")
if os.environ.get("PUBLISH") == "true":
    releases = json.loads(subprocess.check_output(["gh", "api", "repos/BatchRouter/MailWiz/releases"]))
    for release in releases:
        tag = release["tag_name"]
        if release["draft"] or not release["prerelease"] or not re.fullmatch(r"v\d+\.\d+\.\d+", tag):
            continue
        if tuple(map(int, tag[1:].split("."))) < tuple(map(int, fallback[1:].split("."))):
            continue
        assets = {asset["name"] for asset in release["assets"]
                  if asset["state"] == "uploaded" and asset["size"] > 0}
        if required <= assets:
            page.write_text(source.replace(fallback, tag), encoding="utf-8")
            break
    else:
        raise ValueError("No complete public MailWiz preview found")
