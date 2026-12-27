#!/usr/bin/env python3
"""Render docs/graft-api-26.3-coverage.md from the inventory + mapping table."""
from __future__ import annotations

import argparse
from pathlib import Path
import yaml


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--inventory", default="docs/fabric-api-inventory.yaml")
    ap.add_argument("--map", dest="map_path", default="docs/graft-fabric-api-map.yaml")
    ap.add_argument("--out", default="docs/graft-api-26.3-coverage.md")
    args = ap.parse_args()
    inv = yaml.safe_load(Path(args.inventory).read_text(encoding="utf-8"))
    mp = yaml.safe_load(Path(args.map_path).read_text(encoding="utf-8"))
    by_mod: dict[str, list[dict]] = {}
    for e in mp["entries"]:
        if e.get("fabric_module"):
            by_mod.setdefault(e["fabric_module"], []).append(e)

    lines = [
        "# Graft API 26.3 全模块覆盖表",
        "",
        f"- Fabric API `{inv['fabric_api_version']}` / Minecraft `{inv['minecraft_version']}` / commit `{inv['source_commit']}`",
        f"- 模块数：**{inv['module_count']}**；API Java 文件：**{sum(m['api_files'] for m in inv['modules'])}**；公开 API 类型：**{sum(len(m['api_types']) for m in inv['modules'])}**",
        f"- 映射条目：**{len(mp['entries'])}**（`{args.map_path}`）",
        "",
        "| Fabric 模块 | 版本 | API 文件/类型 | 映射支持 | Graft facade | 说明 |",
        "| --- | --- | ---: | --- | --- | --- |",
    ]
    for m in inv["modules"]:
        entries = by_mod.get(m["name"], [])
        support = ", ".join(sorted({e["support"] for e in entries})) or "—"
        apis = "<br>".join(sorted({e["graft_api"] for e in entries})) or "—"
        notes = "；".join(e.get("notes", "") for e in entries if e.get("notes"))[:160].replace("|", "\\|")
        lines.append(
            f"| `{m['name']}` | {m.get('version') or '—'} | {m['api_files']}/{len(m['api_types'])} | "
            f"{support} | `{apis}` | {notes} |"
        )
    lines += [
        "",
        "> 说明：`adapted` 表示已有可编译 facade + mock/ABI v2 调用路径；`partial` 表示仅部分能力或仅注册元数据；",
        "> `manual` 表示 Mixin/Access Widener/内部渲染管线等需要人工迁移。真实 Horizon bridge 仍需在 Windows 基线逐项接入。",
        "",
    ]
    Path(args.out).write_text("\n".join(lines), encoding="utf-8")
    print(f"wrote {args.out}: {len(inv['modules'])} modules")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
