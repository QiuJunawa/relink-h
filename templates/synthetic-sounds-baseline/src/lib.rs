//! Synthetic "sounds" baseline for cloud-host packaging self-test (NOT Horizon).
//!
//! Declares the 17 Relink slots the `sounds` Relink mod hooks and exports the 15
//! `relink_sounds_*` bridge host functions as link-time symbols, so `relink-h build` can compile,
//! resolve, pack and apply the real Sounds port end-to-end without Windows or Horizon sources.
//! All host functions are inert stubs here; the real implementations are in
//! `baseline/relink-bridge` (a built-in Horizon mod at the pinned commit).

#![no_std]
#![no_main]

use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU32, Ordering};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

/// Log sink used by relink-site / mods (inert here).
#[unsafe(no_mangle)]
pub extern "C" fn relink_site_log(_ptr: *const u8, _len: usize) {}

/// MSVC float-used marker referenced when f32/f64 code is linked.
#[unsafe(no_mangle)]
pub static _fltused: u32 = 0;

/// Minimal CRT stubs: clang emits calls to these for slice copies/compares in `no_std` code.
/// A real MSVC-linked Horizon baseline gets them from the CRT and they appear in its map.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcpy(dst: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    let mut i = 0;
    while i < n {
        unsafe {
            core::ptr::write_volatile(dst.add(i), core::ptr::read_volatile(src.add(i)));
        }
        i += 1;
    }
    dst
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memset(dst: *mut u8, v: i32, n: usize) -> *mut u8 {
    let mut i = 0;
    while i < n {
        unsafe { core::ptr::write_volatile(dst.add(i), v as u8) };
        i += 1;
    }
    dst
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    let mut i = 0;
    while i < n {
        let (x, y) = unsafe { (core::ptr::read_volatile(a.add(i)), core::ptr::read_volatile(b.add(i))) };
        if x != y {
            return x as i32 - y as i32;
        }
        i += 1;
    }
    0
}

// ------------------------------------------------------------------ default implementations

fn d_noop() {}
fn d_str(_a: *const u8, _b: usize) {}
fn d_screen(_a: *const u8, _b: usize, _c: *const u8, _d: usize, _e: u32) {}
fn d_scroll(_has: u32, _y: f64) {}
fn d_btn(_has: u32, _a: *const u8, _b: usize, _btn: i32) {}
fn d_has(_has: u32) {}
fn d_f64(_y: f64) {}
fn d_key(_a: *const u8, _b: usize, _pressed: u32) {}
fn d_chat(_overlay: u32, _a: *const u8, _b: usize) {}
fn d_block_sound(_a: *const u8, _b: usize, _c: *const u8, _d: usize, _cause: u32, _out: *mut u8) -> u32 {
    0
}
fn d_hit(_a: *const u8, _b: usize, _c: *const u8, _d: usize) -> u32 {
    0
}

relink_site::define_site! {
    pub static CLIENT_REGISTER = "client.register", d_noop;
    pub static CLIENT_TICK_POST = "client.tick.post", d_noop;
    pub static CLIENT_SETTING_CHANGED = "client.setting_changed", d_str;
    pub static CLIENT_SCREEN_OPENING = "client.screen.opening", d_screen;
    pub static CLIENT_SCREEN_CLOSING = "client.screen.closing", d_screen;
    pub static CLIENT_SCREEN_CHAR_TYPED_PRE = "client.screen.char_typed_pre", d_noop;
    pub static CLIENT_SCREEN_MOUSE_SCROLL_PRE = "client.screen.mouse_scroll_pre", d_scroll;
    pub static CLIENT_SCREEN_MOUSE_BTN_PRE = "client.screen.mouse_btn_pre", d_btn;
    pub static CLIENT_SCREEN_MOUSE_DRAG_PRE = "client.screen.mouse_drag_pre", d_has;
    pub static CLIENT_MOUSE_SCROLLING = "client.mouse_scrolling", d_f64;
    pub static CLIENT_KEY_MAPPING_PRE = "client.key_mapping_pre", d_key;
    pub static CLIENT_LEFT_CLICK_EMPTY = "client.left_click_empty", d_noop;
    pub static CLIENT_ATTACK_TARGET = "client.attack_target", d_noop;
    pub static CLIENT_RIGHT_CLICK_EMPTY = "client.right_click_empty", d_noop;
    pub static CLIENT_CHAT_RECEIVED = "client.chat_received", d_chat;
    pub static BLOCK_SOUND_TYPE = "block.sound_type", d_block_sound;
    pub static BLOCK_PLAY_HIT_SOUND = "block.play_hit_sound", d_hit;
}

