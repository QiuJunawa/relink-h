//! Interface sounds: containers, books, typing, scrolling, item clicks/drags,
//! dropping, the hotbar, sword swings and bow drawing.
//!
//! Each function corresponds to one or more official Mixin hooks. The Relink-H
//! v0 slots often carry less context than the Java injections (no carried
//! item, no ContainerInput, no EditBox values, no sound handles); the exact
//! approximations are documented next to the code and in `HANDOFF_REPORT.md`.

use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};

use crate::audio::{self, ItemContext, SoundDef};
use crate::config::{self, SoundId};
use crate::ffi;
use crate::util;

/// `minecraft:entity.villager.work_librarian`, the hard-coded book open/close
/// event in `ScreenSoundEffect` (both `BookViewScreen` and `BookEditScreen`).
const BOOK_EVENT: &str = "minecraft:entity.villager.work_librarian";

/// `#minecraft:swords` in Horizon 26.3 (data/minecraft/tags/item/swords.json).
/// The v0 host has no item-tag query, so the built-in membership is compiled
/// in; a modded sword added to the tag by a data pack cannot be detected until
/// the host exposes a tag query.
const SWORDS: &[&str] = &[
    "minecraft:copper_sword",
    "minecraft:diamond_sword",
    "minecraft:golden_sword",
    "minecraft:iron_sword",
    "minecraft:netherite_sword",
    "minecraft:stone_sword",
    "minecraft:wooden_sword",
];

const SCREEN_ID_CAP: usize = 32;
static SCREEN_ID: [AtomicU8; SCREEN_ID_CAP] = [const { AtomicU8::new(0) }; SCREEN_ID_CAP];
static SCREEN_ID_LEN: AtomicUsize = AtomicUsize::new(0);
/// Set by `screen_opening` when the new screen is `playing` (vanilla's null).
/// Horizon fires `screen_opening(current, new)` before `screen_closing(current)`;
/// the official mixin only plays a close sound when the new screen is null.
static CLOSING_TO_GAME: AtomicBool = AtomicBool::new(false);

fn cacheScreen(id: &str) {
    let bytes = id.as_bytes();
    let n = bytes.len().min(SCREEN_ID_CAP);
    let mut i = 0;
    while i < n {
        if let Some(slot) = SCREEN_ID.get(i) {
            slot.store(bytes[i], Ordering::Relaxed);
        }
        i += 1;
    }
    SCREEN_ID_LEN.store(n, Ordering::Relaxed);
}

fn currentScreenIs(id: &str) -> bool {
    let bytes = id.as_bytes();
    let len = SCREEN_ID_LEN.load(Ordering::Relaxed);
    if len != bytes.len() || len > SCREEN_ID_CAP {
        return false;
    }
    let mut i = 0;
    while i < len {
        match SCREEN_ID.get(i) {
            Some(slot) if slot.load(Ordering::Relaxed) == bytes[i] => {}
            _ => return false,
        }
        i += 1;
    }
    true
}

fn clearScreenIf(id: &str) {
    if currentScreenIs(id) {
        SCREEN_ID_LEN.store(0, Ordering::Relaxed);
    }
}

/// The book screens in `ScreenView.id`: `book_view` (`BookViewScreen`),
/// `book_edit` (`BookEditScreen`), `book_sign` (`BookSignScreen`, which
/// extends `BookEditScreen` in vanilla) and `lectern` (`LecternScreen`, which
/// extends `BookViewScreen`). Upstream's `instanceof BookViewScreen ||
/// instanceof BookEditScreen` therefore catches all four. Other editors
/// (`sign_editor`, `sign_edit`, ...) are not book screens and stay silent.
fn isBookScreen(id: &str) -> bool {
    util::eq(id, "book_view")
        || util::eq(id, "book_edit")
        || util::eq(id, "book_sign")
        || util::eq(id, "lectern")
}

