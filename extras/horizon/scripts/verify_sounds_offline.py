#!/usr/bin/env python3
"""Offline sound-output / subtitle verifier for the Relink-H Sounds port.

No sound card, Windows exe or GPU is needed:
  1. compiles the real no_std mod (`templates/mod-sounds`) on Linux with the mock host
     (`rustc --test`) and dumps every block group's `sound_type` answer for all five causes;
  2. re-implements Horizon's `SoundRegistry::load` / `resolve` / `notify` checks against the
     real `sounds-assets/assets/sounds` package (sounds.json + ogg files + lang files);
  3. reports which block sounds the game will attempt to play and which subtitle text the
     subtitle overlay receives.
"""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from collections import OrderedDict

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SNAP = os.path.join(ROOT, "work-from-snapshot")
MOD_SRC = os.path.join(SNAP, "templates", "mod-sounds")
ASSETS = os.path.join(SNAP, "sounds-assets", "assets", "sounds")
REPORT_JSON = os.path.join(ROOT, "sounds-verification-report.json")
REPORT_MD = os.path.join(ROOT, "sounds-verification-report.md")

PROBE_RS = r'''
use crate::{blocks, data, ffi, sounds_register, sounds_setting_changed, sounds_tick_post};

#[test]
fn dump_probe_json() {
    ffi::mock_reset();
    sounds_register();
    crate::config::refresh();
    sounds_tick_post();

    let (toggles, ranges) = ffi::mock_with(|s| (s.toggles.clone(), s.ranges.clone()));
    println!("PROBE_SETTINGS_BEGIN");
    for (key, label, tooltip, default) in &toggles {
        println!("T\t{key}\t{label}\t{tooltip}\t{default}");
    }
    for (key, label, tooltip, default, min, max, step) in &ranges {
        println!("R\t{key}\t{label}\t{tooltip}\t{default}\t{min}\t{max}\t{step}");
    }
    println!("PROBE_SETTINGS_END");

    println!("PROBE_EVENTS_BEGIN");
    for group in data::BLOCK_GROUPS {
        if !group.enabled {
            continue;
        }
        let block = group.blocks.first().copied().unwrap_or("");
        let tag = if block.is_empty() {
            group.tags.first().copied().unwrap_or("")
        } else {
            ""
        };
        for (cause_name, cause) in [("step", 1u32), ("fall", 2), ("place", 3), ("break", 4), ("dig", 5)] {
            let mut out = ffi::SoundDefOut {
                event: core::ptr::null(),
                event_len: 0,
                pitch: 0.0,
                volume: 0.0,
            };
            let ok = blocks::sound_type(block, tag, cause, &mut out);
            let event = if ok {
                let bytes = unsafe { core::slice::from_raw_parts(out.event, out.event_len) };
                unsafe { core::str::from_utf8_unchecked(bytes) }
            } else {
                ""
            };
            println!(
                "E\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                group.id, block, tag, cause_name, ok as u32, event, out.pitch, out.volume
            );
        }
    }
    for (label, block, tag) in [
        ("extra_acacia_log", "minecraft:acacia_log", ""),
        ("extra_blue_ice", "minecraft:blue_ice", ""),
        ("extra_glass", "minecraft:glass", ""),
        ("extra_cauldron_by_tag", "", "minecraft:cauldrons"),
        ("extra_uncovered_stone", "minecraft:stone", ""),
    ] {
        for (cause_name, cause) in [("step", 1u32), ("fall", 2), ("place", 3), ("break", 4), ("dig", 5)] {
            let mut out = ffi::SoundDefOut {
                event: core::ptr::null(),
                event_len: 0,
                pitch: 0.0,
                volume: 0.0,
            };
            let ok = blocks::sound_type(block, tag, cause, &mut out);
            let event = if ok {
                let bytes = unsafe { core::slice::from_raw_parts(out.event, out.event_len) };
                unsafe { core::str::from_utf8_unchecked(bytes) }
            } else {
                ""
            };
            println!(
                "X\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                label, block, tag, cause_name, ok as u32, event, out.pitch, out.volume
            );
        }
    }
    println!("PROBE_EVENTS_END");

    // Toggle check: `blocks = false` + setting_changed("relink_sounds") must silence the override;
    // switching back on must restore it.
    ffi::mock_with(|s| {
        s.bools.insert("blocks".to_owned(), false);
    });
    sounds_setting_changed(b"relink_sounds".as_ptr(), 13);
    let mut out = ffi::SoundDefOut {
        event: core::ptr::null(),
        event_len: 0,
        pitch: 0.0,
        volume: 0.0,
    };
    let off = blocks::sound_type("minecraft:acacia_log", "", 3, &mut out);
    ffi::mock_with(|s| {
        s.bools.insert("blocks".to_owned(), true);
    });
    sounds_setting_changed(b"relink_sounds".as_ptr(), 13);
    let on = blocks::sound_type("minecraft:acacia_log", "", 3, &mut out);
    println!("PROBE_TOGGLE\t{}\t{}", off as u32, on as u32);
    println!("PROBE_DONE");
}
'''


