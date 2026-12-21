//! Relink-H template mod: `extra` — demonstrates cross-mod references and load order.
//!
//! `extra` requires `hello` (`[[require]]` in relink.mod.toml) and calls hello's exported
//! function `hello_on_tick` directly. At pack time `relink-h` resolves that undefined symbol
//! to the address of hello's code in the new `.relink` section and fixes up the REL32 call.
//! No header, no bindings, no runtime symbol lookup: it is an ordinary direct call.

#![no_std]

use core::sync::atomic::{AtomicU32, Ordering};

unsafe extern "C" {
    /// Export of mod `hello` (declared in templates/mod-hello/relink.mod.toml [[export]]).
    fn hello_on_tick() -> u32;
    /// Provided by the baseline.
    fn relink_site_log(ptr: *const u8, len: usize);
}

static TICKS: AtomicU32 = AtomicU32::new(0);
const MESSAGE: &[u8] = b"[mod-extra] client.tick.post hooked\n";

/// A static table of fat pointers `(ptr, len)`. The `ptr` half is stored as an absolute
/// address in the object → ADDR64 relocation → DIR64 base relocation in the new section.
/// `#[used]` keeps it in the object even though nothing reads it at runtime.
#[used]
static LOG_TABLE: [&[u8]; 1] = [MESSAGE];

/// Hook implementation for site `client.tick.post`.
#[unsafe(no_mangle)]
pub extern "C" fn extra_on_tick() -> u32 {
    let n = TICKS.fetch_add(1, Ordering::Relaxed);
    if n == 0 || n % 100 == 0 {
        unsafe { relink_site_log(MESSAGE.as_ptr(), MESSAGE.len()) };
    }
    // Cross-mod call resolved by the packer to hello's code in the same new section.
    let base = unsafe { hello_on_tick() };
    base + 1
}