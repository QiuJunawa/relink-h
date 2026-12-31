"""Jar input support for java2rs-llm.

java2rs needs Java *source*.  This module lets java2rs-llm accept compiled
``.jar`` mod files (a single jar or a directory of jars), decompiles them with
CFR into a per-jar source tree, then returns a plan describing each jar's
source root and output directory for the normal translation pipeline.
"""
from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.request
import zipfile
from dataclasses import dataclass, field
from pathlib import Path

CFR_VERSION = "0.152"
CFR_URLS = (
    f"https://repo1.maven.org/maven2/org/benf/cfr/{CFR_VERSION}/cfr-{CFR_VERSION}.jar",
    f"https://www.benf.org/other/cfr/cfr-{CFR_VERSION}.jar",
)


class JarSupportError(RuntimeError):
    pass


@dataclass
class JarPlan:
    jar: Path
    source_dir: Path
    output_dir: Path
    decompile_ok: bool
    decompile_error: str = ""
    java_files: int = 0
    extra_jars: tuple[Path, ...] = field(default_factory=tuple)


def find_java(explicit: str | None = None) -> str:
    candidates: list[Path] = []
    if explicit:
        candidates.append(Path(explicit))
    if os.environ.get("J2R_JAVA"):
        candidates.append(Path(os.environ["J2R_JAVA"]))
    if os.environ.get("JAVA_HOME"):
        candidates.append(Path(os.environ["JAVA_HOME"]) / "bin" / ("java.exe" if os.name == "nt" else "java"))
    found = shutil.which("java")
    if found:
        candidates.append(Path(found))
    appdata = os.environ.get("APPDATA")
    if appdata:
        rt = Path(appdata) / ".minecraft" / "runtime"
        candidates.append(rt / "java-runtime-epsilon" / "bin" / "java.exe")
        if rt.is_dir():
            candidates.extend(sorted(rt.glob("*/bin/java.exe")))
    for c in candidates:
        try:
            if c.is_file():
                return str(c)
        except OSError:
            pass
    raise JarSupportError(
        "需要 Java 运行时来反编译 jar；请安装 Java 25 或设置 JAVA_HOME / --jar-java"
    )


def _cache_dir() -> Path:
    if os.name == "nt" and os.environ.get("LOCALAPPDATA"):
        base = Path(os.environ["LOCALAPPDATA"])
    else:
        base = Path.home() / ".cache"
    return base / "java2rs-llm"


def _download_file(url: str, dest: Path, timeout: float = 120.0) -> None:
    req = urllib.request.Request(url, headers={"User-Agent": "java2rs-llm/jar-support"})
    with urllib.request.urlopen(req, timeout=timeout) as r, dest.open("wb") as f:
        shutil.copyfileobj(r, f)


def find_cfr(explicit: str | None = None, tool_dir: Path | None = None) -> Path:
    candidates: list[Path] = []
    if explicit:
        candidates.append(Path(explicit))
    if os.environ.get("J2R_CFR_JAR"):
        candidates.append(Path(os.environ["J2R_CFR_JAR"]))
    if tool_dir is not None:
        candidates += [tool_dir / f"cfr-{CFR_VERSION}.jar", tool_dir / "cfr.jar", tool_dir / "bin" / "cfr.jar"]
    candidates += [
        Path.cwd() / f"cfr-{CFR_VERSION}.jar",
        Path.cwd() / "cfr.jar",
        _cache_dir() / f"cfr-{CFR_VERSION}.jar",
    ]
    for c in candidates:
        try:
            if c.is_file() and c.stat().st_size > 100_000:
                return c
        except OSError:
            pass
    # Download CFR once into the user cache (requires network; jars themselves
    # are usually distributed as bytecode, so decompilation is unavoidable).
    cache = _cache_dir() / f"cfr-{CFR_VERSION}.jar"
    cache.parent.mkdir(parents=True, exist_ok=True)
    errors: list[str] = []
    tmp = cache.with_suffix(".jar.part")
    for url in CFR_URLS:
        try:
            print(f"[java2rs-llm] 下载 CFR {CFR_VERSION}: {url}", file=sys.stderr)
            _download_file(url, tmp)
            if tmp.stat().st_size < 100_000:
                raise JarSupportError("downloaded CFR is unexpectedly small")
            tmp.replace(cache)
            return cache
        except Exception as e:  # try next mirror
            errors.append(f"{url}: {e}")
            try:
                if tmp.exists():
                    tmp.unlink()
            except OSError:
                pass
    raise JarSupportError(
        "找不到 CFR 反编译器且自动下载失败；请手动下载 cfr-0.152.jar 后用 --jar-cfr 指定。\n  "
        + "\n  ".join(errors)
    )


