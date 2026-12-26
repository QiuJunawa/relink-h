//! Native (`rustc --test`) tests for the Relink-H Sounds port.
//!
//! Run from any platform:
//!   rustc --edition 2024 --test templates/mod-sounds/src/lib.rs -o sounds-tests
//!   ./sounds-tests
//!
//! Tests run against `mock_host.rs`, never against a live game. They cover the
//! data tables, the official settings mapping, every implemented hook branch,
//! the documented approximations, and the gaps whose config must stay inert.

use std::sync::{Mutex, MutexGuard};

use crate::audio::{self, ItemContext};
use crate::config::{self, SoundId};
use crate::data;
use crate::{blocks, chat, ffi, ui};

static LOCK: Mutex<()> = Mutex::new(());

fn setup() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ffi::mockReset();
    config::resetForTests();
    ui::resetForTests();
    chat::resetForTests();
    config::refresh();
    g
}

fn plays() -> Vec<(String, f32, f32)> {
    ffi::mockWith(|s| s.plays.clone())
}

fn clearPlays() {
    ffi::mockWith(|s| {
        s.plays.clear();
        s.play_subtitles.clear();
    });
}

fn playSubtitles() -> Vec<bool> {
    ffi::mockWith(|s| s.play_subtitles.clone())
}

fn millis(ms: u64) {
    ffi::mockWith(|s| s.millis = ms);
}

fn setBool(key: &str, value: bool) {
    ffi::mockWith(|s| {
        s.bools.insert(key.to_string(), value);
    });
    config::refresh();
}

fn setFloat(key: &str, value: f64) {
    ffi::mockWith(|s| {
        s.floats.insert(key.to_string(), value);
    });
    config::refresh();
}

fn expectOne(event: &str, pitch: f32, volume: f32) {
    let p = plays();
    assert_eq!(p.len(), 1, "expected exactly one play, got {p:?}");
    assert_eq!(p[0].0, event);
    assert!((p[0].1 - pitch).abs() < 1e-6, "pitch {} != {pitch}", p[0].1);
    assert!((p[0].2 - volume).abs() < 1e-6, "volume {} != {volume}", p[0].2);
}

fn expectLast(event: &str, pitch: f32, volume: f32) {
    let p = plays();
    let last = p.last().expect("a sound was played");
    assert_eq!(last.0, event);
    assert!((last.1 - pitch).abs() < 1e-6, "pitch {} != {pitch}", last.1);
    assert!((last.2 - volume).abs() < 1e-6, "volume {} != {volume}", last.2);
}

fn openScreen(id: &str, menu: Option<&str>) {
    match menu {
        Some(menu) => crate::sounds_screen_opening(
            id.as_ptr(),
            id.len(),
            menu.as_ptr(),
            menu.len(),
            1,
        ),
        None => crate::sounds_screen_opening(id.as_ptr(), id.len(), core::ptr::null(), 0, 0),
    }
}

fn closeScreen(id: &str, menu: Option<&str>) {
    match menu {
        Some(menu) => crate::sounds_screen_closing(
            id.as_ptr(),
            id.len(),
            menu.as_ptr(),
            menu.len(),
            1,
        ),
        None => crate::sounds_screen_closing(id.as_ptr(), id.len(), core::ptr::null(), 0, 0),
    }
}

/// Mirrors Horizon's real event order when leaving a screen for gameplay:
/// `screen_opening(current, playing)` first, then `screen_closing(current)`.
fn closeToGame(id: &str, menu: Option<&str>) {
    openScreen("playing", None);
    closeScreen(id, menu);
}

fn mouseButton(has_menu: bool, id: &str, button: i32) {
    crate::sounds_screen_mouse_btn_pre(has_menu as u32, id.as_ptr(), id.len(), button);
}

fn scroll(has_menu: bool, y: f64) {
    crate::sounds_screen_mouse_scroll_pre(has_menu as u32, y);
}

fn pressKey(mapping: &str, pressed: bool) {
    crate::sounds_key_mapping_pre(mapping.as_ptr(), mapping.len(), pressed as u32);
}

fn chatLine(overlay: bool, text: &str) {
    crate::sounds_chat_received(overlay as u32, text.as_ptr(), text.len());
}

fn blockSound(block: &str, tag: &str, cause: u32) -> (u32, String, f32, f32) {
    let mut out = ffi::SoundDefOut {
        event: core::ptr::null(),
        event_len: 0,
        pitch: 0.0,
        volume: 0.0,
    };
    let overridden = crate::sounds_block_sound(
        block.as_ptr(),
        block.len(),
        tag.as_ptr(),
        tag.len(),
        cause,
        &mut out,
    );
    let event = unsafe { ffi::strFromRaw(out.event, out.event_len) }.to_string();
    (overridden, event, out.pitch, out.volume)
}

fn hitSound(block: &str, tag: &str) -> u32 {
    crate::sounds_play_hit_sound(block.as_ptr(), block.len(), tag.as_ptr(), tag.len())
}

// -----------------------------------------------------------------------------
// Data integrity
// -----------------------------------------------------------------------------

#[test]
fn dataTablesHaveTheOfficialCountsAndValidEvents() {
    let _g = setup();
    assert_eq!(data::BLOCK_GROUPS.len(), 57);
    assert_eq!(data::ITEM_SOUNDS.len(), 49);
    assert_eq!(data::SCREEN_SOUNDS.len(), 14, "one row per screen file");
    assert_eq!(data::SOUND_EVENTS.len(), 270);
    assert!(data::SOUND_EVENTS.iter().all(|e| e.starts_with("sounds:")));

    for group in data::BLOCK_GROUPS {
        for (name, event) in [
            ("break", group.break_sound),
            ("step", group.step),
            ("place", group.place),
            ("hit", group.hit),
            ("fall", group.fall),
        ] {
            assert!(
                event.starts_with("minecraft:") || data::SOUND_EVENTS.contains(&event),
                "block group {} has undefined {name} event {event}",
                group.id
            );
        }
        assert!(group.blocks.len() + group.tags.len() > 0);
        assert!(group.enabled, "all 57 official block groups are enabled");
    }
    for item in data::ITEM_SOUNDS {
        assert!(
            item.event.starts_with("minecraft:") || data::SOUND_EVENTS.contains(&item.event),
            "item {} has undefined event {}",
            item.id,
            item.event
        );
        assert!(item.items.len() + item.tags.len() > 0);
        assert!(item.volume.is_none_or(|v| v > 0.0));
        assert!(item.pitch.is_none_or(|v| v > 0.0));
    }
    for screen in data::SCREEN_SOUNDS {
        assert!(
            screen.event.starts_with("minecraft:") || data::SOUND_EVENTS.contains(&screen.event),
            "screen {} has undefined event {}",
            screen.id,
            screen.event
        );
        assert!(!screen.menus.is_empty() || !screen.tags.is_empty());
        assert!(screen.tags.is_empty(), "official screens have no tag keys");
    }
    let menuCount: usize = data::SCREEN_SOUNDS.iter().map(|s| s.menus.len()).sum();
    assert_eq!(menuCount, 16, "14 files expand to 16 explicit menu keys");
    assert!(
        data::SCREEN_SOUNDS
            .iter()
            .any(|s| s.menus.contains(&"minecraft:enchantment")),
        "enchantment_table uses the registered menu id minecraft:enchantment"
    );
}

#[test]
fn itemOptionalFieldsKeepTheirPresenceBit() {
    let _g = setup();
    assert_eq!(data::ITEM_SOUNDS.iter().filter(|i| i.volume.is_some()).count(), 19);
    assert_eq!(data::ITEM_SOUNDS.iter().filter(|i| i.pitch.is_some()).count(), 19);
    let trial = data::ITEM_SOUNDS.iter().find(|i| i.id == "trial_keys").unwrap();
    assert_eq!(trial.pitch, Some(1.0), "explicit 1.0 must not collapse to None");
    assert_eq!(trial.volume, Some(0.4));
    let anvil = data::ITEM_SOUNDS.iter().find(|i| i.id == "anvils").unwrap();
    assert_eq!((anvil.pitch, anvil.volume), (None, None));
    let bowl = data::ITEM_SOUNDS.iter().find(|i| i.id == "bowl").unwrap();
    assert_eq!((bowl.pitch, bowl.volume), (Some(1.85), Some(0.25)));
}

