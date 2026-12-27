#!/usr/bin/env python3
"""Validate docs/graft-fabric-api-map.yaml against the Fabric API inventory.

Usage: python3 scripts/check_graft_map.py docs/graft-fabric-api-map.yaml

Checks:
- YAML parses and top-level schema/target fields exist (ABI v2, Fabric API pinned);
- docs/fabric-api-inventory.yaml exists and every Fabric module has a mapping entry;
- ids are unique; every entry has category, kind, support, graft_api starting with `graft::`;
- categories/support levels are declared;
- every required capability id is represented;
- reports counts by support level.
"""
from __future__ import annotations

import sys
from collections import Counter
from pathlib import Path

try:
    import yaml
except ImportError:
    print("FAIL: PyYAML is required (python3 -m pip install pyyaml)", file=sys.stderr)
    sys.exit(2)

REQUIRED_IDS = {
    "core.identifier",
    "core.api_base",
    "player.player_ref",
    "entity.entity_ref",
    "world.world_ref",
    "block.register",
    "block.properties",
    "block_getter.access",
    "item.register",
    "item.component",
    "item.tooltip",
    "entity_type.register",
    "biome.register",
    "biome.modify",
    "dimension.register",
    "dimensions.effects",
    "villager_profession.register",
    "sound.register",
    "input.key_binding",
    "input.key_event",
    "chat.send",
    "chat.on_message",
    "debug.overlay",
    "debug.entries",
    "gui.screen",
    "screen.events",
    "render.shader",
    "render.fluid_handler",
    "hud.registry",
    "networking.channel",
    "networking.payload_registry",
    "networking.global_receiver",
    "command.register",
    "tag.register",
    "convention_tags.v2",
    "game_rule.register",
    "permission.check",
    "data_attachment.register",
    "module.protocol",
    "registry.sync",
    "menu.register",
    "creative_tab.register",
    "advancement.register",
    "loot.modify",
    "recipe.register",
    "particles.spawn",
    "resource_loader.listener",
    "resource_condition.register",
    "transfer.storage",
    "serialization.value",
    "crash_report.info",
    "test.gametest",
    "test.client_gametest",
    "build.data_generation",
    "settings.modify",
    "audio.play",
    # Simulation / AI-fish essentials
    "entity.spawn",
    "entity.motion",
    "entity.velocity",
    "entity.rotation",
    "entity.teleport",
    "entity.discard",
    "entity.state_query",
    "entity.damage",
    "entity.tag",
    "entity.query",
    "world.world_border",
    "world.block_state",
    "data_attachment.scalar",
    "data_attachment.blob",
}

