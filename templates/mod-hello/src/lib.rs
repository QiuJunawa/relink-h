//! Relink-H template mod: `hello`.
//!
//! Compiled by `relink-h build` into a COFF object and linked into the new `.relink` section
//! of the moded executable. No std, no external crates: the only link-time dependency is the
//! baseline's `relink_site_log` function (resolved through the baseline symbol map).

#![no_std]

use core::sync::atomic::{AtomicU32, Ordering};

unsafe extern "C" {
    /// Provided by the baseline (relink-site). Prints `ptr[..len]` to the game log.
    fn relink_site_log(ptr: *const u8, len: usize);
}

static TICKS: AtomicU32 = AtomicU32::new(0);
const MESSAGE: &[u8] = b"[mod-hello] client.tick.pre hooked\n";

/// Hook implementation for site `client.tick.pre`.
///
/// *Signature contract:* `unsafe extern "C" fn() -> u32` — must match what the baseline does
/// with the site's return value. Returning `42` replaces the default `7`.
#[unsafe(no_mangle)]
pub extern "C" fn hello_on_tick() -> u32 {
    let n = TICKS.fetch_add(1, Ordering::Relaxed);
    if n == 0 || n % 100 == 0 {
        // `MESSAGE.as_ptr()` yields an absolute address in .rdata → ADDR64 relocation +
        // DIR64 base relocation inside the new section (exercises both code paths).
        unsafe { relink_site_log(MESSAGE.as_ptr(), MESSAGE.len()) };
    }
    42
}