#!/usr/bin/env python3
"""Generate src/data.rs from Sounds 2.6.0's dynamic sound data.

Usage:
    python gen_data.py <official-sounds-root>
    python gen_data.py <sounds-2.6.0+26.3-fabric.jar>

<official-sounds-root> is the official `sounds` source checkout: the directory
holding `src/main/generated/assets/minecraft/sounds/{blocks,items,screens}/*.json`
and `src/main/resources/assets/sounds/sounds.json`. A directory laid out like
the jar's `assets/` tree, the generated sounds data directory itself, or the
parent of the `sounds` checkout is also auto-detected. The jar form stays
supported so a sounds-2.6.0+26.3-fabric.jar can still be passed directly.

The generator reads all data files recursively, expands the item tags referenced
by the item definitions through the embedded Horizon 26.3 tag snapshot below,
validates event references and numeric fields, and prints the resulting counts.
It writes `src/data.rs` next to this script and is deterministic: running it
twice on the same input writes byte-identical output.

Expected for Sounds 2.6.0: 57 block groups, 49 item sounds, 14 screen sounds,
270 sound events. Those counts are checked by `validate`.
"""
from __future__ import annotations

import json
import math
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
OUT = ROOT / "src" / "data.rs"

SOUNDS_PREFIX = "assets/minecraft/sounds/"
EVENTS_PATH = "assets/sounds/sounds.json"
EXPECTED_COUNTS = {
    "block groups": 57,
    "item sounds": 49,
    "screen sounds": 14,
    "sound events": 270,
}

# ---------------------------------------------------------------------------
# Horizon 26.3 item tag snapshot
# ---------------------------------------------------------------------------
# Sounds 2.6.0's item definitions reference 13 tags. Horizon is not Fabric, so
# Fabric's convention tags and the vanilla item tags are not queryable at
# runtime. This is the resolved members snapshot for exactly the referenced
# tags and their recursive dependencies; `expanded_items` in data.rs is derived
# from it. Sources:
#
#   * `c:*` convention entries (module `item` and the `dyes` colour macro):
#       hz-latest/crates/horizon-core/src/convention_tags.rs
#     Bare member names are item registry paths in namespace `minecraft`
#     (e.g. "apple" -> "minecraft:apple"). `c:dyes` expands through the 16
#     `c:dyes/<colour>` tags to `<colour>_dye`.
#
#   * `minecraft:decorated_pot_sherds`:
#       hz-latest/.local/horizon-client/26.3/data/minecraft/tags/item/
#       decorated_pot_sherds.json
#     Already qualified `minecraft:` item ids.
#
# Entries are either explicit ids (qualified or bare) or `#tag` references back
# into this snapshot. A reference that is not in the snapshot is reported as a
# warning and expands to nothing, per the generator contract. Keep this table
# limited to the tags Sounds 2.6.0 needs (plus what they reference); update it
# if the Horizon tag data changes.
TAG_SNAPSHOT = {
    # c:foods/* (convention_tags.rs, module item::DEFAULTS)
    "c:foods/soup": ["beetroot_soup", "mushroom_stew", "rabbit_stew", "suspicious_stew"],
    "c:foods/berry": ["sweet_berries", "glow_berries"],
    "c:foods/bread": ["bread"],
    "c:foods/fruit": ["apple", "melon_slice", "chorus_fruit", "#c:foods/berry"],
    "c:foods/vegetable": ["carrot", "potato", "beetroot"],
    "c:foods/cooked_fish": ["cooked_cod", "cooked_salmon"],
    "c:foods/cooked_meat": ["cooked_beef", "cooked_chicken", "cooked_mutton", "cooked_porkchop", "cooked_rabbit"],
    "c:foods/raw_fish": ["cod", "salmon", "tropical_fish", "pufferfish"],
    "c:foods/raw_meat": ["beef", "chicken", "mutton", "porkchop", "rabbit"],
    # c:buckets/* (convention_tags.rs, module block_items::DEFAULTS)
    "c:buckets/water": ["water_bucket"],
    "c:buckets/entity_water": ["axolotl_bucket", "cod_bucket", "pufferfish_bucket", "salmon_bucket", "tadpole_bucket", "tropical_fish_bucket"],
    # c:dyes (convention_tags.rs, `colors!` -> module dyes::DEFAULTS)
    "c:dyes": ["#c:dyes/white", "#c:dyes/orange", "#c:dyes/magenta", "#c:dyes/light_blue", "#c:dyes/yellow", "#c:dyes/lime", "#c:dyes/pink", "#c:dyes/gray", "#c:dyes/light_gray", "#c:dyes/cyan", "#c:dyes/purple", "#c:dyes/blue", "#c:dyes/brown", "#c:dyes/green", "#c:dyes/red", "#c:dyes/black"],
    "c:dyes/white": ["white_dye"],
    "c:dyes/orange": ["orange_dye"],
    "c:dyes/magenta": ["magenta_dye"],
    "c:dyes/light_blue": ["light_blue_dye"],
    "c:dyes/yellow": ["yellow_dye"],
    "c:dyes/lime": ["lime_dye"],
    "c:dyes/pink": ["pink_dye"],
    "c:dyes/gray": ["gray_dye"],
    "c:dyes/light_gray": ["light_gray_dye"],
    "c:dyes/cyan": ["cyan_dye"],
    "c:dyes/purple": ["purple_dye"],
    "c:dyes/blue": ["blue_dye"],
    "c:dyes/brown": ["brown_dye"],
    "c:dyes/green": ["green_dye"],
    "c:dyes/red": ["red_dye"],
    "c:dyes/black": ["black_dye"],
    # Vanilla item tag (Horizon 26.3 extracted data)
    "minecraft:decorated_pot_sherds": ["minecraft:angler_pottery_sherd", "minecraft:archer_pottery_sherd", "minecraft:arms_up_pottery_sherd", "minecraft:blade_pottery_sherd", "minecraft:brewer_pottery_sherd", "minecraft:burn_pottery_sherd", "minecraft:danger_pottery_sherd", "minecraft:explorer_pottery_sherd", "minecraft:friend_pottery_sherd", "minecraft:heart_pottery_sherd", "minecraft:heartbreak_pottery_sherd", "minecraft:howl_pottery_sherd", "minecraft:miner_pottery_sherd", "minecraft:mourner_pottery_sherd", "minecraft:plenty_pottery_sherd", "minecraft:prize_pottery_sherd", "minecraft:sheaf_pottery_sherd", "minecraft:shelter_pottery_sherd", "minecraft:skull_pottery_sherd", "minecraft:snort_pottery_sherd", "minecraft:flow_pottery_sherd", "minecraft:guster_pottery_sherd", "minecraft:scrape_pottery_sherd"],
}


