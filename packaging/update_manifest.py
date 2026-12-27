#!/usr/bin/env python3
"""The signed-update directory of a release (spec 0022, step 7), from its archives:

    python3 packaging/update_manifest.py VERSION DIST OUT

takes swarm-agent-VERSION-<platform>.tar.gz / .zip from DIST, puts each platform's
swarm-agent and swarm-tray in OUT as plain files, and writes OUT/manifest.json with
every file's size and SHA-256. Sign the manifest next (examples/update-key.rs, or
`minisign -S`), then copy OUT to the coordinator's SWARM_AGENT_UPDATES directory.
Standard library only.
"""

import hashlib
import json
import re
import sys
import tarfile
import zipfile
from pathlib import Path

PLATFORMS = ("linux-x86_64", "linux-aarch64", "macos-universal", "windows-x86_64")
PROGRAMS = ("swarm-agent", "swarm-tray")


def members(archive: Path):
    """(name, bytes) of every regular file in a tarball or zip."""
    if archive.name.endswith(".tar.gz"):
        with tarfile.open(archive) as t:
            for m in t.getmembers():
                if m.isfile():
                    yield m.name, t.extractfile(m).read()
    else:
        with zipfile.ZipFile(archive) as z:
            for m in z.infolist():
                if not m.is_dir():
                    yield m.filename, z.read(m)


def build(version: str, dist: Path, out: Path) -> dict:
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise SystemExit(f"{version!r} is not MAJOR.MINOR.PATCH")
    out.mkdir(parents=True, exist_ok=True)
    platforms = {}
    for platform in PLATFORMS:
        ext = ".zip" if platform.startswith("windows") else ".tar.gz"
        archive = dist / f"swarm-agent-{version}-{platform}{ext}"
        if not archive.exists():
            print(f"no {archive.name}: {platform} gets no update", file=sys.stderr)
            continue
        exe = ".exe" if platform.startswith("windows") else ""
        found = {Path(name.replace("\\", "/")).name: body for name, body in members(archive)}
        files = []
        for program in PROGRAMS:
            body = found.get(program + exe)
            if body is None:
                if program == "swarm-agent":
                    raise SystemExit(f"{archive.name} has no swarm-agent{exe}")
                continue
            path = f"{program}-{version}-{platform}{exe}"
            (out / path).write_bytes(body)
            files.append({"name": program + exe, "path": path, "size": len(body),
                          "sha256": hashlib.sha256(body).hexdigest()})
        platforms[platform] = files
    # The installer for a computer room (spec 0051): the site offers it, the agents, who
    # look only for their own platform, pass over it.
    lab = dist / f"swarm-lab-{version}-windows-x86_64.msi"
    if lab.exists():
        body = lab.read_bytes()
        (out / lab.name).write_bytes(body)
        platforms["windows-lab"] = [{"name": "swarm-lab.msi", "path": lab.name, "size": len(body),
                                     "sha256": hashlib.sha256(body).hexdigest()}]
    if not platforms:
        raise SystemExit(f"no archives of {version} in {dist}")
    manifest = {"version": version, "platforms": platforms}
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    return manifest


if __name__ == "__main__":
    if len(sys.argv) != 4:
        raise SystemExit(__doc__)
    m = build(sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3]))
    for platform, files in m["platforms"].items():
        print(platform, ", ".join(f["name"] for f in files))
