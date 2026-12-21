//! The mod's settings and their cached values (port of `sounds/src/config.rs` to Relink-H).
//!
//! `BlockPart` hooks get no `Host`, so the values a block sound needs are kept in atomics,
//! refreshed from the host on the tick and when the player changes one on the mod's page.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::ffi;

pub const MASTER: &str = "master";
pub const BLOCKS: &str = "blocks";
pub const BLOCK_VOLUME: &str = "block_volume";
pub const UI: &str = "ui";
pub const UI_VOLUME: &str = "ui_volume";
pub const HOTBAR: &str = "hotbar";
pub const ITEMS: &str = "items";
pub const CHAT: &str = "chat";
pub const MENTION: &str = "mention";
pub const CHAT_VOLUME: &str = "chat_volume";
pub const SWING: &str = "swing";

pub static MASTER_ON: AtomicBool = AtomicBool::new(true);
pub static BLOCKS_ON: AtomicBool = AtomicBool::new(true);
pub static BLOCK_GAIN: AtomicU32 = AtomicU32::new(F32_ONE);
pub static UI_ON: AtomicBool = AtomicBool::new(true);
pub static UI_GAIN: AtomicU32 = AtomicU32::new(F32_ONE);
pub static HOTBAR_ON: AtomicBool = AtomicBool::new(true);
pub static ITEMS_ON: AtomicBool = AtomicBool::new(true);
pub static CHAT_ON: AtomicBool = AtomicBool::new(true);
pub static MENTION_ON: AtomicBool = AtomicBool::new(true);
pub static CHAT_GAIN: AtomicU32 = AtomicU32::new(F32_ONE);
pub static SWING_ON: AtomicBool = AtomicBool::new(true);

const F32_ONE: u32 = 0x3f80_0000;
const REFRESH_MS: u64 = 500;
static LAST_REFRESH: AtomicU64 = AtomicU64::new(0);

fn gain(atom: &AtomicU32) -> f32 {
    f32::from_bits(atom.load(Ordering::Relaxed))
}

fn set_gain(atom: &AtomicU32, value: f32) {
    // `f32::clamp` lives in core; keep the original 0.0..=2.0 range.
    let v = if value.is_nan() {
        0.0
    } else if value < 0.0 {
        0.0
    } else if value > 2.0 {
        2.0
    } else {
        value
    };
    atom.store(v.to_bits(), Ordering::Relaxed);
}

pub fn master() -> bool {
    MASTER_ON.load(Ordering::Relaxed)
}

pub fn blocks() -> bool {
    master() && BLOCKS_ON.load(Ordering::Relaxed)
}

pub fn block_gain() -> f32 {
    gain(&BLOCK_GAIN)
}

pub fn ui() -> bool {
    master() && UI_ON.load(Ordering::Relaxed)
}

pub fn ui_gain() -> f32 {
    gain(&UI_GAIN)
}

pub fn hotbar() -> bool {
    ui() && HOTBAR_ON.load(Ordering::Relaxed)
}

pub fn items() -> bool {
    ui() && ITEMS_ON.load(Ordering::Relaxed)
}

pub fn swing() -> bool {
    master() && SWING_ON.load(Ordering::Relaxed)
}

pub fn chat() -> bool {
    master() && CHAT_ON.load(Ordering::Relaxed)
}

pub fn mention() -> bool {
    chat() && MENTION_ON.load(Ordering::Relaxed)
}

pub fn chat_gain() -> f32 {
    gain(&CHAT_GAIN)
}

/// Registers the 11 settings on the host: the categories the original's config screen had,
/// flattened into toggles and volume sliders.
pub fn register() {
    register_toggle_pair(MASTER, true);
    register_toggle_pair(BLOCKS, true);
    register_range_pair(BLOCK_VOLUME, 0.0, 2.0, 0.05, 1.0);
    register_toggle_pair(UI, true);
    register_range_pair(UI_VOLUME, 0.0, 2.0, 0.05, 1.0);
    register_toggle_pair(HOTBAR, true);
    register_toggle_pair(ITEMS, true);
    register_toggle_pair(CHAT, true);
    register_toggle_pair(MENTION, true);
    register_range_pair(CHAT_VOLUME, 0.0, 2.0, 0.05, 1.0);
    register_toggle_pair(SWING, true);
}