def rust_str(value: str) -> str:
    return '"' + value.replace("\\", "\\\\").replace('"', '\\"') + '"'


def rust_opt_f32(value) -> str:
    """Render an optional number as Rust `Option<f32>`; None means the JSON key was absent."""
    return "None" if value is None else f"Some({float(value)}f32)"


# ---------------------------------------------------------------------------
# Loading: jar or official source checkout / assets tree, recursively
# ---------------------------------------------------------------------------

def _load_jar_category(jar: zipfile.ZipFile, category: str) -> dict:
    directory = f"{SOUNDS_PREFIX}{category}/"
    files = {}
    for name in jar.namelist():
        if name.startswith(directory) and name.endswith(".json"):
            # Keep nested paths: `items/foo/bar.json` gets id `foo/bar`; flat
            # data still gets the file stem as before.
            stem = name[len(directory):-len(".json")]
            files[stem] = json.loads(jar.read(name).decode("utf-8"))
    return dict(sorted(files.items()))


def _load_dir_category(directory: Path, category: str) -> dict:
    base = directory / category
    files = {}
    for path in sorted(base.rglob("*.json")):
        rel = path.relative_to(base).with_suffix("").as_posix()
        files[rel] = json.loads(path.read_text(encoding="utf-8"))
    return dict(sorted(files.items()))


