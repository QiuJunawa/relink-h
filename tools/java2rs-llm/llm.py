"""LLM-assisted post-pass for java2rs.

The deterministic translator runs offline first.  When an OpenAI-compatible
chat-completions endpoint is configured, this module sends each remaining
``MANUAL`` item (plus the surrounding Java and generated Rust context) to the
user's own model and applies the returned Rust snippet where it is safe to do
so.

No provider is hard-coded: pass your own endpoint URL, API key and model name.
"""
from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

SYSTEM_PROMPT = """You are the LLM-assisted translator for Graft's java2rs tool.
Target crate conventions:
- Rust edition 2024, `#![no_std]`, `use graft::java::*;` is already in scope.
- Java values are represented by `JVal`. Generated methods look like:
  `pub fn name(this: JVal, __jargs: &[JVal]) -> JVal { ... }`.
- Common helpers: jNull(), jBool(bool), jInt(i32), jLong(i64), jFloat(f32),
  jDouble(f64), jStr(&'static str), jGet(obj, "field"), jSet(obj, "field", val),
  jCall(recv, "method", &[...]), jStaticCall("Class", "method", &[...]),
  jNew("Class", &[...]), jNewArr/jArrayFrom, jRawObj/jInit, jThrow(...).
- Keep existing signatures, braces, and fallback `jNull()` intact. Emit Rust
  statements/expressions that can replace the marked `// MANUAL[...]` comment
  block. If a Java value must be returned, write an explicit `return ...;`.
- For a native method, replace the marked comment block with a real host/JNI
  bridge stub or a safe fallback; do not invent Java APIs that are not in the
  provided context. Keep the code small and compilable.
- If you cannot produce safe Rust for the item, return an empty `rust` string.

Return ONE JSON object only, without markdown fences:
{"rust": "<Rust snippet or empty>", "explanation": "<short reason>", "confidence": 0.0}
"""


class LLMError(RuntimeError):
    pass


@dataclass
class LLMConfig:
    url: str
    model: str = "gpt-4o-mini"
    api_key: str = ""
    auth_header: str = "Authorization"
    auth_prefix: str = "Bearer "
    timeout: float = 60.0
    temperature: float = 0.1
    max_tokens: int = 1024
    max_items: int = 200
    retries: int = 1
    use_cache: bool = True

    def endpoint(self) -> str:
        u = self.url.strip()
        parts = urllib.parse.urlsplit(u)
        path = parts.path.rstrip("/")
        if path.endswith("/chat/completions"):
            return u
        if path.endswith("/v1"):
            new_path = path + "/chat/completions"
        else:
            new_path = path + "/v1/chat/completions"
        return urllib.parse.urlunsplit((parts.scheme, parts.netloc, new_path, parts.query, parts.fragment))


def config_from_args(args: Any) -> LLMConfig | None:
    url = getattr(args, "llm_url", None) or os.environ.get("J2R_LLM_URL", "")
    enabled = bool(getattr(args, "llm", False) or url)
    if not enabled:
        return None
    if not url:
        raise LLMError(
            "LLM 辅助转译需要 --llm-url（或环境变量 J2R_LLM_URL），"
            "例如 https://api.openai.com/v1/chat/completions"
        )
    key = (
        getattr(args, "llm_key", None)
        or os.environ.get("J2R_LLM_KEY")
        or os.environ.get("J2R_LLM_API_KEY")
        or os.environ.get("LLM_API_KEY")
        or os.environ.get("OPENAI_API_KEY")
        or ""
    )
    model = (
        getattr(args, "llm_model", None)
        or os.environ.get("J2R_LLM_MODEL")
        or "gpt-4o-mini"
    )
    return LLMConfig(
        url=url,
        model=model,
        api_key=key,
        auth_header=getattr(args, "llm_auth_header", None) or os.environ.get("J2R_LLM_AUTH_HEADER", "Authorization"),
        auth_prefix=getattr(args, "llm_auth_prefix", None) or os.environ.get("J2R_LLM_AUTH_PREFIX", "Bearer "),
        timeout=float(getattr(args, "llm_timeout", None) or os.environ.get("J2R_LLM_TIMEOUT") or 60.0),
        temperature=float(getattr(args, "llm_temperature", 0.1)),
        max_tokens=int(getattr(args, "llm_max_tokens", 1024)),
        max_items=int(getattr(args, "llm_max_items", 200)),
        retries=int(getattr(args, "llm_retries", 1)),
        use_cache=not bool(getattr(args, "llm_no_cache", False)),
    )


