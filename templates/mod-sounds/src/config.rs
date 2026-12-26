//! Official Sounds 2.6.0 settings, mapped onto the host's toggle/range settings.
//!
//! The official mod has five YACL configuration groups (`mod_utils`, `world`,
//! `chat`, `event`, `ui`). Relink-H only exposes flat boolean toggles and f64
//! sliders, so every `ConfiguredSound` / `DynamicConfiguredSound` becomes three
//! or four host settings:
//!
//! * `<group>.<officialId>.enabled` — `shouldPlay`
//! * `<group>.<officialId>.pitch` — pitch, 0.0..=2.0, step 0.1
//! * `<group>.<officialId>.volume` — volume, 0.0..=2.0, step 0.1
//! * `<group>.<officialId>.dynamic` — `enableDynamicSounds` (dynamic sounds only)
//!
//! Sound event ids (`soundEvent`), `mentionKeywords`, `ignoredItems` and
//! `ignoredBlocks` need host controls Relink-H v0 does not have (string /
//! list / dropdown); the official defaults are compiled into `SOUND_SPECS` and
//! `data.rs`. `hideSoundsButtonInSoundMenu` is not applicable because the host
//! has no Sounds button in its sound options page.
//!
//! All state is kept in atomics: block hooks get no host context, and the UI
//! hooks need the cached values without reading host settings every call.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::ffi;

// -----------------------------------------------------------------------------
// Official non-sound settings
// -----------------------------------------------------------------------------

pub const KEY_GLOBAL_VOLUME: &str = "global_volume";
pub const KEY_ENABLE_ENDERPEARL_VARIETY: &str = "world.enable_enderpearl_variety";
pub const KEY_DISABLE_BLOCKS_ENTIRELY: &str = "world.disable_blocks_entirely";
pub const KEY_IGNORE_EMPTY_INVENTORY_SLOTS: &str = "world.ignore_empty_inventory_slots";
pub const KEY_IGNORE_EMPTY_HOTBAR_SLOTS: &str = "world.ignore_empty_hotbar_slots";
pub const KEY_ENABLE_ITEM_SOUND_COOLDOWN: &str = "world.enable_item_sound_cooldown";
pub const KEY_ITEM_SOUND_COOLDOWN: &str = "world.item_sound_cooldown";
pub const KEY_ENABLE_DYNAMIC_ITEM_SOUNDS: &str = "world.enable_dynamic_item_sounds";
pub const KEY_IGNORE_SYSTEM_CHATS: &str = "chat.ignore_system_chats";
pub const KEY_ENABLE_CHAT_SOUND_COOLDOWN: &str = "chat.enable_chat_sound_cooldown";
pub const KEY_CHAT_SOUND_COOLDOWN: &str = "chat.chat_sound_cooldown";
pub const KEY_IGNORE_SILENCED_STATUS_EFFECTS: &str = "event.ignore_silenced_status_effects";

const F32_ONE: u32 = 0x3f80_0000;
const REFRESH_MS: u64 = 500;

static REFRESHED: AtomicBool = AtomicBool::new(false);
static LAST_REFRESH: AtomicU64 = AtomicU64::new(0);
static GLOBAL_GAIN: AtomicU32 = AtomicU32::new(F32_ONE);
static ENABLE_ENDERPEARL_VARIETY: AtomicBool = AtomicBool::new(true);
static DISABLE_BLOCKS_ENTIRELY: AtomicBool = AtomicBool::new(false);
static IGNORE_EMPTY_INVENTORY_SLOTS: AtomicBool = AtomicBool::new(false);
static IGNORE_EMPTY_HOTBAR_SLOTS: AtomicBool = AtomicBool::new(false);
static ENABLE_ITEM_SOUND_COOLDOWN: AtomicBool = AtomicBool::new(true);
static ITEM_SOUND_COOLDOWN_MS: AtomicU64 = AtomicU64::new(50);
static ENABLE_DYNAMIC_ITEM_SOUNDS: AtomicBool = AtomicBool::new(true);
static IGNORE_SYSTEM_CHATS: AtomicBool = AtomicBool::new(false);
static ENABLE_CHAT_SOUND_COOLDOWN: AtomicBool = AtomicBool::new(false);
static CHAT_SOUND_COOLDOWN_MS: AtomicU64 = AtomicU64::new(500);
static IGNORE_SILENCED_STATUS_EFFECTS: AtomicBool = AtomicBool::new(true);