def _resolve_dir_source(path: Path):
    """Find (data_root, sounds_json) for an official checkout or assets tree."""
    bases = [path]
    if (path / "sounds").is_dir():
        bases.append(path / "sounds")
    tried = []
    data_candidates = [
        "src/main/generated/assets/minecraft/sounds",
        "assets/minecraft/sounds",
        "generated/assets/minecraft/sounds",
        "minecraft/sounds",
        ".",
    ]
    event_candidates = [
        "src/main/resources/assets/sounds/sounds.json",
        "assets/sounds/sounds.json",
        "sounds.json",
    ]
    for base in bases:
        for data_rel in data_candidates:
            data = base if data_rel == "." else base / data_rel
            if not all((data / category).is_dir() for category in ("blocks", "items", "screens")):
                continue
            events = [base / rel for rel in event_candidates]
            # Also search upward from the data directory: this finds
            # `src/main/resources/...` from `src/main/generated/assets/minecraft/sounds`
            # and `<assets>/sounds/sounds.json` from `<assets>/minecraft/sounds`.
            ancestor = data
            for _ in range(8):
                for rel in (
                    "src/main/resources/assets/sounds/sounds.json",
                    "assets/sounds/sounds.json",
                    "sounds/sounds.json",
                    "sounds.json",
                ):
                    events.append(ancestor / rel)
                if ancestor.parent == ancestor:
                    break
                ancestor = ancestor.parent
            for event_path in events:
                if event_path.is_file():
                    return data, event_path
                tried.append(str(event_path))
    raise SystemExit(
        "could not locate the Sounds data under %s.\n"
        "Pass the official `sounds` checkout (with src/main/generated and "
        "src/main/resources), an extracted assets tree, or a jar.\n"
        "No matching layout found; checked event files such as:\n  %s"
        % (path, "\n  ".join(dict.fromkeys(tried)) or "(none)")
    )


def load_source(path: Path):
    """Return (blocks, items, screens, sounds) from a jar or a directory."""
    if path.is_file():
        if not zipfile.is_zipfile(path):
            raise SystemExit(f"not a jar/zip file: {path}")
        with zipfile.ZipFile(path) as jar:
            blocks = _load_jar_category(jar, "blocks")
            items = _load_jar_category(jar, "items")
            screens = _load_jar_category(jar, "screens")
            sounds = json.loads(jar.read(EVENTS_PATH).decode("utf-8"))
        return blocks, items, screens, sounds
    if path.is_dir():
        data_root, sounds_path = _resolve_dir_source(path)
        blocks = _load_dir_category(data_root, "blocks")
        items = _load_dir_category(data_root, "items")
        screens = _load_dir_category(data_root, "screens")
        sounds = json.loads(sounds_path.read_text(encoding="utf-8"))
        return blocks, items, screens, sounds
    raise SystemExit(f"input does not exist: {path}")


# ---------------------------------------------------------------------------
# Tag expansion
# ---------------------------------------------------------------------------

def normalize_id(name: str) -> str:
    """`apple` -> `minecraft:apple`; already-qualified ids are unchanged."""
    name = name.strip()
    return name if ":" in name else "minecraft:" + name


def expand_tag(tag: str, warnings: list, stack: tuple = ()) -> list:
    """Recursively expand one tag key through TAG_SNAPSHOT.

    Explicit ids are normalized to `namespace:path`, `#refs` are expanded in
    place, and unknown tags/references produce a warning and an empty result.
    """
    key = normalize_id(tag)
    if key in stack:
        warnings.append("tag cycle ignored: " + " -> ".join(stack + (key,)))
        return []
    members = TAG_SNAPSHOT.get(key)
    if members is None:
        warnings.append(f"unknown tag (left empty): {key}")
        return []
    out = []
    for member in members:
        if member.startswith("#"):
            out.extend(expand_tag(member[1:], warnings, stack + (key,)))
        else:
            out.append(normalize_id(member))
    return out


def split_keys(keys):
    explicit, tags = [], []
    for key in keys:
        if key.startswith("#"):
            tags.append(key[1:])
        else:
            explicit.append(key)
    return explicit, tags


def prepare_items(items: dict, warnings: list) -> dict:
    """Resolve each item definition's explicit keys, tags and expanded items."""
    meta = {}
    for item_id in sorted(items):
        data = items[item_id]
        explicit, tags = split_keys(data.get("keys", []))
        expanded, seen = [], set()
        raw_count = 0
        for tag in tags:
            members = expand_tag(tag, warnings)
            raw_count += len(members)
            for member in members:
                if member not in seen:
                    seen.add(member)
                    expanded.append(member)
        meta[item_id] = {
            "items": explicit,
            "tags": tags,
            "expanded_items": expanded,
            "raw_expanded": raw_count,
        }
    return meta


def prepare_screens(screens: dict, warnings: list) -> dict:
    meta = {}
    for screen_id in sorted(screens):
        data = screens[screen_id]
        menus, tags = split_keys(data.get("keys", []))
        for tag in tags:
            # Menu tags have no snapshot; the raw key is still emitted so a
            # runtime with a menu-tag query can use it. Current data has none.
            warnings.append(f"screens/{screen_id}.json: menu tag has no snapshot expansion (kept as tag key): {tag}")
        meta[screen_id] = {"menus": menus, "tags": tags}
    return meta


