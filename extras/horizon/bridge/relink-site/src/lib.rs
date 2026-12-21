//! Relink-H baseline kit: site slots that live inside the Horizon baseline executable.
//!
//! A *site* is a place in game code where a mod may hook in. The baseline declares it with
//! [`define_site!`], which creates a `static RelinkSlot` record whose layout is part of the
//! Relink-H patch format:
//!
//! ```text
//! off  size  field
//!   0     8  magic = b"RLHSLOT1"
//!   8    32  site_id (ASCII, NUL padded)
//!  40     4  kind (1 = call slot: `target` is an `extern "C"` function pointer)
//!  44     4  abi_version (1)
//!  48     8  target          — function pointer; the patcher rewrites this one field
//!  56     8  default_target  — the original implementation (never modified)
//!  64     8  flags (reserved, 0)
//! ```
//!
//! Pointers are stored as `AtomicPtr<()>` (same 8-byte layout as a plain pointer) because a
//! `static` initializer cannot cast a function pointer to an integer in const eval; a raw
//! pointer field would also not be `Sync`. Callers convert to the right `extern "C"` fn type
//! through [`RelinkSlot::get`].
//!
//! The patcher finds slots by scanning the baseline for `RLHSLOT1`; it never needs a symbol
//! name for the slot. Baseline code calls a site like this:
//!
//! ```ignore
//! let f: unsafe extern "C" fn() -> u32 = unsafe { CLIENT_TICK_PRE.get() };
//! let result = f();
//! ```
//!
//! After a mod is applied, `target` points at the mod's `extern "C"` function in the appended
//! `.relink` section. Without mods it points at `default_target`.

#![cfg_attr(not(feature = "std"), no_std)]

use core::sync::atomic::{AtomicPtr, Ordering};

/// Magic at the start of every slot record. The patcher scans for it.
pub const SLOT_MAGIC: [u8; 8] = *b"RLHSLOT1";
/// Slot record layout version.
pub const SLOT_ABI_VERSION: u32 = 1;
/// `kind` for a call slot: `target` is a function pointer with `extern "C"` ABI.
pub const SLOT_KIND_CALL: u32 = 1;
/// Maximum site id length in bytes (one byte is kept for the NUL terminator).
pub const SITE_ID_MAX: usize = 31;
/// Size of a slot record in bytes. Must match `RelinkSlot`'s layout.
pub const SLOT_SIZE: usize = 72;

/// A hook site record. `#[repr(C)]` layout is the wire format (see crate docs).
#[repr(C)]
pub struct RelinkSlot {
    pub magic: [u8; 8],
    pub site_id: [u8; 32],
    pub kind: u32,
    pub abi_version: u32,
    pub target: AtomicPtr<()>,
    pub default_target: AtomicPtr<()>,
    pub flags: u64,
}

impl RelinkSlot {
    /// Creates a slot. `default_target` is the address of the original implementation or of a
    /// no-op with the same `extern "C"` signature: `default_fn as *mut ()`.
    pub const fn new(id: &str, default_target: *mut ()) -> Self {
        let mut site_id = [0u8; 32];
        let bytes = id.as_bytes();
        let mut i = 0;
        while i < bytes.len() && i < SITE_ID_MAX {
            site_id[i] = bytes[i];
            i += 1;
        }
        Self {
            magic: SLOT_MAGIC,
            site_id,
            kind: SLOT_KIND_CALL,
            abi_version: SLOT_ABI_VERSION,
            target: AtomicPtr::new(default_target),
            default_target: AtomicPtr::new(default_target),
            flags: 0,
        }
    }

    /// The site id as a string slice (up to the first NUL).
    pub fn id(&self) -> &str {
        let mut len = 0;
        while len < 32 && self.site_id[len] != 0 {
            len += 1;
        }
        // Site ids are ASCII by construction; on corruption fall back to an empty string.
        core::str::from_utf8(&self.site_id[..len]).unwrap_or("")
    }

    /// Current target pointer as an integer address (diagnostics only).
    #[inline]
    pub fn current(&self) -> usize {
        self.target.load(Ordering::Acquire) as usize
    }