#[test]
fn itemTagDefinitionsAreExpandedUsingTheHorizonSnapshot() {
    let _g = setup();
    let bowl = data::ITEM_SOUNDS.iter().find(|i| i.id == "bowl_food").unwrap();
    assert_eq!(bowl.tags, &["c:foods/soup"]);
    assert!(bowl.expanded_items.contains(&"minecraft:beetroot_soup"));

    let crop = data::ITEM_SOUNDS.iter().find(|i| i.id == "crop_food").unwrap();
    assert!(crop.expanded_items.contains(&"minecraft:apple"));
    assert!(crop.expanded_items.contains(&"minecraft:carrot"));
    assert!(crop.expanded_items.contains(&"minecraft:sweet_berries"));
    assert!(crop.expanded_items.contains(&"minecraft:bread"));

    let dyes = data::ITEM_SOUNDS.iter().find(|i| i.id == "dyes").unwrap();
    assert!(dyes.expanded_items.contains(&"minecraft:red_dye"));
    assert_eq!(dyes.expanded_items.len(), 16);

    let buckets = data::ITEM_SOUNDS.iter().find(|i| i.id == "filled_buckets").unwrap();
    assert!(buckets.expanded_items.contains(&"minecraft:water_bucket"));
    assert!(buckets.expanded_items.contains(&"minecraft:axolotl_bucket"));

    let meat = data::ITEM_SOUNDS.iter().find(|i| i.id == "meat_and_fish").unwrap();
    assert!(meat.expanded_items.contains(&"minecraft:beef"));
    assert!(meat.expanded_items.contains(&"minecraft:cooked_cod"));

    let shards = data::ITEM_SOUNDS.iter().find(|i| i.id == "shards").unwrap();
    assert_eq!(shards.items, &["minecraft:disc_fragment_5"]);
    assert!(shards.expanded_items.contains(&"minecraft:angler_pottery_sherd"));
    assert!(!shards.expanded_items.contains(&"minecraft:disc_fragment_5"));

    let expanded: usize = data::ITEM_SOUNDS.iter().map(|i| i.expanded_items.len()).sum();
    assert_eq!(expanded, 75, "deduplicated expansion count from the snapshot");
    assert!(
        data::ITEM_SOUNDS.iter().all(|i| i.expanded_items.is_empty() == i.tags.is_empty()),
        "only the six tag definitions have expanded items"
    );
}

#[test]
fn overlappingBlockGroupsKeepTheObservedLastWinner() {
    let _g = setup();
    assert_eq!(blocks::groupForItem("minecraft:frosted_ice").unwrap().id, "packed_ice");
    assert_eq!(blocks::groupForItem("minecraft:end_stone").unwrap().id, "prismarine");
    assert_eq!(
        blocks::groupForItem("minecraft:mossy_cobblestone").unwrap().id,
        "mossy_cobblestone"
    );
    // The one block-tag group is also usable for BlockItem fallback.
    assert_eq!(blocks::groupForItem("minecraft:cauldron").unwrap().id, "sheet_metal");
    assert_eq!(blocks::groupForItem("minecraft:water_cauldron").unwrap().id, "sheet_metal");
}

// -----------------------------------------------------------------------------
// Settings registration and refresh
// -----------------------------------------------------------------------------

#[test]
fn registerPublishesTheCompleteOfficialSettingsSurface() {
    let _g = setup();
    let (settingsBefore, clocksBefore) =
        ffi::mockWith(|s| (s.setting_reads, s.clock_reads));
    crate::sounds_register();
    ffi::mockWith(|s| {
        // The real bridge enters no HostGuard during client.register: reading
        // a setting or the clock there would panic the game. Registration may
        // only call the register/registry/attach functions.
        assert_eq!(s.setting_reads, settingsBefore, "register must not read settings");
        assert_eq!(s.clock_reads, clocksBefore, "register must not read the clock");
        assert_eq!(s.toggles.len(), 47, "27 enabled + 11 dynamic + 9 official flags");
        assert_eq!(s.ranges.len(), 57, "27 pitch + 27 volume + 3 official ranges");
        // Unique keys only (the host registrar silently ignores duplicates).
        let mut keys: Vec<&str> = s
            .toggles
            .iter()
            .map(|t| t.0.as_str())
            .chain(s.ranges.iter().map(|r| r.0.as_str()))
            .collect();
        let total = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), total, "every registered setting key is unique");
        // Horizon's SettingSpec key rules: <= 64 bytes of a-z, 0-9, _, -, .
        // and never starting with a dot. Labels/tooltips must be non-empty.
        for key in &keys {
            assert!(key.len() <= 64, "key too long for the host: {key}");
            assert!(!key.is_empty() && !key.starts_with('.'), "bad key: {key}");
            assert!(
                key.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.')),
                "key uses a character the host rejects: {key}"
            );
        }
        for (key, label, tooltip, _) in &s.toggles {
            assert!(!key.is_empty() && !label.is_empty() && !tooltip.is_empty());
        }
        for (key, label, tooltip, default, min, max, step) in &s.ranges {
            assert!(!key.is_empty() && !label.is_empty() && !tooltip.is_empty());
            assert!(min.is_finite() && max.is_finite() && min < max, "bad range {key}");
            assert!(*step > 0.0 && *step <= max - min, "bad step {key}");
            assert!(*default >= *min && *default <= *max, "bad default {key}");
        }

        // Sound labels reuse the official resource-pack language keys.
        let sword = s
            .toggles
            .iter()
            .find(|t| t.0 == "world.sword_swoosh.enabled")
            .expect("sword enabled toggle");
        assert_eq!(sword.1, "sounds.config.swordSwoosh.option");
        assert_eq!(sword.2, "sounds.config.swordSwoosh.option.description");
        assert!(sword.3);
        let closeDynamic = s
            .toggles
            .iter()
            .find(|t| t.0 == "ui.inventory_close.dynamic")
            .expect("inventoryClose dynamic toggle");
        assert!(!closeDynamic.3, "official inventoryClose dynamic default is false");
        let openDynamic = s
            .toggles
            .iter()
            .find(|t| t.0 == "ui.inventory_open.dynamic")
            .expect("inventoryOpen dynamic toggle");
        assert!(openDynamic.3);

        let pitch = s
            .ranges
            .iter()
            .find(|r| r.0 == "world.bow_pull.pitch")
            .expect("bow pitch range");
        assert_eq!(pitch.1, "sounds.config.pitch.name");
        assert_eq!(pitch.2, "sounds.config.pitch.description");
        assert_eq!((pitch.3, pitch.4, pitch.5, pitch.6), (1.0, 0.0, 2.0, 0.1));
        let volume = s
            .ranges
            .iter()
            .find(|r| r.0 == "world.bow_pull.volume")
            .expect("bow volume range");
        assert_eq!(volume.1, "sounds.config.volume.name");
        assert_eq!((volume.3, volume.4, volume.5, volume.6), (0.25, 0.0, 2.0, 0.1));

        let global = s
            .ranges
            .iter()
            .find(|r| r.0 == "global_volume")
            .expect("global volume range");
        assert_eq!(global.1, "sounds.config.option.globalVolume");
        assert_eq!((global.3, global.4, global.5, global.6), (1.0, 0.0, 1.0, 0.1));
        let itemCd = s
            .ranges
            .iter()
            .find(|r| r.0 == "world.item_sound_cooldown")
            .unwrap();
        assert_eq!((itemCd.3, itemCd.4, itemCd.5, itemCd.6), (0.05, 0.0, 60.0, 0.05));
        let chatCd = s
            .ranges
            .iter()
            .find(|r| r.0 == "chat.chat_sound_cooldown")
            .unwrap();
        assert_eq!((chatCd.3, chatCd.4, chatCd.5, chatCd.6), (0.5, 0.0, 60.0, 0.05));

        for key in [
            "world.enable_enderpearl_variety",
            "world.disable_blocks_entirely",
            "world.ignore_empty_inventory_slots",
            "world.ignore_empty_hotbar_slots",
            "world.enable_item_sound_cooldown",
            "world.enable_dynamic_item_sounds",
            "chat.ignore_system_chats",
            "chat.enable_chat_sound_cooldown",
            "event.ignore_silenced_status_effects",
        ] {
            assert!(s.toggles.iter().any(|t| t.0 == key), "missing flag {key}");
        }
        // All 27 official sounds have the three base options and the 11
        // dynamic sounds have a fourth.
        assert_eq!(
            s.toggles.iter().filter(|t| t.0.ends_with(".enabled")).count(),
            27
        );
        assert_eq!(
            s.toggles.iter().filter(|t| t.0.ends_with(".dynamic")).count(),
            11
        );
        assert_eq!(s.ranges.iter().filter(|r| r.0.ends_with(".pitch")).count(), 27);
        assert_eq!(s.ranges.iter().filter(|r| r.0.ends_with(".volume")).count(), 27);

        // Attach every block/tag of every enabled group exactly as before; the
        // global disable toggle is a live filter, not a registration filter.
        let blocksN: usize = data::BLOCK_GROUPS.iter().map(|g| g.blocks.len()).sum();
        let tagsN: usize = data::BLOCK_GROUPS.iter().map(|g| g.tags.len()).sum();
        assert_eq!(s.attached_blocks.len(), blocksN);
        assert_eq!(s.attached_tags.len(), tagsN);
        assert!(tagsN > 0);
    });
}

#[test]
fn registerSkipsBlocksMissingFromTheRegistry() {
    let _g = setup();
    let mut known = std::collections::HashSet::new();
    known.insert("minecraft:oak_log".to_string());
    ffi::mockWith(|s| s.known_blocks = Some(known));
    crate::sounds_register();
    ffi::mockWith(|s| {
        assert_eq!(s.attached_blocks, vec!["minecraft:oak_log".to_string()]);
        assert!(s.attached_tags.contains(&"minecraft:cauldrons".to_string()));
    });
}