# ---------------------------------------------------------------------------
# Validation
# ---------------------------------------------------------------------------

def _is_number(value) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(float(value))


def validate(blocks, items, screens, sounds, item_meta, screen_meta, warnings) -> list:
    """Check event references, required fields and numeric pitch/volume values.

    Returns a list of fatal error strings; unknown tags are non-fatal warnings
    collected while expanding.
    """
    errors = []
    known_events = {"sounds:" + name for name in sounds}

    def check_event(where, event):
        if not isinstance(event, str) or not event:
            errors.append(f"{where}: missing or empty sound event")
            return
        if ":" not in event:
            errors.append(f"{where}: event {event!r} is not a namespaced id")
        elif event.startswith("sounds:") and event not in known_events:
            errors.append(f"{where}: event {event!r} is missing from assets/sounds/sounds.json")

    def check_keys(where, keys):
        if not isinstance(keys, list) or not keys:
            errors.append(f"{where}: keys must be a non-empty list")
            return
        for key in keys:
            if not isinstance(key, str) or not key or key == "#":
                errors.append(f"{where}: invalid key {key!r}")
            elif not key.startswith("#") and ":" not in key:
                errors.append(f"{where}: key {key!r} is not a namespaced id")

    def check_positive(where, data, key, required=False):
        if key not in data:
            if required:
                errors.append(f"{where}: missing required {key}")
            return
        if not _is_number(data[key]) or float(data[key]) <= 0:
            errors.append(f"{where}: {key} must be a positive finite number, got {data[key]!r}")

    if not isinstance(sounds, dict) or not sounds:
        errors.append("assets/sounds/sounds.json: expected a non-empty event map")

    # blocks / TagPair: enabled, keys, group with five events + pitch + volume
    for group_id in sorted(blocks):
        where = f"blocks/{group_id}.json"
        data = blocks[group_id]
        if not isinstance(data, dict):
            errors.append(f"{where}: expected an object")
            continue
        if not isinstance(data.get("enabled"), bool):
            errors.append(f"{where}: enabled must be a boolean")
        check_keys(where, data.get("keys"))
        group = data.get("group")
        if not isinstance(group, dict):
            errors.append(f"{where}: group must be an object")
            continue
        for cause in ("break", "step", "place", "hit", "fall"):
            entry = group.get(cause)
            if not isinstance(entry, dict):
                errors.append(f"{where}: group.{cause} must be an object with sound_id")
            else:
                check_event(f"{where}: group.{cause}", entry.get("sound_id"))
        check_positive(where + ": group", group, "pitch", required=True)
        check_positive(where + ": group", group, "volume", required=True)

    # items: SoundDefinition with optional pitch/volume (strictly positive)
    for item_id in sorted(items):
        where = f"items/{item_id}.json"
        data = items[item_id]
        if not isinstance(data, dict):
            errors.append(f"{where}: expected an object")
            continue
        check_event(where, data.get("soundEvent"))
        check_keys(where, data.get("keys"))
        check_positive(where, data, "volume")
        check_positive(where, data, "pitch")
        for tag in item_meta.get(item_id, {}).get("tags", []):
            if normalize_id(tag) not in TAG_SNAPSHOT:
                # expand_tag has already warned; do not add a fatal error.
                pass

    # screens: SoundDefinition<MenuType> with optional pitch/volume
    for screen_id in sorted(screens):
        where = f"screens/{screen_id}.json"
        data = screens[screen_id]
        if not isinstance(data, dict):
            errors.append(f"{where}: expected an object")
            continue
        check_event(where, data.get("soundEvent"))
        check_keys(where, data.get("keys"))
        check_positive(where, data, "volume")
        check_positive(where, data, "pitch")

    # Counts are the Sounds 2.6.0 contract; a mismatch means the wrong data was
    # passed or a file was skipped.
    actual = {
        "block groups": len(blocks),
        "item sounds": len(items),
        "screen sounds": len(screens),
        "sound events": len(sounds),
    }
    for label, expected in EXPECTED_COUNTS.items():
        if actual[label] != expected:
            errors.append(f"expected {expected} {label} for Sounds 2.6.0, found {actual[label]}")
    return errors


