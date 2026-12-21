//! Data-integrity tests carried over from the native port plus host-mock behaviour tests.
//! Run on Linux with:  rustc --edition 2024 --test src/lib.rs -o /tmp/sounds-test

use std::sync::{Mutex, MutexGuard};

use crate::data;
use crate::{blocks, ffi, sounds_register};

static LOCK: Mutex<()> = Mutex::new(());

fn setup() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ffi::mock_reset();
    g
}

fn plays() -> Vec<(String, f32, f32)> {
    ffi::mock_with(|s| s.plays.clone())
}

fn defined(event: &str) -> bool {
    data::SOUND_EVENTS.contains(&event)
}

// ---------------------------------------------------------------- data integrity

#[test]
fn every_block_group_has_its_five_events() {
    let _g = setup();
    assert_eq!(data::BLOCK_GROUPS.len(), 57, "block groups from the jar");
    for group in data::BLOCK_GROUPS {
        for (cause, event) in [
            ("break", group.break_sound),
            ("step", group.step),
            ("place", group.place),
            ("hit", group.hit),
            ("fall", group.fall),
        ] {
            assert!(
                event.starts_with("minecraft:") || defined(event),
                "block group {} has no {cause} event {event}",
                group.id
            );
        }
        assert!(
            group.blocks.len() + group.tags.len() > 0,
            "group {} names nothing",
            group.id
        );
    }
}

#[test]
fn every_item_and_screen_event_is_defined() {
    let _g = setup();
    for item in data::ITEM_SOUNDS {
        assert!(
            item.event.starts_with("minecraft:") || defined(item.event),
            "item {} names {}",
            item.id,
            item.event
        );
    }
    for screen in data::SCREEN_SOUNDS {
        assert!(
            screen.event.starts_with("minecraft:") || defined(screen.event),
            "screen {} names {}",
            screen.menu,
            screen.event
        );
    }
}

#[test]
fn the_event_table_is_the_jar_s() {
    let _g = setup();
    assert_eq!(data::SOUND_EVENTS.len(), 270);
    assert!(data::SOUND_EVENTS.iter().all(|event| event.starts_with("sounds:")));
}

#[test]
fn a_block_is_covered_once_by_the_last_group_that_names_it() {
    let _g = setup();
    let mut seen = std::collections::HashMap::new();
    for group in data::BLOCK_GROUPS {
        for block in group.blocks {
            seen.insert(block, group.id);
        }
    }
    assert_eq!(seen.get(&"minecraft:ice"), Some(&"ice"));
    assert_eq!(seen.get(&"minecraft:oak_log"), Some(&"oak_log"));
    assert!(seen.contains_key(&"minecraft:glass"));
}

// ---------------------------------------------------------------- behaviour on the mock bridge

#[test]
fn register_registers_11_settings_and_attaches_groups() {
    let _g = setup();
    sounds_register();
    ffi::mock_with(|s| {
        assert_eq!(s.toggles.len(), 8, "8 toggles");
        assert_eq!(s.ranges.len(), 3, "3 volume sliders");
        let names: Vec<&str> = s.toggles.iter().map(|t| t.0.as_str()).collect();
        assert!(names.contains(&"master") && names.contains(&"swing"));
        let rnames: Vec<&str> = s.ranges.iter().map(|t| t.0.as_str()).collect();
        assert_eq!(rnames, vec!["block_volume", "ui_volume", "chat_volume"]);
        // Label/tooltip keys follow the original's translation keys.
        assert_eq!(s.toggles[0].1, "sounds.setting.master");
        assert_eq!(s.toggles[0].2, "sounds.setting.master.tooltip");
        assert_eq!(s.ranges[0].1, "sounds.setting.block_volume");
        assert_eq!(s.ranges[0].2, "sounds.setting.block_volume.tooltip");
        // Every block and tag of the enabled groups is attached when the registry is unknown.
        let mut blocks_n = 0usize;
        let mut tags_n = 0usize;
        for g in data::BLOCK_GROUPS.iter().filter(|g| g.enabled) {
            blocks_n += g.blocks.len();
            tags_n += g.tags.len();
        }
        assert_eq!(s.attached_blocks.len(), blocks_n);
        assert_eq!(s.attached_tags.len(), tags_n);
        assert!(tags_n > 0, "some group uses tags");
    });
}

#[test]
fn register_skips_blocks_missing_from_the_registry() {
    let _g = setup();
    let mut known = std::collections::HashSet::new();
    known.insert("minecraft:oak_log".to_string());
    ffi::mock_with(|s| s.known_blocks = Some(known));
    sounds_register();
    ffi::mock_with(|s| {
        assert_eq!(s.attached_blocks, vec!["minecraft:oak_log".to_string()]);
    });
}