/// Every container, station and mod container draws on `inventory` (or the
/// client's own `creative` screen) and carries a menu when the server opened
/// one. This mirrors `instanceof AbstractContainerScreen` in the official mixin.
fn isContainer(has_menu: bool, id: &str) -> bool {
    has_menu || util::eq(id, "inventory") || util::eq(id, "creative")
}

fn playBookSound(id: SoundId) {
    // ScreenSoundEffect calls the single-argument `playDynamicSound(SoundEvent)`
    // with VILLAGER_WORK_LIBRARIAN: it uses inventoryOpen/Close's own
    // enabled/pitch/volume, ignores enableDynamicSounds and plays the fixed
    // event. The book is not looked up in the screen definitions table.
    let base = audio::configured(id);
    audio::playCandidate(id, SoundDef::new(BOOK_EVENT, base.pitch, base.volume));
}

/// A screen opened: book overlays play the villager work sound, container
/// screens use their menu definition (when the dynamic switch is on) and fall
/// back to the configured open sound.
pub fn opened(id: &str, menu: Option<&str>) {
    // Horizon fires screen_opening before screen_closing for the old screen.
    // Remember whether this replacement goes back to gameplay; only then may
    // the following screen_closing play a close sound.
    CLOSING_TO_GAME.store(util::eq(id, "playing"), Ordering::Relaxed);
    cacheScreen(id);

    if isBookScreen(id) {
        playBookSound(SoundId::InventoryOpen);
        return;
    }
    if !isContainer(menu.is_some(), id) {
        return;
    }

    let base = audio::configured(SoundId::InventoryOpen);
    let sound = if config::soundDynamic(SoundId::InventoryOpen) {
        match menu {
            Some(menu) => audio::resolveScreen(menu, base),
            None => base,
        }
    } else {
        base
    };
    audio::playCandidateWithSubtitle(
        SoundId::InventoryOpen,
        sound,
        !config::soundDynamic(SoundId::InventoryOpen),
    );
}

/// A screen closed: the same selection as opening, except that official
/// `inventoryClose.enableDynamicSounds` defaults to `false`, so a plain close
/// plays `minecraft:ui.toast.out` unless the user enables the dynamic switch.
pub fn closed(id: &str, menu: Option<&str>) {
    // Switching directly from container A to container B fires opening(B)
    // first and then closing(A); upstream only sounds on a close to null, so
    // respect the flag recorded by the preceding opening. The `current == old`
    // fallback keeps direct/native calls (and a host variant that emits only
    // closing) working; Horizon's real screen change always emits opening
    // first, and an in-place inventory menu swap emits neither event.
    let closingToGame = CLOSING_TO_GAME.swap(false, Ordering::Relaxed);
    if closingToGame || currentScreenIs(id) {
        if isBookScreen(id) {
            playBookSound(SoundId::InventoryClose);
        } else if isContainer(menu.is_some(), id) {
            let base = audio::configured(SoundId::InventoryClose);
            let sound = if config::soundDynamic(SoundId::InventoryClose) {
                match menu {
                    Some(menu) => audio::resolveScreen(menu, base),
                    None => base,
                }
            } else {
                base
            };
            audio::playCandidateWithSubtitle(
                SoundId::InventoryClose,
                sound,
                !config::soundDynamic(SoundId::InventoryClose),
            );
        }
    }
    if currentScreenIs("playing") {
        SCREEN_ID_LEN.store(0, Ordering::Relaxed);
    } else {
        clearScreenIf(id);
    }
}

/// A character reached a text box.
///
/// Official `EditBoxSoundEffects` wraps both `keyPressed` and `charTyped` and
/// only plays when `getValue()` changed. The v0 slot fires before every typed
/// character with no text value; it therefore cannot detect rejected input,
/// backspaces or edits that leave the value unchanged. This approximation
/// plays on each character event.
pub fn typed() {
    audio::playConfigured(SoundId::Typing);
}