#[test]
fn defaultsMatchTheOfficialClasses() {
    let _g = setup();
    // The SoundId discriminant is the index into the atomic state array;
    // guard that the enum and SOUND_SPECS stay in the same order.
    for (index, spec) in config::SOUND_SPECS.iter().enumerate() {
        assert_eq!(spec.id as usize, index, "spec order mismatch for {}", spec.key);
        assert_eq!(config::specOf(spec.id).unwrap().key, spec.key);
        assert_eq!(config::soundPitch(spec.id), spec.pitch);
        assert_eq!(config::soundVolume(spec.id), spec.volume);
        assert!(config::soundEnabled(spec.id));
    }
    assert_eq!(config::globalVolume(), 1.0);
    assert!(!config::blocksDisabled());
    assert!(!config::ignoreEmptyInventorySlots());
    assert!(!config::ignoreEmptyHotbarSlots());
    assert!(config::itemSoundCooldownEnabled());
    assert_eq!(config::itemSoundCooldownMs(), 50);
    assert!(config::dynamicItemSoundsEnabled());
    assert!(!config::ignoreSystemChats());
    assert!(!config::chatSoundCooldownEnabled());
    assert_eq!(config::chatSoundCooldownMs(), 500);
    assert!(config::ignoreSilencedStatusEffects());

    assert_eq!(config::specOf(SoundId::SwordSwoosh).unwrap().event, "sounds:item.sword.swoosh");
    assert_eq!(audio::configured(SoundId::SwordSwoosh).pitch, 1.3);
    assert_eq!(audio::configured(SoundId::SwordSwoosh).volume, 0.3);
    assert_eq!(
        audio::configured(SoundId::LeadSnapping).event,
        "minecraft:item.lead.break"
    );
    assert_eq!(
        audio::configured(SoundId::BowPull).event,
        "minecraft:item.crossbow.loading_middle"
    );
    assert_eq!(audio::configured(SoundId::BowPull).volume, 0.25);
    assert_eq!(audio::configured(SoundId::InventoryOpen).event, "minecraft:ui.toast.in");
    assert_eq!(audio::configured(SoundId::InventoryClose).event, "minecraft:ui.toast.out");
    assert!(!config::soundDynamic(SoundId::InventoryClose));
    assert!(config::soundDynamic(SoundId::InventoryOpen));
    assert!(!config::soundDynamic(SoundId::Typing));
    assert!(config::soundEnabled(SoundId::CakeEat), "blocked sounds still have config defaults");
}

#[test]
fn settingChangedRefreshesForTheRealSoundsModIdAndTheVariantAlias() {
    let _g = setup();
    assert!(config::soundEnabled(SoundId::SwordSwoosh));

    // Raw mock write without refresh: the mod cache still has the old value.
    ffi::mockWith(|s| {
        s.bools
            .insert("world.sword_swoosh.enabled".to_string(), false);
    });
    crate::sounds_setting_changed("another_mod".as_ptr(), 11);
    assert!(
        config::soundEnabled(SoundId::SwordSwoosh),
        "an unrelated mod id must not refresh"
    );
    // The actual horizon-baseline.exe bridge is the built-in mod `sounds`.
    crate::sounds_setting_changed("sounds".as_ptr(), 6);
    assert!(
        !config::soundEnabled(SoundId::SwordSwoosh),
        "setting_changed('sounds') refreshes immediately"
    );

    // The handoff bridge variant uses relink_sounds; accepted as an alias.
    ffi::mockWith(|s| {
        s.bools
            .insert("world.sword_swoosh.enabled".to_string(), true);
    });
    crate::sounds_setting_changed("relink_sounds".as_ptr(), 13);
    assert!(
        config::soundEnabled(SoundId::SwordSwoosh),
        "the relink_sounds variant alias also refreshes"
    );

    // Empty/null strings are harmless.
    crate::sounds_setting_changed(core::ptr::null(), 0);
    crate::sounds_setting_changed("".as_ptr(), 0);
}

#[test]
fn tickRefreshIsCachedFor500MillisAndClampsValues() {
    let _g = setup();
    ffi::mockWith(|s| s.millis = 1_000);
    config::refresh();
    ffi::mockWith(|s| {
        s.bools.insert("ui.typing.enabled".to_string(), false);
        s.floats.insert("ui.typing.pitch".to_string(), f64::NAN);
        s.floats.insert("ui.typing.volume".to_string(), 99.0);
        s.floats.insert("global_volume".to_string(), -3.0);
        s.floats.insert("world.item_sound_cooldown".to_string(), 1_000.0);
        s.floats.insert("chat.chat_sound_cooldown".to_string(), f64::NAN);
        s.millis = 1_499;
    });
    crate::sounds_tick_post();
    assert!(config::soundEnabled(SoundId::Typing), "499 ms is still fresh");
    ffi::mockWith(|s| s.millis = 1_500);
    crate::sounds_tick_post();
    assert!(!config::soundEnabled(SoundId::Typing), "500 ms refreshes");
    assert_eq!(config::soundPitch(SoundId::Typing), 0.0, "NaN pitch clamps to 0");
    assert_eq!(config::soundVolume(SoundId::Typing), 2.0, "volume clamps to 2");
    assert_eq!(config::globalVolume(), 0.0, "negative global volume clamps to 0");
    assert_eq!(config::itemSoundCooldownMs(), 60_000, "cooldown clamps to 60 s");
    assert_eq!(config::chatSoundCooldownMs(), 0, "NaN cooldown clamps to 0");
}

#[test]
fn clampsEveryGainAndPitchToValidRanges() {
    let _g = setup();
    setFloat("world.sword_swoosh.pitch", 9.0);
    setFloat("world.sword_swoosh.volume", -1.0);
    setFloat("global_volume", 2.0);
    assert_eq!(config::soundPitch(SoundId::SwordSwoosh), 2.0);
    assert_eq!(config::soundVolume(SoundId::SwordSwoosh), 0.0);
    assert_eq!(config::globalVolume(), 2.0);
    setFloat("world.sword_swoosh.pitch", f64::NAN);
    assert_eq!(config::soundPitch(SoundId::SwordSwoosh), 0.0);
    setFloat("world.sword_swoosh.pitch", 1.0);
    setFloat("world.sword_swoosh.volume", 1.0);
    setFloat("global_volume", 1.0);
}

// -----------------------------------------------------------------------------
// Playback and global volume
// -----------------------------------------------------------------------------

#[test]
fn globalVolumeScalesOnlyConfiguredPlayback() {
    let _g = setup();
    millis(1_000);
    setFloat("global_volume", 0.5);
    crate::sounds_screen_char_typed_pre();
    expectOne("sounds:ui.inventory.scroll", 1.6, 0.2);

    // The final volume is capped at 2.0 as before.
    clearPlays();
    setFloat("global_volume", 2.0);
    setFloat("ui.typing.volume", 2.0);
    crate::sounds_screen_char_typed_pre();
    expectOne("sounds:ui.inventory.scroll", 1.6, 2.0);

    // Disabled mod or zero volume plays nothing.
    clearPlays();
    ffi::mockWith(|s| s.enabled = false);
    crate::sounds_screen_char_typed_pre();
    assert!(plays().is_empty());
    ffi::mockWith(|s| s.enabled = true);
    setFloat("global_volume", 0.0);
    crate::sounds_screen_char_typed_pre();
    assert!(plays().is_empty());
}

#[test]
fn perSoundEnablePitchAndVolumeAreApplied() {
    let _g = setup();
    millis(2_000);
    setFloat("ui.typing.pitch", 0.75);
    setFloat("ui.typing.volume", 0.3);
    crate::sounds_screen_char_typed_pre();
    expectOne("sounds:ui.inventory.scroll", 0.75, 0.3);

    clearPlays();
    setBool("ui.typing.enabled", false);
    crate::sounds_screen_char_typed_pre();
    assert!(plays().is_empty());
}

// -----------------------------------------------------------------------------
// Screens: containers, creative, books and close dynamic default
// -----------------------------------------------------------------------------

#[test]
fn screenOpeningUsesMenuDefinitionsAndKnownContainers() {
    let _g = setup();

    // Client inventory: id inventory, no menu -> fallback toast-in.
    openScreen("inventory", None);
    expectOne("minecraft:ui.toast.in", 2.0, 0.5);
    closeToGame("inventory", None);

    // Server-opened anvil menu -> dynamic screen definition.
    clearPlays();
    openScreen("inventory", Some("minecraft:anvil"));
    expectOne("sounds:block.anvil.use", 2.0, 0.5);
    closeToGame("inventory", Some("minecraft:anvil"));

    // Fallback when the menu has no definition.
    clearPlays();
    openScreen("inventory", Some("minecraft:unknown_menu"));
    expectOne("minecraft:ui.toast.in", 2.0, 0.5);
    // A non-container screen is silent.
    clearPlays();
    openScreen("chat", None);
    assert!(plays().is_empty());
    openScreen("options", None);
    assert!(plays().is_empty());
    // Creative is a container with no menu.
    clearPlays();
    openScreen("creative", None);
    expectOne("minecraft:ui.toast.in", 2.0, 0.5);
    closeToGame("creative", None);

    // Directly replacing container A with container B fires opening(B) before
    // closing(A); upstream plays only the open sound, never a close sound.
    clearPlays();
    openScreen("inventory", Some("minecraft:anvil"));
    clearPlays();
    openScreen("creative", None);
    expectOne("minecraft:ui.toast.in", 2.0, 0.5);
    clearPlays();
    closeScreen("inventory", Some("minecraft:anvil"));
    assert!(plays().is_empty(), "A -> B replacement must not play the close sound");
    closeToGame("creative", None);

    // A direct closing call with no preceding opening is tolerated for native
    // tests/other host variants that only emit closing.
    openScreen("inventory", Some("minecraft:anvil"));
    clearPlays();
    closeScreen("inventory", Some("minecraft:anvil"));
    expectOne("minecraft:ui.toast.out", 2.0, 0.5);

    // Disabled inventoryOpen silences opening (and closing separately).
    clearPlays();
    setBool("ui.inventory_open.enabled", false);
    openScreen("inventory", Some("minecraft:anvil"));
    assert!(plays().is_empty());
    closeToGame("inventory", Some("minecraft:anvil"));
    expectOne("minecraft:ui.toast.out", 2.0, 0.5);
}