/// Clamp a configured gain/pitch to the official slider range `0.0..=2.0`.
/// NaN is treated as silence; game code checks `<= 0.0` and skips playback.
pub fn clampGain(value: f32) -> f32 {
    if value.is_nan() || value < 0.0 {
        0.0
    } else if value > 2.0 {
        2.0
    } else {
        value
    }
}

/// Clamp a non-negative f64 setting (seconds) and convert NaN to zero.
fn clampSeconds(value: f64) -> f64 {
    if value.is_nan() || value < 0.0 {
        0.0
    } else if value > 60.0 {
        60.0
    } else {
        value
    }
}

fn setGain(atom: &AtomicU32, value: f32) {
    atom.store(clampGain(value).to_bits(), Ordering::Relaxed);
}

fn gain(atom: &AtomicU32) -> f32 {
    f32::from_bits(atom.load(Ordering::Relaxed))
}

pub fn globalVolume() -> f32 {
    if REFRESHED.load(Ordering::Relaxed) {
        gain(&GLOBAL_GAIN)
    } else {
        1.0
    }
}

#[allow(dead_code)]
pub fn enderpearlVariety() -> bool {
    ENABLE_ENDERPEARL_VARIETY.load(Ordering::Relaxed)
}

pub fn blocksDisabled() -> bool {
    DISABLE_BLOCKS_ENTIRELY.load(Ordering::Relaxed)
}

pub fn ignoreEmptyInventorySlots() -> bool {
    IGNORE_EMPTY_INVENTORY_SLOTS.load(Ordering::Relaxed)
}

#[allow(dead_code)]
pub fn ignoreEmptyHotbarSlots() -> bool {
    IGNORE_EMPTY_HOTBAR_SLOTS.load(Ordering::Relaxed)
}

pub fn itemSoundCooldownEnabled() -> bool {
    ENABLE_ITEM_SOUND_COOLDOWN.load(Ordering::Relaxed)
}

pub fn itemSoundCooldownMs() -> u64 {
    ITEM_SOUND_COOLDOWN_MS.load(Ordering::Relaxed)
}

pub fn dynamicItemSoundsEnabled() -> bool {
    ENABLE_DYNAMIC_ITEM_SOUNDS.load(Ordering::Relaxed)
}

#[allow(dead_code)]
pub fn ignoreSystemChats() -> bool {
    IGNORE_SYSTEM_CHATS.load(Ordering::Relaxed)
}

pub fn chatSoundCooldownEnabled() -> bool {
    ENABLE_CHAT_SOUND_COOLDOWN.load(Ordering::Relaxed)
}

pub fn chatSoundCooldownMs() -> u64 {
    CHAT_SOUND_COOLDOWN_MS.load(Ordering::Relaxed)
}

#[allow(dead_code)]
pub fn ignoreSilencedStatusEffects() -> bool {
    IGNORE_SILENCED_STATUS_EFFECTS.load(Ordering::Relaxed)
}

// -----------------------------------------------------------------------------
// Per-sound settings
// -----------------------------------------------------------------------------

/// The 27 official configured sounds, in a stable order. The discriminant is
/// also the index into `SOUND_STATES`; `tests.rs` guards the two stay aligned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum SoundId {
    // UI (UISoundsConfig)
    HotbarScroll,
    HotbarPick,
    InventoryOpen,
    InventoryClose,
    InventoryScroll,
    Typing,
    ItemDrop,
    ItemCopy,
    ItemDelete,
    ItemDrag,
    ItemPick,
    // Chat (ChatSoundsConfig)
    ChatMessage,
    ChatMention,
    // World (WorldSoundsConfig)
    RepeaterUse,
    JukeboxUse,
    DaylightDetectorUse,
    FurnaceMinecartFuel,
    SwordSwoosh,
    FrostWalker,
    LeadSnapping,
    BowPull,
    PlantPotFill,
    CakeEat,
    // Events (EventSoundsConfig)
    PositiveStatusEffectGain,
    NegativeStatusEffectGain,
    PositiveStatusEffectLose,
    NegativeStatusEffectLose,
}

