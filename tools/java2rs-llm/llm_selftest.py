#!/usr/bin/env python3
"""Offline self-test for java2rs-llm using a local mock chat-completions server."""
from __future__ import annotations
import json, subprocess, sys, tempfile, threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
MAIN = HERE / "main.py"


def make_server():
    state = {"calls": 0, "mode": "ok", "seen": []}

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_POST(self):
            n = int(self.headers.get("Content-Length", "0"))
            body = json.loads(self.rfile.read(n))
            state["calls"] += 1
            state["seen"].append({
                "path": self.path, "auth": self.headers.get("Authorization"),
                "model": body.get("model"), "messages": body.get("messages"),
            })
            if state["mode"] == "500":
                self.send_response(500); self.end_headers(); self.wfile.write(b"mock failure"); return
            if state["mode"] == "bad":
                content = json.dumps({"rust": "", "explanation": "cannot", "confidence": 0})
            else:
                content = json.dumps({"rust": "return jInt(7);", "explanation": "mock", "confidence": 0.9})
            raw = json.dumps({"choices": [{"message": {"role": "assistant", "content": content}}]}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(raw)))
            self.end_headers(); self.wfile.write(raw)

    srv = HTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv, state


def run_tool(args):
    return subprocess.run([sys.executable, str(MAIN), *args], capture_output=True, text=True)


def main() -> int:
    srv, state = make_server()
    port = srv.server_address[1]
    url = f"http://127.0.0.1:{port}/v1/chat/completions"
    checks = []
    with tempfile.TemporaryDirectory(prefix="j2r-llm-selftest-") as td:
        td = Path(td)
        src = td / "src" / "com" / "example"
        src.mkdir(parents=True)
        (src / "NativeTest.java").write_text(
            "package com.example;\npublic class NativeTest {\n    private native int answer();\n}\n", encoding="utf-8")
        out = td / "out"
        base = [str(td / "src"), "-o", str(out), "--llm-url", url, "--llm-key", "test-key", "--llm-model", "mock-model"]
        p1 = run_tool(base)
        r1 = json.loads((out / "llm-report.json").read_text())
        rs1 = (out / "src" / "classes" / "com__example__NativeTest.rs").read_text()
        checks += [
            ("exit code 0", p1.returncode == 0, p1.stderr[-300:]),
            ("one request", state["calls"] == 1, state["calls"]),
            ("endpoint path", state["seen"][-1]["path"] == "/v1/chat/completions", state["seen"][-1]["path"]),
            ("auth header", state["seen"][-1]["auth"] == "Bearer test-key", state["seen"][-1]["auth"]),
            ("model", state["seen"][-1]["model"] == "mock-model", state["seen"][-1]["model"]),
            ("prompt contains java context", "NativeTest.java" in state["seen"][-1]["messages"][1]["content"], ""),
            ("applied inline", r1["applied"] == 1 and "LLM-ASSISTED" in rs1 and "jInt(7)" in rs1, r1["applied"]),
            ("backup exists", (out / ".llm-backup" / "src" / "classes" / "com__example__NativeTest.rs").exists(), ""),
        ]
        # second run uses cache and makes no new HTTP request
        p2 = run_tool(base)
        r2 = json.loads((out / "llm-report.json").read_text())
        checks.append(("cache hit", p2.returncode == 0 and state["calls"] == 1 and r2["cache_hits"] == 1,
                       (state["calls"], r2["cache_hits"])))
        # HTTP 500 fallback keeps MANUAL output
        state["mode"] = "500"
        out2 = td / "out-fail"
        p3 = run_tool([str(td / "src"), "-o", str(out2), "--llm-url", url, "--llm-model", "mock-model",
                       "--llm-retries", "0", "--llm-no-cache"])
        r3 = json.loads((out2 / "llm-report.json").read_text())
        rs3 = (out2 / "src" / "classes" / "com__example__NativeTest.rs").read_text()
        checks.append(("500 fallback", p3.returncode == 0 and r3["failed"] == 1 and "// MANUAL[" in rs3, r3["failed"]))
        # parse error becomes suggestion file, not inline mutation
        state["mode"] = "ok"
        badsrc = td / "bad" / "Bad.java"
        badsrc.parent.mkdir(parents=True)
        badsrc.write_text("public class Bad { void broken( { }\n", encoding="utf-8")
        out3 = td / "out-bad"
        p4 = run_tool([str(td / "bad"), "-o", str(out3), "--llm-url", url, "--llm-model", "mock-model",
                       "--llm-no-cache"])
        r4 = json.loads((out3 / "llm-report.json").read_text())
        suggestions = list((out3 / "llm_suggestions").glob("*.rs")) if (out3 / "llm_suggestions").exists() else []
        checks.append(("parse-error suggestion", p4.returncode == 1 and r4["suggested"] == 1 and len(suggestions) == 1,
                       (r4["suggested"], len(suggestions))))
        # offline mode never calls the server
        before = state["calls"]
        p5 = run_tool([str(td / "src"), "-o", str(td / "out-offline")])
        r5 = json.loads((td / "out-offline" / "report.json").read_text())
        checks.append(("offline no network", p5.returncode == 0 and state["calls"] == before and r5["llm"]["enabled"] is False,
                       state["calls"] - before))
        # --llm without URL is a clear argument error
        p6 = run_tool([str(td / "src"), "-o", str(td / "out-nourl"), "--llm"])
        checks.append(("missing url rejected", p6.returncode == 2 and "--llm-url" in p6.stderr, p6.returncode))
    srv.shutdown()
    ok = True
    for name, passed, detail in checks:
        print(("PASS" if passed else "FAIL"), name, detail if not passed else "")
        ok = ok and bool(passed)
    print(f"selftest: {sum(1 for _, p, _ in checks if p)}/{len(checks)} passed")
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