#[test]
fn inventoryCloseDefaultsToToastOutAndHonorsItsDynamicSwitch() {
    let _g = setup();
    openScreen("inventory", Some("minecraft:anvil"));
    clearPlays();

    // Official inventoryClose.enableDynamicSounds defaults to false: closing an
    // anvil must NOT look up the screen table.
    closeToGame("inventory", Some("minecraft:anvil"));
    expectOne("minecraft:ui.toast.out", 2.0, 0.5);

    // Enabling the close dynamic switch makes it resolve the screen table.
    clearPlays();
    setBool("ui.inventory_close.dynamic", true);
    openScreen("inventory", Some("minecraft:enchantment"));
    expectOne("sounds:block.enchantment_table.use", 2.0, 0.5);
    clearPlays();
    closeToGame("inventory", Some("minecraft:enchantment"));
    expectOne("sounds:block.enchantment_table.use", 2.0, 0.5);

    // With the switch off again, even the close pitch/volume config is used.
    clearPlays();
    setBool("ui.inventory_close.dynamic", false);
    setFloat("ui.inventory_close.pitch", 1.25);
    setFloat("ui.inventory_close.volume", 0.3);
    setFloat("global_volume", 0.5);
    openScreen("inventory", Some("minecraft:anvil"));
    clearPlays();
    closeToGame("inventory", Some("minecraft:anvil"));
    expectOne("minecraft:ui.toast.out", 1.25, 0.15);
}

#[test]
fn booksUseTheHardCodedLibrarianSoundAndIgnoreTheScreenTable() {
    let _g = setup();
    for book in ["book_view", "book_edit", "book_sign", "lectern"] {
        clearPlays();
        millis(1_000);
        openScreen(book, None);
        expectOne("minecraft:entity.villager.work_librarian", 2.0, 0.5);
        clearPlays();
        closeToGame(book, None);
        expectOne("minecraft:entity.villager.work_librarian", 2.0, 0.5);
    }
    // Sign editors are not BookViewScreen/BookEditScreen subclasses.
    clearPlays();
    openScreen("sign_editor", None);
    assert!(plays().is_empty());
    closeToGame("sign_editor", None);
    assert!(plays().is_empty());

    // Books use inventoryOpen/Close's own switch, not enableDynamicSounds.
    setBool("ui.inventory_open.dynamic", false);
    setBool("ui.inventory_close.dynamic", false);
    setBool("ui.inventory_open.enabled", false);
    clearPlays();
    openScreen("book_view", None);
    assert!(plays().is_empty());
    setBool("ui.inventory_close.enabled", false);
    closeToGame("book_view", None);
    assert!(plays().is_empty());
}

// -----------------------------------------------------------------------------
// Scrolling and typing
// -----------------------------------------------------------------------------

#[test]
fn creativeScrollRequiresTheCreativeScreenAndFiftyMillis() {
    let _g = setup();
    millis(1_000);
    openScreen("creative", None);
    clearPlays();

    scroll(false, 1.0);
    expectOne("sounds:ui.inventory.scroll", 1.8, 0.2);
    millis(1_049);
    scroll(false, -1.0);
    assert_eq!(plays().len(), 1, "50 ms throttle");
    millis(1_050);
    scroll(false, -1.0);
    assert_eq!(plays().len(), 2, "exactly 50 ms is allowed");
    scroll(false, 0.0);
    scroll(false, f64::NAN);
    assert_eq!(plays().len(), 2);

    // A normal container scroll stays silent upstream.
    clearPlays();
    openScreen("inventory", Some("minecraft:crafting"));
    clearPlays();
    millis(2_000);
    scroll(true, 1.0);
    assert!(plays().is_empty(), "only the creative inventory scrolls with a sound");

    // Leaving creative clears the cached screen; a later wheel is silent.
    setBool("ui.inventory_close.dynamic", false);
    closeToGame("inventory", Some("minecraft:crafting"));
    clearPlays();
    millis(3_000);
    scroll(false, 1.0);
    assert!(plays().is_empty());

    // Disabled inventoryScroll silences the creative wheel.
    openScreen("creative", None);
    setBool("ui.inventory_scroll.enabled", false);
    clearPlays();
    millis(4_000);
    scroll(false, 1.0);
    assert!(plays().is_empty());
}

#[test]
fn typingPlaysTheConfiguredSound() {
    let _g = setup();
    millis(1_000);
    crate::sounds_screen_char_typed_pre();
    expectOne("sounds:ui.inventory.scroll", 1.6, 0.4);
    clearPlays();
    setFloat("ui.typing.pitch", 1.1);
    setFloat("ui.typing.volume", 0.2);
    setFloat("global_volume", 0.5);
    crate::sounds_screen_char_typed_pre();
    expectOne("sounds:ui.inventory.scroll", 1.1, 0.1);
}

// -----------------------------------------------------------------------------
// Item clicks, dynamic resolution, cooldowns
// -----------------------------------------------------------------------------

#[test]
fn itemClickResolvesBlockFallbackAndExplicitDefinitions() {
    let _g = setup();
    millis(10_000);
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:oak_log".to_string()));
    mouseButton(true, "inventory", 0);
    // BlockItem fallback: event from the group's PLACE field, base pitch/volume.
    expectOne("sounds:block.oak_log.place", 2.0, 0.4);

    // Same item within 50 ms is blocked.
    clearPlays();
    millis(10_049);
    mouseButton(true, "inventory", 0);
    assert!(plays().is_empty());

    // A different item is allowed immediately (cooldown is per item, not global).
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:bowl".to_string()));
    millis(10_050);
    mouseButton(true, "inventory", 0);
    expectOne("sounds:item.bowl.dynamic", 1.85, 0.25);

    // Back to oak_log, now 50 ms after its own last play.
    clearPlays();
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:oak_log".to_string()));
    millis(10_050);
    mouseButton(true, "inventory", 0);
    expectOne("sounds:block.oak_log.place", 2.0, 0.4);

    // Explicit 1.0 pitch works: trial_key keeps 1.0/0.4, not the itemClick base 2.0.
    clearPlays();
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:trial_key".to_string()));
    millis(11_000);
    mouseButton(true, "inventory", 0);
    expectOne("sounds:block.trial_spawner.spawn_item_begin", 1.0, 0.4);

    // Missing optional fields keep the base: anvils define neither pitch nor volume.
    clearPlays();
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:anvil".to_string()));
    millis(12_000);
    mouseButton(true, "inventory", 0);
    expectOne("sounds:block.anvil.fall", 2.0, 0.4);
    clearPlays();
    mouseButton(true, "inventory", 0); // same millis, same item -> cooldown
    assert!(plays().is_empty());

    // Global volume scales the resolved item sound too.
    millis(13_000);
    setFloat("global_volume", 0.5);
    mouseButton(true, "inventory", 0);
    expectOne("sounds:block.anvil.fall", 2.0, 0.2);
}

#[test]
fn itemDynamicFlagsAndIgnoreListEquivalent() {
    let _g = setup();
    millis(1_000);
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:oak_log".to_string()));

    // Global enableDynamicItemSounds=false -> configured fallback.
    setBool("world.enable_dynamic_item_sounds", false);
    mouseButton(true, "inventory", 0);
    expectOne("sounds:ui.inventory.pick", 2.0, 0.4);

    // Per-item enableDynamicSounds=false -> configured fallback even when global is on.
    clearPlays();
    setBool("world.enable_dynamic_item_sounds", true);
    setBool("ui.item_pick.dynamic", false);
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:bowl".to_string()));
    millis(1_100);
    mouseButton(true, "inventory", 0);
    expectOne("sounds:ui.inventory.pick", 2.0, 0.4);

    // Re-enabling both returns to the explicit item definition.
    clearPlays();
    setBool("ui.item_pick.dynamic", true);
    millis(1_200);
    mouseButton(true, "inventory", 0);
    expectOne("sounds:item.bowl.dynamic", 1.85, 0.25);
}