pub const SOUND_COUNT: usize = 27;

/// One official `ConfiguredSound` / `DynamicConfiguredSound` default.
#[derive(Clone, Copy)]
pub struct SoundSpec {
    pub id: SoundId,
    /// Host setting prefix, lower-case dot-separated, e.g. `world.sword_swoosh`.
    pub key: &'static str,
    /// Official field id, also the prefix of the resource-pack option lang keys.
    pub official_id: &'static str,
    pub event: &'static str,
    pub pitch: f32,
    pub volume: f32,
    /// `Some(default)` for `DynamicConfiguredSound`, `None` for `ConfiguredSound`.
    pub dynamic: Option<bool>,
}

/// Defaults transcribed from official Sounds 2.6.0 (MC 26.3) config classes.
pub static SOUND_SPECS: [SoundSpec; SOUND_COUNT] = [
    SoundSpec { id: SoundId::HotbarScroll, key: "ui.hotbar_scroll", official_id: "hotbarScroll", event: "sounds:ui.inventory.scroll", pitch: 1.8, volume: 0.2, dynamic: Some(true) },
    SoundSpec { id: SoundId::HotbarPick, key: "ui.hotbar_pick", official_id: "hotbarPick", event: "sounds:ui.inventory.scroll", pitch: 1.8, volume: 0.2, dynamic: Some(true) },
    SoundSpec { id: SoundId::InventoryOpen, key: "ui.inventory_open", official_id: "inventoryOpen", event: "minecraft:ui.toast.in", pitch: 2.0, volume: 0.5, dynamic: Some(true) },
    SoundSpec { id: SoundId::InventoryClose, key: "ui.inventory_close", official_id: "inventoryClose", event: "minecraft:ui.toast.out", pitch: 2.0, volume: 0.5, dynamic: Some(false) },
    SoundSpec { id: SoundId::InventoryScroll, key: "ui.inventory_scroll", official_id: "inventoryScroll", event: "sounds:ui.inventory.scroll", pitch: 1.8, volume: 0.2, dynamic: None },
    SoundSpec { id: SoundId::Typing, key: "ui.typing", official_id: "typing", event: "sounds:ui.inventory.scroll", pitch: 1.6, volume: 0.4, dynamic: None },
    SoundSpec { id: SoundId::ItemDrop, key: "ui.item_drop", official_id: "itemDrop", event: "sounds:ui.inventory.drop", pitch: 1.5, volume: 0.4, dynamic: Some(true) },
    SoundSpec { id: SoundId::ItemCopy, key: "ui.item_copy", official_id: "itemCopy", event: "sounds:ui.inventory.copy", pitch: 2.0, volume: 0.2, dynamic: Some(true) },
    SoundSpec { id: SoundId::ItemDelete, key: "ui.item_delete", official_id: "itemDelete", event: "sounds:ui.inventory.delete", pitch: 1.6, volume: 0.2, dynamic: Some(true) },
    SoundSpec { id: SoundId::ItemDrag, key: "ui.item_drag", official_id: "itemDrag", event: "sounds:ui.inventory.pick", pitch: 1.6, volume: 0.4, dynamic: Some(true) },
    SoundSpec { id: SoundId::ItemPick, key: "ui.item_pick", official_id: "itemPick", event: "sounds:ui.inventory.pick", pitch: 2.0, volume: 0.4, dynamic: Some(true) },
    SoundSpec { id: SoundId::ChatMessage, key: "chat.message", official_id: "message", event: "sounds:ui.inventory.scroll", pitch: 2.0, volume: 0.8, dynamic: None },
    SoundSpec { id: SoundId::ChatMention, key: "chat.mention", official_id: "mention", event: "sounds:ui.chat.ping", pitch: 1.8, volume: 0.9, dynamic: None },
    SoundSpec { id: SoundId::RepeaterUse, key: "world.repeater_use", official_id: "repeaterUse", event: "sounds:block.repeater.click_on", pitch: 0.95, volume: 0.3, dynamic: Some(true) },
    SoundSpec { id: SoundId::JukeboxUse, key: "world.jukebox_use", official_id: "jukeboxUse", event: "minecraft:block.note_block.basedrum", pitch: 0.8, volume: 0.75, dynamic: None },
    SoundSpec { id: SoundId::DaylightDetectorUse, key: "world.daylight_detector_use", official_id: "daylightDetectorUse", event: "sounds:block.daylight_detector.use", pitch: 0.8, volume: 0.45, dynamic: None },
    SoundSpec { id: SoundId::FurnaceMinecartFuel, key: "world.furnace_minecart_fuel", official_id: "furnaceMinecartFuel", event: "sounds:entity.furnace_minecart.use", pitch: 1.9, volume: 0.2, dynamic: None },
    SoundSpec { id: SoundId::SwordSwoosh, key: "world.sword_swoosh", official_id: "swordSwoosh", event: "sounds:item.sword.swoosh", pitch: 1.3, volume: 0.3, dynamic: None },
    SoundSpec { id: SoundId::FrostWalker, key: "world.frost_walker", official_id: "frostWalker", event: "minecraft:block.powder_snow.fall", pitch: 2.0, volume: 0.5, dynamic: None },
    SoundSpec { id: SoundId::LeadSnapping, key: "world.lead_snapping", official_id: "leadSnapping", event: "minecraft:item.lead.break", pitch: 1.0, volume: 0.5, dynamic: None },
    SoundSpec { id: SoundId::BowPull, key: "world.bow_pull", official_id: "bowPull", event: "minecraft:item.crossbow.loading_middle", pitch: 1.0, volume: 0.25, dynamic: None },
    SoundSpec { id: SoundId::PlantPotFill, key: "world.plant_pot_fill", official_id: "plantPotFill", event: "minecraft:block.grass.place", pitch: 1.1, volume: 0.4, dynamic: Some(true) },
    SoundSpec { id: SoundId::CakeEat, key: "world.cake_eat", official_id: "cakeEat", event: "minecraft:entity.generic.eat", pitch: 1.2, volume: 0.7, dynamic: None },
    SoundSpec { id: SoundId::PositiveStatusEffectGain, key: "event.positive_status_effect_gain", official_id: "positiveStatusEffectGain", event: "sounds:event.status_effect.gain_positive", pitch: 2.0, volume: 0.1, dynamic: None },
    SoundSpec { id: SoundId::NegativeStatusEffectGain, key: "event.negative_status_effect_gain", official_id: "negativeStatusEffectGain", event: "sounds:event.status_effect.gain_negative", pitch: 0.3, volume: 0.2, dynamic: None },
    SoundSpec { id: SoundId::PositiveStatusEffectLose, key: "event.positive_status_effect_lose", official_id: "positiveStatusEffectLose", event: "sounds:event.status_effect.lose", pitch: 0.5, volume: 0.1, dynamic: None },
    SoundSpec { id: SoundId::NegativeStatusEffectLose, key: "event.negative_status_effect_lose", official_id: "negativeStatusEffectLose", event: "sounds:event.status_effect.lose", pitch: 0.5, volume: 0.1, dynamic: None },
];