    /// Reads `target` as a function pointer of type `F`.
    ///
    /// # Safety
    /// `F` must be a function pointer type (`size_of::<F>() == size_of::<usize>()`) with an
    /// `extern "C"` signature matching the function that is stored in the slot.
    #[inline]
    pub unsafe fn get<F: Copy>(&self) -> F {
        let p = self.target.load(Ordering::Acquire);
        debug_assert_eq!(core::mem::size_of::<F>(), core::mem::size_of::<usize>());
        unsafe { core::mem::transmute_copy::<*mut (), F>(&p) }
    }

    /// True while no mod replaced the default target.
    #[inline]
    pub fn is_default(&self) -> bool {
        self.target.load(Ordering::Acquire) == self.default_target.load(Ordering::Acquire)
    }

    /// Calls the current target as `extern "C" fn() -> R` without writing `unsafe` in the
    /// baseline crate (which may be `#![forbid(unsafe_code)]`). The site's documented contract
    /// must match the signature; a mismatched contract is the site author's responsibility,
    /// the same way the default function's signature is.
    #[inline]
    pub fn call0<R>(&self) -> R {
        let f: unsafe extern "C" fn() -> R = unsafe { self.get() };
        unsafe { f() }
    }
}

// The slot layout is the patch wire format; fail compilation if it ever drifts.
const _: () = assert!(core::mem::size_of::<RelinkSlot>() == SLOT_SIZE);
const _: () = assert!(core::mem::align_of::<RelinkSlot>() == 8);
const _: () = assert!(core::mem::offset_of!(RelinkSlot, target) == 48);
const _: () = assert!(core::mem::offset_of!(RelinkSlot, default_target) == 56);
const _: () = assert!(core::mem::offset_of!(RelinkSlot, flags) == 64);

/// Declares hook sites: static [`RelinkSlot`] records.
///
/// ```ignore
/// fn default_tick() -> bool { false }
/// relink_site::define_site! {
///     /// Called at the start of every client tick.
///     pub static CLIENT_TICK_PRE = "client.tick.pre", default_tick;
/// }
/// ```
///
/// Each site takes its id (string literal, max 31 bytes) and a default function.
#[macro_export]
macro_rules! define_site {
    ($(
        $(#[$meta:meta])*
        $vis:vis static $name:ident = $id:literal, $default:expr;
    )*) => {
        $(
            $(#[$meta])*
            #[used]
            $vis static $name: $crate::RelinkSlot =
                $crate::RelinkSlot::new($id, $default as *mut ());
        )*
    };
}

/// Writes the pinned slot layout back (used by tests and generated docs).
pub const fn slot_layout() -> [(u32, u32, &'static str); 8] {
    [
        (0, 8, "magic"),
        (8, 32, "site_id"),
        (40, 4, "kind"),
        (44, 4, "abi_version"),
        (48, 8, "target"),
        (56, 8, "default_target"),
        (64, 8, "flags"),
        (72, 0, "end"),
    ]
}

/// Writes a message to the baseline log (stderr with the `std` feature; a no-op otherwise).
///
/// Mod code calls this by its C name:
/// ```ignore
/// unsafe extern "C" { fn relink_site_log(ptr: *const u8, len: usize); }
/// ```
#[cfg(feature = "std")]
#[unsafe(no_mangle)]
pub extern "C" fn relink_site_log(ptr: *const u8, len: usize) {
    use std::io::Write;
    if ptr.is_null() || len == 0 {
        return;
    }
    // Safety: the caller passes a valid pointer/length pair.
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
    let stderr = std::io::stderr();
    let mut lock = stderr.lock();
    let _ = lock.write_all(bytes);
    let _ = lock.flush();
}

/// No-std fallback: swallows the message. Used only by synthetic, no_std test baselines.
#[cfg(not(feature = "std"))]
#[unsafe(no_mangle)]
pub extern "C" fn relink_site_log(_ptr: *const u8, _len: usize) {}

/// Keeps [`relink_site_log`] in the final link even if nothing in Rust code names it.
///
/// Baselines should call `relink_site::install();` once during early startup.
pub fn install() {
    let _f: unsafe extern "C" fn(*const u8, usize) = relink_site_log;
    core::hint::black_box(_f as usize);
}