def run_rust_probe():
    rustc = os.path.join(os.path.expanduser("~"), ".cargo", "bin", "rustc")
    if not os.path.exists(rustc):
        rustc = "rustc"
    tmp = tempfile.mkdtemp(prefix="sounds-probe-")
    mod_copy = os.path.join(tmp, "mod-sounds")
    shutil.copytree(MOD_SRC, mod_copy)
    shutil.rmtree(os.path.join(mod_copy, ".relink"), ignore_errors=True)
    lib_rs = os.path.join(mod_copy, "src", "lib.rs")
    with open(lib_rs, "a", encoding="utf-8") as f:
        f.write("\n#[cfg(test)]\nmod verify_probe;\n")
    with open(os.path.join(mod_copy, "src", "verify_probe.rs"), "w", encoding="utf-8") as f:
        f.write(PROBE_RS)
    exe = os.path.join(tmp, "probe-test")
    env = dict(os.environ)
    env["PATH"] = os.path.join(os.path.expanduser("~"), ".cargo", "bin") + os.pathsep + env.get("PATH", "")
    build = subprocess.run(
        [rustc, "--edition", "2024", "--test", "src/lib.rs", "-o", exe],
        cwd=mod_copy, env=env, capture_output=True, text=True,
    )
    if build.returncode != 0:
        print(build.stdout)
        print(build.stderr)
        raise SystemExit("rustc failed")
    run = subprocess.run(
        [exe, "--test-threads=1", "--nocapture"],
        cwd=mod_copy, env=env, capture_output=True, text=True,
    )
    if "PROBE_DONE" not in run.stdout:
        print(run.stdout)
        print(run.stderr)
        raise SystemExit("probe did not finish")
    return run.stdout


class SoundRegistry:
    """Python replica of horizon-client-render::sound_events::SoundRegistry for our root."""

    def __init__(self, assets_dir):
        self.assets = assets_dir
        self.events = OrderedDict()
        self.namespaces = ["sounds"]
        self.files = {}
        for ns in self.namespaces:
            base = os.path.join(assets_dir, "sounds")
            found = set()
            for root, _, files in os.walk(base):
                for name in files:
                    rel = os.path.relpath(os.path.join(root, name), base).replace("\\", "/")
                    found.add("sounds/" + rel)
            self.files[ns] = found
        with open(os.path.join(assets_dir, "sounds.json"), encoding="utf-8") as f:
            raw = json.load(f)
        for name, definition in raw.items():
            if not isinstance(definition, dict):
                continue
            events = []
            for s in definition.get("sounds", []):
                if isinstance(s, str):
                    events.append({"name": normalize(s), "event": False, "exists": None})
                elif isinstance(s, dict):
                    typ = s.get("type")
                    if typ not in (None, "file", "event"):
                        continue
                    events.append({
                        "name": normalize(s.get("name", "")),
                        "event": typ == "event",
                        "exists": None,
                    })
            self.events[f"sounds:{name}"] = {
                "subtitle": definition.get("subtitle"),
                "sounds": events,
                "replace": bool(definition.get("replace")),
            }
        # Filter non-event files by existence: `sounds:` against our package, `minecraft:`
        # against the prepared vanilla resources (not on this VM: marked as assumed).
        for event in self.events.values():
            kept = []
            for s in event["sounds"]:
                if s["event"]:
                    kept.append(s)
                else:
                    ns, path = s["name"].split(":", 1)
                    if ns == "sounds":
                        if ("sounds/" + path + ".ogg") in self.files["sounds"]:
                            kept.append(s)
                    elif ns == "minecraft":
                        kept.append(s)  # prepared 26.3 vanilla resources (not present offline)
            event["sounds"] = kept

    def resolve_event(self, event_id, seen=None):
        """Return ('sounds'|'minecraft'|'event-ref', detail) or None if not playable."""
        seen = seen or set()
        if event_id in seen:
            return None
        seen.add(event_id)
        ev = self.events.get(event_id)
        if ev is None:
            return None
        for s in ev["sounds"]:
            if s["event"]:
                res = self.resolve_event(s["name"], seen)
                if res:
                    return res
            else:
                ns, path = s["name"].split(":", 1)
                if ns == "sounds":
                    return ("sounds_ogg", f"sounds/{path}.ogg")
                if ns == "minecraft":
                    return ("vanilla_ref", f"minecraft/{path}.ogg")
        return None

    def subtitle(self, event_id):
        ev = self.events.get(event_id)
        return ev["subtitle"] if ev else None