struct SoundState {
    enabled: AtomicBool,
    pitch: AtomicU32,
    volume: AtomicU32,
    dynamic: AtomicBool,
}

impl SoundState {
    const fn new() -> Self {
        Self {
            enabled: AtomicBool::new(true),
            pitch: AtomicU32::new(F32_ONE),
            volume: AtomicU32::new(F32_ONE),
            dynamic: AtomicBool::new(false),
        }
    }
}

static SOUND_STATES: [SoundState; SOUND_COUNT] = [const { SoundState::new() }; SOUND_COUNT];

pub fn specOf(id: SoundId) -> Option<&'static SoundSpec> {
    SOUND_SPECS.get(id as usize)
}

fn stateOf(id: SoundId) -> Option<&'static SoundState> {
    SOUND_STATES.get(id as usize)
}

pub fn soundEnabled(id: SoundId) -> bool {
    if !REFRESHED.load(Ordering::Relaxed) {
        return specOf(id).is_some();
    }
    stateOf(id)
        .map(|state| state.enabled.load(Ordering::Relaxed))
        .unwrap_or(false)
}

pub fn soundPitch(id: SoundId) -> f32 {
    if !REFRESHED.load(Ordering::Relaxed) {
        return specOf(id).map(|spec| spec.pitch).unwrap_or(1.0);
    }
    stateOf(id)
        .map(|state| gain(&state.pitch))
        .unwrap_or(1.0)
}

