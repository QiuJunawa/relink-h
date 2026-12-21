//! Synthetic baseline for Relink-H's cloud-host self-test.
//!
//! This is NOT Horizon. It is a tiny `no_std` PE32+ executable that uses the real
//! `relink-site` kit the same way the patched Horizon baseline will:
//!   * it declares two hook sites (`client.tick.pre`, `client.tick.post`, arbitrary ids),
//!   * its entry point calls both through the slots' `target` pointers,
//!   * it provides a `relink_site_log` sink (a no-op here; Horizon's baseline will print).
//!
//! Built on Linux with `rustc --target x86_64-pc-windows-msvc --emit=obj` and linked with
//! `rust-lld -flavor link` (see scripts/selftest.sh), so the whole COFF -> .hpatch -> moded
//! PE pipeline can be exercised without Windows or Horizon sources.

#![no_std]
#![no_main]

use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU32, Ordering};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

/// Log sink called by mods. The synthetic baseline has no console, so it just records the
/// last length; Horizon's baseline prints to its log instead.
#[unsafe(no_mangle)]
pub extern "C" fn relink_site_log(_ptr: *const u8, len: usize) {
    LAST_LOG_LEN.store(len as u32, Ordering::Relaxed);
}

static LAST_LOG_LEN: AtomicU32 = AtomicU32::new(0);

/// Result sink: makes both site return values observable to a debugger / memory dump.
#[used]
static RESULT_PRE: AtomicU32 = AtomicU32::new(0);
#[used]
static RESULT_POST: AtomicU32 = AtomicU32::new(0);

fn default_tick_pre() -> u32 {
    7
}

fn default_tick_post() -> u32 {
    9
}

relink_site::define_site! {
    /// Called before the client tick runs. Contract: `extern "C" fn() -> u32`.
    pub static CLIENT_TICK_PRE = "client.tick.pre", default_tick_pre;

    /// Called after the client tick runs. Contract: `extern "C" fn() -> u32`.
    pub static CLIENT_TICK_POST = "client.tick.post", default_tick_post;
}

#[unsafe(no_mangle)]
pub extern "C" fn mainCRTStartup() -> ! {
    relink_site::install();
    let mut round: u32 = 0;
    loop {
        // Safe wrapper: no `unsafe` needed in baseline code (which can keep forbid(unsafe_code)).
        let a = CLIENT_TICK_PRE.call0::<u32>();
        let b = CLIENT_TICK_POST.call0::<u32>();
        RESULT_PRE.store(a, Ordering::Relaxed);
        RESULT_POST.store(b, Ordering::Relaxed);
        round = round.wrapping_add(1);
        core::hint::black_box(round);
        // Leave the loop after a few rounds so the state is stable for inspection.
        if round == 4 {
            loop {
                core::hint::spin_loop();
            }
        }
    }
}