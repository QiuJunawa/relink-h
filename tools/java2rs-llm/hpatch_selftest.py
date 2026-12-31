#!/usr/bin/env python3
"""Self-test for java2rs-llm automatic .hpatch packaging (no Rust/Windows needed).

Uses a fake relink-h executable that records the argv it receives and creates
the requested --out / --apply-out files.  Also checks the CLI validation paths
and single/batch output naming.
"""
from __future__ import annotations

import json
import os
import stat
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
MAIN = HERE / "main.py"

passed = 0
failed = 0


def check(name: str, cond: bool, detail: str = "") -> None:
    global passed, failed
    if cond:
        passed += 1
        print(f"PASS {name}")
    else:
        failed += 1
        print(f"FAIL {name} {detail}")


FAKE_PY = r'''#!/usr/bin/env python3
import json, sys
from pathlib import Path
argv = sys.argv[1:]
out = None
apply_out = None
for i, a in enumerate(argv):
    if a == "--out" and i + 1 < len(argv):
        out = argv[i + 1]
    if a == "--apply-out" and i + 1 < len(argv):
        apply_out = argv[i + 1]
log = Path(sys.argv[0]).with_suffix(".argv.json")
log.write_text(json.dumps(argv), encoding="utf-8")
if "FAIL" in str(argv):
    print("fake relink-h failure", file=sys.stderr)
    sys.exit(3)
if out:
    Path(out).parent.mkdir(parents=True, exist_ok=True)
    Path(out).write_bytes(b"FAKE-HPATCH")
if apply_out:
    Path(apply_out).parent.mkdir(parents=True, exist_ok=True)
    Path(apply_out).write_bytes(b"FAKE-EXE")
print("fake relink-h ok")
'''


def make_fake_relink_h(tmp: Path) -> Path:
    py = tmp / "fake_relink_h.py"
    py.write_text(FAKE_PY, encoding="utf-8")
    if os.name == "nt":
        bat = tmp / "fake_relink_h.bat"
        bat.write_text(f'@"{sys.executable}" "{py}" %*\r\n', encoding="utf-8")
        return bat
    sh = tmp / "fake_relink_h"
    sh.write_text(f"#!/bin/sh\nexec \"{sys.executable}\" \"{py}\" \"$@\"\n", encoding="utf-8")
    sh.chmod(sh.stat().st_mode | stat.S_IEXEC)
    return sh


def make_api_dir(tmp: Path) -> Path:
    d = tmp / "api" / "release"
    d.mkdir(parents=True)
    (d / "libgraft.rlib").write_bytes(b"rlib")
    (d / "libgraft_abi.rlib").write_bytes(b"rlib")
    return d