#[test]
fn itemTagDefinitionsResolveAfterExpansion() {
    let _g = setup();
    millis(1_000);
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:apple".to_string()));
    mouseButton(true, "inventory", 0);
    expectOne("sounds:item.dynamic.crop_food", 1.76, 1.0);

    clearPlays();
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:red_dye".to_string()));
    millis(1_100);
    mouseButton(true, "inventory", 0);
    expectOne("sounds:item.dye.dynamic", 2.0, 0.4);

    clearPlays();
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:water_bucket".to_string()));
    millis(1_200);
    mouseButton(true, "inventory", 0);
    expectOne("sounds:item.bucket.dynamic", 2.0, 0.4);

    clearPlays();
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:beetroot_soup".to_string()));
    millis(1_300);
    mouseButton(true, "inventory", 0);
    expectOne("sounds:item.dynamic.soup", 1.58, 0.5);

    clearPlays();
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:angler_pottery_sherd".to_string()));
    millis(1_400);
    mouseButton(true, "inventory", 0);
    expectOne("sounds:item.shards.dynamic", 2.0, 0.4);
}

#[test]
fn emptyInventorySlotsAndCooldownCeilingFollowSettings() {
    let _g = setup();
    millis(1_000);
    ffi::mockWith(|s| s.hovered_item = None);

    // Default ignoreEmptyInventorySlots=false: empty context plays configured fallback.
    mouseButton(true, "inventory", 0);
    expectOne("sounds:ui.inventory.pick", 2.0, 0.4);

    // Empty stacks never enter the cooldown map; this second click still plays.
    clearPlays();
    mouseButton(true, "inventory", 0);
    expectOne("sounds:ui.inventory.pick", 2.0, 0.4);

    // ignoreEmptyInventorySlots=true silences empty contexts.
    clearPlays();
    setBool("world.ignore_empty_inventory_slots", true);
    mouseButton(true, "inventory", 0);
    assert!(plays().is_empty());
    // A non-empty item still plays while the ignore flag is on.
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:bowl".to_string()));
    mouseButton(true, "inventory", 0);
    expectOne("sounds:item.bowl.dynamic", 1.85, 0.25);

    // Disabling the cooldown switch (an official dead setting; honored here)
    // allows the same item twice at the same millisecond.
    clearPlays();
    setBool("world.ignore_empty_inventory_slots", false);
    setBool("world.enable_item_sound_cooldown", false);
    millis(2_000);
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:oak_log".to_string()));
    mouseButton(true, "inventory", 0);
    mouseButton(true, "inventory", 0);
    assert_eq!(plays().len(), 2);

    // Cooldown value is read live: 0.2 s -> 199 ms blocked, 200 ms allowed.
    clearPlays();
    setBool("world.enable_item_sound_cooldown", true);
    setFloat("world.item_sound_cooldown", 0.2);
    millis(3_000);
    mouseButton(true, "inventory", 0);
    assert_eq!(plays().len(), 1);
    millis(3_199);
    mouseButton(true, "inventory", 0);
    assert_eq!(plays().len(), 1);
    millis(3_200);
    mouseButton(true, "inventory", 0);
    assert_eq!(plays().len(), 2);

    // A zero cooldown naturally disables the check.
    clearPlays();
    setFloat("world.item_sound_cooldown", 0.0);
    millis(4_000);
    mouseButton(true, "inventory", 0);
    mouseButton(true, "inventory", 0);
    assert_eq!(plays().len(), 2);
}

#[test]
fn creativeButtonsUseCopyAndPickWithDynamicItems() {
    let _g = setup();
    millis(1_000);
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:oak_log".to_string()));

    // Middle button clones -> itemCopy, PLACE fallback, base 2.0/0.2.
    mouseButton(false, "creative", 2);
    expectOne("sounds:block.oak_log.place", 2.0, 0.2);

    // Ordinary creative right-click is a PICKUP in Horizon, not a delete:
    // it uses itemPick with the hovered stack (PLACE), base 2.0/0.4.
    clearPlays();
    millis(1_100);
    mouseButton(false, "creative", 1);
    expectOne("sounds:block.oak_log.place", 2.0, 0.4);

    // Left button picks -> itemPick, PLACE fallback, base 2.0/0.4.
    clearPlays();
    millis(1_200);
    mouseButton(false, "creative", 0);
    expectOne("sounds:block.oak_log.place", 2.0, 0.4);

    // Dynamic off falls back to each sound's configured event.
    clearPlays();
    setBool("world.enable_dynamic_item_sounds", false);
    millis(1_300);
    mouseButton(false, "creative", 2);
    expectOne("sounds:ui.inventory.copy", 2.0, 0.2);
    clearPlays();
    millis(1_400);
    mouseButton(false, "creative", 1);
    expectOne("sounds:ui.inventory.pick", 2.0, 0.4);
    clearPlays();
    millis(1_500);
    mouseButton(false, "creative", 0);
    expectOne("sounds:ui.inventory.pick", 2.0, 0.4);

    // Empty creative slot with ignoreEmptyInventorySlots=true is silent.
    clearPlays();
    setBool("world.ignore_empty_inventory_slots", true);
    ffi::mockWith(|s| s.hovered_item = None);
    millis(1_600);
    mouseButton(false, "creative", 1);
    assert!(plays().is_empty());
}

#[test]
fn disabledItemSoundStillConsumesTheSharedPerItemCooldown() {
    let _g = setup();
    millis(1_000);
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:oak_log".to_string()));
    // itemPick is disabled, so no sound; upstream still records the shared
    // per-item cooldown before checking ConfiguredSound.enabled.
    setBool("ui.item_pick.enabled", false);
    mouseButton(true, "inventory", 0);
    assert!(plays().is_empty());

    // A different InventoryDynamic sound for the same item is blocked 20 ms
    // later by the cooldown that the silent click consumed.
    ffi::mockWith(|s| {
        s.observed_screen_open = false;
        s.playing = true;
        s.hovered_item = None;
        s.hand_item = Some("minecraft:oak_log".to_string());
    });
    millis(1_020);
    pressKey("key.drop", true);
    assert!(plays().is_empty());
    // At exactly 50 ms the cooldown expires and the drop sounds.
    millis(1_050);
    pressKey("key.drop", true);
    expectOne("sounds:block.oak_log.fall", 1.5, 0.4);
}

#[test]
fn clicksOutsideContainersAndUnknownButtonsAreIgnored() {
    let _g = setup();
    millis(1_000);
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:oak_log".to_string()));
    mouseButton(false, "chat", 0);
    mouseButton(false, "book_view", 0);
    assert!(plays().is_empty());
    mouseButton(true, "inventory", 7);
    assert!(plays().is_empty());
}

// -----------------------------------------------------------------------------
// Drag
// -----------------------------------------------------------------------------

#[test]
fn itemDragIsApproximatedWithConfiguredSoundAndThrottle() {
    let _g = setup();
    millis(1_000);

    // No container -> silent.
    crate::sounds_screen_mouse_drag_pre(0);
    assert!(plays().is_empty());

    // Server container: configured itemDrag, ignoring dynamic item resolution
    // because the carried stack is unavailable in v0.
    openScreen("inventory", Some("minecraft:crafting"));
    clearPlays();
    millis(1_100);
    crate::sounds_screen_mouse_drag_pre(1);
    expectOne("sounds:ui.inventory.pick", 1.6, 0.4);
    clearPlays();
    millis(1_149);
    crate::sounds_screen_mouse_drag_pre(1);
    assert!(plays().is_empty());
    millis(1_150);
    crate::sounds_screen_mouse_drag_pre(1);
    expectOne("sounds:ui.inventory.pick", 1.6, 0.4);

    // The client inventory and creative screen have menu=None in Horizon;
    // the cached screen id still lets drag work there.
    clearPlays();
    setBool("ui.inventory_close.dynamic", false);
    closeToGame("inventory", Some("minecraft:crafting"));
    openScreen("inventory", None);
    clearPlays();
    millis(2_000);
    crate::sounds_screen_mouse_drag_pre(0);
    expectOne("sounds:ui.inventory.pick", 1.6, 0.4);
    closeToGame("inventory", None);

    clearPlays();
    openScreen("creative", None);
    clearPlays();
    millis(2_100);
    crate::sounds_screen_mouse_drag_pre(0);
    expectOne("sounds:ui.inventory.pick", 1.6, 0.4);
    closeToGame("creative", None);

    // Disabled setting silences it.
    clearPlays();
    setBool("ui.item_drag.enabled", false);
    millis(3_000);
    crate::sounds_screen_mouse_drag_pre(1);
    assert!(plays().is_empty());
}

// -----------------------------------------------------------------------------
// Drop
// -----------------------------------------------------------------------------

#[test]
fn dropInGameplayUsesMainHandAndBlockFallback() {
    let _g = setup();
    millis(1_000);
    ffi::mockWith(|s| {
        s.playing = true;
        s.observed_screen_open = false;
        s.hand_item = Some("minecraft:oak_log".to_string());
    });
    pressKey("key.drop", true);
    expectOne("sounds:block.oak_log.fall", 1.5, 0.4);

    // Same item within 50 ms blocked; 50 ms later allowed (shared per-item map).
    clearPlays();
    millis(1_049);
    pressKey("key.drop", true);
    assert!(plays().is_empty());
    millis(1_050);
    pressKey("key.drop", true);
    expectOne("sounds:block.oak_log.fall", 1.5, 0.4);

    // A different item is allowed immediately.
    clearPlays();
    ffi::mockWith(|s| s.hand_item = Some("minecraft:bowl".to_string()));
    millis(1_050);
    pressKey("key.drop", true);
    expectOne("sounds:item.bowl.dynamic", 1.85, 0.25);

    // Releases, other keys, empty hands and non-playing state are ignored.
    clearPlays();
    pressKey("key.drop", false);
    pressKey("key.jump", true);
    ffi::mockWith(|s| s.hand_item = None);
    pressKey("key.drop", true);
    ffi::mockWith(|s| {
        s.hand_item = Some("minecraft:bowl".to_string());
        s.playing = false;
    });
    millis(2_000);
    pressKey("key.drop", true);
    assert!(plays().is_empty());
}

