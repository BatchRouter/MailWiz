"""Use BuildWiz's pinned desktop checks and include the separately locked decoder."""
import os
from pathlib import Path
import shutil
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
GUEST = ROOT / "crates/reader"
TARGET = "wasm32-unknown-unknown"
IN_TREE = {"mailwiz-agenda": "agenda", "mailwiz-delivery": "delivery", "mailwiz-signin": "signin"}


def external(packages):
    """Only our specific path crates are covered by the app's own license."""
    for package in packages:
        if package["source"] is not None:
            yield package
            continue
        name = package["name"]
        if name not in IN_TREE or Path(package["manifest_path"]).resolve() != (
            ROOT / "crates" / IN_TREE[name] / "Cargo.toml"
        ).resolve() or package["license"] != "Apache-2.0":
            raise ValueError(f"Unreviewed local dependency: {name}")


def documents(notices, target, folder, offline=False):
    """Render the active Rust trees of both the native executable and its embedded guest."""
    folder.mkdir(exist_ok=True, parents=True)
    desktop = notices.release_packages(target, os.environ.get("APP_FEATURES", ""), offline)
    # BuildWiz uses its ROOT for cargo, but always reads the shared rules from packaging/.
    host = notices.ROOT
    try:
        notices.ROOT = GUEST
        reader = notices.release_packages(TARGET, "", offline)
    finally:
        notices.ROOT = host
    packages = {}
    for package in [*external(desktop), *external(reader)]:
        packages[package["id"]] = package
    text = notices.render(target, list(packages.values()))
    line = """Includes the dependencies of the bundled mailwiz-reader (wasm32-unknown-unknown).
Reader Rust Standard Library 1.100.1
  Copyright The Rust Project Developers and contributors.
  Apache-2.0 OR MIT, with exceptions described by the Rust Project.
  Source notice: https://github.com/rust-lang/rust/blob/1.100.1/COPYRIGHT
  Release manifest: https://static.rust-lang.org/dist/channel-rust-1.100.1.toml"""
    (folder / "THIRD-PARTY-NOTICES.txt").write_text(
        f"{line}\n\n{text}", encoding="utf-8", newline="\n"
    )
    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
    shutil.copyfile(Path(sysroot) / "share/doc/rust/COPYRIGHT-library.html", folder / "RUST-COPYRIGHT.html")
    for name in ("LICENSE", "NOTICE", "README.md"):
        shutil.copyfile(ROOT / name, folder / name)


def restore_empty_settings(app, config):
    """The Windows child process can lose empty variables across the command boundary."""
    for name, value in app.environment(config, app.version()).items():
        if not value:
            os.environ.setdefault(name, "")


def main():
    os.chdir(ROOT)
    sys.path.insert(0, os.environ["BUILDWIZ"])
    import app

    config = app.settings()
    restore_empty_settings(app, config)
    import notices
    # Delegate packaging and install checks to the standard single-app path.
    standard = {k: v for k, v in config.items() if not k.startswith("own.")}
    if sys.argv[1:] == ["test"]:
        app.run("cargo", "fmt", "--all", "--", "--check")
        app.run("cargo", "clippy", "--locked", "--all-targets", *app.features(), "--", "-D", "warnings")
        app.run("cargo", "test", "--locked", *app.features())
    elif sys.argv[1:] == ["universal"]:
        app.pack(standard, "macos", "universal")
        app.check(standard, "macos", "universal")
    elif len(sys.argv) == 3 and sys.argv[1] == "build":
        name = sys.argv[2]
        system, kind = name.split("-", 1)
        target = app.SYSTEMS[name][1]
        app.run("cargo", "build", "--locked", "--release", "--target", target, *app.features())
        exe = app.built(system, kind) / ("mailwiz.exe" if system == "windows" else "mailwiz")
        app.run(exe, "--self-check", timeout=60)
        documents(notices, target, ROOT / "target/documents")
        app.pack(standard, system, kind)
        app.check(standard, system, kind)
    else:
        sys.exit("Expected test, build SYSTEM or universal")


if __name__ == "__main__":
    main()
