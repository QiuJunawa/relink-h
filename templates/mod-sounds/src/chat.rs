//! Chat sounds: a line arriving, and a line that names the player (port of `chat.rs`).

use core::sync::atomic::{AtomicU64, Ordering};

use crate::{audio, config, ffi};

/// The original's default chat cooldown, in milliseconds.
const CHAT_COOLDOWN_MS: u64 = 500;
static LAST_CHAT_SOUND: AtomicU64 = AtomicU64::new(0);

fn allowed() -> bool {
    let now = ffi::millis();
    let last = LAST_CHAT_SOUND.load(Ordering::Relaxed);
    if now < last.saturating_add(CHAT_COOLDOWN_MS) {
        return false;
    }
    LAST_CHAT_SOUND.store(now, Ordering::Relaxed);
    true
}

/// ASCII case-insensitive substring test (`@name` is ASCII; non-ASCII text is compared as-is).
fn contains_ic(hay: &str, needle: &[u8]) -> bool {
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

/// Whether the line contains `@<the player's name>`, the original's default keyword.
fn mentions_player(plain: &str) -> bool {
    let mut name_buf = [0u8; 64];
    let Some(name) = ffi::player_name(&mut name_buf) else {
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
    contains_ic(plain, needle)
}

/// A chat line is about to show. Mention first: the original plays the mention sound instead of
/// the message sound, not both.
pub fn received(overlay: bool, plain: &str) {
    if overlay || !config::chat() {
        return;
    }
    if config::mention() && mentions_player(plain) {
        audio::play(audio::CHAT_MENTION, config::chat_gain());
        return;
    }
    if allowed() {
        audio::play(audio::CHAT_MESSAGE, config::chat_gain());
    }
}