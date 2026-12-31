#!/usr/bin/env python3
"""Automatic .hpatch packaging for java2rs-llm (calls relink-h build).

After translation (and optional LLM post-pass), java2rs-llm can invoke the
Relink-H CLI to compile the generated no_std crate object for Windows and pack
it into a .hpatch:

    python3 main.py <source|jar> -o <out> --hpatch \
        --hpatch-baseline <horizon.exe> \
        --hpatch-map <baseline.map> \
        --hpatch-api-lib-dir <.../target/x86_64-pc-windows-msvc/release> \
        [--hpatch-out <file-or-dir>] [--hpatch-apply-out <exe-or-dir>] \
        [--hpatch-verify] [--hpatch-keep-aslr] \
        [--hpatch-relink-h <relink-h.exe>] [--hpatch-rustc <rustc.exe>] \
        [--hpatch-target x86_64-pc-windows-msvc] [--hpatch-edition 2024]

Environment fallbacks (CLI flags win):
    J2R_HPATCH_BASELINE, J2R_HPATCH_MAP, J2R_GRAFT_API_LIB_DIR,
    J2R_RELINK_H, J2R_RUSTC, J2R_HPATCH_OUT, J2R_HPATCH_APPLY_OUT
"""
from __future__ import annotations

import json
import os
import shutil
import subprocess
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Optional


class HPatchError(RuntimeError):
    pass


@dataclass
class HPatchConfig:
    baseline: str
    relink_h: str
    api_lib_dir: Optional[str] = None
    map: Optional[str] = None
    out: Optional[str] = None
    rustc: Optional[str] = None
    target: str = "x86_64-pc-windows-msvc"
    edition: str = "2024"
    obj_dir: Optional[str] = None
    apply_out: Optional[str] = None
    verify: bool = False
    keep_aslr: bool = False
    timeout: float = 600.0
    discovered: dict[str, str] = field(default_factory=dict)


def build_parser_group(ap) -> None:
    """Register --hpatch-* options on the main argparse parser."""
    g = ap.add_argument_group("Automatic .hpatch packaging (relink-h build)")
    g.add_argument("--hpatch", action="store_true",
                   help="After translation, compile the generated mod and pack it into a .hpatch via relink-h build")
    g.add_argument("--hpatch-baseline", default=os.environ.get("J2R_HPATCH_BASELINE"),
                   help="Baseline Horizon exe for relink-h build --baseline (env J2R_HPATCH_BASELINE)")
    g.add_argument("--hpatch-out", default=os.environ.get("J2R_HPATCH_OUT"),
                   help="Output .hpatch path (single mod) or directory (jar batch); default <output_dir>/<mod_id>.hpatch")
    g.add_argument("--hpatch-map", default=os.environ.get("J2R_HPATCH_MAP"),
                   help="Optional baseline symbol map for relink-h build --map (env J2R_HPATCH_MAP)")
    g.add_argument("--hpatch-relink-h", default=os.environ.get("J2R_RELINK_H"),
                   help="Path to relink-h executable (env J2R_RELINK_H; auto-discovered if omitted)")
    g.add_argument("--hpatch-api-lib-dir", default=os.environ.get("J2R_GRAFT_API_LIB_DIR"),
                   help="Directory containing libgraft.rlib and libgraft_abi.rlib for the target "
                        "(env J2R_GRAFT_API_LIB_DIR; auto-discovered under target/<triple>/release if omitted)")
    g.add_argument("--hpatch-rustc", default=os.environ.get("J2R_RUSTC"),
                   help="rustc executable passed to relink-h build --rustc (env J2R_RUSTC; default: relink-h's rustc)")
    g.add_argument("--hpatch-target", default=os.environ.get("J2R_HPATCH_TARGET", "x86_64-pc-windows-msvc"),
                   help="rustc target triple passed to relink-h build --target (default x86_64-pc-windows-msvc)")
    g.add_argument("--hpatch-edition", default=os.environ.get("J2R_HPATCH_EDITION", "2024"),
                   help="Rust edition passed to relink-h build --edition (default 2024)")
    g.add_argument("--hpatch-obj-dir", default=os.environ.get("J2R_HPATCH_OBJ_DIR"),
                   help="Directory for compiled COFF objects (batches use <dir>/<mod_id>)")
    g.add_argument("--hpatch-apply-out", default=os.environ.get("J2R_HPATCH_APPLY_OUT"),
                   help="Optional moded exe path (single) or directory (batch) for relink-h build --apply-out; "
                        "implies --verify")
    g.add_argument("--hpatch-verify", action="store_true",
                   help="Pass --verify; if --hpatch-apply-out is omitted, apply to <patch-stem>-moded.exe and verify")
    g.add_argument("--hpatch-keep-aslr", action="store_true",
                   help="Pass --keep-aslr to relink-h build")
    g.add_argument("--hpatch-timeout", type=float, default=float(os.environ.get("J2R_HPATCH_TIMEOUT", "600")),
                   help="relink-h build timeout in seconds (default 600)")


