#!/usr/bin/env python3
"""java2rs command line entry.

Usage:
    python3 main.py <java-source-root> -o <out-dir> [--stats-json path]

The tool parses every `.java` file under the source root and emits a `no_std`
Graft-ready Rust crate skeleton plus `report.json` / `report.md` /
`graft.mixin.yaml` / `relink.mod.toml`.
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


def collect_java_files(root: Path) -> list[Path]:
    files: list[Path] = []
    for p in root.rglob("*.java"):
        rel = p.relative_to(root).as_posix()
        low = rel.lower()
        if "/build/" in "/" + low or "/.gradle/" in low or "/out/" in low or "/.git/" in low:
            continue
        files.append(p)
    return sorted(files)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="java2rs")
    ap.add_argument("source", help="Java source root")
    ap.add_argument("-o", "--out", required=True, help="Output directory")
    ap.add_argument("--parse-only", action="store_true", help="Only parse and report parse errors")
    args = ap.parse_args(argv)

    root = Path(args.source).resolve()
    out = Path(args.out).resolve()
    if not root.is_dir():
        print(f"error: source root not found: {root}", file=sys.stderr)
        return 2
    out.mkdir(parents=True, exist_ok=True)

    t0 = time.time()
    files = collect_java_files(root)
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

    if args.parse_only:
        summary = {
            "root": str(root),
            "files": len(files),
            "parsed": parsed,
            "parse_errors": parse_errors,
            "elapsed_sec": round(time.time() - t0, 2),
        }
        print(json.dumps(summary, ensure_ascii=False, indent=2))
        return 0 if not parse_errors else 1

    report = tr.translate()
    report["elapsed_sec"] = round(time.time() - t0, 2)
    report["source_root"] = str(root)
    report["output_dir"] = str(out)
    (out / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"[java2rs] {root.name}: parsed {parsed}/{len(files)} files, "
          f"types {report['files']['types']}, manual {report['translation']['manual_issues']}, "
          f"mapped calls {sum(report['translation']['mapped_fabric_calls'].values())}, "
          f"elapsed {report['elapsed_sec']}s -> {out}")
    return 0 if not parse_errors else 1


if __name__ == "__main__":
    raise SystemExit(main())