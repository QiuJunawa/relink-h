//! Native (Linux) mock of the bridge's `relink_sounds_*` host functions, used only by
//! `cargo`-free `rustc --test` runs of the mod. The API mirrors `ffi.rs`'s non-test module.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, OnceLock};

#[derive(Default)]
pub struct MockState {
    pub enabled: bool,
    pub millis: u64,
    pub playing: bool,
    pub observed_screen_open: bool,
    pub bools: HashMap<String, bool>,
    pub floats: HashMap<String, f64>,
    pub player_name: Option<String>,
    pub hovered_item: Option<String>,
    pub hand_item: Option<String>,
    pub known_blocks: Option<HashSet<String>>,
    pub plays: Vec<(String, f32, f32)>,
    pub attached_blocks: Vec<String>,
    pub attached_tags: Vec<String>,
    pub toggles: Vec<(String, String, String, bool)>,
    pub ranges: Vec<(String, String, String, f64, f64, f64, f64)>,
}

fn state() -> MutexGuard<'static, MockState> {
    static STATE: OnceLock<Mutex<MockState>> = OnceLock::new();
    let m = STATE.get_or_init(|| {
        Mutex::new(MockState {
            enabled: true,
            playing: true,
            ..MockState::default()
        })
    });
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Resets the mock host to the defaults (enabled, playing, no settings, no items).
pub fn mock_reset() {
    let mut s = state();
    *s = MockState {
        enabled: true,
        playing: true,
        ..MockState::default()
    };
}

/// Runs `f` with the mock state (tests use it to set fields and inspect recordings).
pub fn mock_with<R>(f: impl FnOnce(&mut MockState) -> R) -> R {
    let mut s = state();
    f(&mut s)
}

pub fn play(event: &str, pitch: f32, volume: f32) {
    state().plays.push((event.to_string(), pitch, volume));
}

pub fn enabled() -> bool {
    state().enabled
}

pub fn millis() -> u64 {
    state().millis
}

pub fn setting_bool(key: &str, default: bool) -> bool {
    state().bools.get(key).copied().unwrap_or(default)
}

pub fn setting_f64(key: &str, default: f64) -> f64 {
    state().floats.get(key).copied().unwrap_or(default)
}

pub fn playing() -> bool {
    state().playing
}

pub fn observed_screen_open() -> bool {
    state().observed_screen_open
}

fn copy_out<'a>(buf: &'a mut [u8], value: Option<String>) -> Option<&'a str> {
    let v = value?;
    let b = v.as_bytes();
    let n = b.len().min(buf.len());
    buf[..n].copy_from_slice(&b[..n]);
    core::str::from_utf8(&buf[..n]).ok()
}

pub fn player_name<'a>(buf: &'a mut [u8]) -> Option<&'a str> {
    copy_out(buf, state().player_name.clone())
}

pub fn hovered_item<'a>(buf: &'a mut [u8]) -> Option<&'a str> {
    copy_out(buf, state().hovered_item.clone())
}

pub fn hand_item<'a>(buf: &'a mut [u8]) -> Option<&'a str> {
    copy_out(buf, state().hand_item.clone())
}

pub fn register_toggle(key: &str, label: &str, tooltip: &str, default: bool) {
    state()
        .toggles
        .push((key.to_string(), label.to_string(), tooltip.to_string(), default));
}

#[allow(clippy::too_many_arguments)]
pub fn register_range(
    key: &str,
    label: &str,
    tooltip: &str,
    default: f64,
    min: f64,
    max: f64,
    step: f64,
) {
    state().ranges.push((
        key.to_string(),
        label.to_string(),
        tooltip.to_string(),
        default,
        min,
        max,
        step,
    ));
}

pub fn registry_has(name: &str) -> bool {
    match &state().known_blocks {
        Some(set) => set.contains(name),
        None => true,
    }
}

pub fn attach_block(block: &str) {
    state().attached_blocks.push(block.to_string());
}

pub fn attach_tag(tag: &str) {
    state().attached_tags.push(tag.to_string());
}