def normalize(name):
    if ":" in name:
        ns, p = name.split(":", 1)
        return f"{ns or 'minecraft'}:{p}"
    return f"minecraft:{name}"


def parse_probe(stdout):
    settings, events, toggle, extras = [], [], None, []
    section = None
    for line in stdout.splitlines():
        line = line.rstrip("\r")
        if line.endswith("PROBE_SETTINGS_BEGIN"):
            section = "settings"; continue
        if line.endswith("PROBE_SETTINGS_END"):
            section = None; continue
        if line.endswith("PROBE_EVENTS_BEGIN"):
            section = "events"; continue
        if line.endswith("PROBE_EVENTS_END"):
            section = None; continue
        if line.startswith("PROBE_TOGGLE"):
            p = line.split("\t"); toggle = (int(p[1]), int(p[2])); continue
        if section == "settings":
            p = line.split("\t")
            settings.append(p)
        elif section == "events":
            p = line.split("\t")
            row = {
                "group": p[1], "block": p[2], "tag": p[3], "cause": p[4],
                "ok": p[5] == "1", "event": p[6], "pitch": float(p[7]), "volume": float(p[8]),
            }
            if p[0] == "X":
                extras.append(row)
            else:
                events.append(row)
    return settings, events, toggle, extras


CAUSE_FACTOR = {
    "step": lambda v, p: (v * 0.15, p),
    "fall": lambda v, p: (v * 0.5, p * 0.75),
    "place": lambda v, p: ((v + 1.0) / 2.0, p * 0.8),
    "break": lambda v, p: ((v + 1.0) / 2.0, p * 0.8),
    "dig": lambda v, p: (0.5, 0.5),
}


