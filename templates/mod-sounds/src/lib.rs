//! Relink-H port of the official Fabric **Sounds 2.6.0** mod (MC 26.3), using
//! the Relink-H v0 ABI: a `no_std` single object with 17 `extern "C"` slot
//! callbacks and 15 `relink_sounds_*` host imports.
//!
//! The official mod implements Horizon/Fabric `Hooks` + `BlockPart` and gets
//! rich SDK objects (`ClientHost`, `AbstractContainerMenu`, `ItemStack`,
//! `EditBox`, sound instances). Relink-H v0 passes only flat strings/numbers
//! and gives no allocator, JSON parsing, registry/tag mutation, or sound
//! handles. This port keeps the official data, config defaults, cooldowns and
//! matching semantics that the ABI can express; each approximation and every
//! missing host capability is listed in `HANDOFF_REPORT.md`.
//!
//! ABI reference: `graft-reference/docs/relink-sounds-abi.md` (handoff copy).
//! The 17 export symbols and hook signatures are unchanged from the template.

#![cfg_attr(not(test), no_std)]
#![allow(non_snake_case)]

mod audio;
mod blocks;
mod chat;
mod config;
pub mod data;
mod ffi;
mod ui;
mod util;

#[cfg(test)]
mod tests;

use crate::ffi::strFromRaw;

/// Called once at startup (site `client.register`). Registers the official
/// sound settings and attaches the block sound groups.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_register() {
    config::register();
    blocks::register();
}

/// Site `client.tick.post`.
///
/// Official Fabric also uses the level tick to diff the player's status-effect
/// map. The v0 host has no effect-list query, so that part is
/// BLOCKED_NEEDS_HOST; this hook only refreshes the settings cache.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_tick_post() {
    config::refreshIfStale();
    ui::tick();
}

/// Site `client.setting_changed`.
///
/// The actual `horizon-baseline.exe` bridge is the built-in mod `sounds`, so
/// the event's `mod_id` is `"sounds"` (verified from the exe's embedded
/// manifest, `hz-latest/extras/mods/relink-bridge/src/lib.rs`, and the
/// `.horizon-mod-data/sounds/` files). The handoff docs' `"relink_sounds"` is
/// the id used by a different bridge variant; accept it too so a baseline
/// rebuilt from that variant still refreshes immediately.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_setting_changed(mod_id: *const u8, mod_id_len: usize) {
    let id = unsafe { strFromRaw(mod_id, mod_id_len) };
    if util::eq(id, "sounds") || util::eq(id, "relink_sounds") {
        config::refresh();
    }
}

/// Site `client.screen.opening` (`ScreenEvent.Opening`).
#[unsafe(no_mangle)]
pub extern "C" fn sounds_screen_opening(
    id: *const u8,
    id_len: usize,
    menu: *const u8,
    menu_len: usize,
    has_menu: u32,
) {
    let id = unsafe { strFromRaw(id, id_len) };
    let menu = if has_menu != 0 {
        Some(unsafe { strFromRaw(menu, menu_len) })
    } else {
        None
    };
    ui::opened(id, menu);
}

/// Site `client.screen.closing` (`ScreenEvent.Closing`).
#[unsafe(no_mangle)]
pub extern "C" fn sounds_screen_closing(
    id: *const u8,
    id_len: usize,
    menu: *const u8,
    menu_len: usize,
    has_menu: u32,
) {
    let id = unsafe { strFromRaw(id, id_len) };
    let menu = if has_menu != 0 {
        Some(unsafe { strFromRaw(menu, menu_len) })
    } else {
        None
    };
    ui::closed(id, menu);
}

/// Site `client.screen.char_typed_pre`.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_screen_char_typed_pre() {
    ui::typed();
}

/// Site `client.screen.mouse_scroll_pre`.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_screen_mouse_scroll_pre(has_menu: u32, scroll_y: f64) {
    ui::scrolled(has_menu != 0, scroll_y);
}

/// Site `client.screen.mouse_btn_pre`.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_screen_mouse_btn_pre(
    has_menu: u32,
    id: *const u8,
    id_len: usize,
    button: i32,
) {
    let id = unsafe { strFromRaw(id, id_len) };
    ui::clicked(has_menu != 0, id, button);
}

/// Site `client.screen.mouse_drag_pre`.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_screen_mouse_drag_pre(has_menu: u32) {
    ui::dragged(has_menu != 0);
}

/// Site `client.mouse_scrolling`.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_mouse_scrolling(scroll_y: f64) {
    ui::hotbarScrolled(scroll_y);
}

/// Site `client.key_mapping_pre`.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_key_mapping_pre(mapping: *const u8, mapping_len: usize, pressed: u32) {
    let mapping = unsafe { strFromRaw(mapping, mapping_len) };
    ui::key(mapping, pressed != 0);
}

/// Site `client.left_click_empty`.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_left_click_empty() {
    ui::swung();
}

/// Site `client.attack_target`.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_attack_target() {
    ui::swung();
}

/// Site `client.right_click_empty`.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_right_click_empty() {
    ui::bowDrawn();
}

/// Site `client.chat_received`. `text` is the plain text of `event.message`
/// (`text_string`), rendered by the bridge.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_chat_received(overlay: u32, text: *const u8, text_len: usize) {
    let plain = unsafe { strFromRaw(text, text_len) };
    chat::received(overlay != 0, plain);
}

/// Site `block.sound_type`: returns 1 and fills `out` when the mod overrides
/// the block's sound for `cause`, 0 to keep the vanilla one.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_block_sound(
    block: *const u8,
    block_len: usize,
    tag: *const u8,
    tag_len: usize,
    cause: u32,
    out: *mut ffi::SoundDefOut,
) -> u32 {
    let block = unsafe { strFromRaw(block, block_len) };
    let tag = unsafe { strFromRaw(tag, tag_len) };
    blocks::soundType(block, tag, cause, out) as u32
}

/// Site `block.play_hit_sound`: returns 1 (cancel the vanilla hit sound) when
/// this mod played the group's scaled hit sound, 0 to continue.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_play_hit_sound(
    block: *const u8,
    block_len: usize,
    tag: *const u8,
    tag_len: usize,
) -> u32 {
    let block = unsafe { strFromRaw(block, block_len) };
    let tag = unsafe { strFromRaw(tag, tag_len) };
    blocks::playHitSound(block, tag) as u32
}