def _hpatch_requested(args) -> bool:
    return bool(
        getattr(args, "hpatch", False)
        or getattr(args, "hpatch_baseline", None)
        or getattr(args, "hpatch_out", None)
        or getattr(args, "hpatch_map", None)
        or getattr(args, "hpatch_relink_h", None)
        or getattr(args, "hpatch_api_lib_dir", None)
        or getattr(args, "hpatch_apply_out", None)
        or getattr(args, "hpatch_verify", False)
    )


def _ancestor_dirs(*starts: Optional[Path], limit: int = 5) -> list[Path]:
    out: list[Path] = []
    seen: set[str] = set()
    for start in starts:
        if start is None:
            continue
        try:
            cur = start.resolve()
        except OSError:
            continue
        if cur.is_file():
            cur = cur.parent
        for _ in range(limit + 1):
            key = str(cur).lower() if os.name == "nt" else str(cur)
            if key not in seen:
                seen.add(key)
                out.append(cur)
            if cur.parent == cur:
                break
            cur = cur.parent
    return out


def _is_file(p: Path) -> bool:
    return p.is_file()


def find_relink_h(explicit: Optional[str], search_starts: list[Optional[Path]]) -> Optional[str]:
    if explicit:
        p = Path(explicit)
        if p.is_file():
            return str(p)
        found = shutil.which(explicit)
        if found:
            return found
        return None
    for env_name in ("J2R_RELINK_H", "RELINK_H"):
        val = os.environ.get(env_name)
        if val and Path(val).is_file():
            return val
    for name in ("relink-h.exe", "relink-h"):
        found = shutil.which(name)
        if found:
            return found
    exe = "relink-h.exe" if os.name == "nt" else "relink-h"
    for base in _ancestor_dirs(*search_starts):
        for rel in (exe, f"target/release/{exe}", f"target/debug/{exe}",
                    f"relink-dist/{exe}", f"graft/target/release/{exe}"):
            cand = base / rel
            if _is_file(cand):
                return str(cand)
    return None


def find_api_lib_dir(explicit: Optional[str], target: str, relink_h: Optional[str],
                     search_starts: list[Optional[Path]]) -> Optional[str]:
    def ok(d: Path) -> bool:
        return (d / "libgraft.rlib").is_file() and (d / "libgraft_abi.rlib").is_file()

    if explicit:
        p = Path(explicit)
        return str(p) if ok(p) else None
    val = os.environ.get("J2R_GRAFT_API_LIB_DIR")
    if val and ok(Path(val)):
        return val
    candidates: list[Path] = []
    if relink_h:
        rp = Path(relink_h).resolve()
        # target/release/relink-h -> target/<triple>/release
        for parent in list(rp.parents)[:4]:
            candidates.append(parent / "target" / target / "release")
            candidates.append(parent / "target" / target / "debug")
            candidates.append(parent / "graft" / "target" / target / "release")
            candidates.append(parent / "graft" / "target" / target / "debug")
        candidates.append(rp.parent / target / "release")
        candidates.append(rp.parent / target / "debug")
    for base in _ancestor_dirs(*search_starts):
        candidates.append(base / "target" / target / "release")
        candidates.append(base / "target" / target / "debug")
        candidates.append(base / "graft" / "target" / target / "release")
        candidates.append(base / "graft" / "target" / target / "debug")
    seen: set[str] = set()
    for cand in candidates:
        key = str(cand)
        if key in seen:
            continue
        seen.add(key)
        if ok(cand):
            return str(cand)
    return None


