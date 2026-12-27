#!/usr/bin/env python3
"""Generate docs/fabric-api-inventory.yaml from a Fabric API source checkout.

Usage:
    python3 scripts/fabric_inventory.py --fabric-src /path/to/fabric \
        --out docs/fabric-api-inventory.yaml

The inventory records every Fabric API module, its version (from gradle.properties),
API Java file/type/method counts, and the public API type names. It is the coverage
baseline used by scripts/check_graft_map.py and translate_suggestions.exe.
"""
from __future__ import annotations

import argparse
import re
import subprocess
from pathlib import Path

import yaml

TYPE_RE = re.compile(
    r"^\s*public\s+(?:static\s+)?(?:final\s+|abstract\s+|sealed\s+|non-sealed\s+)*"
    r"(class|interface|enum|record|@interface)\s+([A-Za-z_][A-Za-z0-9_]*)"
)
METHOD_RE = re.compile(
    r"^\s*public\s+(?:static\s+)?(?:final\s+)?(?:synchronized\s+)?"
    r"(?:<[^>]+>\s+)?(?:[\w.$<>\[\], ?]+\s+)+([A-Za-z_][A-Za-z0-9_]*)\s*\("
)


def module_version(props: dict[str, str], module: str) -> str | None:
    for key in (f"{module}-version",):
        if key in props:
            return props[key]
    # fabric-api uses e.g. fabric-renderer-indigo-version or fabric-api-bom-version
    return None


def scan_module(root: Path, module_dir: Path, name: str, props: dict[str, str], client_only: bool) -> dict:
    files: list[Path] = []
    for src in ("src/main/java", "src/client/java"):
        base = module_dir / src
        if not base.exists():
            continue
        for path in base.rglob("*.java"):
            # only public API packages count toward the Fabric API surface
            parts = path.parts
            if "net" in parts and "fabricmc" in parts and "api" in parts:
                files.append(path)
    types: set[str] = set()
    methods = 0
    for path in files:
        text = path.read_text(encoding="utf-8", errors="ignore")
        for line in text.splitlines():
            m = TYPE_RE.match(line)
            if m:
                types.add(m.group(2))
            if METHOD_RE.match(line):
                methods += 1
    return {
        "name": name,
        "version": module_version(props, name),
        "dir": str(module_dir.relative_to(root)) if module_dir.is_relative_to(root) else str(module_dir),
        "client_only": client_only,
        "api_files": len(files),
        "api_types": sorted(types),
        "public_methods": methods,
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--fabric-src", required=True)
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    root = Path(args.fabric_src).resolve()
    props: dict[str, str] = {}
    gp = root / "gradle.properties"
    gp_text = ""
    if gp.exists():
        gp_text = gp.read_text(encoding="utf-8", errors="ignore")
    else:
        try:
            gp_text = subprocess.check_output(
                ["git", "-C", str(root), "show", "HEAD:gradle.properties"], text=True
            )
        except Exception:
            gp_text = ""
    for line in gp_text.splitlines():
        if "=" in line and not line.lstrip().startswith("#"):
            k, v = line.split("=", 1)
            props[k.strip()] = v.strip()

    commit = "unknown"
    try:
        commit = subprocess.check_output(
            ["git", "-C", str(root), "rev-parse", "HEAD"], text=True
        ).strip()
    except Exception:
        pass

    module_dirs: list[tuple[str, Path, str]] = []
    try:
        tree = subprocess.check_output(
            ["git", "-C", str(root), "ls-tree", "--name-only", "HEAD"], text=True
        ).splitlines()
        for entry in tree:
            if entry.startswith("fabric-"):
                p = root / entry
                if p.is_dir():
                    module_dirs.append((entry, p, entry))
                else:
                    # metadata-only module (bom/catalog): still include in inventory
                    module_dirs.append((entry, p, entry))
        if "deprecated" in tree:
            dep_tree = subprocess.check_output(
                ["git", "-C", str(root), "ls-tree", "--name-only", "HEAD", "deprecated/"], text=True
            ).splitlines()
            for entry in dep_tree:
                if entry.startswith("deprecated/fabric-"):
                    p = root / entry
                    module_dirs.append((entry.split("/")[-1], p, entry))
    except Exception:
        for p in sorted(root.glob("fabric-*")):
            module_dirs.append((p.name, p, p.name))
        for p in sorted((root / "deprecated").glob("fabric-*")):
            module_dirs.append((p.name, p, f"deprecated/{p.name}"))

    modules = []
    for name, module_dir, rel_dir in module_dirs:
        if not module_dir.exists():
            modules.append({
                "name": name,
                "version": module_version(props, name),
                "dir": rel_dir,
                "client_only": False,
                "api_files": 0,
                "api_types": [],
                "public_methods": 0,
            })
            continue
        client_only = (module_dir / "src/client/java").exists() and not (module_dir / "src/main/java").exists()
        modules.append(scan_module(root, module_dir, name, props, client_only))

    out = {
        "schema_version": 1,
        "fabric_api_version": props.get("version", "unknown"),
        "minecraft_version": props.get("minecraft_version", "unknown"),
        "source_commit": commit,
        "module_count": len(modules),
        "modules": modules,
    }
    Path(args.out).write_text(
        "# Generated by scripts/fabric_inventory.py. Do not edit by hand.\n"
        + yaml.safe_dump(out, sort_keys=False, allow_unicode=True, width=120),
        encoding="utf-8",
    )
    print(f"wrote {args.out}: {len(modules)} modules, "
          f"{sum(m['api_files'] for m in modules)} API files, "
          f"{sum(len(m['api_types']) for m in modules)} API types")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
