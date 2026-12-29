#!/usr/bin/env python3
"""Download release assets listed in a .release/*.json manifest, verify hashes, and publish a GitHub Release with gh.

Requires: gh CLI authenticated (GH_TOKEN) with contents: write on the current repository.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def run(cmd: list[str], **kw) -> subprocess.CompletedProcess:
    print("+", " ".join(cmd), flush=True)
    return subprocess.run(cmd, check=False, text=True, **kw)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("manifest", help="Path to .release/<version>.json")
    ap.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY", "QiuJunawa/relink-h"))
    ap.add_argument("--target", default=os.environ.get("GITHUB_SHA", "main"))
    args = ap.parse_args()

    manifest = json.loads(Path(args.manifest).read_text(encoding="utf-8"))
    tag = manifest["tag"]
    title = manifest["title"]
    notes_file = manifest["notes_file"]
    prerelease = bool(manifest.get("prerelease", False))

    with tempfile.TemporaryDirectory() as td:
        work = Path(td)
        sums: list[str] = []
        downloaded: list[Path] = []
        for asset in manifest["assets"]:
            name = asset["name"]
            dest = work / name
            print(f"[release] downloading {name} from {asset['url']}", flush=True)
            req = urllib.request.Request(asset["url"], headers={"User-Agent": "relink-h-release/1.0"})
            with urllib.request.urlopen(req, timeout=180) as r, dest.open("wb") as f:
                shutil.copyfileobj(r, f)
            actual = sha256(dest)
            expected = asset["sha256"].lower()
            if actual != expected:
                print(f"error: sha256 mismatch for {name}: expected {expected}, got {actual}", file=sys.stderr)
                return 1
            print(f"[release] verified {name}: {dest.stat().st_size} bytes, sha256={actual}", flush=True)
            sums.append(f"{actual}  {name}")
            downloaded.append(dest)

        sums_file = work / "SHA256SUMS.txt"
        sums_file.write_text("\n".join(sums) + "\n", encoding="utf-8")
        downloaded.append(sums_file)

        # Create or update the release metadata.
        view = run(["gh", "release", "view", tag, "--repo", args.repo])
        if view.returncode != 0:
            create = ["gh", "release", "create", tag, "--repo", args.repo, "--target", args.target,
                      "--title", title, "--notes-file", notes_file]
            if prerelease:
                create.append("--prerelease")
            r = run(create)
            if r.returncode != 0:
                return r.returncode
        else:
            edit = ["gh", "release", "edit", tag, "--repo", args.repo, "--title", title,
                    "--notes-file", notes_file]
            if prerelease:
                edit.append("--prerelease")
            else:
                edit.append("--latest=false")
            r = run(edit)
            if r.returncode != 0:
                return r.returncode

        upload = ["gh", "release", "upload", tag, "--repo", args.repo, "--clobber"] + [str(p) for p in downloaded]
        r = run(upload)
        if r.returncode != 0:
            return r.returncode

        print(f"[release] published {tag}: {', '.join(p.name for p in downloaded)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