const SCROLL_THROTTLE_MS: u64 = 50;
static LAST_SCROLL: AtomicU64 = AtomicU64::new(u64::MAX);

/// The wheel turned over a screen. Only the creative inventory scrollbar has a
/// sound upstream (`CreativeInventoryScrollSoundMixin`), and only when
/// `scrollOffs` actually changed with >= 50 ms since the previous sound.
///
/// The host gives `has_menu` and the scaled scroll delta, but no scroll
/// position or screen id on this slot; the screen id is cached from
/// `screen.opening`. A non-zero delta on the creative screen is an
/// approximation: scrolling past the end leaves `scrollOffs` unchanged and
/// would be silent upstream.
pub fn scrolled(_has_menu: bool, scroll_y: f64) {
    if scroll_y == 0.0 || scroll_y.is_nan() || !currentScreenIs("creative") {
        return;
    }
    if !config::soundEnabled(SoundId::InventoryScroll) {
        return;
    }
    let now = ffi::millis();
    let last = LAST_SCROLL.load(Ordering::Relaxed);
    if last != u64::MAX && now < last.saturating_add(SCROLL_THROTTLE_MS) {
        return;
    }
    LAST_SCROLL.store(now, Ordering::Relaxed);
    audio::playConfigured(SoundId::InventoryScroll);
}

// -----------------------------------------------------------------------------
// Per-item cooldown shared by InventoryDynamicConfiguredSound instances
// -----------------------------------------------------------------------------

const COOLDOWN_SLOTS: usize = 32;
static COOLDOWN_HASH: [AtomicU64; COOLDOWN_SLOTS] = [const { AtomicU64::new(0) }; COOLDOWN_SLOTS];
static COOLDOWN_TIME: [AtomicU64; COOLDOWN_SLOTS] =
    [const { AtomicU64::new(u64::MAX) }; COOLDOWN_SLOTS];

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Official `InventoryDynamicConfiguredSound`: a static map keyed by the item's
/// description id, shared by itemDrop/itemCopy/itemDelete/itemDrag/itemClick.
/// The host gives registry ids, which are unique per item as well; use a
/// direct-mapped fixed hash table because the mod has no allocator.
///
/// Official 2.6.0 defines `enableItemSoundCooldown` but never reads it. This
/// port honors the setting (documented in the report); `itemSoundCooldown == 0`
/// naturally disables the check.
fn itemCooldownAllowed(item: &str) -> bool {
    if !config::itemSoundCooldownEnabled() {
        return true;
    }
    let ms = config::itemSoundCooldownMs();
    if ms == 0 {
        return true;
    }
    let now = ffi::millis();
    let hash = fnv1a(item.as_bytes());
    let index = (hash as usize) & (COOLDOWN_SLOTS - 1);
    let Some(hash_slot) = COOLDOWN_HASH.get(index) else {
        return true;
    };
    let Some(time_slot) = COOLDOWN_TIME.get(index) else {
        return true;
    };
    if hash_slot.load(Ordering::Relaxed) == hash {
        let last = time_slot.load(Ordering::Relaxed);
        if last != u64::MAX && now < last.saturating_add(ms) {
            return false;
        }
    }
    hash_slot.store(hash, Ordering::Relaxed);
    time_slot.store(now, Ordering::Relaxed);
    true
}

/// Shared path for `InventoryDynamicConfiguredSound` actions. The `item` is
/// the stack the official handler would pass to `ItemStackSoundContext`; an
/// empty stack is `None` (the host reports no item).
fn playInventoryItem(id: SoundId, item: Option<&str>, context: ItemContext) {
    if item.is_none() && config::ignoreEmptyInventorySlots() {
        return;
    }
    // Official InventoryDynamicConfiguredSound checks/updates its shared
    // per-item map before ConfiguredSound.enabled is consulted, so a disabled
    // item sound still consumes the cooldown for the other item sounds.
    if let Some(item) = item
        && !itemCooldownAllowed(item)
    {
        return;
    }
    if !config::soundEnabled(id) {
        return;
    }
    let base = audio::configured(id);
    let sound = if config::soundDynamic(id) {
        audio::resolveItem(id, base, item, context)
    } else {
        base
    };
    // Official DynamicConfiguredSound: per-sound dynamic on -> ItemStackSoundContext
    // creates a captions=false instance; dynamic off -> fallback `playSound(true)`.
    audio::playWithSubtitle(sound, !config::soundDynamic(id));
}

