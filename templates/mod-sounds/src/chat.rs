//! Chat sounds (official `MentionSoundEffect` + `ChatSoundsConfig`).
//!
//! Defaults: chat cooldown is disabled; mention keywords are `["@<username>"]`
//! (case-insensitive regex in the Java mod, equivalent to an ASCII
//! case-insensitive substring for the default keyword). The official cooldown
//! timer is reset on every incoming message even while the cooldown switch is
//! off; this port keeps that behavior using the host millisecond clock.

use core::sync::atomic::{AtomicU64, Ordering};

use crate::audio;
use crate::config::{self, SoundId};
use crate::ffi;

/// Millisecond time of the previous chat message; `u64::MAX` = none yet.
static LAST_MESSAGE_MS: AtomicU64 = AtomicU64::new(u64::MAX);

/// ASCII case-insensitive substring test (`@name` is ASCII; non-ASCII text is
/// compared byte-for-byte).
fn containsIc(hay: &str, needle: &[u8]) -> bool {
    let h = hay.as_bytes();
    if needle.is_empty() {
        return true;
    }
    if needle.len() > h.len() {
        return false;
    }
    for w in h.windows(needle.len()) {
        let mut same = true;
        for (a, b) in w.iter().zip(needle.iter()) {
            if a.to_ascii_lowercase() != b.to_ascii_lowercase() {
                same = false;
                break;
            }
        }
        if same {
            return true;
        }
    }
    false
}

/// Whether the line contains `@<the player's name>`, the official default
/// mention keyword. The custom `mentionKeywords` list needs a list setting, so
/// only the compiled default is available in v0.
fn mentionsPlayer(plain: &str) -> bool {
    let mut nameBuf = [0u8; 64];
    let Some(name) = ffi::playerName(&mut nameBuf) else {
        return false;
    };
    if name.is_empty() || name.len() > 40 {
        return false;
    }
    let mut needle = [0u8; 64];
    needle[0] = b'@';
    let nb = name.as_bytes();
    for (i, &b) in nb.iter().enumerate() {
        // SAFETY: `name.len() <= 40` was checked above, so the index is < 64.
        unsafe { *needle.get_unchecked_mut(1 + i) = b };
    }
    let n = 1 + nb.len();
    let needle = match needle.get(..n) {
        Some(s) => s,
        None => return false,
    };
    containsIc(plain, needle)
}

/// A chat line is about to show.
///
/// Official order:
/// 1. if the cooldown is enabled and still running, return immediately (no
///    timer reset);
/// 2. otherwise reset the timer to `chatSoundCooldown * 20` ticks — even when
///    the cooldown switch is off, and even for system messages;
/// 3. work out mention match;
/// 4. optionally skip system/error messages (not distinguishable in v0);
/// 5. if mentioned, play mention (with its own enabled/volume/pitch); if not,
///    play message. A disabled mention does not fall back to the message sound.
///
/// `overlay` is the action-bar flag (`ChatComponent.addMessage` is not used
/// for overlay messages); overlay lines stay silent as in the current port.
pub fn received(overlay: bool, plain: &str) {
    if overlay {
        return;
    }

    let now = ffi::millis();
    let last = LAST_MESSAGE_MS.load(Ordering::Relaxed);
    if config::chatSoundCooldownEnabled()
        && last != u64::MAX
        && now < last.saturating_add(config::chatSoundCooldownMs())
    {
        return;
    }
    // Reset on every message, regardless of whether the cooldown is enabled.
    LAST_MESSAGE_MS.store(now, Ordering::Relaxed);

    let isMention = mentionsPlayer(plain);
    if isMention {
        // Official MentionSoundEffect: `.playSound(true)` (shown in subtitles).
        audio::playConfiguredWithSubtitle(SoundId::ChatMention, true);
    } else {
        // Official: plain `.playSound()` (subtitle suppressed).
        audio::playConfigured(SoundId::ChatMessage);
    }
}

#[cfg(test)]
pub fn resetForTests() {
    LAST_MESSAGE_MS.store(u64::MAX, Ordering::Relaxed);
}