def find_rustc(explicit: Optional[str]) -> Optional[str]:
    if explicit:
        p = Path(explicit)
        if p.is_file():
            return str(p)
        found = shutil.which(explicit)
        if found:
            return found
        return None
    val = os.environ.get("J2R_RUSTC")
    if val and Path(val).is_file():
        return val
    exe = "rustc.exe" if os.name == "nt" else "rustc"
    found = shutil.which(exe) or shutil.which("rustc")
    if found:
        return found
    candidates: list[Path] = []
    homes = [Path.home()]
    cargo_home = os.environ.get("CARGO_HOME")
    if cargo_home:
        homes.insert(0, Path(cargo_home).parent)
    for h in homes:
        candidates.append(h / ".cargo" / "bin" / exe)
        candidates.append(h / ".rustup" / "toolchains")
    for cand in candidates:
        if cand.is_file():
            return str(cand)
        if cand.is_dir():
            for sub in sorted(cand.iterdir(), reverse=True):
                r = sub / "bin" / exe
                if r.is_file():
                    return str(r)
    return None


def make_hpatch_config(args, source_path: Optional[Path] = None) -> Optional[HPatchConfig]:
    """Validate CLI/env and return a config, or None when hpatch packaging is off."""
    if not _hpatch_requested(args):
        return None
    baseline = getattr(args, "hpatch_baseline", None)
    if not baseline:
        raise HPatchError(
            "启用 .hpatch 打包需要 --hpatch-baseline <Horizon 基线 exe>（或设置 J2R_HPATCH_BASELINE）"
        )
    bp = Path(baseline)
    if not bp.is_file():
        raise HPatchError(f"--hpatch-baseline 不存在: {bp}")
    search_starts: list[Optional[Path]] = [Path.cwd(), Path(__file__).resolve().parent, source_path]
    relink_h = find_relink_h(getattr(args, "hpatch_relink_h", None), search_starts)
    if not relink_h:
        raise HPatchError(
            "找不到 relink-h 可执行文件；请用 --hpatch-relink-h <relink-h.exe> 指定"
            "（或设置 J2R_RELINK_H，或把 relink-h 放到 PATH）"
        )
    target = getattr(args, "hpatch_target", None) or "x86_64-pc-windows-msvc"
    api_dir = find_api_lib_dir(getattr(args, "hpatch_api_lib_dir", None), target, relink_h, search_starts)
    if not api_dir:
        raise HPatchError(
            "找不到包含 libgraft.rlib 与 libgraft_abi.rlib 的目录；请用 --hpatch-api-lib-dir 指定，"
            f"例如 Graft 仓库执行 `cargo build --release -p graft-abi -p graft-api --target {target}` 后的 "
            f"target/{target}/release"
        )
    map_path = getattr(args, "hpatch_map", None)
    if map_path and not Path(map_path).is_file():
        raise HPatchError(f"--hpatch-map 不存在: {map_path}")
    rustc = find_rustc(getattr(args, "hpatch_rustc", None))
    if getattr(args, "hpatch_rustc", None) and not rustc:
        raise HPatchError(f"--hpatch-rustc 不存在: {getattr(args, 'hpatch_rustc', None)}")
    discovered = {"relink_h": relink_h, "api_lib_dir": api_dir}
    if rustc:
        discovered["rustc"] = rustc
    return HPatchConfig(
        baseline=str(bp),
        relink_h=relink_h,
        api_lib_dir=api_dir,
        map=str(Path(map_path)) if map_path else None,
        out=getattr(args, "hpatch_out", None),
        rustc=rustc,
        target=target,
        edition=getattr(args, "hpatch_edition", None) or "2024",
        obj_dir=getattr(args, "hpatch_obj_dir", None),
        apply_out=getattr(args, "hpatch_apply_out", None),
        verify=bool(getattr(args, "hpatch_verify", False) or getattr(args, "hpatch_apply_out", None)),
        keep_aslr=bool(getattr(args, "hpatch_keep_aslr", False)),
        timeout=float(getattr(args, "hpatch_timeout", 600.0) or 600.0),
        discovered=discovered,
    )