/// A mouse button went down over a container.
///
/// Official `ItemTransferSoundEffects`/creative mixins distinguish
/// `ContainerInput` (`PICKUP`, `PICKUP_ALL`, `SWAP`, `QUICK_MOVE`, `CLONE`,
/// mass delete, ...) and use the slot/carried/hotbar stack. The v0 slot only
/// has the screen id, button and hovered item, so this port approximates:
/// * non-creative: every button is `itemPick` with the hovered stack (PLACE);
/// * creative: middle = `itemCopy` (PLACE); left and right = `itemPick`
///   (PLACE). Right-clicking an ordinary creative slot is a PICKUP in Horizon
///   (`inventory_press(right)`), not a delete; `itemDelete` only sounds on the
///   creative destroy-item slot (or mass delete), which needs host slot/action
///   context and is left BLOCKED_NEEDS_HOST rather than misplayed on every
///   right click.
///
/// Empty hovered slots use `None`; `ignoreEmptyInventorySlots` is honored for
/// them and the configured fallback is used when dynamic items are off.
pub fn clicked(has_menu: bool, screen_id: &str, button: i32) {
    let creative = util::eq(screen_id, "creative");
    if !isContainer(has_menu, screen_id) || !(0..=2).contains(&button) {
        return;
    }

    let mut buf = [0u8; 128];
    let hovered = ffi::hoveredItem(&mut buf);

    let (id, context) = if creative {
        match button {
            2 => (SoundId::ItemCopy, ItemContext::Place),
            _ => (SoundId::ItemPick, ItemContext::Place),
        }
    } else {
        (SoundId::ItemPick, ItemContext::Place)
    };
    playInventoryItem(id, hovered, context);
}

const DRAG_THROTTLE_MS: u64 = 50;
static LAST_DRAG: AtomicU64 = AtomicU64::new(u64::MAX);

/// An item is dragged across slots.
///
/// Official `ItemDragSoundEffect` plays only when a new slot joins the
/// quick-craft set and uses `menu.getCarried()` with PLACE. The v0 slot has
/// neither the carried stack nor the slot set, so dynamic definitions cannot
/// be resolved faithfully here; the configured itemDrag sound is played with a
/// 50 ms throttle to approximate "one sound per newly entered slot". The
/// 50 ms throttle is a host-ABI workaround, not the per-item official cooldown.
pub fn dragged(has_menu: bool) {
    let inContainer = has_menu || currentScreenIs("creative") || currentScreenIs("inventory");
    if !inContainer {
        return;
    }
    if !config::soundEnabled(SoundId::ItemDrag) {
        return;
    }
    let now = ffi::millis();
    let last = LAST_DRAG.load(Ordering::Relaxed);
    if last != u64::MAX && now < last.saturating_add(DRAG_THROTTLE_MS) {
        return;
    }
    LAST_DRAG.store(now, Ordering::Relaxed);
    // Official ItemDragSoundEffect uses ItemStackSoundContext (captions=false)
    // while dynamic is on; dynamic off falls back to `playSound(true)`.
    audio::playCandidateWithSubtitle(
        SoundId::ItemDrag,
        audio::configured(SoundId::ItemDrag),
        !config::soundDynamic(SoundId::ItemDrag),
    );
}

// -----------------------------------------------------------------------------
// Hotbar and keys
// -----------------------------------------------------------------------------

