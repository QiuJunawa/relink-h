//! Block sound groups on Relink-H (official `BlockSoundMixin` + `TagPair`).
//!
//! The official native mod attached a `BlockPart` trait object to every block
//! and tag; in Relink-H the baseline-side bridge owns one C-ABI part per
//! block/tag and calls this mod with the block id (and the tag, when the part
//! was attached through a tag) plus the sound cause. `sound_type` returns the
//! group's event/pitch/volume for that cause; `play_hit_sound` reproduces the
//! scaled mining-hit sound and cancels the vanilla one.

use crate::audio::{self, ItemContext};
use crate::config;
use crate::data::{BlockGroup, BLOCK_GROUPS};
use crate::ffi::{self, SoundDefOut};
use crate::util;

/// Sound cause codes shared with the bridge (independent of Rust enum layout).
pub const CAUSE_STEP: u32 = 1;
pub const CAUSE_FALL: u32 = 2;
pub const CAUSE_PLACE: u32 = 3;
pub const CAUSE_BREAK: u32 = 4;
pub const CAUSE_DIG: u32 = 5;

/// Vanilla block tags referenced by the current block groups, expanded from
/// Horizon 26.3's item/block tag data. `BLOCK_GROUPS` keeps the raw tag in
/// `tags` (the bridge passes the tag for tag-attached parts), while this table
/// lets BlockItem fallback find a group by block id.
const CAULDRON_BLOCKS: &[&str] = &[
    "minecraft:cauldron",
    "minecraft:water_cauldron",
    "minecraft:lava_cauldron",
    "minecraft:powder_snow_cauldron",
];

/// Attaches a part to every block and tag each enabled group names.
///
/// The block registry is read first: an id a build no longer has is skipped
/// instead of refused at load, so a block renamed since 26.3 cannot take the
/// whole mod down. Attaching happens regardless of `disableBlocksEntirely`,
/// because that official option is checked live on each call.
pub fn register() {
    for group in BLOCK_GROUPS {
        if !group.enabled {
            continue;
        }
        for block in group.blocks {
            if ffi::registryHas(block) {
                ffi::attachBlock(block);
            }
        }
        for tag in group.tags {
            ffi::attachTag(tag);
        }
    }
}

/// Official `BlockSoundMixin` excludes every `LiquidBlock` before consulting
/// the group table. The v0 ABI only passes ids, so cover the vanilla liquids.
fn isLiquidBlock(block: &str) -> bool {
    util::eq(block, "minecraft:water") || util::eq(block, "minecraft:lava")
}

fn blockTagMatches(tag: &str, block: &str) -> bool {
    if util::eq(tag, "minecraft:cauldrons") {
        util::contains(CAULDRON_BLOCKS, block)
    } else {
        false
    }
}

/// The group a block/tag belongs to: the last enabled group that names it
/// wins, matching the port's registration/data order (the official cache is a
/// HashMap, so its winner for the six overlapping blocks is arbitrary; the
/// generated table order reproduces the observed winners).
fn findGroup(block: &str, tag: &str) -> Option<&'static BlockGroup> {
    if isLiquidBlock(block) {
        return None;
    }
    let mut found = None;
    for group in BLOCK_GROUPS {
        if !group.enabled {
            continue;
        }
        let named = util::contains(group.blocks, block)
            || (!tag.is_empty() && util::contains(group.tags, tag))
            || (!block.is_empty() && group.tags.iter().any(|t| blockTagMatches(t, block)));
        if named {
            found = Some(group);
        }
    }
    found
}

/// The block group covering a `BlockItem` id, used for the official
/// `ItemStackSoundContext` fallback (event only). Only blocks covered by the
/// custom groups are known here; vanilla SoundTypes for other BlockItems need
/// a host query.
pub fn groupForItem(item: &str) -> Option<&'static BlockGroup> {
    findGroup(item, "")
}

/// Resolves the group event for an item context. Kept here so `audio.rs` does
/// not need to know the field names of `BlockGroup`.
pub fn eventForItem(item: &str, context: ItemContext) -> Option<&'static str> {
    let group = groupForItem(item)?;
    let event = match context {
        ItemContext::Place => group.place,
        ItemContext::Step => group.step,
        ItemContext::Fall => group.fall,
        ItemContext::Hit => group.hit,
    };
    if event.is_empty() { None } else { Some(event) }
}

/// Writes the group's event for `cause` into `out`; returns false when the mod
/// leaves the vanilla sound alone (disabled, unknown block, liquid, unknown
/// cause, or null out pointer).
pub fn soundType(block: &str, tag: &str, cause: u32, out: *mut SoundDefOut) -> bool {
    // The baseline bridge does NOT enter a HostGuard for `block.sound_type`
    // (only `block.play_hit_sound` does), so this hook must never call a host
    // function. It only reads the atomic config cache and writes `out`.
    if config::blocksDisabled() || out.is_null() {
        return false;
    }
    let Some(group) = findGroup(block, tag) else {
        return false;
    };
    let event = match cause {
        CAUSE_STEP => group.step,
        CAUSE_FALL => group.fall,
        CAUSE_PLACE => group.place,
        CAUSE_BREAK => group.break_sound,
        CAUSE_DIG => group.hit,
        _ => return false,
    };
    if event.is_empty() {
        return false;
    }
    let out = unsafe { &mut *out };
    out.event = event.as_ptr();
    out.event_len = event.len();
    // SoundType pitch/volume are passed through raw; Horizon applies the same
    // per-cause volume/pitch scaling as vanilla when it plays the event.
    out.pitch = group.pitch;
    out.volume = group.volume;
    true
}

/// The hit while a block is mined: plays the group's hit sound and returns
/// true (cancel the vanilla hit sound).
///
/// Horizon's `Game::play_mining_hit_sound` plays the base-state `hit` sound at
/// `pitch * 0.5` and `volume = (volume + 1.0) / 8.0`; cancelling the hook must
/// reproduce that scaling for the custom group (and does not apply
/// `globalVolume`, just like official block sounds).
pub fn playHitSound(block: &str, tag: &str) -> bool {
    if config::blocksDisabled() || !ffi::enabled() {
        return false;
    }
    let Some(group) = findGroup(block, tag) else {
        return false;
    };
    if group.hit.is_empty() {
        return false;
    }
    let pitch = group.pitch * 0.5;
    let volume = (group.volume + 1.0) / 8.0;
    audio::playRaw(group.hit, pitch, volume, true);
    true
}

/// Convenience for tests: the event written for a block/cause.
#[cfg(test)]
pub fn eventFor(block: &str, tag: &str, cause: u32) -> Option<&'static str> {
    let mut out = SoundDefOut {
        event: core::ptr::null(),
        event_len: 0,
        pitch: 0.0,
        volume: 0.0,
    };
    if soundType(block, tag, cause, &mut out) {
        Some(unsafe { ffi::strFromRaw(out.event, out.event_len) })
    } else {
        None
    }
}

/// Convenience for tests: the full definition written for a block/cause.
#[cfg(test)]
pub fn defFor(block: &str, tag: &str, cause: u32) -> Option<(&'static str, f32, f32)> {
    let mut out = SoundDefOut {
        event: core::ptr::null(),
        event_len: 0,
        pitch: 0.0,
        volume: 0.0,
    };
    if soundType(block, tag, cause, &mut out) {
        Some((
            unsafe { ffi::strFromRaw(out.event, out.event_len) },
            out.pitch,
            out.volume,
        ))
    } else {
        None
    }
}