class LLMClient:
    def __init__(self, cfg: LLMConfig, out_dir: Path):
        self.cfg = cfg
        self.endpoint = cfg.endpoint()
        self.cache_path = out_dir / ".java2rs-llm-cache.json"
        self.cache: dict[str, Any] = {}
        if cfg.use_cache and self.cache_path.exists():
            try:
                data = json.loads(self.cache_path.read_text(encoding="utf-8"))
                if isinstance(data, dict):
                    self.cache = data
            except Exception:
                self.cache = {}

    def _save_cache(self) -> None:
        if not self.cfg.use_cache:
            return
        try:
            self.cache_path.write_text(json.dumps(self.cache, ensure_ascii=False, indent=2), encoding="utf-8")
        except Exception:
            pass

    @staticmethod
    def _key(system: str, user: str, model: str, endpoint: str) -> str:
        raw = "\x1f".join((endpoint, model, hashlib.sha256(system.encode()).hexdigest(), user))
        return hashlib.sha256(raw.encode()).hexdigest()

    def chat(self, system: str, user: str) -> tuple[str, bool]:
        key = self._key(system, user, self.cfg.model, self.endpoint)
        if self.cfg.use_cache and key in self.cache:
            entry = self.cache[key]
            if isinstance(entry, dict) and isinstance(entry.get("content"), str):
                return entry["content"], True
        payload: dict[str, Any] = {
            "model": self.cfg.model,
            "messages": [
                {"role": "system", "content": system},
                {"role": "user", "content": user},
            ],
            "temperature": self.cfg.temperature,
            "stream": False,
        }
        if self.cfg.max_tokens > 0:
            payload["max_tokens"] = self.cfg.max_tokens
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        headers = {"Content-Type": "application/json", "Accept": "application/json",
                   "User-Agent": "java2rs-llm/0.1"}
        if self.cfg.api_key:
            headers[self.cfg.auth_header] = f"{self.cfg.auth_prefix}{self.cfg.api_key}"
        last_err: Exception | None = None
        attempts = max(0, self.cfg.retries) + 1
        for attempt in range(attempts):
            req = urllib.request.Request(self.endpoint, data=body, headers=headers, method="POST")
            try:
                with urllib.request.urlopen(req, timeout=self.cfg.timeout) as resp:
                    raw = resp.read().decode("utf-8", errors="replace")
                data = json.loads(raw)
                content = _extract_message_content(data)
                if content is None:
                    raise LLMError(f"response has no choices[0].message.content: {raw[:500]}")
                if self.cfg.use_cache:
                    self.cache[key] = {"content": content, "model": self.cfg.model, "endpoint": self.endpoint}
                    self._save_cache()
                return content, False
            except urllib.error.HTTPError as e:
                detail = ""
                try:
                    detail = e.read().decode("utf-8", errors="replace")[:800]
                except Exception:
                    pass
                last_err = LLMError(f"HTTP {e.code} from {self.endpoint}: {detail}")
                if e.code not in (408, 409, 425, 429, 500, 502, 503, 504):
                    break
            except (urllib.error.URLError, TimeoutError, OSError, json.JSONDecodeError) as e:
                last_err = LLMError(f"request to {self.endpoint} failed: {e}")
            if attempt + 1 < attempts:
                time.sleep(0.5 * (attempt + 1))
        raise last_err or LLMError("unknown LLM request failure")


def _extract_message_content(data: Any) -> str | None:
    if not isinstance(data, dict):
        return None
    choices = data.get("choices")
    if not isinstance(choices, list) or not choices:
        return None
    msg = choices[0].get("message") if isinstance(choices[0], dict) else None
    if not isinstance(msg, dict):
        return None
    content = msg.get("content")
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        parts: list[str] = []
        for p in content:
            if isinstance(p, dict) and isinstance(p.get("text"), str):
                parts.append(p["text"])
            elif isinstance(p, str):
                parts.append(p)
        return "".join(parts) if parts else None
    return None


