#!/usr/bin/env python3
"""Run java2rs on the agreed stress corpus and compile every generated crate.

Usage:
    python3 stress_suite.py --repo <graft-gh> --src <stress-src> --out <stress-out>
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

MODS = [
    ("dynamiccrosshair", "简单组", "Crendgrim/DynamicCrosshair"),
    ("minihud", "简单组", "sakura-ryoko/minihud"),
    ("tweakeroo", "简单组", "sakura-ryoko/tweakeroo"),
    ("carpet", "简单组", "gnembon/fabric-carpet"),
    ("baritone", "简单组", "cabaletta/baritone"),
    ("jade", "简单组", "Snownee/Jade"),
    ("journeymap_src", "简单组", "JourneyMap (CFR decompile)"),
    ("viafabricplus", "困难组", "ViaVersion/ViaFabricPlus"),
    ("mcef_montoyo", "困难组", "montoyo/mcef"),
]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", required=True)
    ap.add_argument("--src", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--no-translate", action="store_true")
    args = ap.parse_args()
    repo = Path(args.repo).resolve()
    src_root = Path(args.src).resolve()
    out_root = Path(args.out).resolve()
    out_root.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    env["PATH"] = str(Path.home() / ".cargo/bin") + ":" + env.get("PATH", "")

    results = []
    for mod, group, upstream in MODS:
        src = src_root / mod
        out = out_root / mod
        t0 = time.time()
        if not args.no_translate:
            p = subprocess.run(
                [sys.executable, "main.py", str(src), "-o", str(out)],
                cwd=repo / "tools" / "java2rs", env=env,
                capture_output=True, text=True,
            )
            if p.returncode not in (0, 1):
                results.append({"mod": mod, "group": group, "upstream": upstream,
                                "status": "translate-crash", "stderr": p.stderr[-2000:]})
                print(f"[suite] {mod}: translate crashed: {p.stderr[-500:]}", flush=True)
                continue
            if p.returncode == 1:
                print(f"[suite] {mod}: note parse errors reported", flush=True)
        translate_sec = round(time.time() - t0, 2)
        report_path = out / "report.json"
        report = json.loads(report_path.read_text(encoding="utf-8")) if report_path.exists() else {}
        rust_lines = 0
        for f in (out / "src").rglob("*.rs"):
            rust_lines += sum(1 for _ in f.open(encoding="utf-8", errors="replace"))
        t1 = time.time()
        cmd = [
            "rustc", "--edition", "2024", "--crate-type", "lib", "--emit=metadata",
            "-A", "warnings",
            str(out / "src" / "lib.rs"),
            "--extern", f"graft={repo / 'target' / 'debug' / 'libgraft.rlib'}",
            "-L", f"dependency={repo / 'target' / 'debug'}",
            "-L", f"dependency={repo / 'target' / 'debug' / 'deps'}",
            "-o", str(out / f"{mod}.rmeta"),
        ]
        cp = subprocess.run(cmd, env=env, capture_output=True, text=True)
        (out / "compile.log").write_text(cp.stderr, encoding="utf-8")
        compile_sec = round(time.time() - t1, 2)
        errors = [ln for ln in cp.stderr.splitlines() if ln.startswith("error")]
        f = report.get("files", {})
        tr = report.get("translation", {})
        st = report.get("stats", {})
        row = {
            "mod": mod,
            "group": group,
            "upstream": upstream,
            "status": "ok" if cp.returncode == 0 else "compile-failed",
            "translate_sec": translate_sec,
            "compile_sec": compile_sec,
            "java_files": f.get("java_files", 0),
            "parsed_files": f.get("parsed_files", 0),
            "parse_errors": f.get("parse_errors", 0),
            "types": f.get("types", 0),
            "methods": st.get("methods", 0),
            "statements": st.get("statements", 0),
            "expressions": st.get("expressions", 0),
            "rust_lines": rust_lines,
            "manual_issues": tr.get("manual_issues", 0),
            "manual_by_kind": tr.get("manual_by_kind", {}),
            "mixin_auto_entries": tr.get("mixin_auto_entries", 0),
            "syntax_auto": tr.get("syntax_auto", {}),
            "mapped_calls": sum((tr.get("mapped_fabric_calls") or {}).values()),
            "mapped_fabric_calls": tr.get("mapped_fabric_calls", {}),
            "dynamic_symbols": tr.get("bridge_dynamic_symbols", 0),
            "compile_errors": len(errors),
            "compile_error_head": errors[:10],
            "compile_ok": cp.returncode == 0,
        }
        results.append(row)
        print(f"[suite] {mod}: {row['status']} files={row['java_files']} types={row['types']} "
              f"manual={row['manual_issues']} mapped={row['mapped_calls']} "
              f"rust={rust_lines} lines compile={compile_sec}s", flush=True)

    manual_by_kind: dict[str, int] = {}
    syntax_totals: dict[str, int] = {}
    for r in results:
        for k, v in (r.get("manual_by_kind") or {}).items():
            manual_by_kind[k] = manual_by_kind.get(k, 0) + int(v)
        for k, v in (r.get("syntax_auto") or {}).items():
            syntax_totals[k] = syntax_totals.get(k, 0) + int(v)
        syntax_totals["mixin_yaml_entries"] = syntax_totals.get("mixin_yaml_entries", 0) + int(r.get("mixin_auto_entries", 0))
    summary = {
        "schema_version": 1,
        "generated_at": time.strftime("%Y-%m-%d %H:%M:%S"),
        "compiler": "rustc --edition 2024 --crate-type lib --emit=metadata",
        "results": results,
        "totals": {
            "mods": len(results),
            "compile_ok": sum(1 for r in results if r.get("compile_ok")),
            "java_files": sum(r.get("java_files", 0) for r in results),
            "parsed_files": sum(r.get("parsed_files", 0) for r in results),
            "types": sum(r.get("types", 0) for r in results),
            "methods": sum(r.get("methods", 0) for r in results),
            "statements": sum(r.get("statements", 0) for r in results),
            "expressions": sum(r.get("expressions", 0) for r in results),
            "rust_lines": sum(r.get("rust_lines", 0) for r in results),
            "manual_issues": sum(r.get("manual_issues", 0) for r in results),
            "manual_by_kind": manual_by_kind,
            "syntax_auto": syntax_totals,
            "mapped_calls": sum(r.get("mapped_calls", 0) for r in results),
        },
    }
    (out_root / "stress-summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(summary["totals"], ensure_ascii=False), flush=True)
    return 0 if summary["totals"]["compile_ok"] == summary["totals"]["mods"] else 1


if __name__ == "__main__":
    raise SystemExit(main())