def detect_jars(source: Path) -> list[Path]:
    """Return jar inputs when source is a jar file or a jar-only directory."""
    if source.is_file() and source.suffix.lower() == ".jar":
        return [source]
    if not source.is_dir():
        return []
    # A normal Java source tree always wins over any jars beside it.
    if any(source.rglob("*.java")):
        return []
    jars = sorted(p for p in source.iterdir() if p.is_file() and p.suffix.lower() == ".jar")
    return jars


def _safe_name(stem: str, used: set[str]) -> str:
    s = re.sub(r'[<>:"/\\|?*\x00-\x1f]', "_", stem).strip(" .")
    s = s or "mod"
    if len(s) > 90:
        s = s[:90].rstrip(" .")
    base = s
    n = 2
    while s.lower() in used:
        s = f"{base}_{n}"
        n += 1
    used.add(s.lower())
    return s


def _clean_java_count(src_dir: Path) -> int:
    return sum(1 for _ in src_dir.rglob("*.java")) if src_dir.is_dir() else 0


def decompile_jar(jar: Path, src_dir: Path, cfr: Path, java: str, timeout: float = 300.0) -> tuple[bool, str, int]:
    if src_dir.exists():
        shutil.rmtree(src_dir)
    src_dir.mkdir(parents=True, exist_ok=True)
    cmd = [
        java, "-Xmx2G", "-jar", str(cfr), str(jar),
        "--outputdir", str(src_dir), "--silent", "true",
    ]
    print(f"[java2rs-llm] 反编译 jar: {jar.name}", file=sys.stderr)
    try:
        cp = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=timeout)
    except subprocess.TimeoutExpired:
        return False, f"CFR timeout after {timeout}s", _clean_java_count(src_dir)
    except OSError as e:
        return False, f"cannot run Java/CFR: {e}", _clean_java_count(src_dir)
    n = _clean_java_count(src_dir)
    if n == 0:
        err = (cp.stderr or cp.stdout or "").strip()
        return False, err[-1200:] or f"CFR exited {cp.returncode} with no .java output", 0
    return True, (cp.stderr or "").strip()[-500:], n


def extract_jar_metadata(jar: Path, src_dir: Path) -> None:
    """Copy Fabric metadata files (fabric.mod.json, mixin configs, AW) out of the jar.

    CFR only decompiles bytecode.  Without these root resource files java2rs cannot
    see Fabric entrypoints, so generated mods would compile but never run their
    onInitialize/onInitializeClient hooks.
    """
    try:
        with zipfile.ZipFile(jar) as zf:
            for info in zf.infolist():
                if info.is_dir():
                    continue
                name = info.filename.replace("\\", "/")
                if "/" in name:
                    continue
                low = name.lower()
                if low == "fabric.mod.json" or low.endswith(".accesswidener") or (
                    low.endswith(".json") and "mixin" in low
                ):
                    if info.file_size > 8_000_000:
                        continue
                    dest = src_dir / name
                    dest.parent.mkdir(parents=True, exist_ok=True)
                    dest.write_bytes(zf.read(info))
    except (OSError, zipfile.BadZipFile):
        return


def read_jar_mod_id(jar: Path) -> str:
    try:
        with zipfile.ZipFile(jar) as zf:
            raw = zf.read("fabric.mod.json").decode("utf-8", errors="replace")
        data = json.loads(raw)
        return str(data.get("id", "")) if isinstance(data, dict) else ""
    except Exception:
        return ""


def read_jar_depends(jar: Path) -> set[str]:
    try:
        with zipfile.ZipFile(jar) as zf:
            raw = zf.read("fabric.mod.json").decode("utf-8", errors="replace")
        data = json.loads(raw)
        dep = data.get("depends", {}) if isinstance(data, dict) else {}
        return set(dep.keys()) if isinstance(dep, dict) else set()
    except Exception:
        return set()


def _copy_tree_files(src: Path, dst: Path, suffixes: tuple[str, ...]) -> int:
    copied = 0
    for p in sorted(src.rglob("*")):
        if not p.is_file() or p.suffix.lower() not in suffixes:
            continue
        rel = p.relative_to(src)
        target = dst / rel
        if target.exists():
            continue
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(p, target)
        copied += 1
    return copied


