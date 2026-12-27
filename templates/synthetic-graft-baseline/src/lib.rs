//! Synthetic baseline for the Graft API layer end-to-end self-test (NOT Horizon).
//!
//! Same two slots as `templates/synthetic-baseline`, plus:
//! - minimal CRT symbols (`memcpy`, `memset`, `_fltused`) needed by no_std COFF objects;
//! - all `graft_*` host functions linked from `graft-mock-host`'s object so
//!   `relink-h build --api-lib-dir ... --mod templates/graft-demo` resolves them from the map.

#![no_std]
#![no_main]

use core::ffi::c_void;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU32, Ordering};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[unsafe(no_mangle)]
pub static _fltused: u32 = 0;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcpy(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void {
    let d = dst as *mut u8;
    let s = src as *const u8;
    let mut i = 0;
    while i < n {
        unsafe {
            core::ptr::write_volatile(d.add(i), core::ptr::read_volatile(s.add(i)));
        }
        i += 1;
    }
    dst
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memset(dst: *mut c_void, v: i32, n: usize) -> *mut c_void {
    let d = dst as *mut u8;
    let mut i = 0;
    while i < n {
        unsafe { core::ptr::write_volatile(d.add(i), v as u8) };
        i += 1;
    }
    dst
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcmp(a: *const c_void, b: *const c_void, n: usize) -> i32 {
    let ap = a as *const u8;
    let bp = b as *const u8;
    let mut i = 0;
    while i < n {
        let (x, y) = unsafe {
            (core::ptr::read_volatile(ap.add(i)), core::ptr::read_volatile(bp.add(i)))
        };
        if x != y {
            return x as i32 - y as i32;
        }
        i += 1;
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_site_log(_ptr: *const u8, len: usize) {
    LAST_LOG_LEN.store(len as u32, Ordering::Relaxed);
}

static LAST_LOG_LEN: AtomicU32 = AtomicU32::new(0);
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
    pub static CLIENT_TICK_PRE = "client.tick.pre", default_tick_pre;
    pub static CLIENT_TICK_POST = "client.tick.post", default_tick_post;
}

unsafe extern "C" {
    fn graft_mock_host_install();
}

#[unsafe(no_mangle)]
pub extern "C" fn mainCRTStartup() -> ! {
    relink_site::install();
    unsafe { graft_mock_host_install() };
    let mut round: u32 = 0;
    loop {
        let a = CLIENT_TICK_PRE.call0::<u32>();
        let b = CLIENT_TICK_POST.call0::<u32>();
        RESULT_PRE.store(a, Ordering::Relaxed);
        RESULT_POST.store(b, Ordering::Relaxed);
        round = round.wrapping_add(1);
        core::hint::black_box(round);
        if round == 4 {
            loop {
                core::hint::spin_loop();
            }
        }
    }
}
