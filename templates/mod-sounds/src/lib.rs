//! Relink-H port of the Horizon native mod **Sounds 2.6.0** (itself a port of Fabric Sounds 2.6.0).
//!
//! The official version implements `mod_api::Hooks` + `BlockPart` and receives SDK trait objects
//! (`&dyn ClientHost`, `ScreenView`, `Text`, …). Relink-H mods are single `no_std` objects with a
//! C ABI, so this port keeps all of the mod's logic and data here and talks to a thin bridge
//! compiled into the baseline exe (`baseline/relink-bridge`, a built-in Horizon mod at the
//! latest commit) through plain `extern "C"` functions and `(ptr, len)` strings.
//!
//! ABI reference: `docs/relink-sounds-abi.md`.

#![cfg_attr(not(test), no_std)]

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

use crate::ffi::str_from_raw;

/// Called once at startup (site `client.register`). Registers the 11 settings and attaches the
/// block sound groups.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_register() {
    config::register();
    blocks::register();
}

/// Site `client.tick.post`.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_tick_post() {
    config::refresh_if_stale();
}

/// Site `client.setting_changed`.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_setting_changed(mod_id: *const u8, mod_id_len: usize) {
    let id = unsafe { str_from_raw(mod_id, mod_id_len) };
    if util::eq(id, "sounds") {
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
    let id = unsafe { str_from_raw(id, id_len) };
    let menu = if has_menu != 0 {
        Some(unsafe { str_from_raw(menu, menu_len) })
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
    let id = unsafe { str_from_raw(id, id_len) };
    let menu = if has_menu != 0 {
        Some(unsafe { str_from_raw(menu, menu_len) })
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
    let id = unsafe { str_from_raw(id, id_len) };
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
    ui::hotbar_scrolled(scroll_y);
}

/// Site `client.key_mapping_pre`.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_key_mapping_pre(mapping: *const u8, mapping_len: usize, pressed: u32) {
    let mapping = unsafe { str_from_raw(mapping, mapping_len) };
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
    ui::bow_drawn();
}

/// Site `client.chat_received`. `text` is the plain text of `event.message` (`text_string`),
/// rendered by the bridge.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_chat_received(overlay: u32, text: *const u8, text_len: usize) {
    let plain = unsafe { str_from_raw(text, text_len) };
    chat::received(overlay != 0, plain);
}

/// Site `block.sound_type`: returns 1 and fills `out` when the mod overrides the block's sound
/// for `cause`, 0 to keep the vanilla one.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_block_sound(
    block: *const u8,
    block_len: usize,
    tag: *const u8,
    tag_len: usize,
    cause: u32,
    out: *mut ffi::SoundDefOut,
) -> u32 {
    let block = unsafe { str_from_raw(block, block_len) };
    let tag = unsafe { str_from_raw(tag, tag_len) };
    blocks::sound_type(block, tag, cause, out) as u32
}

/// Site `block.play_hit_sound`: returns 1 (cancel the vanilla hit sound) when this mod played
/// the group's hit sound, 0 to continue.
#[unsafe(no_mangle)]
pub extern "C" fn sounds_play_hit_sound(
    block: *const u8,
    block_len: usize,
    tag: *const u8,
    tag_len: usize,
) -> u32 {
    let block = unsafe { str_from_raw(block, block_len) };
    let tag = unsafe { str_from_raw(tag, tag_len) };
    blocks::play_hit_sound(block, tag) as u32
}