# ---------------------------------------------------------------------------
# Rendering
# ---------------------------------------------------------------------------

def render(blocks, items, screens, sounds, item_meta, screen_meta) -> str:
    lines = [
        "// @generated by gen_data.py from the Sounds 2.6.0 data files; do not edit.",
        "//! The mod's sound data, compiled in from the original's data files.",
        "//! `ITEM_SOUNDS.expanded_items` is a Horizon 26.3 tag snapshot; see gen_data.py.",
        "",
        "/// One block sound group: the five events and the volume and pitch the original",
        "/// `assets/minecraft/sounds/blocks/<id>.json` gives them.",
        "pub struct BlockGroup {",
        "    /// The data file's name, kept for diagnostics.",
        "    pub id: &'static str,",
        "    /// Whether the file enabled the group.",
        "    pub enabled: bool,",
        "    pub blocks: &'static [&'static str],",
        "    /// Block tags the group also covers, without the leading `#`.",
        "    pub tags: &'static [&'static str],",
        "    pub break_sound: &'static str,",
        "    pub step: &'static str,",
        "    pub place: &'static str,",
        "    pub hit: &'static str,",
        "    pub fall: &'static str,",
        "    pub volume: f32,",
        "    pub pitch: f32,",
        "}",
        "",
        "/// The groups in data-file order; a block named by two files keeps the later one,",
        "/// as the original's tag cache did.",
        "pub static BLOCK_GROUPS: &[BlockGroup] = &[",
    ]

    for group_id in sorted(blocks):
        data = blocks[group_id]
        group = data.get("group", {})
        blocks_list, tags = split_keys(data.get("keys", []))
        lines.append("    BlockGroup {")
        lines.append(f"        id: {rust_str(group_id)},")
        lines.append(f"        enabled: {'true' if data.get('enabled', True) else 'false'},")
        lines.append(
            "        blocks: &["
            + ", ".join(rust_str(b) for b in blocks_list)
            + "],"
        )
        lines.append(
            "        tags: &[" + ", ".join(rust_str(t) for t in tags) + "],"
        )
        for cause, field in (
            ("break", "break_sound"),
            ("step", "step"),
            ("place", "place"),
            ("hit", "hit"),
            ("fall", "fall"),
        ):
            entry = group.get(cause) or {}
            sound_id = entry.get("sound_id", "")
            lines.append(f"        {field}: {rust_str(sound_id)},")
        lines.append(f"        volume: {float(group.get('volume', 1.0))}f32,")
        lines.append(f"        pitch: {float(group.get('pitch', 1.0))}f32,")
        lines.append("    },")
    lines += ["];", ""]

    lines += [
        "/// One item sound from `assets/minecraft/sounds/items/<id>.json`: the event the",
        "/// original plays for a dynamic item sound, its optional pitch/volume overrides,",
        "/// and the item sets it covers. `tags` are the original's tag keys without `#`;",
        "/// `expanded_items` is their Horizon 26.3 snapshot expansion to explicit item ids",
        "/// (derived in gen_data.py). `None` means the JSON omitted the field, so the",
        "/// triggering sound's configured pitch/volume is kept instead of a 1.0 default.",
        "pub struct ItemSound {",
        "    pub id: &'static str,",
        "    pub items: &'static [&'static str],",
        "    pub tags: &'static [&'static str],",
        "    pub expanded_items: &'static [&'static str],",
        "    pub event: &'static str,",
        "    pub volume: Option<f32>,",
        "    pub pitch: Option<f32>,",
        "}",
        "",
        "pub static ITEM_SOUNDS: &[ItemSound] = &[",
    ]
    for item_id in sorted(items):
        data = items[item_id]
        meta = item_meta[item_id]
        lines.append("    ItemSound {")
        lines.append(f"        id: {rust_str(item_id)},")
        lines.append("        items: &[" + ", ".join(rust_str(k) for k in meta["items"]) + "],")
        lines.append("        tags: &[" + ", ".join(rust_str(t) for t in meta["tags"]) + "],")
        lines.append(
            "        expanded_items: &["
            + ", ".join(rust_str(k) for k in meta["expanded_items"])
            + "],"
        )
        lines.append(f"        event: {rust_str(data.get('soundEvent', ''))},")
        lines.append(f"        volume: {rust_opt_f32(data['volume'] if 'volume' in data else None)},")
        lines.append(f"        pitch: {rust_opt_f32(data['pitch'] if 'pitch' in data else None)},")
        lines.append("    },")
    lines += ["];", ""]

    lines += [
        "/// One `assets/minecraft/sounds/screens/<id>.json` definition. `menus` are the",
        "/// explicit menu ids it matches; `tags` are menu tag keys without `#` (currently",
        "/// none; no menu-tag snapshot exists). `volume`/`pitch` are optional overrides",
        "/// for the open/close sound's configured defaults when the menu matches.",
        "pub struct ScreenSound {",
        "    pub id: &'static str,",
        "    pub menus: &'static [&'static str],",
        "    pub tags: &'static [&'static str],",
        "    pub event: &'static str,",
        "    pub volume: Option<f32>,",
        "    pub pitch: Option<f32>,",
        "}",
        "",
        "pub static SCREEN_SOUNDS: &[ScreenSound] = &[",
    ]
    for screen_id in sorted(screens):
        data = screens[screen_id]
        meta = screen_meta[screen_id]
        lines.append(
            "    ScreenSound { id: %s, menus: &[%s], tags: &[%s], event: %s, volume: %s, pitch: %s },"
            % (
                rust_str(screen_id),
                ", ".join(rust_str(m) for m in meta["menus"]),
                ", ".join(rust_str(t) for t in meta["tags"]),
                rust_str(data.get("soundEvent", "")),
                rust_opt_f32(data["volume"] if "volume" in data else None),
                rust_opt_f32(data["pitch"] if "pitch" in data else None),
            )
        )
    lines += ["];", ""]

    # Sound events the mod's assets/sounds/sounds.json defines, for a startup check.
    lines += [
        "/// Every event `assets/sounds/sounds.json` defines.",
        "pub static SOUND_EVENTS: &[&str] = &[",
    ]
    for event in sorted(sounds):
        lines.append(f"    {rust_str('sounds:' + event)},")
    lines += ["];", ""]
    return "\n".join(lines)