// ------------------------------------------------------------------ host function stubs

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_play(_event: *const u8, _len: usize, _pitch: f32, _volume: f32) {}
#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_enabled() -> u32 {
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_millis() -> u64 {
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_setting_bool(_key: *const u8, _len: usize, default: u32) -> u32 {
    default
}
#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_setting_f64(_key: *const u8, _len: usize, default: f64) -> f64 {
    default
}
#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_playing() -> u32 {
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_observed_screen_open() -> u32 {
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_player_name(_buf: *mut u8, _cap: usize) -> i64 {
    -1
}
#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_hovered_item(_buf: *mut u8, _cap: usize) -> i64 {
    -1
}
#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_hand_item(_buf: *mut u8, _cap: usize) -> i64 {
    -1
}
#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_register_toggle(
    _key: *const u8,
    _key_len: usize,
    _label: *const u8,
    _label_len: usize,
    _tooltip: *const u8,
    _tooltip_len: usize,
    _default: u32,
) {
}
#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_register_range(
    _key: *const u8,
    _key_len: usize,
    _label: *const u8,
    _label_len: usize,
    _tooltip: *const u8,
    _tooltip_len: usize,
    _default: f64,
    _min: f64,
    _max: f64,
    _step: f64,
) {
}
#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_registry_has(_name: *const u8, _len: usize) -> u32 {
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_attach_block(_name: *const u8, _len: usize) {}
#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_attach_tag(_name: *const u8, _len: usize) {}

// Keep every host export in the object and image (`/opt:ref` drops unreferenced code).
#[repr(transparent)]
struct SyncPtr(*const u8);
// SAFETY: the table is never read; it only pins function addresses against /opt:ref.
unsafe impl Sync for SyncPtr {}

#[used]
static KEEP_TABLE: [SyncPtr; 18] = [
    SyncPtr(relink_sounds_play as *const u8),
    SyncPtr(relink_sounds_enabled as *const u8),
    SyncPtr(relink_sounds_millis as *const u8),
    SyncPtr(relink_sounds_setting_bool as *const u8),
    SyncPtr(relink_sounds_setting_f64 as *const u8),
    SyncPtr(relink_sounds_playing as *const u8),
    SyncPtr(relink_sounds_observed_screen_open as *const u8),
    SyncPtr(relink_sounds_player_name as *const u8),
    SyncPtr(relink_sounds_hovered_item as *const u8),
    SyncPtr(relink_sounds_hand_item as *const u8),
    SyncPtr(relink_sounds_register_toggle as *const u8),
    SyncPtr(relink_sounds_register_range as *const u8),
    SyncPtr(relink_sounds_registry_has as *const u8),
    SyncPtr(relink_sounds_attach_block as *const u8),
    SyncPtr(relink_sounds_attach_tag as *const u8),
    SyncPtr(memcpy as *const u8),
    SyncPtr(memset as *const u8),
    SyncPtr(memcmp as *const u8),
];

#[used]
static RESULT: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn mainCRTStartup() -> ! {
    relink_site::install();
    // Call every slot once so none is dropped and the patch targets are all observable.
    CLIENT_REGISTER.call0::<()>();
    CLIENT_TICK_POST.call0::<()>();
    CLIENT_SETTING_CHANGED.call0::<()>();
    CLIENT_SCREEN_OPENING.call0::<()>();
    CLIENT_SCREEN_CLOSING.call0::<()>();
    CLIENT_SCREEN_CHAR_TYPED_PRE.call0::<()>();
    CLIENT_SCREEN_MOUSE_SCROLL_PRE.call0::<()>();
    CLIENT_SCREEN_MOUSE_BTN_PRE.call0::<()>();
    CLIENT_SCREEN_MOUSE_DRAG_PRE.call0::<()>();
    CLIENT_MOUSE_SCROLLING.call0::<()>();
    CLIENT_KEY_MAPPING_PRE.call0::<()>();
    CLIENT_LEFT_CLICK_EMPTY.call0::<()>();
    CLIENT_ATTACK_TARGET.call0::<()>();
    CLIENT_RIGHT_CLICK_EMPTY.call0::<()>();
    CLIENT_CHAT_RECEIVED.call0::<()>();
    let _ = BLOCK_SOUND_TYPE.call0::<u32>();
    let _ = BLOCK_PLAY_HIT_SOUND.call0::<u32>();
    core::hint::black_box(KEEP_TABLE.as_ptr() as usize);
    RESULT.store(KEEP_TABLE.len() as u32, Ordering::Relaxed);
    loop {
        core::hint::spin_loop();
    }
}