def _strip_fence(text: str) -> str:
    t = text.strip()
    if t.startswith("```"):
        lines = t.splitlines()
        if lines and lines[0].strip().startswith("```"):
            lines = lines[1:]
        if lines and lines[-1].strip().startswith("```"):
            lines = lines[:-1]
        t = "\n".join(lines).strip()
    return t


def _parse_llm_answer(text: str) -> dict[str, Any]:
    t = _strip_fence(text)
    obj: Any = None
    try:
        obj = json.loads(t)
    except Exception:
        i, j = t.find("{"), t.rfind("}")
        if i >= 0 and j > i:
            try:
                obj = json.loads(t[i:j + 1])
            except Exception:
                obj = None
    if isinstance(obj, dict):
        rust = obj.get("rust")
        if not isinstance(rust, str):
            rust = obj.get("code") if isinstance(obj.get("code"), str) else ""
        rust = _strip_fence(rust)
        expl = obj.get("explanation") if isinstance(obj.get("explanation"), str) else ""
        conf = obj.get("confidence")
        if not isinstance(conf, (int, float)):
            conf = None
        return {"rust": rust, "explanation": expl.strip(), "confidence": conf}
    # Tolerate a bare Rust answer (no JSON wrapper) but reject prose-looking failures.
    if t.startswith("```"):
        t = _strip_fence(t)
    return {"rust": t.strip(), "explanation": "", "confidence": None}


def _find_marker(out_dir: Path, rel_file: str, line: int, kind: str) -> tuple[Path, int, int, list[str]] | None:
    needle = f"// MANUAL[{rel_file}:{line}]"
    classes = out_dir / "src" / "classes"
    if not classes.is_dir():
        return None
    for rs in sorted(classes.rglob("*.rs")):
        try:
            lines = rs.read_text(encoding="utf-8", errors="replace").splitlines()
        except Exception:
            continue
        for i, ln in enumerate(lines):
            if needle in ln:
                j = i + 1
                while j < len(lines) and lines[j].strip().startswith("//   JAVA:"):
                    j += 1
                return rs, i, j, lines
    return None


def _java_context(root: Path, rel: str, line: int, radius: int = 18) -> str:
    p = root / rel
    if not p.is_file():
        return "(source file unavailable)"
    try:
        lines = p.read_text(encoding="utf-8", errors="replace").splitlines()
    except Exception as e:
        return f"(cannot read source: {e})"
    lo = max(1, line - radius)
    hi = min(len(lines), line + radius)
    out = []
    for n in range(lo, hi + 1):
        mark = ">>" if n == line else "  "
        out.append(f"{mark} {n:4d} | {lines[n - 1]}")
    return "\n".join(out)


def _rust_context(rs: Path | None, start: int, end: int | None, lines: list[str] | None) -> str:
    if rs is None or lines is None or end is None:
        return "(no inline generated Rust location; this MANUAL item is a file-level suggestion)"
    lo = max(0, start - 14)
    hi = min(len(lines), (end or start + 1) + 14)
    out = []
    for i in range(lo, hi):
        mark = ">>" if start <= i < (end or start + 1) else "  "
        out.append(f"{mark} {i + 1:4d} | {lines[i]}")
    return "\n".join(out)


