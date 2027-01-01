"""Check the release version or bump all Brago crates together."""
import argparse
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CRATES = {"brago", "brago-core", "brago-mcp", "brago-server"}


def check(tag=None):
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version=1"], cwd=ROOT
    ))
    packages = {p["name"]: p for p in metadata["packages"]}
    if packages.keys() != CRATES:
        raise SystemExit(f"Unexpected workspace members: {sorted(packages)}")
    version = packages["brago"]["version"]
    for name, package in packages.items():
        if package["version"] != version:
            raise SystemExit(f"{name} must match brago {version}")
        for dep in package["dependencies"]:
            if dep["name"] in CRATES and dep["req"] != "=" + version:
                raise SystemExit(f"{name} must pin {dep['name']} to ={version}")
    if tag is not None and tag != "v" + version:
        raise SystemExit(f"Expected tag v{version}, got {tag}")
    return version


def bump(version):
    old = check()
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", version):
        raise SystemExit("Use a release version such as 0.1.1")
    manifest, lock = ROOT / "Cargo.toml", ROOT / "Cargo.lock"
    original, locked = manifest.read_text(), lock.read_bytes()
    # Limit replacements to the workspace version and internal dependency pins.
    updated, count = re.subn(
        rf'^version = "{re.escape(old)}"$', f'version = "{version}"', original, flags=re.M
    )
    if count != 1:
        raise SystemExit("Expected one workspace version in Cargo.toml")
    for name in sorted(CRATES - {"brago"}):
        updated, count = re.subn(
            rf'^({re.escape(name)} = .*?version = "=){re.escape(old)}"',
            lambda match: match[1] + version + '"', updated, flags=re.M,
        )
        if count != 1:
            raise SystemExit(f"Expected one workspace pin for {name}")
    try:
        manifest.write_text(updated)
        subprocess.run(["cargo", "update", "--workspace", "--offline"], cwd=ROOT, check=True)
        check("v" + version)
    except (Exception, SystemExit, KeyboardInterrupt):
        manifest.write_text(original)
        lock.write_bytes(locked)
        raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options = parser.add_mutually_exclusive_group()
    options.add_argument("--tag", help="Require an exact tag such as v0.1.1")
    options.add_argument("--bump", help="Update Cargo.toml and Cargo.lock together")
    args = parser.parse_args()
    if args.bump is not None:
        bump(args.bump)
    print(check(args.tag))