REQUIRED_CATEGORIES = {
    "core", "registry", "registry_modify", "world", "player", "entity", "event",
    "input", "chat", "debug", "gui", "render", "audio", "settings",
    "networking", "command", "tag", "data", "client", "content", "worldgen",
    "resource", "permission", "menu", "transfer", "protocol", "serialization",
    "test", "build",
}


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    path = Path(sys.argv[1])
    data = yaml.safe_load(path.read_text(encoding="utf-8"))
    errors: list[str] = []

    if not isinstance(data, dict):
        print("FAIL: top-level YAML must be a mapping", file=sys.stderr)
        return 1
    if data.get("schema_version") != 1:
        errors.append("schema_version must be 1")
    target = data.get("target") or {}
    if target.get("loader") != "graft":
        errors.append("target.loader must be graft")
    if target.get("minecraft") != "26.3":
        errors.append("target.minecraft must be 26.3")
    if target.get("mappings") != "yarn":
        errors.append("target.mappings must be yarn")
    if target.get("abi_version") != 2:
        errors.append("target.abi_version must be 2 (Graft ABI v2)")
    if str(target.get("fabric_api")) != "0.170.0":
        errors.append("target.fabric_api must be pinned to 0.170.0 for Minecraft 26.3")
    if target.get("fabric_api_commit") != "d70742fc2078992e3848a3a4263267896c09a4a0":
        errors.append("target.fabric_api_commit must match Fabric API 26.3 inventory commit")

    levels = set((data.get("support_levels") or {}).keys())
    if not levels:
        errors.append("support_levels must not be empty")
    runtime_levels = set((data.get("runtime_layers") or {}).keys())
    if not runtime_levels:
        errors.append("runtime_layers must not be empty")
    runtime_overrides = data.get("runtime_overrides") or {}
    if not isinstance(runtime_overrides, dict):
        errors.append("runtime_overrides must be a mapping")
        runtime_overrides = {}
    categories = set(data.get("categories") or [])
    missing_categories = REQUIRED_CATEGORIES - categories
    if missing_categories:
        errors.append(f"categories missing: {sorted(missing_categories)}")

    entries = data.get("entries")
    if not isinstance(entries, list) or not entries:
        errors.append("entries must be a non-empty list")
        entries = []

    seen: set[str] = set()
    mapped_modules: set[str] = set()
    counts: Counter[str] = Counter()
    runtime_counts: Counter[str] = Counter(runtime_overrides.values())
    for i, entry in enumerate(entries):
        where = f"entries[{i}]"
        if not isinstance(entry, dict):
            errors.append(f"{where}: must be a mapping")
            continue
        eid = entry.get("id")
        if not isinstance(eid, str) or not eid:
            errors.append(f"{where}: missing id")
            continue
        if eid in seen:
            errors.append(f"{where}: duplicate id {eid!r}")
        seen.add(eid)
        cat = entry.get("category")
        if cat not in categories:
            errors.append(f"{where} ({eid}): unknown category {cat!r}")
        support = entry.get("support")
        if support not in levels:
            errors.append(f"{where} ({eid}): unknown support {support!r}")
        else:
            counts[support] += 1
        api = entry.get("graft_api")
        if not isinstance(api, str) or not api.startswith("graft::"):
            errors.append(f"{where} ({eid}): graft_api must start with graft:: (got {api!r})")
        if not (entry.get("fabric_symbols") or entry.get("fabric_concept")):
            errors.append(f"{where} ({eid}): needs fabric_symbols or fabric_concept")
        if "kind" not in entry:
            errors.append(f"{where} ({eid}): missing kind")
        fm = entry.get("fabric_module")
        if isinstance(fm, str) and fm:
            mapped_modules.add(fm)

    missing_required = REQUIRED_IDS - seen
    if missing_required:
        errors.append(f"required capability ids missing: {sorted(missing_required)}")

    for eid, layer in runtime_overrides.items():
        if eid not in seen:
            errors.append(f"runtime_overrides references unknown entry {eid!r}")
        if layer not in runtime_levels:
            errors.append(f"runtime_overrides[{eid}] has unknown layer {layer!r}")

    # Every Fabric API module in the pinned inventory must be represented by an entry.
    inv_path = Path(data.get("inventory") or (path.parent / "fabric-api-inventory.yaml"))
    if not inv_path.is_absolute():
        inv_path = path.parent / inv_path
    if not inv_path.exists():
        errors.append(f"Fabric inventory missing: {inv_path}")
    else:
        inv = yaml.safe_load(inv_path.read_text(encoding="utf-8"))
        modules = [m.get("name") for m in (inv.get("modules") or []) if isinstance(m, dict)]
        if len(modules) < 49:
            errors.append(f"inventory should contain all 49 Fabric 26.3 modules (got {len(modules)})")
        unmapped = sorted(set(modules) - mapped_modules)
        if unmapped:
            errors.append(f"Fabric modules missing from map entries: {unmapped}")
        if str(inv.get("fabric_api_version")) != str(target.get("fabric_api")):
            errors.append("inventory fabric_api_version does not match map target.fabric_api")

    if errors:
        print(f"FAIL: {path}", file=sys.stderr)
        for e in errors:
            print(f"  - {e}", file=sys.stderr)
        return 1

    print(f"OK: {path}")
    print(f"  entries: {len(entries)}  target: minecraft {target['minecraft']} / {target['mappings']} / fabric_api={target['fabric_api']} / abi={target['abi_version']}")
    print(f"  modules: {len(mapped_modules)} mapped")
    print("  support: " + ", ".join(f"{k}={counts[k]}" for k in sorted(counts)))
    if runtime_counts:
        print("  runtime overrides: " + ", ".join(f"{k}={runtime_counts[k]}" for k in sorted(runtime_counts)))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