def _build_user_prompt(root: Path, issue: dict[str, Any], marker: tuple[Path, int, int, list[str]] | None,
                       rel_to_out: str = "") -> str:
    file = str(issue.get("file") or "")
    line = int(issue.get("line") or 1)
    kind = str(issue.get("kind") or "")
    msg = str(issue.get("message") or "")
    rs = marker[0] if marker else None
    start = marker[1] if marker else 0
    end = marker[2] if marker else 0
    lines = marker[3] if marker else None
    rust_ctx = _rust_context(rs, start, end, lines)
    java_ctx = _java_context(root, file, line)
    inline = bool(marker and lines is not None and start < len(lines) and lines[start][:1].isspace())
    hint = (
        "该 MANUAL 位于函数体内，可以内联替换注释块。请输出要替换 `// MANUAL[...]`（及其 JAVA 注释）的 Rust 语句；"
        "保留原函数签名和末尾的 `jNull()` fallback。"
        if inline else
        "该 MANUAL 不在可安全内联的函数体中（例如解析失败、@Overwrite 或文件级问题）。请输出一个可单独保存的 Rust 建议片段；"
        "若无法自动修复请把 rust 返回为空字符串。"
    )
    return (
        f"请辅助转译以下 java2rs MANUAL 项。\n"
        f"元数据：file={json.dumps(file, ensure_ascii=False)}, line={line}, kind={json.dumps(kind, ensure_ascii=False)}, "
        f"message={json.dumps(msg, ensure_ascii=False)}\n"
        f"说明：{hint}\n\n"
        f"Java 源码上下文（>> 标记目标行）：\n```java\n{java_ctx}\n```\n\n"
        f"当前生成的 Rust 目标位置上下文（>> 标记 MANUAL 注释块）：\n```rust\n{rust_ctx}\n```\n"
    )


def _safe_rel(rel: str, line: int, kind: str) -> str:
    base = re.sub(r"[^A-Za-z0-9._-]+", "__", rel)
    return f"{base}__{line}__{kind or 'manual'}"


def _indent_snippet(rust: str, base_indent: str) -> list[str]:
    raw = rust.replace("\r\n", "\n").replace("\r", "\n").split("\n")
    while raw and not raw[0].strip():
        raw.pop(0)
    while raw and not raw[-1].strip():
        raw.pop()
    out: list[str] = []
    for ln in raw:
        if not ln.strip():
            out.append("")
        else:
            # preserve relative indentation; strip an accidentally uniform prefix
            out.append(base_indent + ln)
    return out