/// The wheel turned while playing, which moves the hotbar.
///
/// Official `HotbarSoundEffects` plays `hotbarScrollSoundEffect` on
/// `Inventory.setSelectedSlot` RETURN using the *new* main-hand stack (PLACE).
/// Horizon fires `mouse_scrolling` before it changes the selected slot, and
/// the slot is not exposed, so the dynamic item/empty rules cannot be applied
/// here; the configured fallback event/pitch/volume is used.
pub fn hotbarScrolled(steps: f64) {
    if steps == 0.0 || steps.is_nan() || !ffi::playing() {
        return;
    }
    // Official HotbarDynamicConfiguredSound uses ItemStackSoundContext
    // (captions=false) while dynamic is on; dynamic off falls back to
    // `playSound(true)`.
    audio::playConfiguredWithSubtitle(
        SoundId::HotbarScroll,
        !config::soundDynamic(SoundId::HotbarScroll),
    );
}

/// A control was pressed: the hotbar number keys pick a slot, and Q drops an
/// item.
pub fn key(mapping: &str, pressed: bool) {
    // `key.use` (right mouse) is the only reachable bow-start signal: the
    // actual baseline's `right_click_empty` only fires with an empty hand, so
    // it can never see a held bow. Track press/release to ignore key repeats;
    // stopping the sound on release still needs a host sound handle.
    if util::eq(mapping, "key.use") {
        if pressed {
            if !BOW_USE_HELD.load(Ordering::Relaxed) && bowDrawn() {
                BOW_USE_HELD.store(true, Ordering::Relaxed);
            }
        } else {
            BOW_USE_HELD.store(false, Ordering::Relaxed);
        }
        return;
    }
    if !pressed {
        return;
    }

    if let Some(number) = util::stripPrefix(mapping, "key.hotbar.") {
        if number.len() == 1
            && number.as_bytes().first().is_some_and(|b| (b'1'..=b'9').contains(b))
            && ffi::playing()
        {
            // In official Minecraft the number keys call
            // `Inventory.setSelectedSlot`, which is the `hotbarScrollSoundEffect`
            // hook (main-hand stack, PLACE) -- pickSlot/hotbarPick is the
            // Pick Block action instead. The v0 host cannot read the target
            // slot at key_mapping_pre time, so use the configured fallback.
            audio::playConfiguredWithSubtitle(
                SoundId::HotbarScroll,
                !config::soundDynamic(SoundId::HotbarScroll),
            );
        }
        return;
    }

    if util::eq(mapping, "key.drop") {
        if !config::soundEnabled(SoundId::ItemDrop) {
            return;
        }
        let mut buf = [0u8; 128];
        if ffi::observedScreenOpen() {
            // In a container, Q throws the hovered/carried stack. The hovered
            // stack is available; the carried stack is not. When nothing is
            // hovered there is nothing this ABI can identify as droppable.
            if let Some(item) = ffi::hoveredItem(&mut buf) {
                playInventoryItem(SoundId::ItemDrop, Some(item), ItemContext::Fall);
            }
        } else if ffi::playing() {
            // In gameplay Q drops the main-hand stack.
            if let Some(item) = ffi::handItem(&mut buf) {
                playInventoryItem(SoundId::ItemDrop, Some(item), ItemContext::Fall);
            }
        }
        return;
    }

    if util::eq(mapping, "key.pickItem") {
        // `key.pickItem` is the Pick Block action, which calls
        // `Inventory.pickSlot` upstream -> hotbarPickSoundEffect with the
        // target slot stack (STEP). The v0 host cannot read the picked slot
        // or its item at key_mapping_pre time, so use the configured fallback.
        if ffi::playing() {
            audio::playConfiguredWithSubtitle(
                SoundId::HotbarPick,
                !config::soundDynamic(SoundId::HotbarPick),
            );
        }
    }
}

// -----------------------------------------------------------------------------
// Sword, bow
// -----------------------------------------------------------------------------