#[test]
fn dropInGameplayUsesVanillaBlockSoundTypeFallback() {
    let _g = setup();
    millis(1_000);
    ffi::mockWith(|s| {
        s.playing = true;
        s.observed_screen_open = false;
    });

    // Common vanilla blocks outside the Sounds custom block groups still use
    // their block SoundType fall event (official ItemStackSoundContext), so
    // dropping them is dynamic instead of all sharing ui.inventory.drop.
    let cases = [
        ("minecraft:dirt", "minecraft:block.gravel.fall"),
        ("minecraft:stone", "minecraft:block.stone.fall"),
        ("minecraft:granite", "minecraft:block.stone.fall"),
        ("minecraft:oak_planks", "minecraft:block.wood.fall"),
        ("minecraft:oak_leaves", "minecraft:block.grass.fall"),
        ("minecraft:sand", "minecraft:block.sand.fall"),
        ("minecraft:white_wool", "minecraft:block.wool.fall"),
        ("minecraft:snow_block", "minecraft:block.snow.fall"),
        // Existing custom block groups must still win over the vanilla table.
        ("minecraft:cobblestone", "sounds:block.cobblestone.fall"),
        ("minecraft:gold_block", "minecraft:block.netherite_block.fall"),
    ];
    let mut tick: u64 = 2_000;
    for (item, event) in cases {
        tick += 1;
        clearPlays();
        ffi::mockWith(|s| s.hand_item = Some(item.to_string()));
        millis(tick);
        pressKey("key.drop", true);
        expectOne(event, 1.5, 0.4);
    }

    // Explicit item definitions still win over the block fallback (tools are
    // not blocks, but this also guards a future item that shares a block id).
    clearPlays();
    ffi::mockWith(|s| s.hand_item = Some("minecraft:bowl".to_string()));
    millis(3_000);
    pressKey("key.drop", true);
    expectOne("sounds:item.bowl.dynamic", 1.85, 0.25);

    // Non-block items with no definition stay on the configured fallback.
    clearPlays();
    ffi::mockWith(|s| s.hand_item = Some("minecraft:ender_pearl".to_string()));
    millis(4_000);
    pressKey("key.drop", true);
    expectOne("sounds:ui.inventory.drop", 1.5, 0.4);
}

#[test]
fn dropInScreensUsesHoveredItemAndDoesNotFallBackToHand() {
    let _g = setup();
    millis(1_000);
    ffi::mockWith(|s| {
        s.observed_screen_open = true;
        s.playing = false;
        s.hand_item = Some("minecraft:oak_log".to_string());
        s.hovered_item = Some("minecraft:bowl".to_string());
    });
    pressKey("key.drop", true);
    expectOne("sounds:item.bowl.dynamic", 1.85, 0.25);

    // Hovered empty: no droppable stack known; the hand item must not leak in.
    clearPlays();
    ffi::mockWith(|s| s.hovered_item = None);
    millis(2_000);
    pressKey("key.drop", true);
    assert!(plays().is_empty());

    // Dynamic items off -> configured itemDrop event/pitch/volume.
    clearPlays();
    setBool("world.enable_dynamic_item_sounds", false);
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:bowl".to_string()));
    millis(3_000);
    pressKey("key.drop", true);
    expectOne("sounds:ui.inventory.drop", 1.5, 0.4);
}

// -----------------------------------------------------------------------------
// Hotbar and keys
// -----------------------------------------------------------------------------

#[test]
fn hotbarScrollAndNumberKeysUseConfiguredFallbacks() {
    let _g = setup();
    millis(1_000);
    ffi::mockWith(|s| {
        s.playing = true;
        s.hand_item = Some("minecraft:bowl".to_string());
    });

    // Official hotbarScroll uses the newly selected stack, which v0 cannot
    // read at mouse_scrolling time; the configured event/pitch/volume is used.
    crate::sounds_mouse_scrolling(1.0);
    expectOne("sounds:ui.inventory.scroll", 1.8, 0.2);
    clearPlays();
    crate::sounds_mouse_scrolling(-1.0);
    expectOne("sounds:ui.inventory.scroll", 1.8, 0.2);
    clearPlays();
    crate::sounds_mouse_scrolling(0.0);
    crate::sounds_mouse_scrolling(f64::NAN);
    assert!(plays().is_empty());

    // Number keys call Inventory.setSelectedSlot upstream, which is the
    // hotbarScroll hook (not hotbarPick; pickSlot is Pick Block).
    pressKey("key.hotbar.3", true);
    expectOne("sounds:ui.inventory.scroll", 1.8, 0.2);
    clearPlays();
    pressKey("key.hotbar.3", false);
    pressKey("key.hotbar.0", true);
    pressKey("key.hotbar.10", true);
    pressKey("key.jump", true);
    assert!(plays().is_empty());

    // Pick Block (`key.pickItem`) is the trigger for hotbarPick upstream.
    clearPlays();
    pressKey("key.pickItem", true);
    expectOne("sounds:ui.inventory.scroll", 1.8, 0.2);
    clearPlays();
    pressKey("key.pickItem", false);
    assert!(plays().is_empty());

    // Not playing -> both hotbar paths are silent.
    ffi::mockWith(|s| s.playing = false);
    crate::sounds_mouse_scrolling(1.0);
    pressKey("key.hotbar.9", true);
    pressKey("key.pickItem", true);
    assert!(plays().is_empty());

    // Disabled settings silence each path; global volume scales them.
    ffi::mockWith(|s| s.playing = true);
    // hotbarPick is dormant (no v0 hook for Pick Block); turning it off does
    // not affect the hotbar wheel/key path.
    setBool("ui.hotbar_pick.enabled", false);
    crate::sounds_mouse_scrolling(1.0);
    pressKey("key.hotbar.1", true);
    assert_eq!(plays().len(), 2);
    clearPlays();
    pressKey("key.pickItem", true);
    assert!(plays().is_empty(), "hotbarPick is disabled");
    clearPlays();
    setBool("ui.hotbar_scroll.enabled", false);
    crate::sounds_mouse_scrolling(1.0);
    pressKey("key.hotbar.1", true);
    assert!(plays().is_empty());
}

// -----------------------------------------------------------------------------
// Sword and bow
// -----------------------------------------------------------------------------

#[test]
fn swordSwooshUsesTheSwordTagSnapshotAndStrict250Millis() {
    let _g = setup();
    millis(1_000);
    ffi::mockWith(|s| s.hand_item = Some("minecraft:diamond_sword".to_string()));
    crate::sounds_left_click_empty();
    expectOne("sounds:item.sword.swoosh", 1.3, 0.3);

    // Exactly 250 ms later is still inside the cooldown (official uses > 250).
    clearPlays();
    millis(1_250);
    crate::sounds_attack_target();
    assert!(plays().is_empty());
    millis(1_251);
    crate::sounds_attack_target();
    expectOne("sounds:item.sword.swoosh", 1.3, 0.3);

    // New copper sword (26.3 tag member) is accepted; a non-tag `_sword` id is not.
    clearPlays();
    millis(2_000);
    ffi::mockWith(|s| s.hand_item = Some("minecraft:copper_sword".to_string()));
    crate::sounds_left_click_empty();
    expectOne("sounds:item.sword.swoosh", 1.3, 0.3);
    clearPlays();
    millis(2_500);
    ffi::mockWith(|s| s.hand_item = Some("mymod:fake_sword".to_string()));
    crate::sounds_attack_target();
    assert!(plays().is_empty(), "official tests the #minecraft:swords tag, not a suffix");

    // Non-swords and empty hands are silent.
    ffi::mockWith(|s| s.hand_item = Some("minecraft:diamond_pickaxe".to_string()));
    crate::sounds_left_click_empty();
    ffi::mockWith(|s| s.hand_item = None);
    crate::sounds_left_click_empty();
    assert!(plays().is_empty());

    // Disabled / global volume / custom pitch and volume.
    clearPlays();
    ffi::mockWith(|s| s.hand_item = Some("minecraft:iron_sword".to_string()));
    setBool("world.sword_swoosh.enabled", false);
    millis(3_000);
    crate::sounds_left_click_empty();
    assert!(plays().is_empty());
    setBool("world.sword_swoosh.enabled", true);
    setFloat("world.sword_swoosh.pitch", 1.7);
    setFloat("world.sword_swoosh.volume", 0.6);
    setFloat("global_volume", 0.5);
    millis(3_100);
    crate::sounds_left_click_empty();
    expectOne("sounds:item.sword.swoosh", 1.7, 0.3);
}