def run_llm_assist(root: Path, out_dir: Path, report: dict[str, Any], cfg: LLMConfig) -> dict[str, Any]:
    t0 = time.time()
    client = LLMClient(cfg, out_dir)
    manual = list(report.get("manual_issues") or [])
    selected = manual[:cfg.max_items] if cfg.max_items > 0 else manual
    backup_root = out_dir / ".llm-backup"
    suggestions_dir = out_dir / "llm_suggestions"
    backups_done: set[str] = set()
    results: list[dict[str, Any]] = []
    applied = suggested = failed = 0
    cache_hits = requests = 0
    print(f"[java2rs-llm] endpoint={client.endpoint} model={cfg.model} manual_items={len(manual)} selected={len(selected)}",
          file=sys.stderr)
    for idx, issue in enumerate(selected):
        file = str(issue.get("file") or "")
        line = int(issue.get("line") or 1)
        kind = str(issue.get("kind") or "")
        marker = _find_marker(out_dir, file, line, kind)
        inline = bool(marker and marker[3] and marker[1] < len(marker[3]) and marker[3][marker[1]][:1].isspace())
        prompt = _build_user_prompt(root, issue, marker)
        entry: dict[str, Any] = {
            "index": idx + 1, "file": file, "line": line, "kind": kind,
            "message": issue.get("message", ""), "status": "failed",
            "inline": inline, "model": cfg.model,
        }
        try:
            content, hit = client.chat(SYSTEM_PROMPT, prompt)
            if hit:
                cache_hits += 1
            else:
                requests += 1
            ans = _parse_llm_answer(content)
            rust = ans["rust"].strip()
            entry.update({
                "explanation": ans["explanation"],
                "confidence": ans["confidence"],
                "cache_hit": hit,
                "rust_chars": len(rust),
            })
            if not rust:
                entry["status"] = "skipped"
                entry["error"] = "LLM returned empty rust"
                results.append(entry)
                continue
            if inline and marker is not None:
                rs, start, end, lines = marker
                indent = re.match(r"\s*", lines[start]).group(0)
                snippet = _indent_snippet(rust, indent)
                marker_line = f"{indent}// LLM-ASSISTED[{file}:{line}] model={cfg.model} kind={kind}"
                new_lines = lines[:start] + [marker_line] + snippet + lines[end:]
                rel_rs = rs.relative_to(out_dir).as_posix()
                if rel_rs not in backups_done:
                    bdst = backup_root / rel_rs
                    bdst.parent.mkdir(parents=True, exist_ok=True)
                    if not bdst.exists():
                        shutil.copy2(rs, bdst)
                    backups_done.add(rel_rs)
                rs.write_text("\n".join(new_lines) + "\n", encoding="utf-8")
                entry["status"] = "applied"
                entry["artifact"] = rel_rs
                applied += 1
            else:
                suggestions_dir.mkdir(parents=True, exist_ok=True)
                sf = suggestions_dir / f"{_safe_rel(file, line, kind)}.rs"
                header = (
                    f"// LLM suggestion for MANUAL[{file}:{line}] kind={kind} model={cfg.model}\n"
                    f"// explanation: {ans['explanation'] or '(none)'}\n"
                )
                sf.write_text(header + rust + "\n", encoding="utf-8")
                entry["status"] = "suggested"
                entry["artifact"] = sf.relative_to(out_dir).as_posix()
                suggested += 1
        except Exception as e:
            entry["status"] = "failed"
            entry["error"] = str(e)
            failed += 1
            print(f"[java2rs-llm] {file}:{line} ({kind}) FAILED: {e}", file=sys.stderr)
            results.append(entry)
            continue
        results.append(entry)
        print(f"[java2rs-llm] {file}:{line} ({kind}) -> {entry['status']}", file=sys.stderr)

    # Link outcomes back onto the deterministic manual issue list.
    for i, entry in enumerate(results):
        if i < len(report.get("manual_issues", [])):
            report["manual_issues"][i]["llm_status"] = entry["status"]
            if entry.get("artifact"):
                report["manual_issues"][i]["llm_artifact"] = entry["artifact"]
            if entry.get("explanation"):
                report["manual_issues"][i]["llm_explanation"] = entry["explanation"]
    summary = {
        "enabled": True,
        "endpoint": client.endpoint,
        "model": cfg.model,
        "requested_manual": len(manual),
        "selected": len(selected),
        "requests": requests,
        "cache_hits": cache_hits,
        "applied": applied,
        "suggested": suggested,
        "skipped": sum(1 for r in results if r["status"] == "skipped"),
        "failed": failed,
        "elapsed_sec": round(time.time() - t0, 2),
        "items": results,
    }
    report["llm"] = summary
    tr = report.setdefault("translation", {})
    tr["llm_assisted_issues"] = applied + suggested
    tr["llm_applied_issues"] = applied
    tr["llm_suggested_issues"] = suggested
    tr["remaining_manual_issues"] = max(0, int(tr.get("manual_issues", 0)) - applied)
    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / "llm-report.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
    (out_dir / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    md_path = out_dir / "report.md"
    md = md_path.read_text(encoding="utf-8") if md_path.exists() else ""
    lines = [
        "",
        "## LLM 辅助转译",
        "",
        f"- 接口：`{summary['endpoint']}`（模型 `{summary['model']}`）",
        f"- 选中 MANUAL 项：{summary['selected']} / {summary['requested_manual']}；网络请求 {requests} 次，缓存命中 {cache_hits} 次",
        f"- 内联应用 {applied} 项；生成建议文件 {suggested} 项；跳过 {summary['skipped']} 项；失败 {failed} 项",
        f"- 剩余需人工处理（未内联）：{tr['remaining_manual_issues']} 项",
        "",
    ]
    if results:
        lines += ["| 位置 | 类型 | 状态 | 产物/说明 |", "| --- | --- | --- | --- |"]
        for r in results[:80]:
            note = r.get("artifact") or r.get("error") or r.get("explanation") or ""
            note = str(note).replace("|", "\\|")[:160]
            lines.append(f"| `{r['file']}:{r['line']}` | `{r['kind']}` | `{r['status']}` | {note} |")
        if len(results) > 80:
            lines.append(f"\n其余 {len(results) - 80} 条见 `llm-report.json`。")
    md_path.write_text(md.rstrip() + "\n" + "\n".join(lines) + "\n", encoding="utf-8")
    return summary
