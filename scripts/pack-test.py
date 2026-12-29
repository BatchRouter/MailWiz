"""Validate the BuildWiz download contract and ExeWiz staging layouts."""
import argparse
import io
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import zipfile

sys.path.insert(0, os.environ["BUILDWIZ"])
import app
import downloads
import ewz


def verify_contract():
    guest = Path("crates/reader/mailwiz_reader.wasm").read_bytes()
    if re.search(rb"(?i)(?:[A-Z]:[\\/](?:users|documents and settings)[\\/]|/(?:home|Users)/)", guest):
        raise ValueError("Rebuild the reader with path remapping to keep home directories private.")
    config = app.settings()
    number = app.version()
    assert app.repository() == "https://github.com/BatchRouter/MailWiz"
    assert config["preview"] and config["more-jobs"]
    assert app.universal(config)
    systems = set(config["systems"])
    assert systems == set(app.SYSTEMS) == set(ewz.TARGETS)
    assert set(app.scripts(config)) == {"install.ps1", "install.sh"}
    expected = app.files(config) | app.scripts(config) | {app.checksums(config)}
    assert len(expected) == 22
    assert "MailWiz-Setup.ewz" in expected
    for system in systems:
        filename = app.archive(config, system)
        assert filename in expected
    table = downloads.table(config, number, app.repository())
    for guide in (Path("README.md"), Path(f"docs/releases/{number}.md")):
        if table.strip() not in guide.read_text(encoding="utf-8"):
            raise ValueError(f"{guide} needs the current app.py downloads table")
    print(f"{len(expected)} release assets and both download tables verified.")
    return config, number


def fixture(config, number, work, binary):
    """Feed inert archive layouts through the real recipe builder. Never launch them."""
    dist = work / "dist"
    dist.mkdir()
    for system in config["systems"]:
        filename = dist / app.archive(config, system)
        payload = ("MailWiz packaging fixture for " + system).encode()
        if system.startswith("windows"):
            with zipfile.ZipFile(filename, "w") as archive:
                archive.writestr("mailwiz.exe", payload)
        else:
            with tarfile.open(filename, "w:gz") as archive:
                program = "MailWiz.app/Contents/MacOS/mailwiz" if system.startswith("macos") else "mailwiz"
                info = tarfile.TarInfo(program)
                info.mode = 0o755
                info.size = len(payload)
                archive.addfile(info, io.BytesIO(payload))
    layout = work / "staging"
    layout.mkdir()
    recipe = ewz.recipe(config, number, dist, layout)
    assert recipe["id"] == "com.batchrouter.mailwiz" and recipe["version"] == number
    assert {s["target"] for s in recipe["sources"]} == set(ewz.TARGETS.values())
    for item in recipe["sources"]:
        assert (layout / item["root"] / item["entry"]).exists()
    print("All six ExeWiz entry paths resolve.")
    if binary is None:
        return
    if not binary.is_file() or binary.name != "mailwiz.exe":
        raise ValueError("Supply the local Windows x64 mailwiz.exe")
    with zipfile.ZipFile(dist / app.archive(config, "windows-x64"), "w", zipfile.ZIP_DEFLATED) as archive:
        archive.write(binary, "mailwiz.exe")
        for document in ("README.md", "LICENSE", "NOTICE"):
            archive.write(document, document)
    config = dict(config, systems=["windows-x64"])
    recipe = ewz.recipe(config, number, dist, work)
    (work / "recipe.json").write_text(json.dumps(recipe), encoding="utf-8")
    bundle = dist / "MailWiz-Setup.ewz"
    print("Fixture only. ExeWiz stages the files without executing them.", flush=True)
    subprocess.run(["ewiz", "pack", work / "recipe.json", "--output", bundle, "--platform-specific", "--test"], check=True)
    subprocess.run(["ewiz", "inspect", bundle], check=True)
    subprocess.run(["ewiz", "test", bundle, "--json"], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--windows-fixture", type=Path, help="Local Windows x64 mailwiz.exe to test with ExeWiz")
    args = parser.parse_args()
    if not __debug__:
        sys.exit("Run the contract checks with Python assertions enabled.")
    with tempfile.TemporaryDirectory() as temp:
        config, number = verify_contract()
        fixture(config, number, Path(temp), args.windows_fixture)