def run_cli(args: list[str]) -> subprocess.CompletedProcess:
    return subprocess.run(
        [sys.executable, str(MAIN)] + args,
        capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=60,
    )


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="j2r_hpatch_") as td:
        tmp = Path(td)
        src = tmp / "src" / "com" / "example"
        src.mkdir(parents=True)
        (src / "Hello.java").write_text(
            "package com.example;\npublic class Hello { public static int add(int a, int b) { return a + b; } }\n",
            encoding="utf-8",
        )
        baseline = tmp / "horizon.exe"
        baseline.write_bytes(b"MZ-fake-baseline")
        smap = tmp / "horizon.map"
        smap.write_text("fake map\n", encoding="utf-8")
        api = make_api_dir(tmp)
        fake = make_fake_relink_h(tmp)
        fake_log = fake.with_suffix(".argv.json")
        rustc = tmp / "rustc"
        rustc.write_bytes(b"fake")

        # 1) single mod default output + verify + apply-out auto + extra flags
        out1 = tmp / "out1"
        p = run_cli([
            str(tmp / "src"), "-o", str(out1),
            "--hpatch", "--hpatch-baseline", str(baseline), "--hpatch-map", str(smap),
            "--hpatch-relink-h", str(fake), "--hpatch-api-lib-dir", str(api),
            "--hpatch-rustc", str(rustc), "--hpatch-obj-dir", str(tmp / "obj"),
            "--hpatch-verify", "--hpatch-keep-aslr",
        ])
        check("single exit 0", p.returncode == 0, p.stdout + p.stderr)
        report = json.loads((out1 / "report.json").read_text(encoding="utf-8"))
        hp = report.get("hpatch", {})
        check("single hpatch ok", hp.get("ok") is True, str(hp))
        patch1 = out1 / "src.hpatch"
        check("single default patch path", hp.get("patch") == str(patch1.resolve()) and patch1.read_bytes() == b"FAKE-HPATCH")
        auto_exe = out1 / "src-moded.exe"
        check("verify auto apply-out", hp.get("apply_out") == str(auto_exe.resolve()) and auto_exe.read_bytes() == b"FAKE-EXE")
        argv = json.loads(fake_log.read_text(encoding="utf-8"))
        def opt(name: str) -> str | None:
            return argv[argv.index(name) + 1] if name in argv else None
        check("argv has --api-lib-dir", opt("--api-lib-dir") == str(api.resolve()), str(argv))
        check("argv has --map", opt("--map") == str(smap.resolve()), str(argv))
        check("argv has --rustc", opt("--rustc") == str(rustc), str(argv))
        check("argv has --target/--edition", opt("--target") == "x86_64-pc-windows-msvc" and opt("--edition") == "2024", str(argv))
        check("argv has --obj-dir", opt("--obj-dir") == str((tmp / "obj").resolve()), str(argv))
        check("argv has --verify/--keep-aslr", "--verify" in argv and "--keep-aslr" in argv, str(argv))
        check("generated java_compat.rs exists", (out1 / "src" / "java_compat.rs").is_file())
        lib_rs = (out1 / "src" / "lib.rs").read_text(encoding="utf-8")
        check("lib.rs uses bundled runtime", "mod java_compat;" in lib_rs and "use crate::java_compat::*;" in lib_rs)

        # 2) explicit .hpatch path and explicit apply-out
        out2 = tmp / "out2"
        explicit_patch = tmp / "custom" / "my.hpatch"
        explicit_exe = tmp / "custom" / "my-moded.exe"
        p = run_cli([
            str(tmp / "src"), "-o", str(out2),
            "--hpatch-baseline", str(baseline), "--hpatch-relink-h", str(fake),
            "--hpatch-api-lib-dir", str(api), "--hpatch-rustc", str(rustc),
            "--hpatch-out", str(explicit_patch), "--hpatch-apply-out", str(explicit_exe),
        ])
        check("explicit paths exit 0", p.returncode == 0, p.stdout + p.stderr)
        report = json.loads((out2 / "report.json").read_text(encoding="utf-8"))
        check("explicit patch path", report["hpatch"].get("patch") == str(explicit_patch) and explicit_patch.is_file())
        check("explicit apply-out path", report["hpatch"].get("apply_out") == str(explicit_exe) and explicit_exe.is_file())

        # 3) hpatch-out as directory
        out3 = tmp / "out3"
        patch_dir = tmp / "patchdir"
        p = run_cli([
            str(tmp / "src"), "-o", str(out3),
            "--hpatch-baseline", str(baseline), "--hpatch-relink-h", str(fake),
            "--hpatch-api-lib-dir", str(api), "--hpatch-rustc", str(rustc),
            "--hpatch-out", str(patch_dir),
        ])
        check("patch dir exit 0", p.returncode == 0, p.stdout + p.stderr)
        report = json.loads((out3 / "report.json").read_text(encoding="utf-8"))
        check("patch dir resolves <dir>/<id>.hpatch", report["hpatch"].get("patch") == str((patch_dir / "src.hpatch").resolve()))

        # 4) missing baseline -> validation error exit 2
        p = run_cli([str(tmp / "src"), "-o", str(tmp / "out4"), "--hpatch"])
        check("missing baseline rejected", p.returncode == 2 and "hpatch-baseline" in p.stderr, p.stderr)

        # 5) missing api lib dir -> validation error exit 2
        empty_api = tmp / "empty_api"
        empty_api.mkdir()
        p = run_cli([
            str(tmp / "src"), "-o", str(tmp / "out5"), "--hpatch-baseline", str(baseline),
            "--hpatch-relink-h", str(fake), "--hpatch-api-lib-dir", str(empty_api),
        ])
        check("bad api-lib-dir rejected", p.returncode == 2 and "libgraft.rlib" in p.stderr, p.stderr)

        # 6) fake relink-h failure -> exit 1, report records error, no patch
        bad_baseline = tmp / "FAIL-baseline.exe"
        bad_baseline.write_bytes(b"MZ")
        out6 = tmp / "out6"
        p = run_cli([
            str(tmp / "src"), "-o", str(out6),
            "--hpatch-baseline", str(bad_baseline), "--hpatch-relink-h", str(fake),
            "--hpatch-api-lib-dir", str(api), "--hpatch-rustc", str(rustc),
        ])
        check("relink-h failure exit 1", p.returncode == 1, p.stdout + p.stderr)
        report = json.loads((out6 / "report.json").read_text(encoding="utf-8"))
        check("failure recorded", report["hpatch"].get("ok") is False and report["hpatch"].get("returncode") == 3)
        check("no patch on failure", not (out6 / "src.hpatch").exists())

        # 7) batch path helpers
        sys.path.insert(0, str(HERE))
        from hpatch_support import HPatchConfig, HPatchError, resolve_patch_out, resolve_apply_out  # noqa: E402
        cfg = HPatchConfig(baseline=str(baseline), relink_h=str(fake), api_lib_dir=str(api),
                           out=str(tmp / "bp"), apply_out=str(tmp / "be"), verify=True)
        bp = resolve_patch_out(cfg, tmp / "moddir", "my-mod", multi=True)
        be = resolve_apply_out(cfg, bp, "my-mod", multi=True)
        check("batch patch naming", bp == (tmp / "bp" / "my-mod.hpatch").resolve(), str(bp))
        check("batch exe naming", be == (tmp / "be" / "my-mod-moded.exe").resolve(), str(be))
        cfg_bad = HPatchConfig(baseline=str(baseline), relink_h=str(fake), out=str(tmp / "bad.hpatch"))
        try:
            resolve_patch_out(cfg_bad, tmp / "moddir", "my-mod", multi=True)
            ok = False
        except HPatchError:
            ok = True
        check("batch rejects .hpatch file out", ok)

    print(f"\nselftest: {passed}/{passed + failed} passed")
    return 0 if failed == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
