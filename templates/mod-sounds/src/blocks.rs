//! Block sound groups on Relink-H (port of `sounds/src/blocks.rs`).
//!
//! The official native mod attached a `BlockPart` trait object to every block and tag; here the
//! baseline-side bridge owns one C-ABI part per block/tag and calls this mod with the block id
//! (and the tag, when the part was attached through a tag) plus the sound cause.

use crate::audio;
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

/// Attaches a part to every block and tag each enabled group names.
///
/// The block registry is read first: an id a build no longer has is skipped instead of refused
/// at load, so a block renamed since 26.3 cannot take the whole mod down.
pub fn register() {
    for group in BLOCK_GROUPS {
        if !group.enabled {
            continue;
        }
        for block in group.blocks {
            if ffi::registry_has(block) {
                ffi::attach_block(block);
            }
        }
        for tag in group.tags {
            ffi::attach_tag(tag);
        }
    }
}

/// The group a block/tag belongs to: the last enabled group that names it wins (same as the
/// original's tag cache and the native port's registration order).
fn find_group(block: &str, tag: &str) -> Option<&'static BlockGroup> {
    let mut found = None;
    for group in BLOCK_GROUPS {
        if !group.enabled {
            continue;
        }
        if util::contains(group.blocks, block) || (!tag.is_empty() && util::contains(group.tags, tag)) {
            found = Some(group);
        }
    }
    found
}

/// Writes the group's event for `cause` into `out`; returns false when the mod leaves the
/// vanilla sound alone (switched off, unknown block, or a cause from a newer game).
pub fn sound_type(block: &str, tag: &str, cause: u32, out: *mut SoundDefOut) -> bool {
    if !config::blocks() || out.is_null() {
        return false;
    }
    let Some(group) = find_group(block, tag) else {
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
    let out = unsafe { &mut *out };
    out.event = event.as_ptr();
    out.event_len = event.len();
    out.pitch = group.pitch;
    out.volume = group.volume;
    true
}

/// The hit while a block is mined: plays the group's hit sound and returns true (cancel the
/// vanilla hit sound).
pub fn play_hit_sound(block: &str, tag: &str) -> bool {
    if !config::blocks() {
        return false;
    }
    let Some(group) = find_group(block, tag) else {
        return false;
    };
    if !group.enabled || group.hit.is_empty() {
        return false;
    }
    audio::play_event(group.hit, group.pitch, group.volume * config::block_gain());
    true
}

/// Convenience for tests: the event written for a block/cause.
#[cfg(test)]
pub fn event_for(block: &str, tag: &str, cause: u32) -> Option<&'static str> {
    let mut out = SoundDefOut {
        event: core::ptr::null(),
        event_len: 0,
        pitch: 0.0,
        volume: 0.0,
    };
    if sound_type(block, tag, cause, &mut out) {
        Some(unsafe { ffi::str_from_raw(out.event, out.event_len) })
    } else {
        None
    }
}