#[test]
fn bowPullStartsOnMainHandBowInAir() {
    let _g = setup();
    millis(1_000);
    ffi::mockWith(|s| s.hand_item = Some("minecraft:bow".to_string()));
    crate::sounds_right_click_empty();
    expectOne("minecraft:item.crossbow.loading_middle", 1.0, 0.25);

    // The actual baseline fires right_click_empty only with an empty hand, so
    // the reachable bow-start path is the physical key.use press. Repeats are
    // ignored until release; release itself cannot stop the sound in v0.
    clearPlays();
    pressKey("key.use", true);
    expectOne("minecraft:item.crossbow.loading_middle", 1.0, 0.25);
    clearPlays();
    pressKey("key.use", true);
    assert!(plays().is_empty(), "key repeat while held must not replay the pull");
    pressKey("key.use", false);
    pressKey("key.use", true);
    expectOne("minecraft:item.crossbow.loading_middle", 1.0, 0.25);
    pressKey("key.use", false);

    // Opening a screen/leaving gameplay while the button is held prevents the
    // release event; tick.post clears the tracker so the next draw is not lost.
    clearPlays();
    pressKey("key.use", true);
    expectOne("minecraft:item.crossbow.loading_middle", 1.0, 0.25);
    clearPlays();
    ffi::mockWith(|s| {
        s.playing = false;
        s.observed_screen_open = true;
    });
    millis(1_100);
    crate::sounds_tick_post();
    ffi::mockWith(|s| {
        s.playing = true;
        s.observed_screen_open = false;
    });
    pressKey("key.use", true);
    expectOne("minecraft:item.crossbow.loading_middle", 1.0, 0.25);
    pressKey("key.use", false);

    clearPlays();
    ffi::mockWith(|s| s.hand_item = Some("minecraft:crossbow".to_string()));
    crate::sounds_right_click_empty();
    ffi::mockWith(|s| s.hand_item = None);
    crate::sounds_right_click_empty();
    assert!(plays().is_empty());

    // Disabled; and configurable pitch/volume/global volume.
    ffi::mockWith(|s| s.hand_item = Some("minecraft:bow".to_string()));
    setBool("world.bow_pull.enabled", false);
    crate::sounds_right_click_empty();
    assert!(plays().is_empty());
    setBool("world.bow_pull.enabled", true);
    setFloat("world.bow_pull.pitch", 0.9);
    setFloat("world.bow_pull.volume", 0.5);
    setFloat("global_volume", 0.5);
    crate::sounds_right_click_empty();
    expectOne("minecraft:item.crossbow.loading_middle", 0.9, 0.25);
}

// -----------------------------------------------------------------------------
// Chat
// -----------------------------------------------------------------------------

#[test]
fn chatMentionIsCaseInsensitiveAndDoesNotFallBackWhenDisabled() {
    let _g = setup();
    millis(10_000);
    ffi::mockWith(|s| s.player_name = Some("Alex".to_string()));

    chatLine(false, "hey @alex, look");
    expectOne("sounds:ui.chat.ping", 1.8, 0.9);

    // Substring regex-like matching: @alexandra contains the default @Alex.
    clearPlays();
    millis(10_001);
    chatLine(false, "@ALEXANDRA online");
    expectOne("sounds:ui.chat.ping", 1.8, 0.9);

    // A plain line uses the message sound.
    clearPlays();
    chatLine(false, "hello everyone");
    expectOne("sounds:ui.inventory.scroll", 2.0, 0.8);

    // Action-bar overlay lines stay silent.
    clearPlays();
    chatLine(true, "hello @alex");
    assert!(plays().is_empty());

    // Missing player name -> cannot be mentioned -> message sound.
    clearPlays();
    ffi::mockWith(|s| s.player_name = None);
    chatLine(false, "hey @alex");
    expectOne("sounds:ui.inventory.scroll", 2.0, 0.8);

    // A disabled mention is silent: official does NOT fall back to message.
    clearPlays();
    ffi::mockWith(|s| s.player_name = Some("Alex".to_string()));
    setBool("chat.mention.enabled", false);
    chatLine(false, "hey @alex");
    assert!(plays().is_empty());

    // ...while a plain line still plays message.
    chatLine(false, "plain");
    expectOne("sounds:ui.inventory.scroll", 2.0, 0.8);

    // A disabled message sound is silent for non-mentions, not for mentions.
    clearPlays();
    setBool("chat.message.enabled", false);
    setBool("chat.mention.enabled", true);
    chatLine(false, "plain");
    assert!(plays().is_empty());
    chatLine(false, "hey @alex");
    expectOne("sounds:ui.chat.ping", 1.8, 0.9);
}

#[test]
fn chatCooldownIsOffByDefaultAndCanBeEnabledLive() {
    let _g = setup();
    ffi::mockWith(|s| s.player_name = Some("Alex".to_string()));
    millis(20_000);

    // Default enableChatSoundCooldown=false: two rapid messages both play.
    chatLine(false, "first");
    chatLine(false, "second");
    assert_eq!(plays().len(), 2, "default chat cooldown is disabled");

    // Enable the cooldown: now messages are limited to one per 500 ms.
    clearPlays();
    setBool("chat.enable_chat_sound_cooldown", true);
    millis(21_000);
    chatLine(false, "a");
    assert_eq!(plays().len(), 1);
    millis(21_499);
    chatLine(false, "b");
    assert_eq!(plays().len(), 1, "499 ms is still inside the 500 ms period");
    millis(21_500);
    chatLine(false, "c");
    assert_eq!(plays().len(), 2, "exactly 500 ms is allowed");

    // Mentions share the same cooldown.
    clearPlays();
    millis(21_600);
    chatLine(false, "hey @alex");
    assert!(plays().is_empty());
    millis(22_000);
    chatLine(false, "hey @alex");
    expectOne("sounds:ui.chat.ping", 1.8, 0.9);

    // Custom cooldown duration.
    clearPlays();
    setFloat("chat.chat_sound_cooldown", 0.1);
    millis(23_000);
    chatLine(false, "x");
    millis(23_099);
    chatLine(false, "y");
    assert_eq!(plays().len(), 1);
    millis(23_100);
    chatLine(false, "z");
    assert_eq!(plays().len(), 2);
}

#[test]
fn chatTimerResetsEvenWhileCooldownIsDisabled() {
    let _g = setup();
    ffi::mockWith(|s| s.player_name = Some("Alex".to_string()));
    millis(30_000);
    assert!(!config::chatSoundCooldownEnabled());
    chatLine(false, "first");
    assert_eq!(plays().len(), 1);

    // Timer from the message at 30_000 is still running when the switch turns on.
    clearPlays();
    setBool("chat.enable_chat_sound_cooldown", true);
    millis(30_100);
    chatLine(false, "blocked");
    assert!(plays().is_empty());
    millis(30_500);
    chatLine(false, "allowed");
    expectOne("sounds:ui.inventory.scroll", 2.0, 0.8);

    // Cooldown zero disables the throttle even when enabled.
    clearPlays();
    setFloat("chat.chat_sound_cooldown", 0.0);
    millis(40_000);
    chatLine(false, "one");
    chatLine(false, "two");
    assert_eq!(plays().len(), 2);

    // Global volume scales chat sounds.
    clearPlays();
    setFloat("chat.chat_sound_cooldown", 0.5);
    setFloat("global_volume", 0.5);
    millis(50_000);
    chatLine(false, "quiet");
    expectOne("sounds:ui.inventory.scroll", 2.0, 0.4);
}

// -----------------------------------------------------------------------------
// Blocks
// -----------------------------------------------------------------------------

#[test]
fn blockSoundTypeMapsAllFiveCausesAndLeavesUnknownAlone() {
    let _g = setup();
    let breakDef = blocks::defFor("minecraft:oak_log", "", blocks::CAUSE_BREAK).unwrap();
    assert_eq!(breakDef.0, "sounds:block.oak_log.break");
    assert_eq!(blocks::eventFor("minecraft:oak_log", "", blocks::CAUSE_STEP), Some("sounds:block.oak_log.step"));
    assert_eq!(blocks::eventFor("minecraft:oak_log", "", blocks::CAUSE_PLACE), Some("sounds:block.oak_log.place"));
    assert_eq!(blocks::eventFor("minecraft:oak_log", "", blocks::CAUSE_DIG), Some("sounds:block.oak_log.hit"));
    assert_eq!(blocks::eventFor("minecraft:oak_log", "", blocks::CAUSE_FALL), Some("sounds:block.oak_log.fall"));

    // Group pitch/volume are written through unchanged; Horizon scales per cause.
    let beehive = blocks::defFor("minecraft:beehive", "", blocks::CAUSE_STEP).unwrap();
    assert_eq!(beehive.0, "sounds:block.bookshelf.step");
    assert_eq!(beehive.1, 1.0);
    assert_eq!(beehive.2, 1.5);

    assert_eq!(blocks::eventFor("minecraft:bedrock_unknown", "", blocks::CAUSE_BREAK), None);
    assert_eq!(blocks::eventFor("minecraft:oak_log", "", 99), None);
    assert_eq!(blocks::eventFor("", "", blocks::CAUSE_BREAK), None);

    // The export reports 0 and does not write through null.
    let (overridden, event, pitch, volume) = blockSound("minecraft:unknown_block", "", blocks::CAUSE_BREAK);
    assert_eq!(overridden, 0);
    assert!(event.is_empty());
    assert_eq!((pitch, volume), (0.0, 0.0));
    let rc = crate::sounds_block_sound(
        "minecraft:oak_log".as_ptr(),
        17,
        core::ptr::null(),
        0,
        blocks::CAUSE_BREAK,
        core::ptr::null_mut(),
    );
    assert_eq!(rc, 0);
}