# ---------------------------------------------------------------------------
# Reporting
# ---------------------------------------------------------------------------

def print_tag_stats(item_meta, warnings) -> None:
    referenced = sorted({tag for meta in item_meta.values() for tag in meta["tags"]})
    unknown = [tag for tag in referenced if normalize_id(tag) not in TAG_SNAPSHOT]
    print(
        f"tag snapshot: {len(TAG_SNAPSHOT)} embedded tags; "
        f"{len(referenced)} referenced item tags; {len(unknown)} unknown"
    )
    total_raw = 0
    total_unique = 0
    definitions = 0
    for item_id in sorted(item_meta):
        meta = item_meta[item_id]
        if not meta["tags"]:
            continue
        definitions += 1
        raw = meta["raw_expanded"]
        unique = len(meta["expanded_items"])
        total_raw += raw
        total_unique += unique
        deduped = raw - unique
        detail = f" (deduped {deduped})" if deduped else ""
        print(
            f"  {item_id}: {len(meta['tags'])} tag(s) -> {unique} explicit item(s){detail}: "
            + ", ".join(meta["tags"])
        )
    print(
        f"  total: {definitions} item sound definitions, {total_unique} expanded item ids "
        f"({total_raw} raw before dedupe)"
    )
    if warnings:
        print(f"  warnings: {len(warnings)}", file=sys.stderr)


def main(argv) -> int:
    if len(argv) != 2:
        raise SystemExit(__doc__)
    source = Path(argv[1]).expanduser()
    blocks, items, screens, sounds = load_source(source)

    warnings = []
    item_meta = prepare_items(items, warnings)
    screen_meta = prepare_screens(screens, warnings)

    errors = validate(blocks, items, screens, sounds, item_meta, screen_meta, warnings)
    if errors:
        for error in errors:
            print(f"ERROR: {error}", file=sys.stderr)
        print(f"validation failed with {len(errors)} error(s); {OUT} was not written", file=sys.stderr)
        return 1
    for warning in dict.fromkeys(warnings):
        print(f"WARNING: {warning}", file=sys.stderr)

    text = render(blocks, items, screens, sounds, item_meta, screen_meta)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(text, encoding="utf-8", newline="\n")

    print(
        f"wrote {OUT}: {len(blocks)} block groups, {len(items)} item sounds, "
        f"{len(screens)} screen sounds, {len(sounds)} events"
    )
    print_tag_stats(item_meta, warnings)
    print(f"validated {len(sounds)} sound events and all referenced `sounds:` events")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
