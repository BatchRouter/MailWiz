"""Exercise BuildWiz's exact notice rules for every supported target."""
import os
import sys
import pack

sys.path.insert(0, os.environ["BUILDWIZ"])
import app
os.environ.update(app.environment(app.settings(), app.version()))
import notices

if __name__ == "__main__":
    systems = sys.argv[1:] or app.settings()["systems"]
    missing = {}
    checked = set()
    for system in systems:
        for folder, target in [(pack.ROOT, app.SYSTEMS[system][1]), (pack.GUEST, pack.TARGET)]:
            if target in checked:
                continue
            checked.add(target)
            notices.ROOT = folder
            deps = list(pack.external(notices.release_packages(target, "", False)))
            print(system, target, len(deps), "external dependencies", flush=True)
            for dep in deps:
                try:
                    notices.package_notices(dep, notices.checked_sources())
                except ValueError as exc:
                    missing.setdefault(str(exc), dep["manifest_path"])
    for problem, source in missing.items():
        print(problem, source)
    if missing:
        sys.exit(1)
