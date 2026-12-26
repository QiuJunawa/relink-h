//! Playing configured sounds and resolving the official dynamic definitions.
//!
//! A configured `SoundDef` is `soundEvent`, `pitch` and `volume` from the
//! official config classes. Every configured/dynamic playback is scaled by
//! `ModConfig.globalVolume` (as `ConfiguredSimpleSoundInstance` does in the
//! Java mod); the vanilla block SoundType path (`blocks::soundType`) and the
//! hit sound played from `blocks::playHitSound` bypass that multiplier, as
//! they do upstream.

use crate::blocks;
use crate::config::{self, SoundId};
use crate::data;
use crate::ffi;
use crate::util;

/// One concrete sound request.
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

    /// Applies the optional pitch/volume fields of a `SoundDefinition` over
    /// this base sound. Absent fields (`None`) keep the triggering config's
    /// pitch/volume instead of resetting them to 1.0.
    pub fn withOverrides(self, pitch: Option<f32>, volume: Option<f32>) -> Self {
        Self {
            event: self.event,
            pitch: pitch.unwrap_or(self.pitch),
            volume: volume.unwrap_or(self.volume),
        }
    }
}

/// Which `SoundType` field a `BlockItem` fallback reads (official
/// `DynamicSoundHelper.BlockSoundType`). Only the item event falls back to the
/// block group; pitch and volume stay those of the triggering config.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ItemContext {
    Place,
    Step,
    Fall,
    Hit,
}

/// The sound currently selected by the official per-sound settings.
pub fn configured(id: SoundId) -> SoundDef {
    let Some(spec) = config::specOf(id) else {
        return SoundDef::new("", 1.0, 0.0);
    };
    SoundDef::new(spec.event, config::soundPitch(id), config::soundVolume(id))
}

/// Plays `event` with raw pitch/volume, without `globalVolume`. Used for the
/// vanilla block group path and the mining hit sound.
///
/// `show_subtitle` is the official `ConfiguredSimpleSoundInstance.showSubtitle`
/// / `playSound(boolean)`: configured UI sounds suppress their subtitle unless
/// upstream plays them with `playSound(true)`, while the block hit sound goes
/// through the vanilla world-sound path with captions enabled.
///
/// Nothing plays when the mod is disabled, the event is empty, the volume is
/// zero/NaN, or the host does not accept the request.
pub fn playRaw(event: &str, pitch: f32, volume: f32, show_subtitle: bool) {
    if !ffi::enabled() || event.is_empty() {
        return;
    }
    let volume = config::clampGain(volume);
    let pitch = config::clampGain(pitch);
    if volume <= 0.0 {
        return;
    }
    // The bridge wraps this in `SoundPlay::ui(event).with_volume(volume).with_pitch(pitch)`
    // (plus `.with_subtitle(show_subtitle)`) and plays it through
    // `ClientHost::play_local_sound(&sound, 0)`.
    ffi::play(event, pitch, volume, show_subtitle);
}

/// Plays a configured/dynamic sound with an explicit subtitle flag, applying
/// the official global volume. `show_subtitle = false` is the default
/// `ConfiguredSound.playSound()` behaviour (subtitle suppressed).
pub fn playWithSubtitle(sound: SoundDef, show_subtitle: bool) {
    let volume = sound.volume * config::globalVolume();
    playRaw(sound.event, sound.pitch, volume, show_subtitle);
}

/// Plays `sound` for `id`, only when that configured sound is enabled.
/// Defaults to the plain `playSound()` behaviour (subtitle suppressed).
pub fn playCandidate(id: SoundId, sound: SoundDef) {
    playCandidateWithSubtitle(id, sound, false);
}

/// Plays `sound` for `id` with an explicit subtitle flag.
pub fn playCandidateWithSubtitle(id: SoundId, sound: SoundDef, show_subtitle: bool) {
    if config::soundEnabled(id) {
        playWithSubtitle(sound, show_subtitle);
    }
}

/// Plays the current configured event/pitch/volume of `id` (subtitle suppressed).
pub fn playConfigured(id: SoundId) {
    playCandidate(id, configured(id));
}

/// Plays the current configured event/pitch/volume of `id` with an explicit subtitle flag.
pub fn playConfiguredWithSubtitle(id: SoundId, show_subtitle: bool) {
    playCandidateWithSubtitle(id, configured(id), show_subtitle);
}

/// Resolves an item-triggered dynamic sound (official
/// `DynamicConfiguredSound.playDynamicSound` + `ItemStackSoundContext`).
///
/// Order of operations:
/// 1. per-sound `enableDynamicSounds` and the global `enableDynamicItemSounds`;
/// 2. explicit item id definitions, last definition wins;
/// 3. tag definitions, expanded at generation time (`expanded_items`);
/// 4. `BlockItem` fallback to a block group's context event, when the item id
///    is one of the blocks covered by `data::BLOCK_GROUPS`;
/// 5. otherwise the triggering config's original event/pitch/volume.
///
/// The official tag branch forgets to apply the definition's sound event on
/// the first hit (only pitch/volume and the cache are updated). This port
/// applies the intended event immediately; see `HANDOFF_REPORT.md`.
pub fn resolveItem(
    id: SoundId,
    base: SoundDef,
    item: Option<&str>,
    context: ItemContext,
) -> SoundDef {
    if !config::soundDynamic(id) || !config::dynamicItemSoundsEnabled() {
        return base;
    }
    let Some(item) = item else {
        return base;
    };
    if item.is_empty() {
        return base;
    }

    // Explicit item definitions are a map in the official mod; later entries
    // overwrite earlier ones, and explicit keys always win over item tags.
    let mut explicit: Option<&'static data::ItemSound> = None;
    for entry in data::ITEM_SOUNDS {
        if util::contains(entry.items, item) {
            explicit = Some(entry);
        }
    }
    if let Some(entry) = explicit {
        return base.withOverrides(entry.pitch, entry.volume).withEvent(entry.event);
    }

    let mut tagged: Option<&'static data::ItemSound> = None;
    for entry in data::ITEM_SOUNDS {
        if util::contains(entry.expanded_items, item) {
            // No two current definitions share a tag; if that changes, a
            // definition's tag membership is what matters, not file order.
            tagged = Some(entry);
        }
    }
    if let Some(entry) = tagged {
        return base.withOverrides(entry.pitch, entry.volume).withEvent(entry.event);
    }

    // Only BlockItems can reach this branch upstream: the block's own
    // SoundType first (vanilla fallback), then the mod's custom block groups
    // replace it; explicit item definitions above already won over both.
    if !config::blocksDisabled()
        && let Some(event) = blocks::eventForItem(item, context)
    {
        return base.withEvent(event);
    }
    if let Some(event) = blocks::vanillaEventForItem(item, context) {
        return base.withEvent(event);
    }

    base
}

impl SoundDef {
    fn withEvent(self, event: &'static str) -> Self {
        Self { event, ..self }
    }
}

/// Resolves a menu id through `data::SCREEN_SOUNDS` (first matching definition
/// wins, as in `ScreenHandlerSoundContext`). Optional pitch/volume override the
/// triggering inventoryOpen/Close config. Menu tags are accepted by the data
/// model but cannot be matched without a host menu-tag query (none currently
/// exist in the official data).
pub fn resolveScreen(menu: &str, base: SoundDef) -> SoundDef {
    for entry in data::SCREEN_SOUNDS {
        if util::contains(entry.menus, menu) {
            return base.withOverrides(entry.pitch, entry.volume).withEvent(entry.event);
        }
    }
    base
}