// The label is "sounds.setting.<key>", the tooltip "sounds.setting.<key>.tooltip".
const LABEL_PREFIX: &str = "sounds.setting.";
const TOOLTIP_SUFFIX: &str = ".tooltip";

struct Joined {
    buf: [u8; 64],
    len: usize,
}

impl Joined {
    fn as_str(&self) -> &str {
        let bytes = match self.buf.get(..self.len) {
            Some(b) => b,
            None => &[],
        };
        unsafe { core::str::from_utf8_unchecked(bytes) }
    }
}

fn label_of(key: &str) -> Joined {
    let mut out = Joined {
        buf: [0u8; 64],
        len: 0,
    };
    for &b in LABEL_PREFIX.as_bytes().iter().chain(key.as_bytes()) {
        if out.len < out.buf.len() {
            // SAFETY: `out.len < out.buf.len()` just checked.
            unsafe { *out.buf.get_unchecked_mut(out.len) = b };
            out.len += 1;
        }
    }
    out
}

fn tooltip_of(label: &str) -> Joined {
    let mut out = Joined {
        buf: [0u8; 64],
        len: 0,
    };
    for &b in label.as_bytes().iter().chain(TOOLTIP_SUFFIX.as_bytes()) {
        if out.len < out.buf.len() {
            // SAFETY: `out.len < out.buf.len()` just checked.
            unsafe { *out.buf.get_unchecked_mut(out.len) = b };
            out.len += 1;
        }
    }
    out
}

fn register_toggle_pair(key: &str, default: bool) {
    let label = label_of(key);
    let tip = tooltip_of(label.as_str());
    ffi::register_toggle(key, label.as_str(), tip.as_str(), default);
}

fn register_range_pair(key: &str, min: f64, max: f64, step: f64, default: f64) {
    let label = label_of(key);
    let tip = tooltip_of(label.as_str());
    ffi::register_range(key, label.as_str(), tip.as_str(), default, min, max, step);
}

/// Reads every setting from the host, keeping the registered defaults when unset.
pub fn refresh() {
    MASTER_ON.store(ffi::setting_bool(MASTER, true), Ordering::Relaxed);
    BLOCKS_ON.store(ffi::setting_bool(BLOCKS, true), Ordering::Relaxed);
    UI_ON.store(ffi::setting_bool(UI, true), Ordering::Relaxed);
    HOTBAR_ON.store(ffi::setting_bool(HOTBAR, true), Ordering::Relaxed);
    ITEMS_ON.store(ffi::setting_bool(ITEMS, true), Ordering::Relaxed);
    CHAT_ON.store(ffi::setting_bool(CHAT, true), Ordering::Relaxed);
    MENTION_ON.store(ffi::setting_bool(MENTION, true), Ordering::Relaxed);
    SWING_ON.store(ffi::setting_bool(SWING, true), Ordering::Relaxed);
    set_gain(&BLOCK_GAIN, ffi::setting_f64(BLOCK_VOLUME, 1.0) as f32);
    set_gain(&UI_GAIN, ffi::setting_f64(UI_VOLUME, 1.0) as f32);
    set_gain(&CHAT_GAIN, ffi::setting_f64(CHAT_VOLUME, 1.0) as f32);
    LAST_REFRESH.store(ffi::millis(), Ordering::Relaxed);
}

/// Refreshes the cache at most twice a second, so a change reaches every hook quickly without
/// reading ten settings every tick.
pub fn refresh_if_stale() {
    let now = ffi::millis();
    let last = LAST_REFRESH.load(Ordering::Relaxed);
    if now >= last.saturating_add(REFRESH_MS) {
        refresh();
    }
}