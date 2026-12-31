#!/usr/bin/env python3
"""java2rs-llm command line entry.

Offline deterministic translation is identical to java2rs.  Adding
``--llm-url`` enables a network post-pass that sends remaining MANUAL items
to your own OpenAI-compatible AI endpoint and merges the returned Rust.

Input can be a Java source directory, a single ``.jar``, or a directory of
compiled ``.jar`` mods.  Jar inputs are automatically decompiled with CFR
(the first run downloads CFR if needed), then translated per jar.

Usage:
    python3 main.py <java-source-root | jar | jar-dir> -o <out-dir> \
        [--llm-url URL --llm-key KEY --llm-model MODEL]

The tool parses every `.java` file under the source root and emits a `no_std`
Graft-ready Rust crate skeleton plus `report.json` / `report.md` /
`graft.mixin.yaml` / `relink.mod.toml`.  With LLM enabled it also writes
`llm-report.json`, backups under `.llm-backup/`, and suggestions under
`llm_suggestions/`.
"""
from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

from parser import ParseError, parse_java  # noqa: E402
from lexer import LexError  # noqa: E402
from translator import Translator  # noqa: E402
from llm import LLMError, config_from_args, run_llm_assist  # noqa: E402
from jar_support import (  # noqa: E402
    JarSupportError,
    archive_previous_top_level,
    build_jar_plans,
    detect_jars,
)
from hpatch_support import (  # noqa: E402
    HPatchConfig,
    HPatchError,
    build_parser_group as build_hpatch_parser_group,
    make_hpatch_config,
    package_hpatch,
)


def collect_java_files(root: Path) -> list[Path]:
    files: list[Path] = []
    for p in root.rglob("*.java"):
        rel = p.relative_to(root).as_posix()
        low = rel.lower()
        if "/build/" in "/" + low or "/.gradle/" in low or "/out/" in low or "/.git/" in low:
            continue
        files.append(p)
    return sorted(files)


def build_parser() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(prog="java2rs-llm")
    ap.add_argument("source", help="Java source root, a .jar file, or a directory containing .jar mods")
    ap.add_argument("-o", "--out", required=True, help="Output directory")
    ap.add_argument("--parse-only", action="store_true", help="Only parse and report parse errors (Java source trees)")
    g = ap.add_argument_group("LLM-assisted translation (optional, network required)")
    g.add_argument("--llm", action="store_true", help="Enable LLM-assisted translation (also enabled when --llm-url is set)")
    g.add_argument("--llm-url", default=None,
                   help="Own OpenAI-compatible endpoint: full .../chat/completions URL or base URL (env J2R_LLM_URL)")
    g.add_argument("--llm-key", default=None,
                   help="API key (env J2R_LLM_KEY / J2R_LLM_API_KEY / LLM_API_KEY / OPENAI_API_KEY; optional for local endpoints)")
    g.add_argument("--llm-model", default=None, help="Model name (env J2R_LLM_MODEL; default gpt-4o-mini)")
    g.add_argument("--llm-auth-header", default=None, help="Auth header name (default Authorization; env J2R_LLM_AUTH_HEADER)")
    g.add_argument("--llm-auth-prefix", default=None, help="Auth value prefix (default 'Bearer '; env J2R_LLM_AUTH_PREFIX)")
    g.add_argument("--llm-timeout", type=float, default=None, help="Request timeout seconds (default 60; env J2R_LLM_TIMEOUT)")
    g.add_argument("--llm-temperature", type=float, default=0.1, help="Sampling temperature (default 0.1)")
    g.add_argument("--llm-max-tokens", type=int, default=1024, help="max_tokens sent to the model (default 1024, <=0 omits)")
    g.add_argument("--llm-max-items", type=int, default=200, help="At most N MANUAL items per run (0 = all; default 200)")
    g.add_argument("--llm-retries", type=int, default=1, help="Retries on transient HTTP/network errors (default 1)")
    g.add_argument("--llm-no-cache", action="store_true", help="Disable .java2rs-llm-cache.json")
    j = ap.add_argument_group("Jar input / CFR decompilation")
    j.add_argument("--jar-cfr", default=None, help="Path to cfr-0.152.jar (env J2R_CFR_JAR; auto-download to cache if omitted)")
    j.add_argument("--jar-java", default=None, help="Path to java executable (env J2R_JAVA / JAVA_HOME; auto-detected)")
    j.add_argument("--jar-timeout", type=float, default=300.0, help="CFR timeout per jar in seconds (default 300)")
    j.add_argument("--merge-jars", action="store_true",
                   help="Merge all input jars into one translation unit (includes dependency mods in the same machine-code mod)")
    build_hpatch_parser_group(ap)
    return ap