def _looks_like_file_path(p: str, suffix: str) -> bool:
    return p.lower().endswith(suffix) or (Path(p).exists() and Path(p).is_file())


def resolve_patch_out(cfg: HPatchConfig, mod_dir: Path, mod_id: str, multi: bool) -> Path:
    safe_id = "".join(c if (c.isalnum() or c in "._-") else "_" for c in mod_id) or mod_dir.name
    if not cfg.out:
        return (mod_dir / f"{safe_id}.hpatch").resolve()
    out = Path(cfg.out)
    if multi:
        if out.suffix.lower() == ".hpatch":
            raise HPatchError("多个 jar 批量打包时 --hpatch-out 必须是目录，不能是单个 .hpatch 文件")
        return (out / f"{safe_id}.hpatch").resolve()
    if out.exists() and out.is_dir():
        return (out / f"{safe_id}.hpatch").resolve()
    if cfg.out.endswith(("/", "\\")) or out.suffix == "":
        return (out / f"{safe_id}.hpatch").resolve()
    return out.resolve()


def resolve_apply_out(cfg: HPatchConfig, patch_path: Path, mod_id: str, multi: bool) -> Optional[Path]:
    safe_id = "".join(c if (c.isalnum() or c in "._-") else "_" for c in mod_id) or mod_id
    if cfg.verify and not cfg.apply_out:
        return patch_path.with_name(f"{patch_path.stem}-moded.exe")
    if not cfg.apply_out:
        return None
    out = Path(cfg.apply_out)
    if multi:
        if out.suffix.lower() == ".exe":
            raise HPatchError("多个 jar 批量打包时 --hpatch-apply-out 必须是目录，不能是单个 .exe 文件")
        return (out / f"{safe_id}-moded.exe").resolve()
    if out.exists() and out.is_dir():
        return (out / f"{safe_id}-moded.exe").resolve()
    if cfg.apply_out.endswith(("/", "\\")):
        return (out / f"{safe_id}-moded.exe").resolve()
    return out.resolve()


def resolve_obj_dir(cfg: HPatchConfig, mod_id: str, multi: bool) -> Optional[Path]:
    if not cfg.obj_dir:
        return None
    safe_id = "".join(c if (c.isalnum() or c in "._-") else "_" for c in mod_id) or mod_id
    base = Path(cfg.obj_dir)
    return (base / safe_id).resolve() if multi else base.resolve()