#[test]
fn blockTagsOverlapsAndLiquidsAreHandledLikeTheOfficialTable() {
    let _g = setup();
    // Tag-attached sheets metal part: block id is empty, tag identifies the group.
    assert_eq!(
        blocks::eventFor("", "minecraft:cauldrons", blocks::CAUSE_BREAK),
        Some("sounds:block.sheet_metal.break")
    );
    // A block part with a concrete cauldron id resolves the same tag group.
    assert_eq!(
        blocks::eventFor("minecraft:cauldron", "", blocks::CAUSE_BREAK),
        Some("sounds:block.sheet_metal.break")
    );
    // The six overlaps follow the generated winner order.
    assert_eq!(blocks::eventFor("minecraft:frosted_ice", "", blocks::CAUSE_BREAK), Some("sounds:block.packed_ice.break"));
    assert_eq!(blocks::eventFor("minecraft:end_stone", "", blocks::CAUSE_BREAK), Some("minecraft:block.deepslate.break"));
    // Vanilla liquids are excluded from groups by the official LiquidBlock check.
    assert_eq!(blocks::eventFor("minecraft:water", "", blocks::CAUSE_BREAK), None);
    assert_eq!(blocks::eventFor("minecraft:lava", "", blocks::CAUSE_BREAK), None);
}

#[test]
fn hitSoundUsesHorizonScalingAndCancelsOnlyWhenPlayed() {
    let _g = setup();
    millis(1_000);
    clearPlays();
    // oak_log group pitch 1.0, volume 1.0 -> pitch 0.5, volume (1+1)/8 = 0.25.
    let cancelled = hitSound("minecraft:oak_log", "");
    assert_eq!(cancelled, 1);
    expectOne("sounds:block.oak_log.hit", 0.5, 0.25);

    // beehive group volume 1.5 -> (1.5+1)/8 = 0.3125.
    clearPlays();
    assert_eq!(hitSound("minecraft:beehive", ""), 1);
    expectOne("sounds:block.beehive.hit", 0.5, 0.3125);

    // globalVolume does NOT affect block sounds/hit sounds.
    clearPlays();
    setFloat("global_volume", 0.5);
    assert_eq!(hitSound("minecraft:oak_log", ""), 1);
    expectOne("sounds:block.oak_log.hit", 0.5, 0.25);

    // Tag-attached hit part uses the tag group and scales the same way.
    clearPlays();
    assert_eq!(hitSound("", "minecraft:cauldrons"), 1);
    let expected = blocks::defFor("", "minecraft:cauldrons", blocks::CAUSE_DIG).unwrap();
    expectLast(expected.0, expected.1 * 0.5, (expected.2 + 1.0) / 8.0);

    // Unknown block / liquid: not cancelled and nothing played.
    clearPlays();
    assert_eq!(hitSound("minecraft:bedrock_unknown", ""), 0);
    assert_eq!(hitSound("minecraft:water", ""), 0);
    assert!(plays().is_empty());

    // Disabled mod -> do not claim the hit sound (otherwise vanilla is silenced).
    clearPlays();
    ffi::mockWith(|s| s.enabled = false);
    assert_eq!(hitSound("minecraft:oak_log", ""), 0);
    assert!(plays().is_empty());
    ffi::mockWith(|s| s.enabled = true);

    // disableBlocksEntirely -> both sound_type and hit fall back to vanilla.
    setBool("world.disable_blocks_entirely", true);
    assert_eq!(blocks::eventFor("minecraft:oak_log", "", blocks::CAUSE_BREAK), None);
    clearPlays();
    assert_eq!(hitSound("minecraft:oak_log", ""), 0);
    assert!(plays().is_empty());
}

#[test]
fn disableBlocksEntirelyDoesNotStopRegistration() {
    let _g = setup();
    setBool("world.disable_blocks_entirely", true);
    crate::sounds_register();
    ffi::mockWith(|s| {
        assert!(!s.attached_blocks.is_empty(), "block parts stay attached; disable is checked live");
        assert_eq!(s.attached_blocks.len(), data::BLOCK_GROUPS.iter().map(|g| g.blocks.len()).sum::<usize>());
    });
}

// -----------------------------------------------------------------------------
// Direct helpers (blocked-feature config remains readable / testable)
// -----------------------------------------------------------------------------

#[test]
fn itemResolutionHelperHonoursBaseAndOverrides() {
    let _g = setup();
    let base = audio::SoundDef::new("sounds:ui.inventory.pick", 2.0, 0.4);
    // Explicit definition: pitch/volume override base.
    let bowl = audio::resolveItem(SoundId::ItemPick, base, Some("minecraft:bowl"), ItemContext::Place);
    assert_eq!(bowl, audio::SoundDef::new("sounds:item.bowl.dynamic", 1.85, 0.25));
    // Missing optional values keep the base instead of resetting to 1.0.
    let anvil = audio::resolveItem(SoundId::ItemPick, base, Some("minecraft:anvil"), ItemContext::Place);
    assert_eq!(anvil, audio::SoundDef::new("sounds:block.anvil.fall", 2.0, 0.4));
    // Block fallback changes only the event, not pitch/volume.
    let step = audio::resolveItem(SoundId::HotbarPick, audio::SoundDef::new("sounds:ui.inventory.scroll", 1.8, 0.2), Some("minecraft:oak_log"), ItemContext::Step);
    assert_eq!(step, audio::SoundDef::new("sounds:block.oak_log.step", 1.8, 0.2));
    let hit = audio::resolveItem(SoundId::ItemDelete, audio::SoundDef::new("sounds:ui.inventory.delete", 1.6, 0.2), Some("minecraft:oak_log"), ItemContext::Hit);
    assert_eq!(hit, audio::SoundDef::new("sounds:block.oak_log.hit", 1.6, 0.2));
    // No item / no definition -> base.
    assert_eq!(audio::resolveItem(SoundId::ItemPick, base, None, ItemContext::Place), base);
    assert_eq!(audio::resolveItem(SoundId::ItemPick, base, Some("minecraft:apple"), ItemContext::Place).event, "sounds:item.dynamic.crop_food");
}

#[test]
fn screenResolutionUsesFirstMatchingMenuDefinition() {
    let _g = setup();
    let base = audio::SoundDef::new("minecraft:ui.toast.in", 2.0, 0.5);
    assert_eq!(
        audio::resolveScreen("minecraft:enchantment", base),
        audio::SoundDef::new("sounds:block.enchantment_table.use", 2.0, 0.5)
    );
    assert_eq!(
        audio::resolveScreen("minecraft:furnace", base),
        audio::SoundDef::new("sounds:block.furnace.use", 2.0, 0.5)
    );
    assert_eq!(audio::resolveScreen("minecraft:no_such_menu", base), base);
}

#[test]
fn subtitlesFollowOfficialConfiguredAndDynamicSemantics() {
    let _g = setup();
    millis(1_000);

    // Vanilla-world block hit sound keeps captions.
    clearPlays();
    assert_eq!(hitSound("minecraft:oak_log", ""), 1);
    assert_eq!(playSubtitles(), vec![true]);

    // Plain configured UI sound (typing) suppresses captions.
    clearPlays();
    crate::sounds_screen_char_typed_pre();
    assert_eq!(playSubtitles(), vec![false]);

    // Dynamic screen sound: dynamic on -> captions=false; dynamic off -> playSound(true).
    clearPlays();
    openScreen("inventory", None);
    assert_eq!(playSubtitles(), vec![false]);
    setBool("ui.inventory_open.dynamic", false);
    clearPlays();
    openScreen("inventory", None);
    assert_eq!(playSubtitles(), vec![true]);

    // inventoryClose dynamic default is false -> fallback captions shown.
    clearPlays();
    openScreen("playing", None);
    closeScreen("inventory", None);
    assert_eq!(playSubtitles(), vec![true]);

    // Mention uses playSound(true); plain chat message uses playSound().
    ffi::mockWith(|s| s.player_name = Some("Alex".to_string()));
    clearPlays();
    chatLine(false, "hey @alex");
    assert_eq!(playSubtitles(), vec![true]);
    clearPlays();
    chatLine(false, "plain line");
    assert_eq!(playSubtitles(), vec![false]);

    // Dynamic item sound: dynamic on suppresses subtitles.
    ffi::mockWith(|s| s.hovered_item = Some("minecraft:oak_log".to_string()));
    millis(100_000);
    clearPlays();
    mouseButton(true, "inventory", 0);
    assert_eq!(playSubtitles(), vec![false]);

    // Hotbar scroll: dynamic on suppresses, dynamic off falls back with captions.
    clearPlays();
    crate::sounds_mouse_scrolling(1.0);
    assert_eq!(playSubtitles(), vec![false]);
    setBool("ui.hotbar_scroll.dynamic", false);
    clearPlays();
    crate::sounds_mouse_scrolling(1.0);
    assert_eq!(playSubtitles(), vec![true]);
}