def translate_tree(root: Path, out: Path, args: argparse.Namespace, llm_cfg,
                   hpatch_cfg: HPatchConfig | None = None,
                   multi: bool = False) -> tuple[int, dict, dict | None]:
    out.mkdir(parents=True, exist_ok=True)
    t0 = time.time()
    files = collect_java_files(root)
    if not files:
        print(f"[java2rs-llm] warning: no .java files under {root}", file=sys.stderr)
    tr = Translator(root, out)
    parse_errors: dict[str, str] = {}
    parsed = 0
    for i, p in enumerate(files, 1):
        rel = p.relative_to(root).as_posix()
        try:
            src = p.read_text(encoding="utf-8", errors="replace")
            if src.startswith("\ufeff"):
                src = src[1:]
            unit = parse_java(src, rel)
            lines = src.splitlines()
            tr.add_unit(unit, rel, lines)
            parsed += 1
        except (ParseError, LexError) as e:
            msg = str(e)
            if "line" not in msg.lower():
                msg = f"line 1: {msg}"
            parse_errors[rel] = msg
        except RecursionError as e:
            parse_errors[rel] = f"line 1: recursion limit exceeded: {e}"
        if i % 200 == 0:
            print(f"[java2rs] parsed {i}/{len(files)} files...", file=sys.stderr)
    tr.parse_errors = parse_errors
    # source_files_total is normally incremented in add_unit; failed files must
    # still count toward java_files so parsed_files cannot go negative.
    tr.source_files_total = len(files)

    if args.parse_only:
        summary = {
            "root": str(root),
            "files": len(files),
            "parsed": parsed,
            "parse_errors": parse_errors,
            "elapsed_sec": round(time.time() - t0, 2),
        }
        print(json.dumps(summary, ensure_ascii=False, indent=2))
        return (0 if not parse_errors else 1), summary, None

    report = tr.translate()
    report["elapsed_sec"] = round(time.time() - t0, 2)
    report["source_root"] = str(root)
    report["output_dir"] = str(out)
    report["tool"] = "java2rs-llm"
    report["llm"] = {"enabled": False}
    (out / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    llm_summary = None
    if llm_cfg is not None:
        llm_summary = run_llm_assist(root, out, report, llm_cfg)
        report["elapsed_sec"] = round(time.time() - t0, 2)
        (out / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"[java2rs-llm] {root.name}: parsed {parsed}/{len(files)} files, "
          f"types {report['files']['types']}, manual {report['translation']['manual_issues']}, "
          f"mapped calls {sum(report['translation']['mapped_fabric_calls'].values())}, "
          f"elapsed {report['elapsed_sec']}s -> {out}")
    if llm_summary is not None:
        print(f"[java2rs-llm] LLM: applied {llm_summary['applied']}, suggested {llm_summary['suggested']}, "
              f"failed {llm_summary['failed']}, remaining manual {report['translation']['remaining_manual_issues']}")
    rc = 0 if not parse_errors else 1
    if hpatch_cfg is not None:
        hp = package_hpatch(out, report, hpatch_cfg, multi=multi)
        report["hpatch"] = hp
        report["elapsed_sec"] = round(time.time() - t0, 2)
        (out / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
        if not hp.get("ok"):
            rc = 1
    return rc, report, llm_summary


def run_jar_batch(root: Path, out: Path, jars: list[Path], args: argparse.Namespace, llm_cfg,
                  hpatch_cfg: HPatchConfig | None = None) -> int:
    if args.parse_only:
        print("error: --parse-only 仅支持 Java 源码目录；jar 输入会自动先反编译", file=sys.stderr)
        return 2
    try:
        plans, cfr, java = build_jar_plans(
            root, out, jars,
            cfr_explicit=args.jar_cfr, java_explicit=args.jar_java,
            tool_dir=HERE, timeout=args.jar_timeout,
            merge_jars=getattr(args, "merge_jars", False),
        )
    except JarSupportError as e:
        print(f"error: {e}", file=sys.stderr)
        return 2
    out.mkdir(parents=True, exist_ok=True)
    single = len(plans) == 1
    backup = None
    if not single:
        backup = archive_previous_top_level(out)
        if backup is not None:
            print(f"[java2rs-llm] 已把旧的顶层输出移动到: {backup}", file=sys.stderr)

    results: list[dict] = []
    all_rc = 0
    for i, plan in enumerate(plans, 1):
        row = {
            "index": i,
            "jar": plan.jar.name,
            "jar_path": str(plan.jar),
            "source_dir": str(plan.source_dir),
            "output_dir": str(plan.output_dir),
            "decompile_ok": plan.decompile_ok,
            "decompile_error": plan.decompile_error,
            "status": "decompile-failed" if not plan.decompile_ok else "ok",
        }
        print(f"[java2rs-llm] ({i}/{len(plans)}) {plan.jar.name}: "
              f"{'decompiled ' + str(plan.java_files) + ' java files' if plan.decompile_ok else 'DECOMPILE FAILED'}",
              file=sys.stderr)
        if not plan.decompile_ok:
            all_rc = 1
            results.append(row)
            if single:
                (out / "report.json").write_text(json.dumps({"tool": "java2rs-llm", "jar": plan.jar.name,
                                                              "error": plan.decompile_error}, ensure_ascii=False, indent=2),
                                                 encoding="utf-8")
            continue
        rc, report, llm_summary = translate_tree(plan.source_dir, plan.output_dir, args, llm_cfg,
                                                 hpatch_cfg=hpatch_cfg, multi=not single)
        if single:
            report["jar_source"] = str(plan.jar)
            (out / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
        row.update({
            "java_files": report["files"]["java_files"],
            "parsed_files": report["files"]["parsed_files"],
            "parse_errors": report["files"]["parse_errors"],
            "types": report["files"]["types"],
            "manual_issues": report["translation"]["manual_issues"],
            "mapped_calls": sum(report["translation"]["mapped_fabric_calls"].values()),
            "llm_applied": llm_summary["applied"] if llm_summary else 0,
            "llm_suggested": llm_summary["suggested"] if llm_summary else 0,
            "llm_failed": llm_summary["failed"] if llm_summary else 0,
            "status": "ok" if report["files"]["parse_errors"] == 0 else "parse-errors",
        })
        hp = report.get("hpatch")
        if hp:
            row["hpatch_ok"] = bool(hp.get("ok"))
            row["hpatch_patch"] = hp.get("patch")
            if hp.get("error"):
                row["hpatch_error"] = hp.get("error")
            if not hp.get("ok"):
                row["status"] = "hpatch-failed"
        results.append(row)
        if rc != 0:
            all_rc = 1
    if single:
        return all_rc

    ok_rows = [r for r in results if r.get("status") in ("ok", "parse-errors")]
    totals = {
        "jars": len(results),
        "decompiled": sum(1 for r in results if r.get("decompile_ok")),
        "translated": len(ok_rows),
        "parse_errors": sum(r.get("parse_errors", 0) for r in ok_rows),
        "java_files": sum(r.get("java_files", 0) for r in ok_rows),
        "types": sum(r.get("types", 0) for r in ok_rows),
        "manual_issues": sum(r.get("manual_issues", 0) for r in ok_rows),
        "llm_applied": sum(r.get("llm_applied", 0) for r in ok_rows),
        "llm_suggested": sum(r.get("llm_suggested", 0) for r in ok_rows),
        "llm_failed": sum(r.get("llm_failed", 0) for r in ok_rows),
        "hpatch_succeeded": sum(1 for r in results if r.get("hpatch_ok")),
        "hpatch_failed": sum(1 for r in results if "hpatch_ok" in r and not r.get("hpatch_ok")),
    }
    summary = {
        "tool": "java2rs-llm",
        "mode": "jar-batch",
        "source_root": str(root),
        "output_dir": str(out),
        "cfr": str(cfr),
        "java": java,
        "previous_output_backup": str(backup) if backup else None,
        "llm_enabled": llm_cfg is not None,
        "totals": totals,
        "jars": results,
    }
    (out / "jar-batch-summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
    lines = [
        "# java2rs-llm jar 批量转译报告",
        "",
        f"- 输入：`{root}`（{len(results)} 个 jar）",
        f"- 反编译成功：{totals['decompiled']}/{totals['jars']}；翻译完成：{totals['translated']}",
        f"- Java 文件：{totals['java_files']}；解析失败：{totals['parse_errors']}；类型：{totals['types']}",
        f"- MANUAL：{totals['manual_issues']}；LLM 内联 {totals['llm_applied']}，建议 {totals['llm_suggested']}，失败 {totals['llm_failed']}",
    ]
    if hpatch_cfg is not None:
        lines.append(f"- .hpatch 打包成功：{totals['hpatch_succeeded']}；失败：{totals['hpatch_failed']}")
    lines += [
        "",
        "| Jar | 状态 | Java 文件 | 类型 | MANUAL | LLM 应用/建议/失败 | 输出目录 |",
        "| --- | --- | ---: | ---: | ---: | --- | --- |",
    ]
    for r in results:
        jarname = str(r["jar"]).replace("|", "\\|")
        outrel = Path(r["output_dir"]).name if Path(r["output_dir"]).resolve() != out.resolve() else "."
        hp_note = ""
        if r.get("hpatch_ok"):
            try:
                hp_note = f"；补丁 `{Path(r['hpatch_patch']).name}`"
            except Exception:
                hp_note = "；补丁已生成"
        elif "hpatch_ok" in r:
            hp_note = f"；补丁失败: {r.get('hpatch_error', '')}"
        lines.append(
            f"| {jarname} | `{r['status']}` | {r.get('java_files', 0)} | {r.get('types', 0)} | "
            f"{r.get('manual_issues', 0)} | {r.get('llm_applied', 0)}/{r.get('llm_suggested', 0)}/{r.get('llm_failed', 0)} | "
            f"`{outrel}`{hp_note} |"
        )
    (out / "report.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    (out / "report.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(totals, ensure_ascii=False))
    return all_rc


def main(argv: list[str] | None = None) -> int:
    ap = build_parser()
    args = ap.parse_args(argv)

    root = Path(args.source).resolve()
    out = Path(args.out).resolve()
    if not root.exists():
        print(f"error: source root not found: {root}", file=sys.stderr)
        return 2

    try:
        llm_cfg = config_from_args(args)
    except LLMError as e:
        print(f"error: {e}", file=sys.stderr)
        return 2
    try:
        hpatch_cfg = make_hpatch_config(args, source_path=root)
    except HPatchError as e:
        print(f"error: {e}", file=sys.stderr)
        return 2

    jars = detect_jars(root)
    if jars:
        return run_jar_batch(root, out, jars, args, llm_cfg, hpatch_cfg=hpatch_cfg)
    if not root.is_dir():
        print(f"error: source root is not a directory or .jar: {root}", file=sys.stderr)
        return 2
    rc, _, _ = translate_tree(root, out, args, llm_cfg, hpatch_cfg=hpatch_cfg, multi=False)
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