def _build_merged_plan(out_dir: Path, jars: list[Path], cfr: Path, java: str,
                       timeout: float) -> JarPlan:
    used: set[str] = set()
    parts_dir = out_dir / "_sources" / "_merge_parts"
    part_dirs: list[tuple[Path, Path, str]] = []
    total_java = 0
    for jar in jars:
        name = _safe_name(jar.stem, used)
        part_dir = parts_dir / name
        ok, err, n = decompile_jar(jar, part_dir, cfr, java, timeout)
        if not ok:
            return JarPlan(jar=jar, source_dir=part_dir, output_dir=out_dir,
                           decompile_ok=False, decompile_error=f"{jar.name}: {err}",
                           java_files=n)
        extract_jar_metadata(jar, part_dir)
        part_dirs.append((jar, part_dir, name))
        total_java += n

    dep_ids: set[str] = set()
    for jar in jars:
        dep_ids |= read_jar_depends(jar)
    primary_idx = 0
    for i, jar in enumerate(jars):
        if read_jar_mod_id(jar) not in dep_ids:
            primary_idx = i
            break
    ordered = [part_dirs[primary_idx]] + [
        p for i, p in enumerate(part_dirs) if i != primary_idx
    ]

    merged_dir = out_dir / "_sources" / "merged"
    if merged_dir.exists():
        shutil.rmtree(merged_dir)
    merged_dir.mkdir(parents=True, exist_ok=True)
    merged_java = 0
    for idx, (jar, part_dir, name) in enumerate(ordered):
        merged_java += _copy_tree_files(part_dir, merged_dir, (".java",))
        meta_root = merged_dir if idx == 0 else merged_dir / "_jar_meta" / name
        src_fm = part_dir / "fabric.mod.json"
        if src_fm.is_file():
            meta_root.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src_fm, meta_root / "fabric.mod.json")
        for p in part_dir.iterdir():
            if not p.is_file():
                continue
            low = p.name.lower()
            if low == "fabric.mod.json":
                continue
            if low.endswith(".json") or low.endswith(".accesswidener"):
                meta_root.mkdir(parents=True, exist_ok=True)
                dest = meta_root / p.name
                if not dest.exists():
                    shutil.copy2(p, dest)

    primary_jar = ordered[0][0]
    return JarPlan(jar=primary_jar, source_dir=merged_dir, output_dir=out_dir,
                   decompile_ok=True, java_files=merged_java,
                   extra_jars=tuple(j for j, _, _ in ordered[1:]))


def build_jar_plans(root: Path, out_dir: Path, jars: list[Path], *,
                    cfr_explicit: str | None, java_explicit: str | None,
                    tool_dir: Path | None, timeout: float = 300.0,
                    merge_jars: bool = False) -> tuple[list[JarPlan], Path, str]:
    cfr = find_cfr(cfr_explicit, tool_dir)
    java = find_java(java_explicit)
    if merge_jars and len(jars) > 1:
        plan = _build_merged_plan(out_dir, jars, cfr, java, timeout)
        plan.source_dir.parent.mkdir(parents=True, exist_ok=True)
        return [plan], cfr, java
    used: set[str] = set()
    multi = len(jars) > 1
    plans: list[JarPlan] = []
    for jar in jars:
        name = _safe_name(jar.stem, used)
        src_dir = out_dir / "_sources" / name
        mod_out = (out_dir / name) if multi else out_dir
        ok, err, n = decompile_jar(jar, src_dir, cfr, java, timeout)
        if ok:
            extract_jar_metadata(jar, src_dir)
        plans.append(JarPlan(jar=jar, source_dir=src_dir, output_dir=mod_out,
                             decompile_ok=ok, decompile_error=err, java_files=n))
    return plans, cfr, java


def archive_previous_top_level(out_dir: Path) -> Path | None:
    """Move a previous top-level single-mod output aside before a multi-jar batch."""
    stale_names = [
        "src", "report.json", "report.md", "llm-report.json",
        "relink.mod.toml", "graft.mixin.yaml", "llm_suggestions",
        ".llm-backup", ".java2rs-llm-cache.json",
    ]
    existing = [out_dir / n for n in stale_names if (out_dir / n).exists()]
    if not existing:
        return None
    # Only archive if the previous output was the empty zero-java run or a
    # single-jar output; never touch _sources or per-jar directories.
    backup = out_dir / f"_previous_output_{time.strftime('%Y%m%d_%H%M%S')}"
    backup.mkdir(parents=True, exist_ok=True)
    for p in existing:
        shutil.move(str(p), str(backup / p.name))
    return backup
