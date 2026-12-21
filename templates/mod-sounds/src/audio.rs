//! Playing the mod's sounds, and the event each action plays (port of `sounds/src/audio.rs`).

use crate::data;
use crate::ffi;
use crate::util;

/// `UISoundsConfig`'s hotbar wheel sound.
pub const HOTBAR_SCROLL: SoundDef = SoundDef::new("sounds:ui.inventory.scroll", 1.8, 0.2);
/// `UISoundsConfig`'s hotbar pick sound.
pub const HOTBAR_PICK: SoundDef = SoundDef::new("sounds:ui.inventory.scroll", 1.8, 0.2);
/// A container opening (`ui.toast.in` at doubled pitch).
pub const INVENTORY_OPEN: SoundDef = SoundDef::new("minecraft:ui.toast.in", 2.0, 0.5);
/// A container closing (`ui.toast.out` at doubled pitch).
pub const INVENTORY_CLOSE: SoundDef = SoundDef::new("minecraft:ui.toast.out", 2.0, 0.5);
/// Scrolling inside a container.
pub const INVENTORY_SCROLL: SoundDef = SoundDef::new("sounds:ui.inventory.scroll", 1.8, 0.2);
/// Typing into a text box.
pub const TYPING: SoundDef = SoundDef::new("sounds:ui.inventory.scroll", 1.6, 0.4);
/// Dropping an item out of a container.
pub const ITEM_DROP: SoundDef = SoundDef::new("sounds:ui.inventory.drop", 1.5, 0.4);
/// Picking an item up from a slot.
pub const ITEM_CLICK: SoundDef = SoundDef::new("sounds:ui.inventory.pick", 2.0, 0.4);
/// Dragging an item across slots.
pub const ITEM_DRAG: SoundDef = SoundDef::new("sounds:ui.inventory.pick", 1.6, 0.4);
/// Creative inventory: cloning a stack with the middle button.
pub const ITEM_COPY: SoundDef = SoundDef::new("sounds:ui.inventory.copy", 2.0, 0.2);
/// Creative inventory: destroying a stack with the right button.
pub const ITEM_DELETE: SoundDef = SoundDef::new("sounds:ui.inventory.delete", 1.6, 0.2);
/// Swinging a sword (`item.sword.swoosh`).
pub const SWORD_SWOOSH: SoundDef = SoundDef::new("sounds:item.sword.swoosh", 1.0, 1.0);
/// Drawing a bow (`item.bow`).
pub const BOW_DRAW: SoundDef = SoundDef::new("sounds:item.bow", 1.0, 1.0);
/// A chat line.
pub const CHAT_MESSAGE: SoundDef = SoundDef::new("sounds:ui.inventory.scroll", 2.0, 0.8);
/// A chat line that names the player.
pub const CHAT_MENTION: SoundDef = SoundDef::new("sounds:ui.chat.ping", 1.8, 0.9);

/// One sound: its event, pitch and volume.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundDef {
    pub event: &'static str,
    pub pitch: f32,
    pub volume: f32,
}

impl SoundDef {
    pub const fn new(event: &'static str, pitch: f32, volume: f32) -> Self {
        Self {
            event,
            pitch,
            volume,
        }
    }
}

fn clamp2(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else if v < 0.0 {
        0.0
    } else if v > 2.0 {
        2.0
    } else {
        v
    }
}

/// Plays a sound for this player only, scaled by `gain` (a category's volume setting).
///
/// Nothing plays when the mod is off or the event is empty.
pub fn play(sound: SoundDef, gain: f32) {
    play_event(sound.event, sound.pitch, sound.volume * gain);
}

/// Plays `event` at `pitch` and `volume`, already scaled.
pub fn play_event(event: &str, pitch: f32, volume: f32) {
    if !ffi::enabled() || event.is_empty() {
        return;
    }
    let volume = clamp2(volume);
    let pitch = clamp2(pitch);
    if volume <= 0.0 {
        return;
    }
    // The bridge wraps this in `SoundPlay::ui(event).with_volume(volume).with_pitch(pitch)`
    // and plays it through `ClientHost::play_local_sound(&sound, 0)`.
    ffi::play(event, pitch, volume);
}

/// The sound data for an item id, if the original had one: the item's own definition first,
/// then the block group whose block it is (a block item shares its block's id).
pub fn item_sound(item: &str) -> Option<SoundDef> {
    for entry in data::ITEM_SOUNDS {
        if util::contains(entry.items, item) {
            return Some(SoundDef::new(entry.event, entry.pitch, entry.volume));
        }
    }
    for group in data::BLOCK_GROUPS {
        if group.enabled && util::contains(group.blocks, item) {
            return Some(SoundDef::new(group.place, group.pitch, group.volume));
        }
    }
    None
}

/// The event a container of `menu` plays when it opens, from the original's screen files.
pub fn screen_sound(menu: &str) -> Option<SoundDef> {
    data::SCREEN_SOUNDS
        .iter()
        .find(|entry| util::eq(entry.menu, menu))
        .map(|entry| SoundDef::new(entry.event, 1.0, 1.0))
}