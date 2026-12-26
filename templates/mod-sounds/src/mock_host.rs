//! Native test mock of the bridge's `relink_sounds_*` host functions. Used
//! only by `rustc --test`; the names/signatures mirror `ffi.rs`'s safe
//! wrappers (the underlying C exports stay snake_case in the real host).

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
    /// Counts host calls that are illegal without a HostGuard; used to assert
    /// `client.register` only talks to the registrar/registry helpers.
    pub setting_reads: usize,
    pub clock_reads: usize,
    pub plays: Vec<(String, f32, f32)>,
    /// Subtitle flag of each play in `plays`, in the same order.
    pub play_subtitles: Vec<bool>,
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

/// Resets the mock host to the defaults (enabled, playing, no settings, no
/// items). Mod-side statics are reset separately by `tests::setup`.
pub fn mockReset() {
    let mut s = state();
    *s = MockState {
        enabled: true,
        playing: true,
        ..MockState::default()
    };
}

/// Runs `f` with the mock state (tests use it to set fields and inspect
/// recordings).
pub fn mockWith<R>(f: impl FnOnce(&mut MockState) -> R) -> R {
    let mut s = state();
    f(&mut s)
}

pub fn play(event: &str, pitch: f32, volume: f32, show_subtitle: bool) {
    let mut s = state();
    s.plays.push((event.to_string(), pitch, volume));
    s.play_subtitles.push(show_subtitle);
}

pub fn enabled() -> bool {
    state().enabled
}

pub fn millis() -> u64 {
    let mut s = state();
    s.clock_reads += 1;
    s.millis
}

pub fn settingBool(key: &str, default: bool) -> bool {
    let mut s = state();
    s.setting_reads += 1;
    s.bools.get(key).copied().unwrap_or(default)
}

pub fn settingF64(key: &str, default: f64) -> f64 {
    let mut s = state();
    s.setting_reads += 1;
    s.floats.get(key).copied().unwrap_or(default)
}

pub fn playing() -> bool {
    state().playing
}

pub fn observedScreenOpen() -> bool {
    state().observed_screen_open
}

fn copyOut<'a>(buf: &'a mut [u8], value: Option<String>) -> Option<&'a str> {
    let v = value?;
    let b = v.as_bytes();
    let n = b.len().min(buf.len());
    buf[..n].copy_from_slice(&b[..n]);
    core::str::from_utf8(&buf[..n]).ok()
}

pub fn playerName<'a>(buf: &'a mut [u8]) -> Option<&'a str> {
    copyOut(buf, state().player_name.clone())
}

pub fn hoveredItem<'a>(buf: &'a mut [u8]) -> Option<&'a str> {
    copyOut(buf, state().hovered_item.clone())
}

pub fn handItem<'a>(buf: &'a mut [u8]) -> Option<&'a str> {
    copyOut(buf, state().hand_item.clone())
}

pub fn registerToggle(key: &str, label: &str, tooltip: &str, default: bool) {
    state().toggles.push((
        key.to_string(),
        label.to_string(),
        tooltip.to_string(),
        default,
    ));
}

#[allow(clippy::too_many_arguments)]
pub fn registerRange(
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

pub fn registryHas(name: &str) -> bool {
    match &state().known_blocks {
        Some(set) => set.contains(name),
        None => true,
    }
}

pub fn attachBlock(block: &str) {
    state().attached_blocks.push(block.to_string());
}

pub fn attachTag(tag: &str) {
    state().attached_tags.push(tag.to_string());
}