#[test]
fn screen_opening_closing_and_container_rules() {
    let _g = setup();
    crate::config::refresh();
    ffi::mock_with(|s| s.millis = 1_000);
    crate::sounds_screen_opening(
        "inventory".as_ptr(),
        9,
        core::ptr::null(),
        0,
        0,
    );
    let p = plays();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].0, "minecraft:ui.toast.in");
    assert_eq!(p[0].1, 2.0);
    assert_eq!(p[0].2, 0.5);

    // A mapped menu plays its own sound.
    crate::sounds_screen_opening(
        "container".as_ptr(),
        9,
        "minecraft:anvil".as_ptr(),
        15,
        1,
    );
    let p = plays();
    assert_eq!(p.last().unwrap().0, "sounds:block.anvil.use");

    // A non-container screen stays silent.
    ffi::mock_with(|s| s.plays.clear());
    crate::sounds_screen_opening("chat".as_ptr(), 4, core::ptr::null(), 0, 0);
    assert!(plays().is_empty());

    // Closing plays toast-out.
    crate::sounds_screen_closing("inventory".as_ptr(), 9, core::ptr::null(), 0, 0);
    assert_eq!(plays().last().unwrap().0, "minecraft:ui.toast.out");
}

#[test]
fn scroll_typed_and_item_click_follow_settings() {
    let _g = setup();
    crate::config::refresh();
    ffi::mock_with(|s| s.millis = 5_000);

    // Wheel over a container, then over a screen with no menu (silent).
    crate::sounds_screen_mouse_scroll_pre(1, 1.0);
    crate::sounds_screen_mouse_scroll_pre(0, 1.0);
    crate::sounds_screen_mouse_scroll_pre(1, 0.0);
    let p = plays();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].0, "sounds:ui.inventory.scroll");
    assert_eq!(p[0].1, 1.8);

    // Typing.
    crate::sounds_screen_char_typed_pre();
    assert_eq!(plays().last().unwrap().0, "sounds:ui.inventory.scroll");
    assert_eq!(plays().last().unwrap().1, 1.6);

    // Creative middle button = copy, right button = delete.
    ffi::mock_with(|s| {
        s.plays.clear();
        s.millis = 6_000;
    });
    crate::sounds_screen_mouse_btn_pre(1, "creative".as_ptr(), 8, 2);
    assert_eq!(plays().last().unwrap().0, "sounds:ui.inventory.copy");
    ffi::mock_with(|s| s.millis = 6_100);
    crate::sounds_screen_mouse_btn_pre(1, "creative".as_ptr(), 8, 1);
    assert_eq!(plays().last().unwrap().0, "sounds:ui.inventory.delete");

    // Container left click with a hovered item plays that item's own sound.
    ffi::mock_with(|s| {
        s.millis = 6_200;
        s.hovered_item = Some("minecraft:oak_log".to_string());
    });
    crate::sounds_screen_mouse_btn_pre(1, "container".as_ptr(), 9, 0);
    assert_eq!(plays().last().unwrap().0, "sounds:block.oak_log.place");

    // Drag plays the drag sound.
    ffi::mock_with(|s| s.millis = 6_300);
    crate::sounds_screen_mouse_drag_pre(1);
    assert_eq!(plays().last().unwrap().0, "sounds:ui.inventory.pick");
    assert_eq!(plays().last().unwrap().1, 1.6);

    // Turning the master switch off silences everything after a refresh.
    ffi::mock_with(|s| {
        s.plays.clear();
        s.bools.insert("master".to_string(), false);
        s.millis = 7_000;
    });
    crate::sounds_tick_post();
    crate::sounds_screen_char_typed_pre();
    assert!(plays().is_empty());
}