def main():
    stdout = run_rust_probe()
    settings, probe_events, toggle, extra_events = parse_probe(stdout)
    registry = SoundRegistry(ASSETS)
    with open(os.path.join(ASSETS, "lang", "zh_cn.json"), encoding="utf-8") as f:
        zh = json.load(f)
    with open(os.path.join(ASSETS, "lang", "en_us.json"), encoding="utf-8") as f:
        en = json.load(f)

    # 1. Settings labels/translations
    setting_rows = []
    for row in settings:
        kind = row[0]
        key, label, tooltip = row[1], row[2], row[3]
        setting_rows.append({
            "key": key, "label": label, "tooltip": tooltip,
            "zh_label": zh.get(label), "zh_tooltip": zh.get(tooltip),
            "en_label": en.get(label), "en_tooltip": en.get(tooltip),
        })
    settings_total = len(setting_rows)
    settings_ok = sum(1 for r in setting_rows if r["zh_label"] and r["zh_tooltip"] and r["en_label"] and r["en_tooltip"])

    # 2. Every block group answer (all 5 causes)
    def evaluate(pe):
        play = None
        if pe["ok"]:
            if pe["event"].startswith("minecraft:"):
                play = ("vanilla_event", "minecraft/sounds.json (prepared 26.3 resources)")
            else:
                play = registry.resolve_event(pe["event"])
        sub_key = None
        sub_zh = None
        sub_source = None
        if pe["ok"]:
            if pe["event"].startswith("minecraft:"):
                sub_source = "vanilla_event_expected" if play else None
            else:
                sub_key = registry.subtitle(pe["event"])
                sub_zh = zh.get(sub_key) if sub_key else None
                if sub_key:
                    if sub_zh:
                        sub_source = "mod_lang"
                    elif sub_key.startswith(("subtitles.", "sound.")):
                        sub_source = "vanilla_lang_expected"
                    else:
                        sub_source = "missing_translation"
        fv, fp = CAUSE_FACTOR[pe["cause"]](pe["volume"], pe["pitch"]) if pe["ok"] else (0.0, 0.0)
        return {
            **pe,
            "playable": bool(play),
            "play_source": play[0] if play else None,
            "play_file": play[1] if play else None,
            "final_volume": round(fv, 4),
            "final_pitch": round(fp, 4),
            "subtitle_key": sub_key,
            "subtitle_zh": sub_zh,
            "subtitle_source": sub_source,
        }

    rows = [evaluate(pe) for pe in probe_events]

    total = len(rows)
    answered = sum(1 for r in rows if r["ok"])
    playable = sum(1 for r in rows if r["playable"])
    by_source = {}
    for r in rows:
        if r["playable"]:
            by_source[r["play_source"]] = by_source.get(r["play_source"], 0) + 1
    subtitle_ready = sum(1 for r in rows if r["playable"] and (
        (r["subtitle_key"] and r["subtitle_source"] in ("mod_lang", "vanilla_lang_expected"))
        or r["subtitle_source"] == "vanilla_event_expected"))
    subtitle_none = sum(1 for r in rows if r["playable"] and r["play_source"] in ("sounds_ogg", "vanilla_ref") and not r["subtitle_key"])
    subtitle_bad = sum(1 for r in rows if r["playable"] and r["subtitle_key"] and r["subtitle_source"] == "missing_translation")
    silent_rows = [r for r in rows if not r["playable"]]
    bad_levels = sum(1 for r in rows if r["playable"] and (r["final_volume"] <= 0 or r["final_pitch"] <= 0))

    # distinct events
    distinct = OrderedDict()
    for r in rows:
        distinct.setdefault(r["event"], r)
    distinct_playable = sum(1 for r in distinct.values() if r["playable"])
    distinct_no_subtitle = sorted(e for e, r in distinct.items() if r["playable"] and r["play_source"] in ("sounds_ogg", "vanilla_ref") and not r["subtitle_key"])
    distinct_vanilla_ref = sorted(e for e, r in distinct.items() if r["play_source"] == "vanilla_ref")
    distinct_vanilla_event = sorted(e for e, r in distinct.items() if r["play_source"] == "vanilla_event")

    # sample block trace (direct probes, independent of group ordering)
    samples = []
    uncovered_samples = []
    for r in [evaluate(pe) for pe in extra_events]:
        if not r["ok"]:
            uncovered_samples.append({"block": r["block"], "tag": r["tag"], "cause": r["cause"], "mod_override": False})
            continue
        sub_display = r["subtitle_zh"]
        if r["subtitle_source"] == "vanilla_lang_expected":
            sub_display = "（原版字幕键，由原版 zh_cn 翻译）"
        elif r["subtitle_source"] == "vanilla_event_expected":
            sub_display = "（原版事件，由原版 sounds.json 提供字幕）"
        samples.append({
            "group": r["group"], "block": r["block"] or f"tag:{r['tag']}", "cause": r["cause"],
            "event": r["event"], "playable": r["playable"], "play_source": r["play_source"],
            "volume": r["volume"], "pitch": r["pitch"],
            "final_volume": r["final_volume"], "final_pitch": r["final_pitch"],
            "subtitle_key": r["subtitle_key"], "subtitle_zh": sub_display,
        })

    toggle_ok = toggle == (0, 1)
    passed = (
        settings_total == 11 and settings_ok == 11
        and toggle_ok
        and total == 57 * 5 and answered == total
        and playable == total and silent_rows == [] and bad_levels == 0
        and subtitle_bad == 0
    )

    report = {
        "ok": bool(passed),
        "environment": {
            "no_audio_device_required": True,
            "method": "real mod-sounds compiled with Linux mock host + Horizon SoundRegistry/subtitle replica + real sounds-assets",
            "limits": [
                "No Horizon executable runs on this VM; this verifies what the game would resolve and notify, not mixer PCM.",
                "minecraft: events and minecraft: file references depend on the prepared 26.3 vanilla resources (not on this VM; assumed present).",
                "18 block events carry no subtitle field in the upstream sounds.json; they still play but cannot appear in the subtitle overlay.",
            ],
        },
        "settings": {"total": settings_total, "translated_zh_en": settings_ok, "items": setting_rows},
        "block_probe": {
            "total": total, "answered_override": answered, "playable": playable,
            "by_source": by_source, "subtitle_ready": subtitle_ready,
            "subtitle_none": subtitle_none, "subtitle_missing_translation": subtitle_bad,
            "silent_rows": len(silent_rows), "bad_levels": bad_levels,
            "distinct_events": len(distinct), "distinct_playable": distinct_playable,
            "distinct_no_subtitle": distinct_no_subtitle,
            "distinct_vanilla_refs": distinct_vanilla_ref,
            "distinct_vanilla_events": distinct_vanilla_event,
        },
        "toggle": {"blocks_off_override": toggle[0], "blocks_on_override": toggle[1], "ok": toggle_ok},
        "samples": samples,
        "uncovered_samples": uncovered_samples,
        "rows": rows,
    }
    with open(REPORT_JSON, "w", encoding="utf-8") as f:
        json.dump(report, f, ensure_ascii=False, indent=2)

    lines = []
    lines.append("# Sounds 离线发声/字幕验证报告\n")
    lines.append(f"**总体结果：{'✅ 通过' if passed else '❌ 未通过'}**\n")
    lines.append("> 无 sound card/Windows exe 也能验证：编译真实 `mod-sounds`（Linux mock host）→ 仿真 Horizon `SoundRegistry` 解析 → 仿真 `resolve`/`notify` 字幕通知。\n")
    lines.append("## 汇总\n")
    lines.append(f"- 真实模组 `sound_type` 应答：{answered}/{total}（57 组 × step/fall/place/break/dig）")
    lines.append(f"- 游戏可解析并尝试播放（会写入音频通道/`heard` 计数）：{playable}/{total}")
    lines.append(f"  - `sounds:` 自有 `.ogg` 文件：{by_source.get('sounds_ogg', 0)}")
    lines.append(f"  - `minecraft:` 原版事件/资源引用：vanilla_event={by_source.get('vanilla_event', 0)} + vanilla_ref={by_source.get('vanilla_ref', 0)}（依赖 prepared 26.3 原版资源，VM 未带）")
    lines.append(f"- 会触发字幕 overlay 通知（含原版事件按原版字幕预计）：{subtitle_ready}/{playable}；自有事件 sounds.json 本身无 subtitle：{subtitle_none}；翻译缺失：{subtitle_bad}")
    lines.append(f"- 最终音量/音高异常：{bad_levels}；静音/未解析：{len(silent_rows)}")
    lines.append(f"- 独立事件数：{len(distinct)}，可播放 {distinct_playable}")
    lines.append(f"- 设置项翻译：{settings_ok}/{settings_total}（zh_cn + en_us 的 label/tooltip）")
    lines.append(f"- 开关回归：关闭 blocks → override={toggle[0]}（应为 0），恢复 → override={toggle[1]}（应为 1）\n")
    lines.append("## 示例事件（真实模组输出）\n")
    lines.append("| 方块 | 原因 | 模组输出事件 | 解析来源 | 游戏最终 vol/pitch | 字幕键 | 中文字幕 |")
    lines.append("|---|---|---|---|---|---|---|")
    for s in samples:
        lines.append(f"| {s['block']} | {s['cause']} | `{s['event']}` | {s['play_source']} | {s['final_volume']} / {s['final_pitch']} | {s['subtitle_key'] or '（无）'} | {s['subtitle_zh'] or '（无）'} |")
    if uncovered_samples:
        blocks = sorted({u["block"] or ("tag:" + u["tag"]) for u in uncovered_samples})
        lines.append(f"\n未覆盖示例：{', '.join('`' + b + '`' for b in blocks)} —— 模组 `sound_type` 返回 0，Horizon 保留原版声音类型，由原版声音接管（不是静音）。")
    lines.append("\n## 限制\n")
    for lim in report["environment"]["limits"]:
        lines.append(f"- {lim}")
    with open(REPORT_MD, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")

    print(f"OK={passed} settings={settings_ok}/{settings_total} events={answered}/{total} playable={playable}/{total} "
          f"subtitle_ready={subtitle_ready} subtitle_none={subtitle_none} subtitle_bad={subtitle_bad} silent={len(silent_rows)} toggle={toggle}")
    print("report:", REPORT_MD)
    print("samples:", len(samples))


if __name__ == "__main__":
    main()