def package_hpatch(mod_dir: Path, report: dict[str, Any], cfg: HPatchConfig, multi: bool = False) -> dict[str, Any]:
    """Compile + pack one translated mod into .hpatch; returns a JSON-able result."""
    t0 = time.time()
    mod_id = str(report.get("mod", {}).get("id") or mod_dir.name)
    result: dict[str, Any] = {
        "enabled": True,
        "ok": False,
        "mod_id": mod_id,
        "mod_dir": str(mod_dir.resolve()),
        "baseline": cfg.baseline,
        "relink_h": cfg.relink_h,
        "api_lib_dir": cfg.api_lib_dir,
        "map": cfg.map,
        "verify": cfg.verify,
        "keep_aslr": cfg.keep_aslr,
    }
    try:
        patch_path = resolve_patch_out(cfg, mod_dir, mod_id, multi)
        patch_path.parent.mkdir(parents=True, exist_ok=True)
        apply_path = resolve_apply_out(cfg, patch_path, mod_id, multi)
        obj_dir = resolve_obj_dir(cfg, mod_id, multi)
        if apply_path is not None:
            apply_path.parent.mkdir(parents=True, exist_ok=True)
        if obj_dir is not None:
            obj_dir.mkdir(parents=True, exist_ok=True)
    except HPatchError as e:
        result["error"] = str(e)
        result["elapsed_sec"] = round(time.time() - t0, 2)
        print(f"[java2rs-llm] hpatch 打包失败 ({mod_id}): {e}", flush=True)
        return result

    result["patch"] = str(patch_path)
    if apply_path is not None:
        result["apply_out"] = str(apply_path)
    if obj_dir is not None:
        result["obj_dir"] = str(obj_dir)

    command: list[str] = [
        cfg.relink_h, "build",
        "--baseline", str(Path(cfg.baseline).resolve()),
        "--mod", str(mod_dir.resolve()),
        "--out", str(patch_path),
    ]
    if cfg.map:
        command += ["--map", str(Path(cfg.map).resolve())]
    if cfg.api_lib_dir:
        command += ["--api-lib-dir", str(Path(cfg.api_lib_dir).resolve())]
    if cfg.rustc:
        command += ["--rustc", cfg.rustc]
    if cfg.target:
        command += ["--target", cfg.target]
    if cfg.edition:
        command += ["--edition", cfg.edition]
    if obj_dir is not None:
        command += ["--obj-dir", str(obj_dir)]
    if apply_path is not None:
        command += ["--apply-out", str(apply_path)]
    if cfg.verify:
        command += ["--verify"]
    if cfg.keep_aslr:
        command += ["--keep-aslr"]
    result["command"] = command
    print(f"[java2rs-llm] hpatch: 正在打包 {mod_id} -> {patch_path} ...", flush=True)
    try:
        proc = subprocess.run(
            command,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=cfg.timeout,
        )
    except subprocess.TimeoutExpired as e:
        msg = f"relink-h build 超时（{cfg.timeout:g}s）"
        result["error"] = msg
        result["elapsed_sec"] = round(time.time() - t0, 2)
        result["log_tail"] = ((e.stdout or "") if isinstance(e.stdout, str) else "")[-4000:]
        print(f"[java2rs-llm] hpatch 打包失败 ({mod_id}): {msg}", flush=True)
        return result
    except OSError as e:
        msg = f"无法启动 relink-h: {e}"
        result["error"] = msg
        result["elapsed_sec"] = round(time.time() - t0, 2)
        print(f"[java2rs-llm] hpatch 打包失败 ({mod_id}): {msg}", flush=True)
        return result

    combined = (proc.stdout or "") + ("\n" + proc.stderr if proc.stderr else "")
    if proc.stdout:
        print(proc.stdout.rstrip())
    if proc.stderr and proc.stderr.strip():
        print(proc.stderr.rstrip())
    result["returncode"] = proc.returncode
    result["log_tail"] = combined[-6000:]
    result["elapsed_sec"] = round(time.time() - t0, 2)
    if proc.returncode == 0 and patch_path.is_file():
        result["ok"] = True
        result["patch_size"] = patch_path.stat().st_size
        if apply_path is not None and apply_path.is_file():
            result["apply_out_size"] = apply_path.stat().st_size
        print(f"[java2rs-llm] hpatch 打包成功: {patch_path} ({result['patch_size']} bytes)", flush=True)
    else:
        if proc.returncode == 0:
            msg = "relink-h 返回成功但未生成 .hpatch 文件"
        else:
            msg = f"relink-h build 退出码 {proc.returncode}"
        result["error"] = msg
        print(f"[java2rs-llm] hpatch 打包失败 ({mod_id}): {msg}", flush=True)
    return result


def write_json(path: Path, data: Any) -> None:
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")
