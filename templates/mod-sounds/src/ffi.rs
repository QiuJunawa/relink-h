//! FFI boundary between the Relink `sounds` mod and the baseline-side bridge.
//!
//! In the moded exe the bridge (a built-in Horizon mod compiled into the
//! baseline) exports the `relink_sounds_*` functions below; `relink-h build
//! --map` resolves the mod's imports against the baseline symbol map. In
//! native unit tests the same functions are implemented by `mock_host.rs`.
//!
//! The exported C names and signatures are the frozen v0 ABI. Internal safe
//! wrappers use camelCase per the project's naming convention.

/// Output of `sounds_block_sound`: an event id (UTF-8, `'static` inside the
/// mod's `.rdata`) plus pitch and volume. C layout: ptr (8) + len (8) +
/// f32 (4) + f32 (4) = 24 bytes.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SoundDefOut {
    pub event: *const u8,
    pub event_len: usize,
    pub pitch: f32,
    pub volume: f32,
}

/// Borrows a `(ptr, len)` pair passed by the bridge as a string; empty/invalid
/// → `""`.
///
/// # Safety
/// `ptr` must be null or point to `len` readable bytes valid for the duration
/// of the call.
#[inline]
pub unsafe fn strFromRaw<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        return "";
    }
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
    // The bridge passes valid UTF-8 (static ASCII ids, `String`s from the
    // game). Validating would pull `core::str::from_utf8` into the
    // single-object build, which has no core rlib.
    #[cfg(test)]
    {
        core::str::from_utf8(bytes).unwrap_or("")
    }
    #[cfg(not(test))]
    unsafe {
        core::str::from_utf8_unchecked(bytes)
    }
}

#[cfg(not(test))]
mod hostFfi {
    unsafe extern "C" {
        pub fn relink_sounds_play(event: *const u8, len: usize, pitch: f32, volume: f32);
        pub fn relink_sounds_play_ex(
            event: *const u8,
            len: usize,
            pitch: f32,
            volume: f32,
            show_subtitle: u32,
        );
        pub fn relink_sounds_enabled() -> u32;
        pub fn relink_sounds_millis() -> u64;
        pub fn relink_sounds_setting_bool(key: *const u8, key_len: usize, default: u32) -> u32;
        pub fn relink_sounds_setting_f64(key: *const u8, key_len: usize, default: f64) -> f64;
        pub fn relink_sounds_playing() -> u32;
        pub fn relink_sounds_observed_screen_open() -> u32;
        pub fn relink_sounds_player_name(buf: *mut u8, cap: usize) -> i64;
        pub fn relink_sounds_hovered_item(buf: *mut u8, cap: usize) -> i64;
        pub fn relink_sounds_hand_item(buf: *mut u8, cap: usize) -> i64;
        pub fn relink_sounds_register_toggle(
            key: *const u8,
            key_len: usize,
            label: *const u8,
            label_len: usize,
            tooltip: *const u8,
            tooltip_len: usize,
            default: u32,
        );
        pub fn relink_sounds_register_range(
            key: *const u8,
            key_len: usize,
            label: *const u8,
            label_len: usize,
            tooltip: *const u8,
            tooltip_len: usize,
            default: f64,
            min: f64,
            max: f64,
            step: f64,
        );
        pub fn relink_sounds_registry_has(name: *const u8, len: usize) -> u32;
        pub fn relink_sounds_attach_block(name: *const u8, len: usize);
        pub fn relink_sounds_attach_tag(name: *const u8, len: usize);
    }

    use super::strFromRaw;

    pub fn play(event: &str, pitch: f32, volume: f32, show_subtitle: bool) {
        unsafe {
            relink_sounds_play_ex(
                event.as_ptr(),
                event.len(),
                pitch,
                volume,
                show_subtitle as u32,
            )
        }
    }
    pub fn enabled() -> bool {
        unsafe { relink_sounds_enabled() != 0 }
    }
    pub fn millis() -> u64 {
        unsafe { relink_sounds_millis() }
    }
    pub fn settingBool(key: &str, default: bool) -> bool {
        unsafe { relink_sounds_setting_bool(key.as_ptr(), key.len(), default as u32) != 0 }
    }
    pub fn settingF64(key: &str, default: f64) -> f64 {
        unsafe { relink_sounds_setting_f64(key.as_ptr(), key.len(), default) }
    }
    pub fn playing() -> bool {
        unsafe { relink_sounds_playing() != 0 }
    }
    pub fn observedScreenOpen() -> bool {
        unsafe { relink_sounds_observed_screen_open() != 0 }
    }
    fn copyOut<'a>(
        buf: &'a mut [u8],
        f: unsafe extern "C" fn(*mut u8, usize) -> i64,
    ) -> Option<&'a str> {
        let n = unsafe { f(buf.as_mut_ptr(), buf.len()) };
        if n <= 0 || n as usize > buf.len() {
            return None;
        }
        let s = match buf.get(..n as usize) {
            Some(s) => s,
            None => return None,
        };
        // The bridge writes UTF-8 (ids and player names); validating would pull
        // `core::str::from_utf8` into the single-object build.
        Some(unsafe { core::str::from_utf8_unchecked(s) })
    }
    pub fn playerName<'a>(buf: &'a mut [u8]) -> Option<&'a str> {
        copyOut(buf, relink_sounds_player_name)
    }
    pub fn hoveredItem<'a>(buf: &'a mut [u8]) -> Option<&'a str> {
        copyOut(buf, relink_sounds_hovered_item)
    }
    pub fn handItem<'a>(buf: &'a mut [u8]) -> Option<&'a str> {
        copyOut(buf, relink_sounds_hand_item)
    }
    pub fn registerToggle(key: &str, label: &str, tooltip: &str, default: bool) {
        unsafe {
            relink_sounds_register_toggle(
                key.as_ptr(),
                key.len(),
                label.as_ptr(),
                label.len(),
                tooltip.as_ptr(),
                tooltip.len(),
                default as u32,
            )
        }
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
        unsafe {
            relink_sounds_register_range(
                key.as_ptr(),
                key.len(),
                label.as_ptr(),
                label.len(),
                tooltip.as_ptr(),
                tooltip.len(),
                default,
                min,
                max,
                step,
            )
        }
    }
    pub fn registryHas(name: &str) -> bool {
        unsafe { relink_sounds_registry_has(name.as_ptr(), name.len()) != 0 }
    }
    pub fn attachBlock(block: &str) {
        unsafe { relink_sounds_attach_block(block.as_ptr(), block.len()) }
    }
    pub fn attachTag(tag: &str) {
        unsafe { relink_sounds_attach_tag(tag.as_ptr(), tag.len()) }
    }
    #[allow(dead_code)]
    fn keepStrFromRawImported() -> &'static str {
        unsafe { strFromRaw(core::ptr::null(), 0) }
    }
}

#[cfg(test)]
#[path = "mock_host.rs"]
mod hostFfi;

pub use hostFfi::*;
