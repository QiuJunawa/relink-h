//! Interface sounds: containers, typing, scrolling, item clicks, the hotbar
//! (port of `sounds/src/ui.rs`).

use core::sync::atomic::{AtomicU64, Ordering};

use crate::{audio, config, ffi, util};

/// The original's `itemSoundCooldown`, in milliseconds.
const ITEM_COOLDOWN_MS: u64 = 50;
static LAST_ITEM_SOUND: AtomicU64 = AtomicU64::new(0);

fn item_sound_allowed() -> bool {
    let now = ffi::millis();
    let last = LAST_ITEM_SOUND.load(Ordering::Relaxed);
    if now < last.saturating_add(ITEM_COOLDOWN_MS) {
        return false;
    }
    LAST_ITEM_SOUND.store(now, Ordering::Relaxed);
    true
}

/// Whether this screen is one the original gave an interface sound: a container screen
/// (`inventory`, with or without a menu) or a book.
fn is_container(menu: Option<&str>, id: &str) -> bool {
    menu.is_some() || util::eq(id, "inventory")
}

/// A screen opened: the container's own sound, else the original's toast-in.
pub fn opened(id: &str, menu: Option<&str>) {
    if !config::ui() || !is_container(menu, id) {
        return;
    }
    let sound = menu
        .and_then(audio::screen_sound)
        .unwrap_or(audio::INVENTORY_OPEN);
    audio::play(sound, config::ui_gain());
}

/// A screen closed: the same selection, closing.
pub fn closed(id: &str, menu: Option<&str>) {
    if !config::ui() || !is_container(menu, id) {
        return;
    }
    let sound = menu
        .and_then(audio::screen_sound)
        .unwrap_or(audio::INVENTORY_CLOSE);
    audio::play(sound, config::ui_gain());
}

/// A character reached a text box.
pub fn typed() {
    if !config::ui() {
        return;
    }
    audio::play(audio::TYPING, config::ui_gain());
}

/// The wheel turned over a container: the original plays its scroll sound there.
pub fn scrolled(has_menu: bool, scroll_y: f64) {
    if !config::ui() || !has_menu || scroll_y == 0.0 {
        return;
    }
    audio::play(audio::INVENTORY_SCROLL, config::ui_gain());
}

/// A mouse button went down over a container: the hovered item's sound, else the generic pick.
pub fn clicked(has_menu: bool, screen_id: &str, button: i32) {
    if !config::items() || !has_menu || !item_sound_allowed() {
        return;
    }
    let creative = util::eq(screen_id, "creative");
    let sound = if creative {
        match button {
            1 => audio::ITEM_DELETE,
            2 => audio::ITEM_COPY,
            _ => hovered_sound(),
        }
    } else {
        hovered_sound()
    };
    audio::play(sound, config::ui_gain());
}

/// The hovered item's own sound, else the generic pick.
fn hovered_sound() -> audio::SoundDef {
    let mut buf = [0u8; 128];
    ffi::hovered_item(&mut buf)
        .and_then(audio::item_sound)
        .unwrap_or(audio::ITEM_CLICK)
}

/// An item is dragged across slots.
pub fn dragged(has_menu: bool) {
    if !config::items() || !has_menu || !item_sound_allowed() {
        return;
    }
    audio::play(audio::ITEM_DRAG, config::ui_gain());
}

/// Runs `f` with the held main-hand item id, if any (buffer reused for the call).
fn with_held_item<R>(f: impl FnOnce(Option<&str>) -> R) -> R {
    let mut buf = [0u8; 128];
    let item = ffi::hand_item(&mut buf);
    f(item)
}

/// The player swung their arm with a sword: the original's swoosh, at most every 250 ms.
///
/// Asked from both `left_click_empty` (nothing under the cursor) and `client_attack_target`
/// (an entity under it), which together are every swing the client predicts.
pub fn swung() {
    static LAST: AtomicU64 = AtomicU64::new(0);
    const COOLDOWN_MS: u64 = 250;
    if !config::swing() {
        return;
    }
    let is_sword = with_held_item(|item| match item {
        Some(i) => util::ends_with_bytes(i, b"_sword"),
        None => false,
    });
    if !is_sword {
        return;
    }
    let now = ffi::millis();
    let last = LAST.load(Ordering::Relaxed);
    if now < last.saturating_add(COOLDOWN_MS) {
        return;
    }
    LAST.store(now, Ordering::Relaxed);
    audio::play(audio::SWORD_SWOOSH, 1.0);
}

/// A right click into the air: drawing a bow starts the original's bow sound.
pub fn bow_drawn() {
    if !config::items() {
        return;
    }
    let is_bow = with_held_item(|item| match item {
        Some(i) => util::eq(i, "minecraft:bow"),
        None => false,
    });
    if is_bow {
        audio::play(audio::BOW_DRAW, config::ui_gain());
    }
}

/// The wheel turned while playing, which moves the hotbar.
pub fn hotbar_scrolled(steps: f64) {
    if steps == 0.0 || !config::hotbar() || !ffi::playing() {
        return;
    }
    audio::play(audio::HOTBAR_SCROLL, config::ui_gain());
}

/// A control was pressed: the hotbar number keys pick a slot, and Q drops an item.
pub fn key(mapping: &str, pressed: bool) {
    if !pressed {
        return;
    }
    if let Some(number) = util::strip_prefix(mapping, "key.hotbar.")
        && number.len() == 1
        && number.as_bytes().first().is_some_and(|b| b.is_ascii_digit())
    {
        if config::hotbar() && ffi::playing() {
            // The client cannot read the hotbar; play the fixed pick sound as the native port did.
            audio::play(audio::HOTBAR_PICK, config::ui_gain());
        }
        return;
    }
    if util::eq(mapping, "key.drop") && config::items() && ffi::observed_screen_open() {
        audio::play(audio::ITEM_DROP, config::ui_gain());
    }
}