#[test]
fn hotbar_key_sword_bow_and_drop() {
    let _g = setup();
    crate::config::refresh();
    ffi::mock_with(|s| s.millis = 10_000);

    crate::sounds_key_mapping_pre("key.hotbar.3".as_ptr(), 12, 1);
    assert_eq!(plays().last().unwrap().0, "sounds:ui.inventory.scroll");
    // Releases and other keys are ignored.
    ffi::mock_with(|s| s.plays.clear());
    crate::sounds_key_mapping_pre("key.hotbar.3".as_ptr(), 12, 0);
    crate::sounds_key_mapping_pre("key.jump".as_ptr(), 8, 1);
    assert!(plays().is_empty());

    // Q in a screen plays the drop sound.
    ffi::mock_with(|s| s.observed_screen_open = true);
    crate::sounds_key_mapping_pre("key.drop".as_ptr(), 8, 1);
    assert_eq!(plays().last().unwrap().0, "sounds:ui.inventory.drop");

    // Sword swing, with the 250 ms cooldown shared between both click hooks.
    ffi::mock_with(|s| {
        s.plays.clear();
        s.millis = 11_000;
        s.hand_item = Some("minecraft:diamond_sword".to_string());
    });
    crate::sounds_left_click_empty();
    assert_eq!(plays().len(), 1);
    assert_eq!(plays()[0].0, "sounds:item.sword.swoosh");
    ffi::mock_with(|s| s.millis = 11_100);
    crate::sounds_attack_target();
    assert_eq!(plays().len(), 1, "cooldown blocks the second swing");
    ffi::mock_with(|s| s.millis = 11_300);
    crate::sounds_attack_target();
    assert_eq!(plays().len(), 2);

    // Bow.
    ffi::mock_with(|s| {
        s.plays.clear();
        s.hand_item = Some("minecraft:bow".to_string());
    });
    crate::sounds_right_click_empty();
    assert_eq!(plays().last().unwrap().0, "sounds:item.bow");

    // Hotbar scrolling while playing.
    ffi::mock_with(|s| s.plays.clear());
    crate::sounds_mouse_scrolling(1.0);
    assert_eq!(plays().len(), 1);
    assert_eq!(plays()[0].0, "sounds:ui.inventory.scroll");
    assert_eq!(plays()[0].1, 1.8);
    crate::sounds_mouse_scrolling(0.0);
    assert_eq!(plays().len(), 1);
}

#[test]
fn chat_mention_prefers_mention_sound_and_ignores_overlay() {
    let _g = setup();
    crate::config::refresh();
    ffi::mock_with(|s| {
        s.millis = 20_000;
        s.player_name = Some("Alex".to_string());
    });

    crate::sounds_chat_received(0, "hey @alex, look".as_ptr(), 15);
    assert_eq!(plays().last().unwrap().0, "sounds:ui.chat.ping");
    assert_eq!(plays().last().unwrap().1, 1.8);

    // Overlay (action bar) messages stay silent.
    ffi::mock_with(|s| s.plays.clear());
    crate::sounds_chat_received(1, "hey @alex, look".as_ptr(), 15);
    assert!(plays().is_empty());

    // An ordinary line is throttled to one per 500 ms.
    ffi::mock_with(|s| s.millis = 21_000);
    crate::sounds_chat_received(0, "hello".as_ptr(), 5);
    assert_eq!(plays().last().unwrap().0, "sounds:ui.inventory.scroll");
    ffi::mock_with(|s| s.millis = 21_200);
    crate::sounds_chat_received(0, "hello again".as_ptr(), 11);
    assert_eq!(plays().len(), 1, "chat cooldown");
}

#[test]
fn block_sound_type_and_hit_sound() {
    let _g = setup();
    crate::config::refresh();

    assert_eq!(
        blocks::event_for("minecraft:oak_log", "", blocks::CAUSE_BREAK),
        Some("sounds:block.oak_log.break")
    );
    assert_eq!(
        blocks::event_for("minecraft:oak_log", "", blocks::CAUSE_STEP),
        Some("sounds:block.oak_log.step")
    );
    assert_eq!(
        blocks::event_for("minecraft:oak_log", "", blocks::CAUSE_DIG),
        Some("sounds:block.oak_log.hit")
    );
    assert_eq!(blocks::event_for("minecraft:bedrock_unknown", "", blocks::CAUSE_BREAK), None);
    assert_eq!(blocks::event_for("minecraft:oak_log", "", 99), None);

    // Tag-attached part: block id unknown, tag names the group.
    assert_eq!(
        blocks::event_for("", "minecraft:cauldrons", blocks::CAUSE_BREAK),
        Some("sounds:block.sheet_metal.break")
    );

    // Hit sound plays the group's hit event and cancels the vanilla one.
    ffi::mock_with(|s| s.plays.clear());
    let cancelled = crate::sounds_play_hit_sound("minecraft:oak_log".as_ptr(), 17, core::ptr::null(), 0);
    assert_eq!(cancelled, 1);
    let p = plays();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].0, "sounds:block.oak_log.hit");

    // Unknown block -> not cancelled, nothing played.
    ffi::mock_with(|s| s.plays.clear());
    let cancelled = crate::sounds_play_hit_sound("minecraft:bedrock_unknown".as_ptr(), 25, core::ptr::null(), 0);
    assert_eq!(cancelled, 0);
    assert!(plays().is_empty());

    // Master switch off at the block layer after refresh.
    ffi::mock_with(|s| {
        s.bools.insert("blocks".to_string(), false);
        s.millis = 50_000;
    });
    crate::sounds_tick_post();
    assert_eq!(blocks::event_for("minecraft:oak_log", "", blocks::CAUSE_BREAK), None);
}