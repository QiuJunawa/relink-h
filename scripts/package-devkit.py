#!/usr/bin/env python3
"""Package the Relink-H DevKit and standalone java2rs program.

Usage:
    python3 scripts/package-devkit.py [--version 0.1.2] [--out-dir dist]

Outputs (inside --out-dir):
    relink-h-devkit-v<version>.zip
    java2rs-v<version>.zip
    SHA256SUMS.txt
"""
from __future__ import annotations

import argparse
import hashlib
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

DEVKIT_TOP_FILES = [
    "Cargo.toml", "Cargo.lock", ".gitignore", "README.md", "DEVKIT.md",
    "RELEASE_NOTES.md", "GraftWiki.md", "LICENSE",
]
DEVKIT_DIRS = [
    "LICENSES", "baseline", "crates", "docs", "extras", "scripts", "templates", "tools/java2rs",
]
SKIP_PARTS = {"__pycache__", ".relink", "target", ".git"}


def copy_tree(src: Path, dst: Path) -> None:
    for p in src.rglob("*"):
        rel = p.relative_to(src)
        if any(part in SKIP_PARTS for part in rel.parts):
            continue
        if p.is_dir():
            continue
        if p.suffix in {".pyc", ".pyo"}:
            continue
        target = dst / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(p, target)


def build_java2rs_pyz(out_file: Path) -> None:
    """Build a single-file executable zipapp from tools/java2rs."""
    src = ROOT / "tools" / "java2rs"
    with tempfile.TemporaryDirectory() as td:
        pkg = Path(td) / "app"
        pkg.mkdir()
        for py in src.glob("*.py"):
            shutil.copy2(py, pkg / py.name)
        # zipapp runs __main__.py; main.py already inserts its own directory into sys.path.
        (pkg / "__main__.py").write_text(
            "from main import main\nraise SystemExit(main())\n", encoding="utf-8"
        )
        out_file.parent.mkdir(parents=True, exist_ok=True)
        import zipapp
        zipapp.create_archive(pkg, target=out_file, interpreter="/usr/bin/env python3", compressed=True)
        out_file.chmod(out_file.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def write_wrappers(bin_dir: Path) -> None:
    sh = bin_dir / "java2rs"
    sh.write_text('#!/usr/bin/env sh\nset -eu\nexec python3 "$(dirname "$0")/java2rs.pyz" "$@"\n', encoding="utf-8")
    sh.chmod(sh.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    cmd = bin_dir / "java2rs.cmd"
    cmd.write_text('@echo off\r\npython "%~dp0java2rs.pyz" %*\r\n', encoding="utf-8")


def zip_dir(root: Path, archive: Path) -> None:
    archive.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for p in sorted(root.rglob("*")):
            if p.is_file():
                zf.write(p, p.relative_to(root.parent).as_posix())


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def smoke_test(pyz: Path) -> None:
    with tempfile.TemporaryDirectory() as td:
        td = Path(td)
        src = td / "src" / "demo"
        src.mkdir(parents=True)
        (src / "Demo.java").write_text(
            "package demo;\npublic class Demo {\n"
            "    public static void main(String[] args) {\n"
            "        System.out.println(\"hello from java2rs\");\n"
            "    }\n}\n", encoding="utf-8")
        out = td / "out"
        subprocess.run([sys.executable, str(pyz), str(src.parent), "-o", str(out)], check=True)
        assert (out / "src" / "lib.rs").is_file(), "java2rs.pyz smoke test did not generate src/lib.rs"
        assert (out / "report.json").is_file(), "java2rs.pyz smoke test did not generate report.json"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--version", default="0.1.2")
    ap.add_argument("--out-dir", default=str(ROOT / "dist"))
    ap.add_argument("--no-smoke-test", action="store_true")
    args = ap.parse_args()
    ver = args.version
    out_dir = Path(args.out_dir).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory() as td:
        td = Path(td)
        pyz = td / "java2rs.pyz"
        build_java2rs_pyz(pyz)
        if not args.no_smoke_test:
            smoke_test(pyz)

        # ---- DevKit ----
        devkit = td / f"relink-h-devkit-v{ver}"
        devkit.mkdir()
        for name in DEVKIT_TOP_FILES:
            shutil.copy2(ROOT / name, devkit / name)
        for name in DEVKIT_DIRS:
            copy_tree(ROOT / name, devkit / name)
        # version docs should match the requested version
        for doc_name in ("DEVKIT.md", "RELEASE_NOTES.md"):
            p = devkit / doc_name
            if p.exists():
                p.write_text(p.read_text(encoding="utf-8").replace("0.1.2", ver), encoding="utf-8")
        bin_dir = devkit / "bin"
        bin_dir.mkdir()
        shutil.copy2(pyz, bin_dir / "java2rs.pyz")
        (bin_dir / "java2rs.pyz").chmod(0o755)
        write_wrappers(bin_dir)
        devkit_zip = out_dir / f"relink-h-devkit-v{ver}.zip"
        zip_dir(devkit, devkit_zip)

        # ---- standalone java2rs ----
        j2r = td / f"java2rs-v{ver}"
        j2r.mkdir()
        shutil.copy2(pyz, j2r / "java2rs.pyz")
        (j2r / "java2rs.pyz").chmod(0o755)
        write_wrappers(j2r)
        shutil.copy2(ROOT / "tools" / "java2rs" / "README.md", j2r / "README.md")
        shutil.copy2(ROOT / "LICENSE", j2r / "LICENSE")
        copy_tree(ROOT / "LICENSES", j2r / "LICENSES")
        (j2r / "USAGE.txt").write_text(
            f"java2rs v{ver} standalone (requires Python 3.9+)\n\n"
            "POSIX:   ./java2rs <java-source-root> -o <out-dir>\n"
            "Windows: java2rs.cmd <java-source-root> -o <out-dir>\n"
            "or:      python3 java2rs.pyz <java-source-root> -o <out-dir>\n\n"
            "生成 src/lib.rs、src/classes/**.rs、graft.mixin.yaml、relink.mod.toml、report.json/report.md。\n"
            "无法自动等价的内容会在生成 Rust 注释中以 // MANUAL[文件:行号] 标出并汇总到报告。\n",
            encoding="utf-8",
        )
        j2r_zip = out_dir / f"java2rs-v{ver}.zip"
        zip_dir(j2r, j2r_zip)

    sums = []
    for archive in (devkit_zip, j2r_zip):
        sums.append(f"{sha256(archive)}  {archive.name}")
    (out_dir / "SHA256SUMS.txt").write_text("\n".join(sums) + "\n", encoding="utf-8")
    for archive in (devkit_zip, j2r_zip):
        print(f"[package-devkit] {archive.name}: {archive.stat().st_size} bytes, sha256={sha256(archive)}")
    print(f"[package-devkit] SHA256SUMS.txt -> {out_dir / 'SHA256SUMS.txt'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