pub fn soundVolume(id: SoundId) -> f32 {
    if !REFRESHED.load(Ordering::Relaxed) {
        return specOf(id).map(|spec| spec.volume).unwrap_or(1.0);
    }
    stateOf(id)
        .map(|state| gain(&state.volume))
        .unwrap_or(1.0)
}

pub fn soundDynamic(id: SoundId) -> bool {
    let Some(spec) = specOf(id) else {
        return false;
    };
    let Some(fallback) = spec.dynamic else {
        return false;
    };
    if !REFRESHED.load(Ordering::Relaxed) {
        return fallback;
    }
    stateOf(id)
        .map(|state| state.dynamic.load(Ordering::Relaxed))
        .unwrap_or(fallback)
}

// -----------------------------------------------------------------------------
// Labels and registration
// -----------------------------------------------------------------------------

/// A short string assembled on the stack; no allocator is available in the mod.
struct Joined<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> Joined<N> {
    fn asStr(&self) -> &str {
        let bytes = match self.buf.get(..self.len) {
            Some(b) => b,
            None => &[],
        };
        // SAFETY: the inputs are ASCII translation keys / ids and only whole bytes are copied.
        unsafe { core::str::from_utf8_unchecked(bytes) }
    }
}

fn joined<const N: usize>(parts: &[&str]) -> Joined<N> {
    let mut out = Joined {
        buf: [0u8; N],
        len: 0,
    };
    for &part in parts {
        for &b in part.as_bytes() {
            if out.len < N {
                // SAFETY: `out.len < N` was just checked.
                unsafe { *out.buf.get_unchecked_mut(out.len) = b };
                out.len += 1;
            }
        }
    }
    out
}

const PITCH_LABEL: &str = "sounds.config.pitch.name";
const PITCH_TOOLTIP: &str = "sounds.config.pitch.description";
const VOLUME_LABEL: &str = "sounds.config.volume.name";
const VOLUME_TOOLTIP: &str = "sounds.config.volume.description";
const DYNAMIC_LABEL: &str = "sounds.config.dynamic.option";
const DYNAMIC_TOOLTIP: &str = "sounds.config.dynamic.option.description";

struct ToggleSetting {
    key: &'static str,
    label: &'static str,
    tooltip: &'static str,
    default: bool,
}

const TOGGLE_SETTINGS: &[ToggleSetting] = &[
    ToggleSetting { key: KEY_ENABLE_ENDERPEARL_VARIETY, label: "sounds.config.option.enableEnderpearlVariety", tooltip: "sounds.config.option.description.enableEnderpearlVariety", default: true },
    ToggleSetting { key: KEY_DISABLE_BLOCKS_ENTIRELY, label: "sounds.config.option.disableBlocksEntirely", tooltip: "sounds.config.option.description.disableBlocksEntirely", default: false },
    ToggleSetting { key: KEY_IGNORE_EMPTY_INVENTORY_SLOTS, label: "sounds.config.option.ignoreEmptyInventorySlots", tooltip: "sounds.config.option.description.ignoreEmptyInventorySlots", default: false },
    ToggleSetting { key: KEY_IGNORE_EMPTY_HOTBAR_SLOTS, label: "sounds.config.option.ignoreEmptyHotbarSlots", tooltip: "sounds.config.option.description.ignoreEmptyHotbarSlots", default: false },
    ToggleSetting { key: KEY_ENABLE_ITEM_SOUND_COOLDOWN, label: "sounds.config.option.enableItemSoundCooldown", tooltip: "sounds.config.option.description.enableItemSoundCooldown", default: true },
    ToggleSetting { key: KEY_ENABLE_DYNAMIC_ITEM_SOUNDS, label: "sounds.config.option.enableDynamicItemSounds", tooltip: "sounds.config.option.description.enableDynamicItemSounds", default: true },
    ToggleSetting { key: KEY_IGNORE_SYSTEM_CHATS, label: "sounds.config.option.ignoreSystemChats", tooltip: "sounds.config.option.description.ignoreSystemChats", default: false },
    ToggleSetting { key: KEY_ENABLE_CHAT_SOUND_COOLDOWN, label: "sounds.config.option.enableChatSoundCooldown", tooltip: "sounds.config.option.description.enableChatSoundCooldown", default: false },
    ToggleSetting { key: KEY_IGNORE_SILENCED_STATUS_EFFECTS, label: "sounds.config.option.ignoreSilencedStatusEffects", tooltip: "sounds.config.option.description.ignoreSilencedStatusEffects", default: true },
];