const SWORD_COOLDOWN_MS: u64 = 250;
static LAST_SWORD: AtomicU64 = AtomicU64::new(u64::MAX);
static BOW_USE_HELD: AtomicBool = AtomicBool::new(false);

fn isSword(item: &str) -> bool {
    util::contains(SWORDS, item)
}

/// The player swung their arm with a sword: the official `swordSwooshSoundEffect`
/// with a 250 ms cooldown shared by both click hooks.
///
/// Official `SwordSwingSoundEffect` triggers on `swingAndResetAttackStrength`
/// for either hand when the item is in `#minecraft:swords`. The v0 host only
/// exposes the main hand and only has empty-click / attack-entity hooks (no
/// left-click-on-block hook), so this covers main-hand empty/entity swings with
/// the built-in tag snapshot.
pub fn swung() {
    if !config::soundEnabled(SoundId::SwordSwoosh) {
        return;
    }
    let mut buf = [0u8; 128];
    let Some(item) = ffi::handItem(&mut buf) else {
        return;
    };
    if !isSword(item) {
        return;
    }
    let now = ffi::millis();
    let last = LAST_SWORD.load(Ordering::Relaxed);
    // Official: `currentTime - lastPlayed > COOLDOWN` (strictly greater).
    if last != u64::MAX && now <= last.saturating_add(SWORD_COOLDOWN_MS) {
        return;
    }
    LAST_SWORD.store(now, Ordering::Relaxed);
    audio::playConfigured(SoundId::SwordSwoosh);
}

/// A right click into the air with a bow: the official `BowPullSoundEffect`
/// starts `bowPullSoundEffect` on `BowItem.use`. The v0 ABI has no sound
/// handle/stop function and no non-empty right-click bow hook, so only the
/// main-hand start in air is reproduced; the sound plays to its natural end
/// instead of being stopped on release.
pub fn bowDrawn() -> bool {
    if !config::soundEnabled(SoundId::BowPull) {
        return false;
    }
    let mut buf = [0u8; 128];
    let Some(item) = ffi::handItem(&mut buf) else {
        return false;
    };
    if util::eq(item, "minecraft:bow") {
        audio::playConfigured(SoundId::BowPull);
        true
    } else {
        false
    }
}

/// Once-per-tick cleanup for the bow press tracker.
///
/// `key_mapping_pre` only fires while playing with no screen. If the player
/// opens a screen (inventory/pause/death) while holding right-click, the
/// release event never arrives; without this reset `BOW_USE_HELD` would stay
/// true and swallow the next bow draw after returning to gameplay.
pub fn tick() {
    if !BOW_USE_HELD.load(Ordering::Relaxed) {
        return;
    }
    let mut buf = [0u8; 128];
    let holdingBow = ffi::handItem(&mut buf).is_some_and(|item| util::eq(item, "minecraft:bow"));
    if !ffi::playing() || ffi::observedScreenOpen() || !holdingBow {
        BOW_USE_HELD.store(false, Ordering::Relaxed);
    }
}

/// Resets the mod's runtime-only state between native tests. No-op in release.
#[cfg(test)]
pub fn resetForTests() {
    SCREEN_ID_LEN.store(0, Ordering::Relaxed);
    CLOSING_TO_GAME.store(false, Ordering::Relaxed);
    LAST_SCROLL.store(u64::MAX, Ordering::Relaxed);
    LAST_DRAG.store(u64::MAX, Ordering::Relaxed);
    LAST_SWORD.store(u64::MAX, Ordering::Relaxed);
    BOW_USE_HELD.store(false, Ordering::Relaxed);
    let mut i = 0;
    while i < COOLDOWN_SLOTS {
        if let Some(h) = COOLDOWN_HASH.get(i) {
            h.store(0, Ordering::Relaxed);
        }
        if let Some(t) = COOLDOWN_TIME.get(i) {
            t.store(u64::MAX, Ordering::Relaxed);
        }
        i += 1;
    }
}