struct RangeSetting {
    key: &'static str,
    label: &'static str,
    tooltip: &'static str,
    default: f64,
    min: f64,
    max: f64,
    step: f64,
}

const RANGE_SETTINGS: &[RangeSetting] = &[
    RangeSetting { key: KEY_GLOBAL_VOLUME, label: "sounds.config.option.globalVolume", tooltip: "sounds.config.option.description.globalVolume", default: 1.0, min: 0.0, max: 1.0, step: 0.1 },
    RangeSetting { key: KEY_ITEM_SOUND_COOLDOWN, label: "sounds.config.option.itemSoundCooldown", tooltip: "sounds.config.option.description.itemSoundCooldown", default: 0.05, min: 0.0, max: 60.0, step: 0.05 },
    RangeSetting { key: KEY_CHAT_SOUND_COOLDOWN, label: "sounds.config.option.chatSoundCooldown", tooltip: "sounds.config.option.description.chatSoundCooldown", default: 0.5, min: 0.0, max: 60.0, step: 0.05 },
];

fn registerSound(spec: &SoundSpec) {
    let enabledKey = joined::<64>(&[spec.key, ".enabled"]);
    let label = joined::<96>(&["sounds.config.", spec.official_id, ".option"]);
    let tooltip = joined::<96>(&[label.asStr(), ".description"]);
    ffi::registerToggle(enabledKey.asStr(), label.asStr(), tooltip.asStr(), true);

    let pitchKey = joined::<64>(&[spec.key, ".pitch"]);
    ffi::registerRange(pitchKey.asStr(), PITCH_LABEL, PITCH_TOOLTIP, spec.pitch as f64, 0.0, 2.0, 0.1);

    let volumeKey = joined::<64>(&[spec.key, ".volume"]);
    ffi::registerRange(volumeKey.asStr(), VOLUME_LABEL, VOLUME_TOOLTIP, spec.volume as f64, 0.0, 2.0, 0.1);

    if let Some(dynamic) = spec.dynamic {
        let dynamicKey = joined::<64>(&[spec.key, ".dynamic"]);
        ffi::registerToggle(dynamicKey.asStr(), DYNAMIC_LABEL, DYNAMIC_TOOLTIP, dynamic);
    }
}

/// Registers all official-derived settings.
///
/// Must run from `sounds_register` (`client.register`). The actual baseline
/// bridge only enters `RegGuard` for registration (no `HostGuard`), so this
/// function may call the register/registry/attach host functions but must NOT
/// read settings or the clock. The first `client.tick.post` (or an immediate
/// `client.setting_changed`) fills the cache; until then getters return the
/// official defaults.
pub fn register() {
    for spec in &SOUND_SPECS {
        registerSound(spec);
    }
    for setting in TOGGLE_SETTINGS {
        ffi::registerToggle(setting.key, setting.label, setting.tooltip, setting.default);
    }
    for setting in RANGE_SETTINGS {
        ffi::registerRange(
            setting.key,
            setting.label,
            setting.tooltip,
            setting.default,
            setting.min,
            setting.max,
            setting.step,
        );
    }
}

/// Reads every host setting into the atomic cache, applying the official
/// defaults when the host has no value yet.
pub fn refresh() {
    let volume = ffi::settingF64(KEY_GLOBAL_VOLUME, 1.0) as f32;
    setGain(&GLOBAL_GAIN, volume);
    ENABLE_ENDERPEARL_VARIETY.store(ffi::settingBool(KEY_ENABLE_ENDERPEARL_VARIETY, true), Ordering::Relaxed);
    DISABLE_BLOCKS_ENTIRELY.store(ffi::settingBool(KEY_DISABLE_BLOCKS_ENTIRELY, false), Ordering::Relaxed);
    IGNORE_EMPTY_INVENTORY_SLOTS.store(ffi::settingBool(KEY_IGNORE_EMPTY_INVENTORY_SLOTS, false), Ordering::Relaxed);
    IGNORE_EMPTY_HOTBAR_SLOTS.store(ffi::settingBool(KEY_IGNORE_EMPTY_HOTBAR_SLOTS, false), Ordering::Relaxed);
    ENABLE_ITEM_SOUND_COOLDOWN.store(ffi::settingBool(KEY_ENABLE_ITEM_SOUND_COOLDOWN, true), Ordering::Relaxed);
    ITEM_SOUND_COOLDOWN_MS.store(millisFromSeconds(ffi::settingF64(KEY_ITEM_SOUND_COOLDOWN, 0.05)), Ordering::Relaxed);
    ENABLE_DYNAMIC_ITEM_SOUNDS.store(ffi::settingBool(KEY_ENABLE_DYNAMIC_ITEM_SOUNDS, true), Ordering::Relaxed);
    IGNORE_SYSTEM_CHATS.store(ffi::settingBool(KEY_IGNORE_SYSTEM_CHATS, false), Ordering::Relaxed);
    ENABLE_CHAT_SOUND_COOLDOWN.store(ffi::settingBool(KEY_ENABLE_CHAT_SOUND_COOLDOWN, false), Ordering::Relaxed);
    CHAT_SOUND_COOLDOWN_MS.store(millisFromSeconds(ffi::settingF64(KEY_CHAT_SOUND_COOLDOWN, 0.5)), Ordering::Relaxed);
    IGNORE_SILENCED_STATUS_EFFECTS.store(ffi::settingBool(KEY_IGNORE_SILENCED_STATUS_EFFECTS, true), Ordering::Relaxed);

    for spec in &SOUND_SPECS {
        let Some(state) = stateOf(spec.id) else { continue };
        let enabledKey = joined::<64>(&[spec.key, ".enabled"]);
        state.enabled.store(ffi::settingBool(enabledKey.asStr(), true), Ordering::Relaxed);
        let pitchKey = joined::<64>(&[spec.key, ".pitch"]);
        setGain(&state.pitch, ffi::settingF64(pitchKey.asStr(), spec.pitch as f64) as f32);
        let volumeKey = joined::<64>(&[spec.key, ".volume"]);
        setGain(&state.volume, ffi::settingF64(volumeKey.asStr(), spec.volume as f64) as f32);
        if let Some(dynamic) = spec.dynamic {
            let dynamicKey = joined::<64>(&[spec.key, ".dynamic"]);
            state.dynamic.store(ffi::settingBool(dynamicKey.asStr(), dynamic), Ordering::Relaxed);
        } else {
            state.dynamic.store(false, Ordering::Relaxed);
        }
    }

    LAST_REFRESH.store(ffi::millis(), Ordering::Relaxed);
    REFRESHED.store(true, Ordering::Relaxed);
}

fn millisFromSeconds(seconds: f64) -> u64 {
    let s = clampSeconds(seconds);
    (s * 1000.0) as u64
}

/// Refreshes the cache at most twice a second so direct setting changes still
/// reach hooks even if a host misses `setting_changed`.
pub fn refreshIfStale() {
    let now = ffi::millis();
    let last = LAST_REFRESH.load(Ordering::Relaxed);
    if !REFRESHED.load(Ordering::Relaxed) || now >= last.saturating_add(REFRESH_MS) {
        refresh();
    }
}

#[cfg(test)]
pub fn resetForTests() {
    REFRESHED.store(false, Ordering::Relaxed);
    LAST_REFRESH.store(0, Ordering::Relaxed);
    setGain(&GLOBAL_GAIN, 1.0);
}
