//! Bundled Graft Java compatibility runtime (generated into each java2rs-llm mod).
//! Adapted from crates/graft-api/src/java_compat.rs so a translated mod object is
//! self-contained for JVal runtime state and only calls documented graft_* host symbols.
//! JavaScript -> Rust compatibility runtime for java2rs generated modules.
//!
//! Generated Rust keeps Java's dynamic value model behind a small `no_std`,
//! allocation-free `JVal`.  The translator lowers every Java expression to a
//! deterministic runtime call (`jInt`, `jCall`, `jGet`, ...), so classes with
//! unknown Minecraft/Fabric internals still compile and can be bound to the
//! host later.  Common Fabric operations (chat, HUD/F3 lines, key bindings,
//! client/server tick callbacks, identifiers) are bridged to the real
//! `graft-api` facade.
//!
//! All public names intentionally follow Graft's PascalCase/camelCase facade
//! convention.  Internals stay private.
#![allow(non_snake_case, dead_code, unused_variables, unused_mut, unused_imports, unused_assignments, non_upper_case_globals, unsafe_op_in_unsafe_fn, suspicious_runtime_symbol_definitions)]

use core::ffi::c_void;
use core::ptr::null_mut;

use graft::player::PlayerExt;
use graft::{chat, debug, event, input, EventCallback, EventPayload, GraftStatus, Ident};

#[inline(always)]
unsafe fn copyBytes(dst: *mut u8, src: *const u8, n: usize) {
    let mut i = 0usize;
    while i < n {
        core::ptr::write(dst.add(i), core::ptr::read(src.add(i)));
        i += 1;
    }
}

// Self-contained MSVC/CRT intrinsics: relink-h single-object mods are packed into a
// new PE section without linking a C runtime, so define the tiny helpers rustc emits.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcpy(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void {
    unsafe { copyBytes(dst as *mut u8, src as *const u8, n); }
    dst
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memmove(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void {
    unsafe {
        let d = dst as *mut u8;
        let s = src as *const u8;
        if (d as usize) <= (s as usize) || (d as usize) >= (s as usize) + n {
            copyBytes(d, s, n);
        } else {
            let mut i = n;
            while i > 0 {
                i -= 1;
                core::ptr::write(d.add(i), core::ptr::read(s.add(i)));
            }
        }
    }
    dst
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memset(dst: *mut c_void, c: i32, n: usize) -> *mut c_void {
    let d = dst as *mut u8;
    let mut i = 0usize;
    while i < n {
        unsafe { core::ptr::write(d.add(i), c as u8); }
        i += 1;
    }
    dst
}

#[unsafe(no_mangle)]
pub static _fltused: i32 = 0x9875;

pub const TAG_NULL: u32 = 0;
pub const TAG_BOOL: u32 = 1;
pub const TAG_INT: u32 = 2;
pub const TAG_LONG: u32 = 3;
pub const TAG_FLOAT: u32 = 4;
pub const TAG_DOUBLE: u32 = 5;
pub const TAG_CHAR: u32 = 6;
pub const TAG_STR: u32 = 7;
pub const TAG_OBJ: u32 = 8;
pub const TAG_ARRAY: u32 = 9;
pub const TAG_CLASS: u32 = 10;
pub const TAG_LAMBDA: u32 = 11;
pub const TAG_METHOD_REF: u32 = 12;
pub const TAG_IDENT: u32 = 13;

/// A dynamic Java value.  `Copy`, 24 bytes, stable layout for generated modules.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct JVal {
    pub tag: u32,
    pub flags: u32,
    pub a: u64,
    pub b: u64,
}

impl JVal {
    pub const NULL: Self = Self { tag: TAG_NULL, flags: 0, a: 0, b: 0 };

    pub const fn tagName(self) -> &'static str {
        match self.tag {
            TAG_NULL => "null",
            TAG_BOOL => "bool",
            TAG_INT => "int",
            TAG_LONG => "long",
            TAG_FLOAT => "float",
            TAG_DOUBLE => "double",
            TAG_CHAR => "char",
            TAG_STR => "string",
            TAG_OBJ => "object",
            TAG_ARRAY => "array",
            TAG_CLASS => "class",
            TAG_LAMBDA => "lambda",
            TAG_METHOD_REF => "method_ref",
            TAG_IDENT => "ident",
            _ => "unknown",
        }
    }
}

#[inline]
pub const fn jNull() -> JVal {
    JVal::NULL
}

#[inline]
pub const fn jBool(v: bool) -> JVal {
    JVal { tag: TAG_BOOL, flags: 0, a: v as u64, b: 0 }
}

#[inline]
pub const fn jInt(v: i32) -> JVal {
    JVal { tag: TAG_INT, flags: 0, a: (v as i64) as u64, b: 0 }
}

#[inline]
pub const fn jLong(v: i64) -> JVal {
    JVal { tag: TAG_LONG, flags: 0, a: v as u64, b: 0 }
}

#[inline]
pub const fn jFloat(v: f32) -> JVal {
    JVal { tag: TAG_FLOAT, flags: 0, a: v.to_bits() as u64, b: 0 }
}

#[inline]
pub const fn jDouble(v: f64) -> JVal {
    JVal { tag: TAG_DOUBLE, flags: 0, a: v.to_bits(), b: 0 }
}

#[inline]
pub const fn jChar(v: u32) -> JVal {
    JVal { tag: TAG_CHAR, flags: 0, a: v as u64, b: 0 }
}

#[inline]
pub fn jStr(v: &'static str) -> JVal {
    JVal { tag: TAG_STR, flags: 0, a: v.as_ptr() as u64, b: v.len() as u64 }
}

#[inline]
pub fn jClass(v: &'static str) -> JVal {
    JVal { tag: TAG_CLASS, flags: 0, a: v.as_ptr() as u64, b: v.len() as u64 }
}

#[inline]
pub fn jStringPtr(p: *const u8, len: usize) -> JVal {
    JVal { tag: TAG_STR, flags: 0, a: p as u64, b: len as u64 }
}

#[inline]
pub fn jStrBytes(v: &'static [u8]) -> JVal {
    JVal { tag: TAG_STR, flags: 0, a: v.as_ptr() as u64, b: v.len() as u64 }
}

/// Shortest textual form for `JVal` strings; numeric values are formatted into
/// a static scratch pool.
pub fn jText(v: JVal) -> &'static str {
    match v.tag {
        TAG_STR => unsafe {
            let p = v.a as usize as *const u8;
            core::str::from_utf8_unchecked(core::slice::from_raw_parts(p, v.b as usize))
        },
        TAG_NULL => "null",
        TAG_BOOL => if v.a != 0 { "true" } else { "false" },
        TAG_CLASS => unsafe {
            let p = v.a as usize as *const u8;
            core::str::from_utf8_unchecked(core::slice::from_raw_parts(p, v.b as usize))
        },
        TAG_IDENT => unsafe {
            let p = core::ptr::addr_of!(IDENT_TEXTS) as *const &'static str;
            core::ptr::read(p.add(v.a as usize))
        },
        TAG_OBJ => {
            let c = classOf(v);
            if c == "java.lang.StringBuilder" || c == "java.lang.StringBuffer" {
                return jText(jGet(v, "value"));
            }
            if c == "java.lang.String" {
                return jText(jGet(v, "value"));
            }
            formatScratch(v)
        }
        _ => formatScratch(v),
    }
}

fn formatScratch(v: JVal) -> &'static str {
    let mut buf = [0u8; 48];
    let bp = buf.as_mut_ptr();
    let mut len = 0usize;
    match v.tag {
        TAG_INT | TAG_CHAR => {
            let n = if v.tag == TAG_CHAR { v.a as i64 } else { (v.a as i64) as i32 as i64 };
            len = writeI64(&mut buf, n);
        }
        TAG_LONG => len = writeI64(&mut buf, v.a as i64),
        TAG_FLOAT => len = writeFloat(&mut buf, f32::from_bits(v.a as u32) as f64),
        TAG_DOUBLE => len = writeFloat(&mut buf, f64::from_bits(v.a)),
        _ => {
            let s = b"<obj>";
            unsafe { copyBytes(bp, s.as_ptr(), s.len()); }
            len = s.len();
        }
    }
    unsafe { storeScratch(core::slice::from_raw_parts(bp, len)) }
}

fn writeI64(buf: &mut [u8; 48], n: i64) -> usize {
    let mut tmp = [0u8; 24];
    let tp = tmp.as_mut_ptr();
    let bp = buf.as_mut_ptr();
    let neg = n < 0;
    let mut x: u64 = if neg { (n as i128).unsigned_abs() as u64 } else { n as u64 };
    let mut i = 0usize;
    if x == 0 {
        unsafe { core::ptr::write(tp, b'0'); }
        i = 1;
    } else {
        while x > 0 && i < 24 {
            unsafe { core::ptr::write(tp.add(i), b'0' + (x % 10) as u8); }
            x /= 10;
            i += 1;
        }
    }
    let mut out = 0usize;
    if neg {
        unsafe { core::ptr::write(bp.add(out), b'-'); }
        out += 1;
    }
    while i > 0 && out < 48 {
        i -= 1;
        let b = unsafe { core::ptr::read(tp.add(i)) };
        unsafe { core::ptr::write(bp.add(out), b); }
        out += 1;
    }
    out
}

fn writeFloat(buf: &mut [u8; 48], n: f64) -> usize {
    let bp = buf.as_mut_ptr();
    if n.is_nan() {
        unsafe { copyBytes(bp, b"NaN".as_ptr(), 3); }
        return 3;
    }
    if n.is_infinite() {
        let s: &[u8] = if n < 0.0 { b"-inf" } else { b"inf" };
        unsafe { copyBytes(bp, s.as_ptr(), s.len()); }
        return s.len();
    }
    let whole = n as i64;
    let mut len = writeI64(buf, whole);
    let frac = (n - whole as f64).abs();
    if frac > 1e-9 {
        let mut tmp = [0u8; 10];
        let tp = tmp.as_mut_ptr();
        let f = ((frac * 1_000_000_000.0) as u64).min(999_999_999);
        let mut i = 0usize;
        let mut x = f;
        while x > 0 && i < 9 {
            unsafe { core::ptr::write(tp.add(i), b'0' + (x % 10) as u8); }
            x /= 10;
            i += 1;
        }
        while i > 0 && unsafe { core::ptr::read(tp.add(i - 1)) } == b'0' {
            i -= 1;
        }
        if i > 0 {
            if len < 48 { unsafe { core::ptr::write(bp.add(len), b'.'); } len += 1; }
            let mut k = i;
            while k > 0 && len < 48 {
                k -= 1;
                let b = unsafe { core::ptr::read(tp.add(k)) };
                unsafe { core::ptr::write(bp.add(len), b); }
                len += 1;
            }
        }
    } else if len == 0 {
        unsafe { core::ptr::write(bp, b'0'); }
        len = 1;
    }
    len
}

const SCRATCH_LEN: usize = 2 * 1024 * 1024;
static mut SCRATCH: [u8; SCRATCH_LEN] = [0; SCRATCH_LEN];
static mut SCRATCH_POS: usize = 0;

/// Allocate `n` bytes from the bump arena.  The runtime has no heap/allocator,
/// so strings live until the arena is exhausted.  Never wrapping around avoids
/// silently corrupting strings already stored in fields/maps/collections; on
/// exhaustion callers get a null pointer and degrade to an empty string.
unsafe fn scratchAlloc(n: usize) -> *mut u8 {
    let start = unsafe { SCRATCH_POS };
    if n == 0 || start.checked_add(n).map(|e| e > SCRATCH_LEN).unwrap_or(true) {
        return core::ptr::null_mut();
    }
    unsafe {
        SCRATCH_POS = start + n;
        (core::ptr::addr_of_mut!(SCRATCH) as *mut u8).add(start)
    }
}

unsafe fn storeScratch(bytes: &[u8]) -> &'static str {
    let n = bytes.len();
    if n == 0 {
        return "";
    }
    let dst = unsafe { scratchAlloc(n) };
    if dst.is_null() {
        return "";
    }
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, n);
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(dst, n))
    }
}

// ---------------------------------------------------------------------------
// Numeric conversions and operators
// ---------------------------------------------------------------------------

pub fn jDoubleValue(v: JVal) -> f64 {
    match v.tag {
        TAG_BOOL => if v.a != 0 { 1.0 } else { 0.0 },
        TAG_INT | TAG_LONG | TAG_CHAR => v.a as i64 as f64,
        TAG_FLOAT => f32::from_bits(v.a as u32) as f64,
        TAG_DOUBLE => f64::from_bits(v.a),
        _ => 0.0,
    }
}

pub fn jIntValue(v: JVal) -> i64 {
    match v.tag {
        TAG_BOOL | TAG_INT | TAG_LONG | TAG_CHAR => v.a as i64,
        TAG_FLOAT => f32::from_bits(v.a as u32) as i64,
        TAG_DOUBLE => f64::from_bits(v.a) as i64,
        _ => 0,
    }
}

fn isFloat(v: JVal) -> bool {
    v.tag == TAG_FLOAT || v.tag == TAG_DOUBLE
}

fn isLong(v: JVal) -> bool {
    v.tag == TAG_LONG
}

pub fn jTruthy(v: JVal) -> bool {
    match v.tag {
        TAG_NULL => false,
        TAG_BOOL => v.a != 0,
        TAG_INT | TAG_LONG | TAG_CHAR => v.a as i64 != 0,
        TAG_FLOAT => f32::from_bits(v.a as u32) != 0.0,
        TAG_DOUBLE => f64::from_bits(v.a) != 0.0,
        TAG_STR => v.b != 0,
        _ => true,
    }
}

pub fn jNot(v: JVal) -> JVal {
    jBool(!jTruthy(v))
}

pub fn jAsInt(v: JVal) -> JVal {
    match v.tag {
        TAG_INT => v,
        TAG_BOOL => jInt(v.a as i32),
        TAG_CHAR | TAG_LONG => jInt(jIntValue(v) as i32),
        TAG_FLOAT => jInt(f32::from_bits(v.a as u32) as i32),
        TAG_DOUBLE => jInt(f64::from_bits(v.a) as i32),
        TAG_STR => jInt(parseI64(jText(v)) as i32),
        _ => jInt(0),
    }
}

pub fn jAsLong(v: JVal) -> JVal {
    match v.tag {
        TAG_LONG => v,
        TAG_FLOAT => jLong(f32::from_bits(v.a as u32) as i64),
        TAG_DOUBLE => jLong(f64::from_bits(v.a) as i64),
        TAG_STR => jLong(parseI64(jText(v))),
        _ => jLong(jIntValue(v)),
    }
}

pub fn jAsFloat(v: JVal) -> JVal {
    jFloat(jDoubleValue(v) as f32)
}

pub fn jAsDouble(v: JVal) -> JVal {
    jDouble(jDoubleValue(v))
}

pub fn jAsBool(v: JVal) -> JVal {
    jBool(jTruthy(v))
}

pub fn jAsChar(v: JVal) -> JVal {
    jChar(jIntValue(v) as u32)
}

fn splitColon(s: &str) -> (&str, Option<&str>) {
    let b = s.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if unsafe { *b.get_unchecked(i) } == b':' {
            let a = unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(b.as_ptr(), i)) };
            let rest = unsafe {
                core::str::from_utf8_unchecked(core::slice::from_raw_parts(b.as_ptr().add(i + 1), b.len() - i - 1))
            };
            return (a, Some(rest));
        }
        i += 1;
    }
    (s, None)
}

fn simpleName(s: &str) -> &str {
    let b = s.as_bytes();
    let mut i = b.len();
    while i > 0 {
        i -= 1;
        if unsafe { *b.get_unchecked(i) } == b'.' {
            let len = b.len() - i - 1;
            return unsafe {
                core::str::from_utf8_unchecked(core::slice::from_raw_parts(b.as_ptr().add(i + 1), len))
            };
        }
    }
    s
}

fn strHas(hay: &str, needle: &str) -> bool {
    let h = hay.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() { return true; }
    if n.len() > h.len() { return false; }
    let mut i = 0usize;
    while i + n.len() <= h.len() {
        let mut j = 0usize;
        while j < n.len() {
            let a = unsafe { *h.get_unchecked(i + j) };
            let b = unsafe { *n.get_unchecked(j) };
            if a != b { break; }
            j += 1;
        }
        if j == n.len() { return true; }
        i += 1;
    }
    false
}

fn trimAscii(s: &str) -> &str {
    let b = s.as_bytes();
    let mut a = 0usize;
    let mut z = b.len();
    while a < z {
        match b.get(a) { Some(&c) if c.is_ascii_whitespace() => a += 1, _ => break }
    }
    while z > a {
        match b.get(z - 1) { Some(&c) if c.is_ascii_whitespace() => z -= 1, _ => break }
    }
    unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(b.as_ptr().add(a), z - a)) }
}

fn parseI64(s: &str) -> i64 {
    let b = s.as_bytes();
    let mut i = 0usize;
    let mut neg = false;
    if let Some(&c) = b.get(i) {
        if c == b'-' || c == b'+' {
            neg = c == b'-';
            i += 1;
        }
    }
    let mut n: i64 = 0;
    while let Some(&c) = b.get(i) {
        if !c.is_ascii_digit() { break; }
        n = n.saturating_mul(10).saturating_add((c - b'0') as i64);
        i += 1;
    }
    if neg { -n } else { n }
}

fn parseF64(s: &str) -> f64 {
    let b = s.as_bytes();
    let mut i = 0usize;
    let mut neg = false;
    if let Some(&c) = b.get(i) {
        if c == b'-' || c == b'+' {
            neg = c == b'-';
            i += 1;
        }
    }
    let mut whole: f64 = 0.0;
    while let Some(&c) = b.get(i) {
        if !c.is_ascii_digit() { break; }
        whole = whole * 10.0 + (c - b'0') as f64;
        i += 1;
    }
    let mut frac: f64 = 0.0;
    let mut scale: f64 = 0.1;
    if b.get(i) == Some(&b'.') {
        i += 1;
        while let Some(&c) = b.get(i) {
            if !c.is_ascii_digit() { break; }
            frac += (c - b'0') as f64 * scale;
            scale *= 0.1;
            i += 1;
        }
    }
    let v = whole + frac;
    if neg { -v } else { v }
}

pub fn jAdd(a: JVal, b: JVal) -> JVal {
    if a.tag == TAG_STR || b.tag == TAG_STR {
        return jConcat(a, b);
    }
    if a.tag == TAG_DOUBLE || b.tag == TAG_DOUBLE {
        return jDouble(jDoubleValue(a) + jDoubleValue(b));
    }
    if a.tag == TAG_FLOAT || b.tag == TAG_FLOAT {
        return jFloat((jDoubleValue(a) + jDoubleValue(b)) as f32);
    }
    let v = jIntValue(a).wrapping_add(jIntValue(b));
    if isLong(a) || isLong(b) { jLong(v) } else { jInt(v as i32) }
}

pub fn jSub(a: JVal, b: JVal) -> JVal {
    if a.tag == TAG_DOUBLE || b.tag == TAG_DOUBLE { return jDouble(jDoubleValue(a) - jDoubleValue(b)); }
    if a.tag == TAG_FLOAT || b.tag == TAG_FLOAT { return jFloat((jDoubleValue(a) - jDoubleValue(b)) as f32); }
    let v = jIntValue(a).wrapping_sub(jIntValue(b));
    if isLong(a) || isLong(b) { jLong(v) } else { jInt(v as i32) }
}

pub fn jMul(a: JVal, b: JVal) -> JVal {
    if a.tag == TAG_DOUBLE || b.tag == TAG_DOUBLE { return jDouble(jDoubleValue(a) * jDoubleValue(b)); }
    if a.tag == TAG_FLOAT || b.tag == TAG_FLOAT { return jFloat((jDoubleValue(a) * jDoubleValue(b)) as f32); }
    let v = jIntValue(a).wrapping_mul(jIntValue(b));
    if isLong(a) || isLong(b) { jLong(v) } else { jInt(v as i32) }
}

pub fn jDiv(a: JVal, b: JVal) -> JVal {
    if a.tag == TAG_DOUBLE || b.tag == TAG_DOUBLE {
        let d = jDoubleValue(b);
        return if d == 0.0 { jDouble(0.0) } else { jDouble(jDoubleValue(a) / d) };
    }
    if a.tag == TAG_FLOAT || b.tag == TAG_FLOAT {
        let d = jDoubleValue(b);
        return if d == 0.0 { jFloat(0.0) } else { jFloat((jDoubleValue(a) / d) as f32) };
    }
    let d = jIntValue(b);
    let v = if d == 0 { 0 } else { jIntValue(a).checked_div(d).unwrap_or(0) };
    if isLong(a) || isLong(b) { jLong(v) } else { jInt(v as i32) }
}

pub fn jRem(a: JVal, b: JVal) -> JVal {
    if a.tag == TAG_DOUBLE || b.tag == TAG_DOUBLE {
        let d = jDoubleValue(b);
        return if d == 0.0 { jDouble(0.0) } else { jDouble(jDoubleValue(a) % d) };
    }
    if a.tag == TAG_FLOAT || b.tag == TAG_FLOAT {
        let d = jDoubleValue(b);
        return if d == 0.0 { jFloat(0.0) } else { jFloat((jDoubleValue(a) % d) as f32) };
    }
    let d = jIntValue(b);
    let v = if d == 0 { 0 } else { jIntValue(a).checked_rem(d).unwrap_or(0) };
    if isLong(a) || isLong(b) { jLong(v) } else { jInt(v as i32) }
}

pub fn jNeg(v: JVal) -> JVal {
    if v.tag == TAG_DOUBLE { jDouble(-jDoubleValue(v)) }
    else if v.tag == TAG_FLOAT { jFloat(-(f32::from_bits(v.a as u32))) }
    else if v.tag == TAG_LONG { jLong((v.a as i64).wrapping_neg()) }
    else { jInt((jIntValue(v) as i32).wrapping_neg()) }
}

pub fn jBitNot(v: JVal) -> JVal {
    if v.tag == TAG_LONG { jLong(!(v.a as i64)) } else { jInt(!(jIntValue(v) as i32)) }
}

pub fn jBitAnd(a: JVal, b: JVal) -> JVal {
    if a.tag == TAG_BOOL && b.tag == TAG_BOOL { return jBool(a.a != 0 && b.a != 0); }
    let v = jIntValue(a) & jIntValue(b);
    if isLong(a) || isLong(b) { jLong(v) } else { jInt(v as i32) }
}

pub fn jBitOr(a: JVal, b: JVal) -> JVal {
    if a.tag == TAG_BOOL && b.tag == TAG_BOOL { return jBool(a.a != 0 || b.a != 0); }
    let v = jIntValue(a) | jIntValue(b);
    if isLong(a) || isLong(b) { jLong(v) } else { jInt(v as i32) }
}

pub fn jBitXor(a: JVal, b: JVal) -> JVal {
    if a.tag == TAG_BOOL && b.tag == TAG_BOOL { return jBool((a.a != 0) ^ (b.a != 0)); }
    let v = jIntValue(a) ^ jIntValue(b);
    if isLong(a) || isLong(b) { jLong(v) } else { jInt(v as i32) }
}

pub fn jShl(a: JVal, b: JVal) -> JVal {
    let s = (jIntValue(b) as u32) & 63;
    if a.tag == TAG_LONG { jLong((a.a as i64).wrapping_shl(s)) } else { jInt((jIntValue(a) as i32).wrapping_shl(s)) }
}
pub fn jShr(a: JVal, b: JVal) -> JVal {
    let s = (jIntValue(b) as u32) & 63;
    if a.tag == TAG_LONG { jLong((a.a as i64).wrapping_shr(s)) } else { jInt((jIntValue(a) as i32).wrapping_shr(s)) }
}
pub fn jUshr(a: JVal, b: JVal) -> JVal {
    let s = (jIntValue(b) as u32) & 63;
    if a.tag == TAG_LONG { jLong(((a.a as u64).wrapping_shr(s)) as i64) } else { jInt(((jIntValue(a) as u32).wrapping_shr(s)) as i32) }
}

pub fn jEq(a: JVal, b: JVal) -> JVal {
    jBool(jEquals(a, b))
}

fn jEquals(a: JVal, b: JVal) -> bool {
    if a.tag == TAG_NULL || b.tag == TAG_NULL {
        return a.tag == TAG_NULL && b.tag == TAG_NULL;
    }
    if a.tag == TAG_STR && b.tag == TAG_STR {
        return jText(a) == jText(b);
    }
    if (a.tag == TAG_OBJ || a.tag == TAG_LAMBDA || a.tag == TAG_METHOD_REF) && a.tag == b.tag {
        return a.a == b.a;
    }
    if a.tag == TAG_IDENT && b.tag == TAG_IDENT {
        return a.a == b.a;
    }
    if a.tag == TAG_BOOL && b.tag == TAG_BOOL {
        return (a.a != 0) == (b.a != 0);
    }
    if a.tag == TAG_CLASS && b.tag == TAG_CLASS {
        return jText(a) == jText(b);
    }
    if (a.tag >= TAG_INT && a.tag <= TAG_DOUBLE || a.tag == TAG_CHAR || a.tag == TAG_BOOL)
        && (b.tag >= TAG_INT && b.tag <= TAG_DOUBLE || b.tag == TAG_CHAR || b.tag == TAG_BOOL)
    {
        return jDoubleValue(a) == jDoubleValue(b);
    }
    a.tag == b.tag && a.a == b.a && a.b == b.b
}

pub fn jNe(a: JVal, b: JVal) -> JVal { jBool(!jEquals(a, b)) }
pub fn jLt(a: JVal, b: JVal) -> JVal { jBool(jDoubleValue(a) < jDoubleValue(b)) }
pub fn jLe(a: JVal, b: JVal) -> JVal { jBool(jDoubleValue(a) <= jDoubleValue(b)) }
pub fn jGt(a: JVal, b: JVal) -> JVal { jBool(jDoubleValue(a) > jDoubleValue(b)) }
pub fn jGe(a: JVal, b: JVal) -> JVal { jBool(jDoubleValue(a) >= jDoubleValue(b)) }

pub fn jCond(cond: JVal, thenVal: JVal, elseVal: JVal) -> JVal {
    if jTruthy(cond) { thenVal } else { elseVal }
}

pub fn jConcat(a: JVal, b: JVal) -> JVal {
    let sa = jText(a);
    let sb = jText(b);
    let n = sa.len() + sb.len();
    if n == 0 { return jStr(""); }
    unsafe {
        let dst = scratchAlloc(n);
        if dst.is_null() { return jStr(""); }
        copyBytes(dst, sa.as_ptr(), sa.len());
        copyBytes(dst.add(sa.len()), sb.as_ptr(), sb.len());
        jStringPtr(dst, n)
    }
}

pub fn jStringOf(v: JVal) -> JVal {
    let s = jText(v);
    jStringPtr(s.as_ptr(), s.len())
}

pub fn jLength(v: JVal) -> JVal {
    match v.tag {
        TAG_STR | TAG_CLASS => jInt(v.b as i32),
        TAG_ARRAY => jInt(arrayLen(v).min(i32::MAX as usize) as i32),
        TAG_OBJ => jGet(v, "length"),
        _ => jInt(0),
    }
}

// ---------------------------------------------------------------------------
// Arrays
// ---------------------------------------------------------------------------

const MAX_ARRAYS: usize = 768;
const ARRAY_ELEMS: usize = 192;

#[derive(Clone, Copy)]
struct ArraySlot {
    used: bool,
    len: usize,
    vals: [JVal; ARRAY_ELEMS],
}

const EMPTY_ARRAY: ArraySlot = ArraySlot { used: false, len: 0, vals: [JVal::NULL; ARRAY_ELEMS] };
static mut ARRAYS: [ArraySlot; MAX_ARRAYS] = [EMPTY_ARRAY; MAX_ARRAYS];

fn allocArray(len: usize) -> JVal {
    let n = len.min(ARRAY_ELEMS);
    unsafe {
        let base = core::ptr::addr_of_mut!(ARRAYS) as *mut ArraySlot;
        for i in 0..MAX_ARRAYS {
            if !(*base.add(i)).used {
                (*base.add(i)).used = true;
                (*base.add(i)).len = n;
                let vals = core::ptr::addr_of_mut!((*base.add(i)).vals) as *mut JVal;
                for j in 0..ARRAY_ELEMS { core::ptr::write(vals.add(j), JVal::NULL); }
                return JVal { tag: TAG_ARRAY, flags: 0, a: i as u64, b: n as u64 };
            }
        }
    }
    JVal { tag: TAG_ARRAY, flags: 0, a: 0, b: 0 }
}

pub fn jArrayNew(len: JVal) -> JVal {
    allocArray(jIntValue(len).max(0) as usize)
}

pub fn jArrayFrom(vals: &[JVal]) -> JVal {
    let a = allocArray(vals.len());
    unsafe {
        let idx = a.a as usize;
        let base = core::ptr::addr_of_mut!(ARRAYS) as *mut ArraySlot;
        let vals_ptr = core::ptr::addr_of_mut!((*base.add(idx)).vals) as *mut JVal;
        for (i, v) in vals.iter().enumerate().take(ARRAY_ELEMS) {
            core::ptr::write(vals_ptr.add(i), *v);
        }
    }
    a
}

fn arrayLen(a: JVal) -> usize {
    if a.tag != TAG_ARRAY { return 0; }
    unsafe {
        let base = core::ptr::addr_of!(ARRAYS) as *const ArraySlot;
        (*base.add(a.a as usize)).len
    }
}

pub fn jArrayGet(arr: JVal, idx: JVal) -> JVal {
    if arr.tag != TAG_ARRAY { return JVal::NULL; }
    let i = jIntValue(idx);
    if i < 0 { return JVal::NULL; }
    let i = i as usize;
    unsafe {
        let base = core::ptr::addr_of!(ARRAYS) as *const ArraySlot;
        let s = &*base.add(arr.a as usize);
        if i < s.len {
            core::ptr::read((core::ptr::addr_of!(s.vals) as *const JVal).add(i))
        } else { JVal::NULL }
    }
}

pub fn jArraySet(arr: JVal, idx: JVal, val: JVal) -> JVal {
    if arr.tag != TAG_ARRAY { return val; }
    let i = jIntValue(idx);
    if i < 0 { return val; }
    let i = i as usize;
    unsafe {
        let base = core::ptr::addr_of_mut!(ARRAYS) as *mut ArraySlot;
        let s = &mut *base.add(arr.a as usize);
        let vals = core::ptr::addr_of_mut!(s.vals) as *mut JVal;
        if i < s.len { core::ptr::write(vals.add(i), val); } else if i == s.len && s.len < ARRAY_ELEMS {
            core::ptr::write(vals.add(i), val);
            s.len += 1;
        }
    }
    val
}

pub fn jIter(v: JVal) -> JVal { v }

pub fn jIterLen(v: JVal) -> JVal {
    if v.tag == TAG_ARRAY { jInt(arrayLen(v) as i32) }
    else if v.tag == TAG_OBJ {
        // Iterate all object fields as indexed list slots for anonymous code.
        let mut n = 0i32;
        for i in 0..MAX_FIELDS {
            let f = match FIELD_NAMES.get(i) { Some(x) => *x, None => break };
            let x = jGet(v, f);
            if x.tag == TAG_NULL && i > 0 { break; }
            n += 1;
        }
        jInt(n)
    } else { jInt(0) }
}

pub fn jIterGet(v: JVal, idx: JVal) -> JVal {
    if v.tag == TAG_ARRAY { jArrayGet(v, idx) }
    else {
        let i = jIntValue(idx);
        if i >= 0 {
            if let Some(&f) = FIELD_NAMES.get(i as usize) { jGet(v, f) } else { JVal::NULL }
        } else { JVal::NULL }
    }
}

const FIELD_NAMES: [&'static str; 24] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11",
    "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23",
];

// ---------------------------------------------------------------------------
// Objects and dynamic dispatch
// ---------------------------------------------------------------------------

const MAX_OBJS: usize = 6144;
const MAX_FIELDS: usize = 24;

#[derive(Clone, Copy)]
struct FieldSlot {
    name: &'static str,
    val: JVal,
}
const EMPTY_FIELD: FieldSlot = FieldSlot { name: "", val: JVal::NULL };

#[derive(Clone, Copy)]
struct ObjSlot {
    used: bool,
    class: &'static str,
    fields: [FieldSlot; MAX_FIELDS],
}
const EMPTY_OBJ: ObjSlot = ObjSlot { used: false, class: "", fields: [EMPTY_FIELD; MAX_FIELDS] };

static mut OBJS: [ObjSlot; MAX_OBJS] = [EMPTY_OBJ; MAX_OBJS];

fn allocObj(class: &'static str) -> u32 {
    unsafe {
        let base = core::ptr::addr_of_mut!(OBJS) as *mut ObjSlot;
        for i in 0..MAX_OBJS {
            if !(*base.add(i)).used {
                (*base.add(i)).used = true;
                (*base.add(i)).class = class;
                let fields = core::ptr::addr_of_mut!((*base.add(i)).fields) as *mut FieldSlot;
                for j in 0..MAX_FIELDS {
                    core::ptr::write(fields.add(j), EMPTY_FIELD);
                }
                return (i + 1) as u32;
            }
        }
    }
    0
}

fn objSlot(id: u32) -> *mut ObjSlot {
    if id == 0 || id as usize > MAX_OBJS { core::ptr::null_mut() }
    else { unsafe { (core::ptr::addr_of_mut!(OBJS) as *mut ObjSlot).add((id - 1) as usize) } }
}

fn classOf(v: JVal) -> &'static str {
    match v.tag {
        TAG_OBJ | TAG_LAMBDA | TAG_METHOD_REF => {
            let p = objSlot(v.a as u32);
            if p.is_null() { "" } else { unsafe { (*p).class } }
        }
        TAG_ARRAY => "__array__",
        TAG_STR => "java.lang.String",
        TAG_CLASS => jText(v),
        TAG_IDENT => "Identifier",
        _ => "",
    }
}

fn looksLikeException(class: &str) -> bool {
    let simple = simpleName(class);
    simple.ends_with("Exception") || simple.ends_with("Error") || simple == "Throwable"
}

fn exceptionMessageField() -> &'static str { "__exception_message__" }

/// Allocate an object without running its constructor.  Used by anonymous
/// classes so captured outer locals / outer `this` are installed before field
/// initializers and constructor bodies run.
pub fn jRawObj(class: &'static str) -> JVal {
    let id = allocObj(class);
    let obj = JVal { tag: TAG_OBJ, flags: 0, a: id as u64, b: 0 };
    if looksLikeException(class) {
        jSet(obj, exceptionMessageField(), JVal::NULL);
    }
    obj
}

/// Run `<init>` on an object previously produced by `jRawObj`.
pub fn jInit(obj: JVal, args: &[JVal]) -> JVal {
    let class = classOf(obj);
    if class.is_empty() {
        return obj;
    }
    if looksLikeException(class) {
        if let Some(first) = args.first() {
            jSet(obj, exceptionMessageField(), *first);
        }
    }
    let _ = dispatchCall(class, "<init>", obj, args);
    obj
}

pub fn jNew(class: &'static str, args: &[JVal]) -> JVal {
    // Common JDK value/collection types are understood by the runtime.
    if class.ends_with("String") {
        return match args.first() { Some(v) => jStringOf(*v), None => jStr("") };
    }
    if class.ends_with("StringBuilder") || class.ends_with("StringBuffer") {
        let id = allocObj("java.lang.StringBuilder");
        let init = match args.first() { Some(v) => jStringOf(*v), None => jStr("") };
        let v = JVal { tag: TAG_OBJ, flags: 0, a: id as u64, b: 0 };
        jSet(v, "value", init);
        return v;
    }
    let new_simple = simpleName(class);
    if matches!(new_simple, "ArrayList" | "LinkedList" | "HashSet" | "LinkedHashSet" | "TreeSet"
        | "ArrayDeque" | "Vector" | "Stack" | "CopyOnWriteArrayList")
    {
        let arr = allocArray(0);
        if let Some(src) = args.first().copied() {
            if src.tag == TAG_ARRAY {
                let n = arrayLen(src).min(ARRAY_ELEMS);
                let mut i = 0usize;
                while i < n {
                    let v = jArrayGet(src, jInt(i as i32));
                    jArraySet(arr, jInt(i as i32), v);
                    i += 1;
                }
            }
        }
        return arr;
    }
    if matches!(new_simple, "HashMap" | "LinkedHashMap" | "TreeMap" | "ConcurrentHashMap" | "IdentityHashMap") {
        let id = allocObj("java.util.Map");
        let v = JVal { tag: TAG_OBJ, flags: 0, a: id as u64, b: 0 };
        let mid = allocMap();
        jSet(v, "__map__", jInt(mid));
        if let Some(src) = args.first().copied() {
            let smid = jGetMapId(src);
            if smid != u32::MAX {
                unsafe {
                    let base = core::ptr::addr_of!(MAPS) as *const MapSlot;
                    let s = &*base.add(smid as usize);
                    let entries = core::ptr::addr_of!(s.entries) as *const MapEntry;
                    let n = s.count.min(MAP_ELEMS);
                    let mut i = 0usize;
                    while i < n {
                        mapSet(mid as u32, (*entries.add(i)).key, (*entries.add(i)).val);
                        i += 1;
                    }
                }
            }
        }
        return v;
    }
    if new_simple == "Pair" && args.len() >= 2 {
        let p = jObj("Pair");
        jSet(p, "first", args[0]);
        jSet(p, "second", args[1]);
        return p;
    }
    if new_simple == "Random" {
        return jMakeRandom(args.first().copied().unwrap_or(jLong(0)));
    }
    if new_simple == "BlockPos" || new_simple == "Vec3i" || new_simple == "MutableBlockPos" || new_simple == "BlockPos$MutableBlockPos" {
        let p = jObj("BlockPos");
        let x = jIntValue(args.first().copied().unwrap_or(jInt(0))) as i32;
        let y = jIntValue(args.get(1).copied().unwrap_or(jInt(0))) as i32;
        let z = jIntValue(args.get(2).copied().unwrap_or(jInt(0))) as i32;
        jSet(p, "x", jInt(x));
        jSet(p, "y", jInt(y));
        jSet(p, "z", jInt(z));
        if args.len() == 1 && classOf(args[0]) == "BlockPos" {
            jSet(p, "x", jGet(args[0], "x"));
            jSet(p, "y", jGet(args[0], "y"));
            jSet(p, "z", jGet(args[0], "z"));
        }
        return p;
    }
    if new_simple == "Vec3" || new_simple == "Vec3d" || new_simple == "Vector3f" || new_simple == "Vec3f" {
        let v = jObj(if new_simple == "Vec3" || new_simple == "Vec3d" { "Vec3" } else { "Vector3f" });
        jSet(v, "x", jDouble(jDoubleValue(args.first().copied().unwrap_or(jDouble(0.0)))));
        jSet(v, "y", jDouble(jDoubleValue(args.get(1).copied().unwrap_or(jDouble(0.0)))));
        jSet(v, "z", jDouble(jDoubleValue(args.get(2).copied().unwrap_or(jDouble(0.0)))));
        return v;
    }
    if new_simple == "ItemStack" {
        let st = jObj("ItemStack");
        let first = args.first().copied().unwrap_or(JVal::NULL);
        if first.tag != TAG_NULL {
            jSet(st, "item", first);
            let id = jGet(first, "__id__");
            if id.tag != TAG_NULL { jSet(st, "__id__", id); }
        } else {
            jSet(st, "__id__", jStr(""));
        }
        let count = args.get(1).map(|v| jIntValue(*v)).unwrap_or_else(|| if first.tag == TAG_NULL { 0 } else { 1 });
        jSet(st, "count", jInt(count as i32));
        return st;
    }
    let id = allocObj(class);
    let obj = JVal { tag: TAG_OBJ, flags: 0, a: id as u64, b: 0 };
    if looksLikeException(class) {
        if let Some(first) = args.first() {
            jSet(obj, exceptionMessageField(), *first);
        }
    }
    if looksLikeAnonymous(class) {
        // no constructor dispatch body for anonymous classes, fields are enough
    }
    let _ = dispatchCall(class, "<init>", obj, args);
    obj
}

fn looksLikeAnonymous(c: &str) -> bool {
    strHas(c, "__Anonymous") || c.starts_with("__")
}

pub fn jObj(class: &'static str) -> JVal {
    let id = allocObj(class);
    JVal { tag: TAG_OBJ, flags: 0, a: id as u64, b: 0 }
}

pub fn jGet(obj: JVal, field: &'static str) -> JVal {
    match obj.tag {
        TAG_OBJ | TAG_LAMBDA | TAG_METHOD_REF => {
            let p = objSlot(obj.a as u32);
            if p.is_null() { return JVal::NULL; }
            unsafe {
                let c = (*p).class;
                if c == "Minecraft" || c == "MinecraftClient" {
                    if field == "player" || field == "playerEntity" {
                        return if graft::player::current().is_ok() { jPlayer() } else { JVal::NULL };
                    }
                    if field == "level" || field == "world" || field == "clientLevel" {
                        return if graft::world::current().is_ok() { jWorld() } else { JVal::NULL };
                    }
                    if field == "options" || field == "gameOptions" {
                        return jMinecraftOptions();
                    }
                }
                if c == "Player" && (field == "level" || field == "world") {
                    return jWorld();
                }
                if c == "Player" && (field == "mainHandItem" || field == "getMainHandItem") {
                    return jHandItem();
                }
                let fields = core::ptr::addr_of!((*p).fields) as *const FieldSlot;
                for i in 0..MAX_FIELDS {
                    let f = &*fields.add(i);
                    if f.name == field && !f.name.is_empty() {
                        return f.val;
                    }
                }
            }
            JVal::NULL
        }
        TAG_ARRAY => {
            if field == "length" { jInt(arrayLen(obj) as i32) } else { JVal::NULL }
        }
        TAG_STR => {
            if field == "length" { jInt(obj.b as i32) } else { JVal::NULL }
        }
        _ => JVal::NULL,
    }
}

pub fn jSet(obj: JVal, field: &'static str, val: JVal) -> JVal {
    if obj.tag == TAG_OBJ || obj.tag == TAG_LAMBDA || obj.tag == TAG_METHOD_REF {
        let p = objSlot(obj.a as u32);
        if !p.is_null() {
            unsafe {
                let fields = core::ptr::addr_of_mut!((*p).fields) as *mut FieldSlot;
                for i in 0..MAX_FIELDS {
                    let f = &mut *fields.add(i);
                    if f.name == field {
                        f.val = val;
                        return val;
                    }
                }
                for i in 0..MAX_FIELDS {
                    let f = &mut *fields.add(i);
                    if f.name.is_empty() {
                        f.name = field;
                        f.val = val;
                        break;
                    }
                }
            }
        }
    }
    val
}

pub fn jSetInt(obj: JVal, field: &'static str, val: i32) -> JVal {
    jSet(obj, field, jInt(val))
}

/// Create a Java lambda value and capture its environment in object fields.
pub fn jLambda(id: &'static str, captures: &[(&'static str, JVal)]) -> JVal {
    let slot = allocObj(id);
    let env = JVal { tag: TAG_LAMBDA, flags: 0, a: slot as u64, b: 0 };
    for (name, val) in captures {
        jSet(env, name, *val);
    }
    env
}

pub fn jMethodRef(target: &'static str, method: &'static str) -> JVal {
    let slot = allocObj("__method_ref__");
    let v = JVal { tag: TAG_METHOD_REF, flags: 0, a: slot as u64, b: 0 };
    jSet(v, "__target__", jStr(target));
    jSet(v, "__method__", jStr(method));
    v
}

pub type DispatchFn = fn(&str, &str, JVal, &[JVal]) -> Option<JVal>;
static mut DISPATCH: Option<DispatchFn> = None;

pub fn jSetDispatch(f: DispatchFn) {
    unsafe {
        core::ptr::write(core::ptr::addr_of_mut!(DISPATCH), Some(f));
    }
}

// ---------------------------------------------------------------------------
// Exception flow for translated Java try/catch/throw.
//
// Generating Rust unwind tables is not possible in `no_std`; instead pending
// exceptions live in one static slot.  `jThrow` records the exception value;
// generated methods check `jExceptionPending()` after statements and unwind
// explicitly to the nearest try block / method return, while `catch` clauses
// consume the slot with `jTakeException` and test `jExceptionMatches`.
static mut PENDING_EXCEPTION: JVal = JVal::NULL;

#[inline]
pub fn jExceptionPending() -> bool {
    unsafe { (*core::ptr::addr_of!(PENDING_EXCEPTION)).tag != TAG_NULL }
}

#[inline]
pub fn jClearException() {
    unsafe { core::ptr::write(core::ptr::addr_of_mut!(PENDING_EXCEPTION), JVal::NULL); }
}

#[inline]
pub fn jSetException(v: JVal) {
    unsafe { core::ptr::write(core::ptr::addr_of_mut!(PENDING_EXCEPTION), v); }
}

#[inline]
pub fn jTakeException() -> JVal {
    unsafe {
        let v = *core::ptr::addr_of!(PENDING_EXCEPTION);
        core::ptr::write(core::ptr::addr_of_mut!(PENDING_EXCEPTION), JVal::NULL);
        v
    }
}

#[inline]
pub fn jThrow(v: JVal) -> JVal {
    if v.tag == TAG_NULL {
        let npe = jObj("java.lang.NullPointerException");
        jSet(npe, exceptionMessageField(), jStr("null"));
        jSetException(npe);
    } else {
        jSetException(v);
    }
    JVal::NULL
}

#[inline]
pub fn jIsNull(v: JVal) -> JVal {
    jBool(v.tag == TAG_NULL)
}

/// Type test used by generated `catch` clauses.  Supports both simple names
/// (`IllegalArgumentException`) and fully qualified names, plus the Java
/// catch-all types `Throwable` / `Exception` / `RuntimeException`.
pub fn jExceptionMatches(exc: JVal, ty: &'static str) -> JVal {
    if exc.tag == TAG_NULL {
        return jBool(false);
    }
    let simple = simpleName(ty);
    if simple == "Throwable" || simple == "Object" {
        return jBool(true);
    }
    let class = classOf(exc);
    let cls_simple = simpleName(class);
    if simple == "Exception" {
        return jBool(!cls_simple.ends_with("Error"));
    }
    if simple == "RuntimeException" {
        return jBool(!cls_simple.ends_with("Error"));
    }
    if simple == "Error" {
        return jBool(cls_simple.ends_with("Error"));
    }
    let ok = class == ty || cls_simple == simple || cls_simple.ends_with(simple) || class.ends_with(ty);
    jBool(ok)
}

fn dispatchCall(class: &str, method: &str, this: JVal, args: &[JVal]) -> Option<JVal> {
    let f = unsafe { *core::ptr::addr_of!(DISPATCH) };
    (f?)(class, method, this, args)
}

pub fn jInvoke(callee: JVal, args: &[JVal]) -> JVal {
    if callee.tag == TAG_LAMBDA {
        let c = classOf(callee);
        if let Some(v) = dispatchCall(c, "call", callee, args) { return v; }
        return JVal::NULL;
    }
    if callee.tag == TAG_METHOD_REF {
        let target = jText(jGet(callee, "__target__"));
        let method = jText(jGet(callee, "__method__"));
        return jStaticCall(target, method, args);
    }
    JVal::NULL
}

// ---------------------------------------------------------------------------
// Java standard-library semantics used by translated mods
// ---------------------------------------------------------------------------

fn jBytesToVal(bytes: &[u8]) -> JVal {
    let s = unsafe { storeScratch(bytes) };
    jStringPtr(s.as_ptr(), s.len())
}

fn jHasPrefix(hay: &[u8], pref: &[u8]) -> bool {
    if pref.len() > hay.len() { return false; }
    let mut i = 0usize;
    while i < pref.len() {
        if hay[i] != pref[i] { return false; }
        i += 1;
    }
    true
}

fn jHasSuffix(hay: &[u8], suff: &[u8]) -> bool {
    if suff.len() > hay.len() { return false; }
    let off = hay.len() - suff.len();
    let mut i = 0usize;
    while i < suff.len() {
        if hay[off + i] != suff[i] { return false; }
        i += 1;
    }
    true
}

fn jBytesIndexOf(hay: &[u8], needle: &[u8], from: usize) -> i32 {
    if from > hay.len() { return -1; }
    if needle.is_empty() { return from as i32; }
    if needle.len() > hay.len() { return -1; }
    let mut i = from;
    while i + needle.len() <= hay.len() {
        let mut k = 0usize;
        while k < needle.len() && hay[i + k] == needle[k] { k += 1; }
        if k == needle.len() { return i as i32; }
        i += 1;
    }
    -1
}

fn jBytesLastIndexOf(hay: &[u8], needle: &[u8]) -> i32 {
    if needle.is_empty() { return hay.len() as i32; }
    if needle.len() > hay.len() { return -1; }
    let mut i = hay.len() - needle.len();
    loop {
        let mut k = 0usize;
        while k < needle.len() && hay[i + k] == needle[k] { k += 1; }
        if k == needle.len() { return i as i32; }
        if i == 0 { break; }
        i -= 1;
    }
    -1
}

fn jBytesCase(bytes: &[u8], upper: bool) -> JVal {
    if bytes.is_empty() { return jStr(""); }
    let dst = unsafe { scratchAlloc(bytes.len()) };
    if dst.is_null() { return jStr(""); }
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        let out = if upper && c >= b'a' && c <= b'z' { c - 32 }
            else if !upper && c >= b'A' && c <= b'Z' { c + 32 }
            else { c };
        unsafe { core::ptr::write(dst.add(i), out); }
        i += 1;
    }
    jStringPtr(dst, bytes.len())
}

fn jBytesReplace(hay: &[u8], from: &[u8], to: &[u8]) -> JVal {
    if from.is_empty() {
        // Java inserts `to` between every character (and at both ends).
        let total = hay.len() + (hay.len() + 1) * to.len();
        let dst = unsafe { scratchAlloc(total) };
        if dst.is_null() { return jStr(""); }
        let mut n = 0usize;
        let mut i = 0usize;
        while i <= hay.len() {
            let mut k = 0usize;
            while k < to.len() { unsafe { core::ptr::write(dst.add(n), to[k]); } n += 1; k += 1; }
            if i < hay.len() { unsafe { core::ptr::write(dst.add(n), hay[i]); } n += 1; }
            i += 1;
        }
        return jStringPtr(dst, n);
    }
    let mut count = 0usize;
    let mut pos = 0usize;
    loop {
        let p = jBytesIndexOf(hay, from, pos);
        if p < 0 { break; }
        count += 1;
        pos = p as usize + from.len();
    }
    if count == 0 { return jBytesToVal(hay); }
    let total = hay.len() - count * from.len() + count * to.len();
    let dst = unsafe { scratchAlloc(total) };
    if dst.is_null() { return jStr(""); }
    let mut n = 0usize;
    let mut src = 0usize;
    loop {
        let p = jBytesIndexOf(hay, from, src);
        if p < 0 { break; }
        let p = p as usize;
        while src < p { unsafe { core::ptr::write(dst.add(n), hay[src]); } n += 1; src += 1; }
        let mut k = 0usize;
        while k < to.len() { unsafe { core::ptr::write(dst.add(n), to[k]); } n += 1; k += 1; }
        src += from.len();
    }
    while src < hay.len() { unsafe { core::ptr::write(dst.add(n), hay[src]); } n += 1; src += 1; }
    jStringPtr(dst, n)
}

fn jBytesSplit(hay: &[u8], sep: &[u8]) -> JVal {
    let out = allocArray(0);
    if sep.is_empty() {
        for (i, &b) in hay.iter().enumerate() {
            let s = jBytesToVal(&[b]);
            jArraySet(out, jInt(i as i32), s);
        }
        return out;
    }
    let mut src = 0usize;
    loop {
        let p = jBytesIndexOf(hay, sep, src);
        if p < 0 {
            let s = jBytesToVal(&hay[src..]);
            let idx = jIntValue(jLength(out));
            jArraySet(out, jInt(idx as i32), s);
            break;
        }
        let p = p as usize;
        let s = jBytesToVal(&hay[src..p]);
        let idx = jIntValue(jLength(out));
        jArraySet(out, jInt(idx as i32), s);
        src = p + sep.len();
    }
    out
}

fn jPushBytes(dst: *mut u8, n: &mut usize, cap: usize, bytes: &[u8]) {
    let mut i = 0usize;
    while i < bytes.len() && *n < cap {
        unsafe { core::ptr::write(dst.add(*n), bytes[i]); }
        *n += 1;
        i += 1;
    }
}

fn jPushI64(dst: *mut u8, n: &mut usize, cap: usize, val: i64) {
    let mut tmp = [0u8; 48];
    let len = writeI64(&mut tmp, val);
    jPushBytes(dst, n, cap, &tmp[..len]);
}

fn jPushHex(dst: *mut u8, n: &mut usize, cap: usize, val: u64, upper: bool) {
    let digits: &[u8] = if upper { b"0123456789ABCDEF" } else { b"0123456789abcdef" };
    let mut tmp = [b'0'; 20];
    let mut i = 20usize;
    let mut x = val;
    if x == 0 { i -= 1; tmp[i] = b'0'; }
    while x > 0 && i > 0 {
        i -= 1;
        tmp[i] = digits[(x & 15) as usize];
        x >>= 4;
    }
    jPushBytes(dst, n, cap, &tmp[i..]);
}

fn jPushFixedFloat(dst: *mut u8, n: &mut usize, cap: usize, val: f64, prec: usize) {
    if val.is_nan() { jPushBytes(dst, n, cap, b"NaN"); return; }
    if val.is_infinite() { jPushBytes(dst, n, cap, if val < 0.0 { b"-inf" } else { b"inf" }); return; }
    let prec = prec.min(9);
    let mut v = val;
    if v < 0.0 {
        jPushBytes(dst, n, cap, b"-");
        v = -v;
    }
    let mut scale = 1.0f64;
    let mut k = 0usize;
    while k < prec { scale *= 10.0; k += 1; }
    let scaled = v * scale + 0.5;
    let whole_scaled = scaled.min(9.0e18) as u64;
    let whole = whole_scaled / (scale as u64);
    let frac = whole_scaled % (scale as u64);
    jPushI64(dst, n, cap, whole as i64);
    if prec > 0 {
        jPushBytes(dst, n, cap, b".");
        let mut div = scale as u64 / 10;
        let mut i = 0usize;
        while i < prec {
            let d = (frac / div) % 10;
            jPushBytes(dst, n, cap, &[b'0' + d as u8]);
            div /= 10;
            i += 1;
        }
    }
}

pub fn jStringFormat(fmt: &str, args: &[JVal]) -> JVal {
    let fb = fmt.as_bytes();
    let mut buf = [0u8; 4096];
    let cap = buf.len();
    let bp = buf.as_mut_ptr();
    let mut n = 0usize;
    let mut i = 0usize;
    let mut next_arg = 0usize;
    while i < fb.len() {
        if fb[i] != b'%' {
            jPushBytes(bp, &mut n, cap, &[fb[i]]);
            i += 1;
            continue;
        }
        i += 1;
        if i >= fb.len() { jPushBytes(bp, &mut n, cap, b"%"); break; }
        if fb[i] == b'%' { jPushBytes(bp, &mut n, cap, b"%"); i += 1; continue; }
        if fb[i] == b'n' { jPushBytes(bp, &mut n, cap, b"\n"); i += 1; continue; }
        // Optional positional index: `%1$s`.
        let mut explicit: Option<usize> = None;
        let save = i;
        let mut num = 0usize;
        let mut saw_digit = false;
        while i < fb.len() && fb[i].is_ascii_digit() {
            saw_digit = true;
            num = num * 10 + (fb[i] - b'0') as usize;
            i += 1;
        }
        if saw_digit && i < fb.len() && fb[i] == b'$' {
            explicit = Some(num.saturating_sub(1));
            i += 1;
        } else {
            i = save;
        }
        let mut left = false;
        let mut zero = false;
        let mut plus = false;
        loop {
            if i >= fb.len() { break; }
            match fb[i] {
                b'-' => { left = true; i += 1; }
                b'0' => { zero = true; i += 1; }
                b'+' => { plus = true; i += 1; }
                b' ' | b'(' | b'#' | b',' => { i += 1; }
                _ => break,
            }
        }
        let mut width = 0usize;
        while i < fb.len() && fb[i].is_ascii_digit() {
            width = width * 10 + (fb[i] - b'0') as usize;
            i += 1;
        }
        let mut prec: Option<usize> = None;
        if i < fb.len() && fb[i] == b'.' {
            i += 1;
            let mut p = 0usize;
            let mut d = false;
            while i < fb.len() && fb[i].is_ascii_digit() {
                d = true;
                p = p * 10 + (fb[i] - b'0') as usize;
                i += 1;
            }
            if d { prec = Some(p); }
        }
        while i < fb.len() && matches!(fb[i], b'l' | b'L' | b'z' | b'Z') { i += 1; }
        if i >= fb.len() { break; }
        let conv = fb[i];
        i += 1;
        let arg = if let Some(idx) = explicit {
            args.get(idx).copied().unwrap_or(JVal::NULL)
        } else {
            let a = args.get(next_arg).copied().unwrap_or(JVal::NULL);
            next_arg += 1;
            a
        };
        let mut tmp = [0u8; 512];
        let tp = tmp.as_mut_ptr();
        let mut tn = 0usize;
        match conv {
            b's' | b'S' => {
                let text = jText(arg);
                let mut upper = conv == b'S';
                if let Some(p) = prec {
                    let cut = p.min(text.len());
                    let bytes = text.as_bytes();
                    let mut k = 0usize;
                    while k < cut {
                        let c = bytes[k];
                        let o = if upper && c >= b'a' && c <= b'z' { c - 32 }
                            else if !upper && c >= b'A' && c <= b'Z' { c + 32 }
                            else { c };
                        if tn < 512 { unsafe { core::ptr::write(tp.add(tn), o); } tn += 1; }
                        k += 1;
                    }
                } else {
                    jPushBytes(tp, &mut tn, 512, text.as_bytes());
                    if upper {
                        let mut k = 0usize;
                        while k < tn {
                            let c = unsafe { core::ptr::read(tp.add(k)) };
                            if c >= b'a' && c <= b'z' { unsafe { core::ptr::write(tp.add(k), c - 32); } }
                            k += 1;
                        }
                    }
                }
                let _ = &mut upper;
            }
            b'd' | b'u' => {
                if conv == b'd' || jIntValue(arg) < 0 {
                    let v = jIntValue(arg);
                    if v >= 0 && plus { jPushBytes(tp, &mut tn, 512, b"+"); }
                    jPushI64(tp, &mut tn, 512, v);
                } else {
                    jPushI64(tp, &mut tn, 512, jIntValue(arg));
                }
            }
            b'x' | b'X' => jPushHex(tp, &mut tn, 512, jIntValue(arg) as u64, conv == b'X' && false),
            b'h' => jPushHex(tp, &mut tn, 512, jIntValue(arg) as u64, false),
            b'f' => jPushFixedFloat(tp, &mut tn, 512, jDoubleValue(arg), prec.unwrap_or(6)),
            b'b' | b'B' => {
                let s: &[u8] = if jTruthy(arg) { b"true" } else { b"false" };
                jPushBytes(tp, &mut tn, 512, s);
                if conv == b'B' { if let Some(&c) = s.first() { if c == b't' { unsafe { core::ptr::write(tp, b'T'); } } } }
            }
            b'c' | b'C' => {
                let c = jIntValue(arg) as u8;
                jPushBytes(tp, &mut tn, 512, &[c]);
            }
            _ => jPushBytes(tp, &mut tn, 512, &[conv]),
        }
        // Width padding (`%-10s`, `%08d`).
        let body = unsafe { core::slice::from_raw_parts(tp, tn) };
        let pad = width.saturating_sub(tn);
        if !left {
            let zero_pad = zero;
            if zero_pad && n < cap && body.first() == Some(&b'-') {
                jPushBytes(bp, &mut n, cap, b"-");
                let mut k = 0usize;
                while k < pad { jPushBytes(bp, &mut n, cap, b"0"); k += 1; }
                jPushBytes(bp, &mut n, cap, &body[1..]);
            } else {
                let ch: &[u8] = if zero_pad { b"0" } else { b" " };
                let mut k = 0usize;
                while k < pad { jPushBytes(bp, &mut n, cap, ch); k += 1; }
                jPushBytes(bp, &mut n, cap, body);
            }
        } else {
            jPushBytes(bp, &mut n, cap, body);
            let mut k = 0usize;
            while k < pad { jPushBytes(bp, &mut n, cap, b" "); k += 1; }
        }
    }
    jBytesToVal(&buf[..n])
}

fn jHashCode(v: JVal) -> i32 {
    match v.tag {
        TAG_NULL => 0,
        TAG_STR => {
            let mut h: u32 = 2166136261;
            for &b in jText(v).as_bytes() { h ^= b as u32; h = h.wrapping_mul(16777619); }
            h as i32
        }
        TAG_BOOL => if v.a != 0 { 1231 } else { 1237 },
        TAG_INT | TAG_LONG | TAG_FLOAT | TAG_DOUBLE | TAG_CHAR => {
            if v.tag == TAG_LONG { (v.a as i64 ^ ((v.a as i64) >> 32)) as i32 }
            else { jIntValue(v) as i32 }
        }
        TAG_OBJ | TAG_LAMBDA | TAG_METHOD_REF => (v.a as i32).wrapping_mul(31),
        TAG_ARRAY => {
            let mut h: i32 = 1;
            let len = arrayLen(v);
            let mut i = 0usize;
            while i < len { h = h.wrapping_mul(31).wrapping_add(jHashCode(jArrayGet(v, jInt(i as i32)))); i += 1; }
            h
        }
        _ => v.a as i32,
    }
}

fn jArrayIndexOfVal(arr: JVal, needle: JVal) -> i32 {
    let len = arrayLen(arr);
    let mut i = 0usize;
    while i < len {
        if jEquals(jArrayGet(arr, jInt(i as i32)), needle) { return i as i32; }
        i += 1;
    }
    -1
}

fn jArrayRemoveAt(arr: JVal, idx: usize) -> JVal {
    if arr.tag != TAG_ARRAY { return JVal::NULL; }
    unsafe {
        let base = core::ptr::addr_of_mut!(ARRAYS) as *mut ArraySlot;
        let s = &mut *base.add(arr.a as usize);
        if idx >= s.len { return JVal::NULL; }
        let vals = core::ptr::addr_of_mut!(s.vals) as *mut JVal;
        let removed = core::ptr::read(vals.add(idx));
        let mut k = idx;
        while k + 1 < s.len {
            core::ptr::write(vals.add(k), core::ptr::read(vals.add(k + 1)));
            k += 1;
        }
        if s.len > 0 { s.len -= 1; }
        removed
    }
}

fn jArrayAddAll(arr: JVal, other: JVal) -> JVal {
    if other.tag == TAG_ARRAY {
        let olen = arrayLen(other);
        let mut i = 0usize;
        let mut added = 0i32;
        while i < olen {
            let v = jArrayGet(other, jInt(i as i32));
            let idx = arrayLen(arr) as i32;
            if idx as usize >= ARRAY_ELEMS { break; }
            jArraySet(arr, jInt(idx), v);
            added += 1;
            i += 1;
        }
        return jBool(added > 0);
    }
    if classOf(other) == "java.util.Map" { return jBool(false); }
    jBool(false)
}

fn jArrayToList(arr: JVal, want_entries: u8) -> JVal {
    // want_entries: 0 keys, 1 values, 2 entries
    let out = allocArray(0);
    let map_obj = if classOf(arr) == "java.util.Map" { Some(jIntValue(jGet(arr, "__map__")) as u32) } else { None };
    let Some(mid) = map_obj else { return out };
    if mid as usize >= MAX_MAPS { return out; }
    unsafe {
        let base = core::ptr::addr_of!(MAPS) as *const MapSlot;
        let s = &*base.add(mid as usize);
        let entries = core::ptr::addr_of!(s.entries) as *const MapEntry;
        let count = s.count;
        let mut i = 0usize;
        while i < count && i < ARRAY_ELEMS {
            let e = &*entries.add(i);
            let v = match want_entries {
                0 => e.key,
                1 => e.val,
                _ => {
                    let ent = jObj("java.util.Map$Entry");
                    jSet(ent, "key", e.key);
                    jSet(ent, "value", e.val);
                    ent
                }
            };
            jArraySet(out, jInt(i as i32), v);
            i += 1;
        }
    }
    out
}

fn jMapForEach(recv: JVal, cb: JVal) {
    let mid = jIntValue(jGet(recv, "__map__")) as u32;
    if mid as usize >= MAX_MAPS { return; }
    let mut keys = [JVal::NULL; MAP_ELEMS];
    let mut vals = [JVal::NULL; MAP_ELEMS];
    let mut count = 0usize;
    unsafe {
        let base = core::ptr::addr_of!(MAPS) as *const MapSlot;
        let s = &*base.add(mid as usize);
        let entries = core::ptr::addr_of!(s.entries) as *const MapEntry;
        count = s.count.min(MAP_ELEMS);
        let mut i = 0usize;
        while i < count {
            keys[i] = (*entries.add(i)).key;
            vals[i] = (*entries.add(i)).val;
            i += 1;
        }
    }
    let mut i = 0usize;
    while i < count {
        let _ = jInvoke(cb, &[keys[i], vals[i]]);
        i += 1;
    }
}

fn jMakeOptional(v: JVal, present: bool) -> JVal {
    let o = jObj("java.util.Optional");
    jSet(o, "__present__", jBool(present));
    jSet(o, "__value__", if present { v } else { JVal::NULL });
    o
}

fn jMakeRandom(seed: JVal) -> JVal {
    let o = jObj("java.util.Random");
    let s = jIntValue(seed).wrapping_add(0x5DEECE66D);
    jSet(o, "__seed__", jLong(s));
    o
}

fn jRandomNext(recv: JVal, bound: i64) -> i64 {
    let old = jIntValue(jGet(recv, "__seed__"));
    let next = old.wrapping_mul(0x5DEECE66D).wrapping_add(0xB) & 0xFFFFFFFFFFFF;
    jSet(recv, "__seed__", jLong(next));
    let v = (next >> 16) & 0x7FFF;
    if bound > 0 { v % bound } else { v }
}

fn jIteratorObj(src: JVal) -> JVal {
    let it = jObj("java.util.Iterator");
    jSet(it, "__src__", src);
    jSet(it, "__pos__", jInt(0));
    it
}

fn jIteratorNext(it: JVal, advance: bool) -> JVal {
    let src = jGet(it, "__src__");
    let pos = jIntValue(jGet(it, "__pos__")) as i32;
    let len = jIntValue(jIterLen(src)) as i32;
    if pos < 0 || pos >= len { return JVal::NULL; }
    let v = jIterGet(src, jInt(pos));
    if advance { jSet(it, "__pos__", jInt(pos + 1)); }
    v
}

fn jMakeStream(arr: JVal, mode: i32) -> JVal {
    let s = jObj("java.util.stream.Stream");
    jSet(s, "__src__", arr);
    jSet(s, "__mode__", jInt(mode));
    s
}

fn jGetMapId(recv: JVal) -> u32 {
    if classOf(recv) == "java.util.Map" { jIntValue(jGet(recv, "__map__")) as u32 } else { u32::MAX }
}

pub fn jCall(recv: JVal, method: &'static str, args: &[JVal]) -> JVal {
    if recv.tag == TAG_LAMBDA {
        if method == "call" || method == "invoke" || method == "apply" || method == "accept" || method == "run" || method == "get" {
            return jInvoke(recv, args);
        }
        return JVal::NULL;
    }
    if recv.tag == TAG_METHOD_REF {
        if method == "call" || method == "invoke" || method == "apply" || method == "accept" || method == "run" || method == "get" {
            return jInvoke(recv, args);
        }
    }
    // Array / list builtins.
    if recv.tag == TAG_ARRAY {
        match method {
            "add" | "offer" | "push" => {
                if args.len() >= 2 {
                    let idx = jIntValue(args[0]).max(0) as usize;
                    let val = args[1];
                    let len = arrayLen(recv);
                    if idx <= len && len < ARRAY_ELEMS {
                        let mut k = len;
                        while k > idx {
                            let prev = jArrayGet(recv, jInt((k - 1) as i32));
                            jArraySet(recv, jInt(k as i32), prev);
                            k -= 1;
                        }
                        jArraySet(recv, jInt(idx as i32), val);
                    }
                    return JVal::NULL;
                }
                if let Some(v) = args.first() {
                    let len = arrayLen(recv);
                    let ok = len < ARRAY_ELEMS;
                    jArraySet(recv, jInt(len as i32), *v);
                    return jBool(ok);
                }
                return jBool(false);
            }
            "get" => {
                let i = jIntValue(args.first().copied().unwrap_or(jInt(0)));
                if i >= 0 && (i as usize) < arrayLen(recv) { return jArrayGet(recv, jInt(i as i32)); }
                return JVal::NULL;
            }
            "set" => {
                let idx = args.first().copied().unwrap_or(jInt(0));
                let val = args.get(1).copied().unwrap_or(JVal::NULL);
                let old = jArrayGet(recv, idx);
                jArraySet(recv, idx, val);
                return old;
            }
            "size" | "length" => return jInt(arrayLen(recv) as i32),
            "isEmpty" => return jBool(arrayLen(recv) == 0),
            "clear" => { unsafe { let base = core::ptr::addr_of_mut!(ARRAYS) as *mut ArraySlot; (*base.add(recv.a as usize)).len = 0; } return JVal::NULL; }
            "contains" => {
                let needle = args.first().copied().unwrap_or(JVal::NULL);
                return jBool(jArrayIndexOfVal(recv, needle) >= 0);
            }
            "indexOf" => return jInt(jArrayIndexOfVal(recv, args.first().copied().unwrap_or(JVal::NULL))),
            "lastIndexOf" => {
                let needle = args.first().copied().unwrap_or(JVal::NULL);
                let mut i = arrayLen(recv);
                while i > 0 {
                    i -= 1;
                    if jEquals(jArrayGet(recv, jInt(i as i32)), needle) { return jInt(i as i32); }
                }
                return jInt(-1);
            }
            "remove" => {
                let arg = args.first().copied().unwrap_or(JVal::NULL);
                if arg.tag == TAG_INT || arg.tag == TAG_LONG {
                    let idx = jIntValue(arg).max(0) as usize;
                    return jArrayRemoveAt(recv, idx);
                }
                if arg.tag == TAG_ARRAY {
                    // removeAll / retainAll style collection removal helper.
                    let mut i = 0usize;
                    let mut removed = false;
                    while i < arrayLen(recv) {
                        let hit = jArrayIndexOfVal(arg, jArrayGet(recv, jInt(i as i32))) >= 0;
                        if hit { let _ = jArrayRemoveAt(recv, i); removed = true; } else { i += 1; }
                    }
                    return jBool(removed);
                }
                let idx = jArrayIndexOfVal(recv, arg);
                if idx >= 0 { let _ = jArrayRemoveAt(recv, idx as usize); return jBool(true); }
                return jBool(false);
            }
            "addAll" => {
                if args.len() >= 2 && (args[0].tag == TAG_INT || args[0].tag == TAG_LONG) {
                    let idx = jIntValue(args[0]).max(0) as usize;
                    let other = args[1];
                    let olen = arrayLen(other);
                    let mut i = olen;
                    while i > 0 {
                        i -= 1;
                        let v = jArrayGet(other, jInt(i as i32));
                        let _ = jCall(recv, "add", &[jInt(idx as i32), v]);
                    }
                    return jBool(olen > 0);
                }
                return jArrayAddAll(recv, args.first().copied().unwrap_or(JVal::NULL));
            }
            "removeAll" | "retainAll" => {
                let other = args.first().copied().unwrap_or(jNull());
                let want_retain = method == "retainAll";
                let mut i = 0usize;
                let mut changed = false;
                while i < arrayLen(recv) {
                    let present = jArrayIndexOfVal(other, jArrayGet(recv, jInt(i as i32))) >= 0;
                    if present != want_retain { let _ = jArrayRemoveAt(recv, i); changed = true; } else { i += 1; }
                }
                return jBool(changed);
            }
            "forEach" => {
                let cb = args.first().copied().unwrap_or(jNull());
                let mut i = 0usize;
                while i < arrayLen(recv) {
                    let v = jArrayGet(recv, jInt(i as i32));
                    let _ = jInvoke(cb, &[v]);
                    i += 1;
                }
                return JVal::NULL;
            }
            "iterator" | "listIterator" => return jIteratorObj(recv),
            "toArray" => return recv,
            "subList" => {
                let from = jIntValue(args.first().copied().unwrap_or(jInt(0))).max(0) as usize;
                let to = args.get(1).map(|v| jIntValue(*v).max(0) as usize).unwrap_or(arrayLen(recv));
                let out = allocArray(0);
                let mut i = from;
                while i < to && i < arrayLen(recv) {
                    let v = jArrayGet(recv, jInt(i as i32));
                    jArraySet(out, jInt((i - from) as i32), v);
                    i += 1;
                }
                return out;
            }
            "reverse" => {
                let len = arrayLen(recv);
                let mut i = 0usize;
                while i < len / 2 {
                    let j = len - 1 - i;
                    let a = jArrayGet(recv, jInt(i as i32));
                    let b = jArrayGet(recv, jInt(j as i32));
                    jArraySet(recv, jInt(i as i32), b);
                    jArraySet(recv, jInt(j as i32), a);
                    i += 1;
                }
                return JVal::NULL;
            }
            "sort" => {
                let len = arrayLen(recv);
                let mut i = 1usize;
                while i < len {
                    let key = jArrayGet(recv, jInt(i as i32));
                    let mut j = i;
                    while j > 0 {
                        let prev = jArrayGet(recv, jInt((j - 1) as i32));
                        let cmp = if let Some(cb) = args.first().copied() {
                            jIntValue(jInvoke(cb, &[prev, key]))
                        } else if prev.tag == TAG_STR || key.tag == TAG_STR {
                            let pa = jText(prev);
                            let pb = jText(key);
                            if pa < pb { -1 } else if pa > pb { 1 } else { 0 }
                        } else {
                            let a = jDoubleValue(prev);
                            let b = jDoubleValue(key);
                            if a < b { -1 } else if a > b { 1 } else { 0 }
                        };
                        if cmp <= 0 { break; }
                        jArraySet(recv, jInt(j as i32), prev);
                        j -= 1;
                    }
                    jArraySet(recv, jInt(j as i32), key);
                    i += 1;
                }
                return JVal::NULL;
            }
            "equals" => {
                let other = args.first().copied().unwrap_or(jNull());
                if other.tag != TAG_ARRAY || arrayLen(other) != arrayLen(recv) { return jBool(false); }
                let mut i = 0usize;
                while i < arrayLen(recv) {
                    if !jEquals(jArrayGet(recv, jInt(i as i32)), jArrayGet(other, jInt(i as i32))) { return jBool(false); }
                    i += 1;
                }
                return jBool(true);
            }
            "hashCode" => return jInt(jHashCode(recv)),
            "toString" => {
                let mut s = jStr("[");
                let mut i = 0usize;
                let len = arrayLen(recv);
                while i < len {
                    if i > 0 { s = jConcat(s, jStr(", ")); }
                    s = jConcat(s, jStringOf(jArrayGet(recv, jInt(i as i32))));
                    i += 1;
                }
                return jConcat(s, jStr("]"));
            }
            "stream" | "parallelStream" => return jMakeStream(recv, 0),
            _ => return JVal::NULL,
        }
    }
    let class = classOf(recv);
    if class == "java.util.stream.Stream" {
        let src = jGet(recv, "__src__");
        let slen = arrayLen(src);
        match method {
            "filter" => {
                let cb = args.first().copied().unwrap_or(jNull());
                let out = allocArray(0);
                let mut i = 0usize;
                let mut k = 0i32;
                while i < slen {
                    let v = jArrayGet(src, jInt(i as i32));
                    if jTruthy(jInvoke(cb, &[v])) {
                        jArraySet(out, jInt(k), v);
                        k += 1;
                    }
                    i += 1;
                }
                return jMakeStream(out, 0);
            }
            "map" | "mapToInt" | "mapToLong" | "mapToDouble" | "mapToObj" | "mapToFloat" => {
                let cb = args.first().copied().unwrap_or(jNull());
                let out = allocArray(0);
                let mut i = 0usize;
                while i < slen {
                    let v = jArrayGet(src, jInt(i as i32));
                    jArraySet(out, jInt(i as i32), jInvoke(cb, &[v]));
                    i += 1;
                }
                return jMakeStream(out, 0);
            }
            "flatMap" | "flatMapToInt" => {
                let cb = args.first().copied().unwrap_or(jNull());
                let out = allocArray(0);
                let mut i = 0usize;
                while i < slen {
                    let v = jArrayGet(src, jInt(i as i32));
                    let r = jInvoke(cb, &[v]);
                    let inner = if classOf(r) == "java.util.stream.Stream" { jGet(r, "__src__") } else { r };
                    let inner_len = arrayLen(inner);
                    let mut j = 0usize;
                    while j < inner_len {
                        let x = jArrayGet(inner, jInt(j as i32));
                        let idx = arrayLen(out) as i32;
                        jArraySet(out, jInt(idx), x);
                        j += 1;
                    }
                    i += 1;
                }
                return jMakeStream(out, 0);
            }
            "forEach" | "forEachOrdered" => {
                let cb = args.first().copied().unwrap_or(jNull());
                let mut i = 0usize;
                while i < slen {
                    let v = jArrayGet(src, jInt(i as i32));
                    let _ = jInvoke(cb, &[v]);
                    i += 1;
                }
                return JVal::NULL;
            }
            "collect" => {
                let col = args.first().copied().unwrap_or(jNull());
                let kind = jText(jGet(col, "__collector__"));
                if kind == "joining" {
                    let delim = jText(jGet(col, "__delim__"));
                    let mut out = jStr("");
                    let mut i = 0usize;
                    while i < slen {
                        if i > 0 { out = jConcat(out, jStr(delim)); }
                        out = jConcat(out, jStringOf(jArrayGet(src, jInt(i as i32))));
                        i += 1;
                    }
                    return out;
                }
                if kind == "toMap" {
                    let kf = jGet(col, "__kf__");
                    let vf = jGet(col, "__vf__");
                    let m = jNew("java.util.HashMap", &[]);
                    let mut i = 0usize;
                    while i < slen {
                        let v = jArrayGet(src, jInt(i as i32));
                        let k = jInvoke(kf, &[v]);
                        let mv = jInvoke(vf, &[v]);
                        let _ = jCall(m, "put", &[k, mv]);
                        i += 1;
                    }
                    return m;
                }
                return src;
            }
            "toList" | "toArray" => return src,
            "count" => return jInt(slen as i32),
            "findFirst" | "findAny" => {
                return if slen > 0 { jMakeOptional(jArrayGet(src, jInt(0)), true) } else { jMakeOptional(JVal::NULL, false) };
            }
            "anyMatch" | "allMatch" | "noneMatch" => {
                let cb = args.first().copied().unwrap_or(jNull());
                let mut any = false;
                let mut all = true;
                let mut i = 0usize;
                while i < slen {
                    let ok = jTruthy(jInvoke(cb, &[jArrayGet(src, jInt(i as i32))]));
                    any |= ok;
                    all &= ok;
                    i += 1;
                }
                return jBool(if method == "anyMatch" { any } else if method == "allMatch" { all } else { !any });
            }
            "sorted" => {
                let out = allocArray(0);
                let mut i = 0usize;
                while i < slen { let v = jArrayGet(src, jInt(i as i32)); jArraySet(out, jInt(i as i32), v); i += 1; }
                let _ = jCall(out, "sort", args);
                return jMakeStream(out, 0);
            }
            "limit" | "skip" => {
                let n = jIntValue(args.first().copied().unwrap_or(jInt(0))).max(0) as usize;
                let out = allocArray(0);
                let (start, end) = if method == "limit" { (0usize, n.min(slen)) } else { (n.min(slen), slen) };
                let mut i = start;
                while i < end {
                    let v = jArrayGet(src, jInt(i as i32));
                    jArraySet(out, jInt((i - start) as i32), v);
                    i += 1;
                }
                return jMakeStream(out, 0);
            }
            "distinct" => {
                let out = allocArray(0);
                let mut i = 0usize;
                while i < slen {
                    let v = jArrayGet(src, jInt(i as i32));
                    if jArrayIndexOfVal(out, v) < 0 {
                        let idx = arrayLen(out) as i32;
                        jArraySet(out, jInt(idx), v);
                    }
                    i += 1;
                }
                return jMakeStream(out, 0);
            }
            "reduce" => {
                let (identity, cb, has_id) = if args.len() >= 2 { (args[0], args[1], true) } else { (JVal::NULL, args.first().copied().unwrap_or(jNull()), false) };
                let mut acc = identity;
                let mut started = has_id;
                let mut i = 0usize;
                while i < slen {
                    let v = jArrayGet(src, jInt(i as i32));
                    if !started { acc = v; started = true; } else { acc = jInvoke(cb, &[acc, v]); }
                    i += 1;
                }
                return if has_id { acc } else { jMakeOptional(acc, started) };
            }
            "iterator" => return jIteratorObj(src),
            "min" | "max" => {
                if slen == 0 { return jMakeOptional(JVal::NULL, false); }
                let mut best = jArrayGet(src, jInt(0));
                let cmp = args.first().copied();
                let mut i = 1usize;
                while i < slen {
                    let v = jArrayGet(src, jInt(i as i32));
                    let better = if let Some(c) = cmp {
                        let r = jIntValue(jCall(c, "compare", &[v, best]));
                        if method == "min" { r < 0 } else { r > 0 }
                    } else if method == "min" { jDoubleValue(v) < jDoubleValue(best) } else { jDoubleValue(v) > jDoubleValue(best) };
                    if better { best = v; }
                    i += 1;
                }
                return jMakeOptional(best, true);
            }
            "sum" => {
                let mut total = 0.0f64;
                let mut is_double = false;
                let mut i = 0usize;
                while i < slen {
                    let v = jArrayGet(src, jInt(i as i32));
                    if v.tag == TAG_DOUBLE || v.tag == TAG_FLOAT { is_double = true; }
                    total += jDoubleValue(v);
                    i += 1;
                }
                return if is_double { jDouble(total) } else { jLong(total as i64) };
            }
            "boxed" | "sequential" | "parallel" | "unordered" => return recv,
            _ => {}
        }
    }
    if class == "Minecraft" || class == "MinecraftClient" {
        match method {
            "setScreen" | "openScreen" | "displayGuiScreen" => {
                jSet(recv, "screen", args.first().copied().unwrap_or(JVal::NULL));
                return JVal::NULL;
            }
            "getInstance" => return jClient(),
            "isSingleplayer" | "isLocalServer" | "isDemo" => return jBool(false),
            "getWindow" => {
                let w = jObj("Window");
                jSet(w, "handle", jLong(0));
                jSet(w, "getWidth", jInt(1280));
                jSet(w, "getHeight", jInt(720));
                jSet(w, "getGuiScale", jInt(2));
                return w;
            }
            "getSoundManager" | "getTextureManager" | "getModelManager" | "getBlockRenderer" | "getEntityRenderDispatcher" | "getItemRenderer" => {
                return jObj("ClientService");
            }
            "getDeltaTracker" | "getTimer" => {
                let t = jObj("DeltaTracker");
                jSet(t, "getGameTimeDeltaPartialTick", jFloat(1.0));
                return t;
            }
            "getProfiler" => return jObj("Profiler"),
            _ => {}
        }
    }
    if class == "Profiler" {
        if method == "push" || method == "pop" || method == "popPush" { return JVal::NULL; }
    }
    if class == "DeltaTracker" {
        if method == "getGameTimeDeltaPartialTick" || method == "getRealtimeDeltaTicks" { return jFloat(1.0); }
    }
    if class == "Window" {
        match method {
            "getWidth" | "getGuiScaledWidth" => return jInt(1280),
            "getHeight" | "getGuiScaledHeight" => return jInt(720),
            "getGuiScale" => return jInt(2),
            "getWindow" => return jLong(0),
            _ => {}
        }
    }
    if class == "Registry" {
        match method {
            "getKey" | "getId" => {
                let v = args.first().copied().unwrap_or(jNull());
                if classOf(v) == "ItemStack" {
                    let id = jGet(jGet(v, "item"), "__id__");
                    if id.tag != TAG_NULL { return id; }
                    let id2 = jGet(v, "__id__");
                    if id2.tag != TAG_NULL { return id2; }
                }
                let id = jGet(v, "__id__");
                if id.tag != TAG_NULL { return id; }
                let txt = jText(v);
                if strHas(txt, ":") { return jStaticCall("Identifier", "of", &[jStringOf(v)]); }
                return jIdentVal("minecraft", "air");
            }
            "get" | "getValue" | "getOptional" => {
                let id = args.first().copied().unwrap_or(jNull());
                let item = jObj("Item");
                jSet(item, "__id__", if id.tag == TAG_IDENT { id } else { jIdentVal("minecraft", jText(id)) });
                return item;
            }
            "containsKey" => return jBool(true),
            _ => {}
        }
    }
    if class == "Direction" {
        let d = jIntValue(jGet(recv, "__dir__")) as i32;
        match method {
            "getStepX" => return jInt(if d == 5 { 1 } else if d == 4 { -1 } else { 0 }),
            "getStepY" => return jInt(if d == 1 { 1 } else if d == 0 { -1 } else { 0 }),
            "getStepZ" => return jInt(if d == 3 { 1 } else if d == 2 { -1 } else { 0 }),
            "getOpposite" => return jDirObj(match d { 0 => 1, 1 => 0, 2 => 3, 3 => 2, 4 => 5, _ => 4 }),
            "getClockWise" | "getCounterClockWise" => {
                let n = match method { "getClockWise" => match d { 2 => 5, 5 => 3, 3 => 4, 4 => 2, _ => d },
                    _ => match d { 2 => 4, 4 => 3, 3 => 5, 5 => 2, _ => d } };
                return jDirObj(n);
            }
            "getName" | "getSerializedName" | "toString" => return jStr(jDirName(d)),
            "getAxis" => return jStr(match d { 0 | 1 => "y", 2 | 3 => "z", _ => "x" }),
            "ordinal" => return jInt(d),
            "get2DDataValue" => return jInt(if d >= 2 { d - 2 } else { -1 }),
            "get3DDataValue" => return jInt(d),
            "getY" => return jInt(if d == 2 { 0 } else if d == 3 { 180 } else if d == 4 { 90 } else if d == 5 { -90 } else { 0 }),
            "equals" => return jBool(classOf(args.first().copied().unwrap_or(jNull())) == "Direction"
                && jIntValue(jGet(args.first().copied().unwrap_or(jNull()), "__dir__")) == d as i64),
            "hashCode" => return jInt(d),
            _ => {}
        }
    }
    if class == "BlockPos" || class == "Vec3i" || class == "BlockPos$MutableBlockPos" {
        match method {
            "getX" => return jGet(recv, "x"),
            "getY" => return jGet(recv, "y"),
            "getZ" => return jGet(recv, "z"),
            "get" => {
                let x = jIntValue(jGet(recv, "x"));
                let y = jIntValue(jGet(recv, "y"));
                let z = jIntValue(jGet(recv, "z"));
                let which = args.first().copied().unwrap_or(jNull());
                let a = jIntValue(which) as i32;
                return jInt(if a == 0 || jTruthy(jEq(which, jStr("x"))) || jTruthy(jEq(which, jGet(jStaticGet("Direction", "Axis"), "X"))) { x as i32 } else if a == 1 { y as i32 } else { z as i32 });
            }
            "above" | "below" | "north" | "south" | "east" | "west" => {
                let mut dx = 0i64; let mut dy = 0i64; let mut dz = 0i64;
                let n = args.first().map(|v| jIntValue(*v)).unwrap_or(1);
                match method {
                    "above" => dy = n, "below" => dy = -n, "north" => dz = -n,
                    "south" => dz = n, "east" => dx = n, "west" => dx = -n, _ => {}
                }
                let p = jObj("BlockPos");
                jSet(p, "x", jInt((jIntValue(jGet(recv, "x")) + dx) as i32));
                jSet(p, "y", jInt((jIntValue(jGet(recv, "y")) + dy) as i32));
                jSet(p, "z", jInt((jIntValue(jGet(recv, "z")) + dz) as i32));
                return p;
            }
            "offset" | "relative" | "add" => {
                let (mut dx, mut dy, mut dz) = (0i64, 0i64, 0i64);
                if args.len() == 1 && classOf(args[0]) == "Direction" {
                    let d = jIntValue(jGet(args[0], "__dir__")) as i32;
                    dx = if d == 5 { 1 } else if d == 4 { -1 } else { 0 };
                    dy = if d == 1 { 1 } else if d == 0 { -1 } else { 0 };
                    dz = if d == 3 { 1 } else if d == 2 { -1 } else { 0 };
                } else if args.len() >= 3 {
                    dx = jIntValue(args[0]); dy = jIntValue(args[1]); dz = jIntValue(args[2]);
                } else if args.len() == 1 && classOf(args[0]) == "BlockPos" {
                    dx = jIntValue(jGet(args[0], "x")); dy = jIntValue(jGet(args[0], "y")); dz = jIntValue(jGet(args[0], "z"));
                }
                let p = jObj("BlockPos");
                jSet(p, "x", jInt((jIntValue(jGet(recv, "x")) + dx) as i32));
                jSet(p, "y", jInt((jIntValue(jGet(recv, "y")) + dy) as i32));
                jSet(p, "z", jInt((jIntValue(jGet(recv, "z")) + dz) as i32));
                return p;
            }
            "mutable" | "immutable" => return recv,
            "asLong" => {
                let x = jIntValue(jGet(recv, "x")) & 0x3FFFFFF;
                let y = jIntValue(jGet(recv, "y")) & 0xFFF;
                let z = jIntValue(jGet(recv, "z")) & 0x3FFFFFF;
                return jLong(x | (y << 26) | (z << 38));
            }
            "equals" => {
                let o = args.first().copied().unwrap_or(jNull());
                return jBool(classOf(o) == class && jEquals(jGet(recv, "x"), jGet(o, "x")) && jEquals(jGet(recv, "y"), jGet(o, "y")) && jEquals(jGet(recv, "z"), jGet(o, "z")));
            }
            "hashCode" => return jInt(jHashCode(jGet(recv, "x")).wrapping_mul(31).wrapping_add(jHashCode(jGet(recv, "y"))).wrapping_mul(31).wrapping_add(jHashCode(jGet(recv, "z")))),
            "toString" => return jConcat(jStr("("), jConcat(jStringOf(jGet(recv, "x")), jConcat(jStr(", "), jConcat(jStringOf(jGet(recv, "y")), jConcat(jStr(", "), jConcat(jStringOf(jGet(recv, "z")), jStr(")"))))))),
            "toShortString" => return jConcat(jStringOf(jGet(recv, "x")), jConcat(jStr(", "), jConcat(jStringOf(jGet(recv, "y")), jConcat(jStr(", "), jStringOf(jGet(recv, "z")))))),
            "compareTo" => {
                let o = args.first().copied().unwrap_or(jNull());
                let a = jIntValue(jGet(recv, "y")) - jIntValue(jGet(o, "y"));
                if a != 0 { return jInt(a as i32); }
                let b = jIntValue(jGet(recv, "z")) - jIntValue(jGet(o, "z"));
                if b != 0 { return jInt(b as i32); }
                return jInt((jIntValue(jGet(recv, "x")) - jIntValue(jGet(o, "x"))) as i32);
            }
            _ => {}
        }
    }
    if class == "Vec3" || class == "Vec3d" || class == "Vector3f" || class == "Vec3f" {
        match method {
            "x" | "getX" => return jGet(recv, "x"),
            "y" | "getY" => return jGet(recv, "y"),
            "z" | "getZ" => return jGet(recv, "z"),
            "xRot" | "xrot" => return jFloat(0.0),
            "yRot" | "yrot" => return jFloat(0.0),
            "add" | "addVector" => {
                if args.len() >= 3 {
                    let v = jObj("Vec3");
                    jSet(v, "x", jDouble(jDoubleValue(jGet(recv, "x")) + jDoubleValue(args[0])));
                    jSet(v, "y", jDouble(jDoubleValue(jGet(recv, "y")) + jDoubleValue(args[1])));
                    jSet(v, "z", jDouble(jDoubleValue(jGet(recv, "z")) + jDoubleValue(args[2])));
                    return v;
                }
                let o = args.first().copied().unwrap_or(jNull());
                let v = jObj("Vec3");
                jSet(v, "x", jDouble(jDoubleValue(jGet(recv, "x")) + jDoubleValue(jGet(o, "x"))));
                jSet(v, "y", jDouble(jDoubleValue(jGet(recv, "y")) + jDoubleValue(jGet(o, "y"))));
                jSet(v, "z", jDouble(jDoubleValue(jGet(recv, "z")) + jDoubleValue(jGet(o, "z"))));
                return v;
            }
            "subtract" => {
                let o = args.first().copied().unwrap_or(jNull());
                let v = jObj("Vec3");
                jSet(v, "x", jDouble(jDoubleValue(jGet(recv, "x")) - jDoubleValue(jGet(o, "x"))));
                jSet(v, "y", jDouble(jDoubleValue(jGet(recv, "y")) - jDoubleValue(jGet(o, "y"))));
                jSet(v, "z", jDouble(jDoubleValue(jGet(recv, "z")) - jDoubleValue(jGet(o, "z"))));
                return v;
            }
            "scale" | "multiply" => {
                let s = jDoubleValue(args.first().copied().unwrap_or(jDouble(1.0)));
                let v = jObj("Vec3");
                jSet(v, "x", jDouble(jDoubleValue(jGet(recv, "x")) * s));
                jSet(v, "y", jDouble(jDoubleValue(jGet(recv, "y")) * s));
                jSet(v, "z", jDouble(jDoubleValue(jGet(recv, "z")) * s));
                return v;
            }
            "length" | "lengthVector" => {
                let x = jDoubleValue(jGet(recv, "x")); let y = jDoubleValue(jGet(recv, "y")); let z = jDoubleValue(jGet(recv, "z"));
                return jDouble(sqrt_approx(x * x + y * y + z * z));
            }
            "lengthSqr" | "lengthSquared" => {
                let x = jDoubleValue(jGet(recv, "x")); let y = jDoubleValue(jGet(recv, "y")); let z = jDoubleValue(jGet(recv, "z"));
                return jDouble(x * x + y * y + z * z);
            }
            "distanceTo" | "distanceToSqr" => {
                let o = args.first().copied().unwrap_or(jNull());
                let dx = jDoubleValue(jGet(recv, "x")) - jDoubleValue(jGet(o, "x"));
                let dy = jDoubleValue(jGet(recv, "y")) - jDoubleValue(jGet(o, "y"));
                let dz = jDoubleValue(jGet(recv, "z")) - jDoubleValue(jGet(o, "z"));
                return jDouble(if method == "distanceTo" { sqrt_approx(dx * dx + dy * dy + dz * dz) } else { dx * dx + dy * dy + dz * dz });
            }
            "normalize" => {
                let x = jDoubleValue(jGet(recv, "x")); let y = jDoubleValue(jGet(recv, "y")); let z = jDoubleValue(jGet(recv, "z"));
                let len = sqrt_approx(x * x + y * y + z * z);
                let v = jObj("Vec3");
                if len > 1e-12 {
                    jSet(v, "x", jDouble(x / len)); jSet(v, "y", jDouble(y / len)); jSet(v, "z", jDouble(z / len));
                } else { jSet(v, "x", jDouble(0.0)); jSet(v, "y", jDouble(0.0)); jSet(v, "z", jDouble(0.0)); }
                return v;
            }
            "equals" => {
                let o = args.first().copied().unwrap_or(jNull());
                return jBool(jEquals(jGet(recv, "x"), jGet(o, "x")) && jEquals(jGet(recv, "y"), jGet(o, "y")) && jEquals(jGet(recv, "z"), jGet(o, "z")));
            }
            "hashCode" => return jInt(jHashCode(jGet(recv, "x")).wrapping_mul(31).wrapping_add(jHashCode(jGet(recv, "y"))).wrapping_mul(31).wrapping_add(jHashCode(jGet(recv, "z")))),
            "toString" => return jConcat(jStr("("), jConcat(jStringOf(jGet(recv, "x")), jConcat(jStr(", "), jConcat(jStringOf(jGet(recv, "y")), jConcat(jStr(", "), jConcat(jStringOf(jGet(recv, "z")), jStr(")"))))))),
            _ => {}
        }
    }
    if class == "Block" {
        match method {
            "defaultBlockState" | "defaultState" => {
                let s = jObj("BlockState");
                jSet(s, "block", recv);
                return s;
            }
            "toString" | "getName" => return jStringOf(jGet(recv, "__id__")),
            "equals" => return jEq(jGet(recv, "__id__"), jGet(args.first().copied().unwrap_or(jNull()), "__id__")),
            "hashCode" => return jInt(jHashCode(jGet(recv, "__id__"))),
            _ => {}
        }
    }
    if class == "BlockState" {
        match method {
            "getBlock" => {
                let b = jGet(recv, "block");
                return if b.tag != TAG_NULL { b } else { jGet(jGet(recv, "state"), "block") };
            }
            "getValue" | "get" => return args.get(1).copied().unwrap_or(jInt(0)),
            "isAir" => return jBool(false),
            "is" => {
                let b = args.first().copied().unwrap_or(jNull());
                return jEq(jCall(recv, "getBlock", &[]), b);
            }
            "getProperties" => return allocArray(0),
            "toString" => return jStringOf(jGet(recv, "block")),
            _ => {}
        }
    }
    // Common Minecraft / Java helper methods understood without the host.
    if class == "Player" {
        match method {
            "displayClientMessage" | "sendMessage" | "sendSystemMessage" => {
                let text = args.first().copied().unwrap_or(jStr(""));
                let overlay = args.get(1).map(|v| jTruthy(*v)).unwrap_or(false);
                jEmitText(text, overlay);
                return JVal::NULL;
            }
            "getX" | "getY" | "getZ" | "getHealth" => return jPlayerCoord(method),
            "getMainHandItem" | "getItemBySlot" | "getOffhandItem" => return jHandItem(),
            "isCreative" | "isSpectator" | "isDeadOrDying" | "isSleeping" => return jBool(false),
            "getPosition" | "position" => {
                let v = jObj("Vec3");
                jSet(v, "x", jPlayerCoord("getX"));
                jSet(v, "y", jPlayerCoord("getY"));
                jSet(v, "z", jPlayerCoord("getZ"));
                return v;
            }
            "getYRot" | "getYaw" => return jFloat(0.0),
            "getXRot" | "getPitch" => return jFloat(0.0),
            "getName" | "getDisplayName" | "getScoreboardName" => return jStr("Player"),
            "getUUID" | "getUUIDAsString" => return jStr("00000000-0000-0000-0000-000000000000"),
            "getInventory" => {
                let inv = jObj("Inventory");
                jSet(inv, "selected", jInt(0));
                return inv;
            }
            "level" | "getLevel" | "getWorld" => return jWorld(),
            _ => {}
        }
    }
    if class == "World" {
        match method {
            "getPlayer" | "getLocalPlayer" | "getFirstPlayer" => return jPlayer(),
            _ => {}
        }
    }
    if class == "java.lang.StringBuilder" {
        match method {
            "append" => {
                let val = jGet(recv, "value");
                let mut add = args.first().copied().unwrap_or(jStr(""));
                if add.tag == TAG_CHAR {
                    let c = jIntValue(add) as u8;
                    let mut one = [c];
                    let s = unsafe { storeScratch(&one) };
                    add = jStringPtr(s.as_ptr(), s.len());
                }
                let nv = jConcat(val, add);
                jSet(recv, "value", nv);
                return recv;
            }
            "insert" => {
                if args.len() >= 2 {
                    let idx = jIntValue(args[0]).max(0) as usize;
                    let cur = jText(jGet(recv, "value")).as_bytes();
                    let mut ins = args[1];
                    if ins.tag == TAG_CHAR {
                        let c = jIntValue(ins) as u8;
                        let mut one = [c];
                        let s = unsafe { storeScratch(&one) };
                        ins = jStringPtr(s.as_ptr(), s.len());
                    }
                    let ib = jText(ins).as_bytes();
                    let idx = idx.min(cur.len());
                    let total = cur.len() + ib.len();
                    let dst = unsafe { scratchAlloc(total) };
                    if !dst.is_null() {
                        unsafe {
                            copyBytes(dst, cur.as_ptr(), idx);
                            copyBytes(dst.add(idx), ib.as_ptr(), ib.len());
                            copyBytes(dst.add(idx + ib.len()), cur.as_ptr().add(idx), cur.len() - idx);
                        }
                        jSet(recv, "value", jStringPtr(dst, total));
                    }
                }
                return recv;
            }
            "toString" => return jStringOf(jGet(recv, "value")),
            "length" => return jInt(jText(jGet(recv, "value")).len() as i32),
            "isEmpty" => return jBool(jGet(recv, "value").b == 0),
            "charAt" => {
                let s = jText(jGet(recv, "value")).as_bytes();
                let i = jIntValue(args.first().copied().unwrap_or(jInt(0)));
                return if i >= 0 && (i as usize) < s.len() { jChar(s[i as usize] as u32) } else { jChar(0) };
            }
            "setLength" => {
                let n = jIntValue(args.first().copied().unwrap_or(jInt(0))).max(0) as usize;
                let cur = jText(jGet(recv, "value")).as_bytes();
                if n <= cur.len() {
                    let sub = unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(cur.as_ptr(), n)) };
                    jSet(recv, "value", jStringPtr(sub.as_ptr(), sub.len()));
                } else {
                    let mut out = jStringOf(jGet(recv, "value"));
                    while jText(out).len() < n { out = jConcat(out, jStr("\0")); }
                    jSet(recv, "value", out);
                }
                return JVal::NULL;
            }
            "deleteCharAt" | "delete" => {
                let s = jGet(recv, "value");
                if method == "deleteCharAt" {
                    let idx = jIntValue(args.first().copied().unwrap_or(jInt(0)));
                    let b = jText(s).as_bytes();
                    if idx >= 0 && (idx as usize) < b.len() {
                        let mut out = jStr("");
                        out = jConcat(out, jStringPtr(b.as_ptr(), idx as usize));
                        out = jConcat(out, jStringPtr(unsafe { b.as_ptr().add(idx as usize + 1) }, b.len() - idx as usize - 1));
                        jSet(recv, "value", out);
                    }
                } else if args.len() >= 2 {
                    let a = jIntValue(args[0]).max(0) as usize;
                    let z = jIntValue(args[1]).max(0) as usize;
                    let b = jText(s).as_bytes();
                    let a = a.min(b.len());
                    let z = z.min(b.len()).max(a);
                    let mut out = jStringPtr(b.as_ptr(), a);
                    let tail = jStringPtr(unsafe { b.as_ptr().add(z) }, b.len() - z);
                    out = jConcat(out, tail);
                    jSet(recv, "value", out);
                }
                return recv;
            }
            "reverse" => {
                let b = jText(jGet(recv, "value")).as_bytes();
                let n = b.len();
                let dst = unsafe { scratchAlloc(n) };
                if !dst.is_null() {
                    let mut i = 0usize;
                    while i < n { unsafe { core::ptr::write(dst.add(i), b[n - 1 - i]); } i += 1; }
                    jSet(recv, "value", jStringPtr(dst, n));
                }
                return recv;
            }
            "indexOf" => {
                let hay = jText(jGet(recv, "value"));
                let needle = jText(args.first().copied().unwrap_or(jStr("")));
                return jInt(jBytesIndexOf(hay.as_bytes(), needle.as_bytes(), 0));
            }
            _ => {}
        }
    }
    if class == "java.lang.String" {
        let sb = jText(recv).as_bytes();
        match method {
            "length" => return jInt(sb.len() as i32),
            "isEmpty" => return jBool(sb.is_empty()),
            "isBlank" => {
                let mut i = 0usize;
                while i < sb.len() { if !sb[i].is_ascii_whitespace() { return jBool(false); } i += 1; }
                return jBool(true);
            }
            "equals" => return jEq(recv, args.first().copied().unwrap_or(JVal::NULL)),
            "equalsIgnoreCase" => {
                let other = args.first().copied().unwrap_or(jNull());
                if other.tag != TAG_STR || other.b != recv.b { return jBool(false); }
                let ob = jText(other).as_bytes();
                let mut i = 0usize;
                while i < sb.len() {
                    let a = if sb[i] >= b'A' && sb[i] <= b'Z' { sb[i] + 32 } else { sb[i] };
                    let b = if ob[i] >= b'A' && ob[i] <= b'Z' { ob[i] + 32 } else { ob[i] };
                    if a != b { return jBool(false); }
                    i += 1;
                }
                return jBool(true);
            }
            "contains" => {
                let needle = jText(args.first().copied().unwrap_or(jStr("")));
                return jBool(strHas(jText(recv), needle));
            }
            "startsWith" => {
                let pref = jText(args.first().copied().unwrap_or(jStr(""))).as_bytes();
                let off = args.get(1).map(|v| jIntValue(*v).max(0) as usize).unwrap_or(0);
                if off > sb.len() { return jBool(false); }
                return jBool(jHasPrefix(&sb[off..], pref));
            }
            "endsWith" => {
                let suff = jText(args.first().copied().unwrap_or(jStr(""))).as_bytes();
                return jBool(jHasSuffix(sb, suff));
            }
            "indexOf" => {
                let a = args.first().copied().unwrap_or(jStr(""));
                let from = if args.len() >= 2 { jIntValue(args[1]).max(0) as usize } else { 0 };
                if a.tag == TAG_INT || a.tag == TAG_CHAR {
                    let mut needle = [(jIntValue(a) & 0xFF) as u8];
                    let _ = &mut needle;
                    return jInt(jBytesIndexOf(sb, &needle, from));
                }
                return jInt(jBytesIndexOf(sb, jText(a).as_bytes(), from));
            }
            "lastIndexOf" => {
                let a = args.first().copied().unwrap_or(jStr(""));
                if a.tag == TAG_INT || a.tag == TAG_CHAR {
                    let needle = [(jIntValue(a) & 0xFF) as u8];
                    return jInt(jBytesLastIndexOf(sb, &needle));
                }
                return jInt(jBytesLastIndexOf(sb, jText(a).as_bytes()));
            }
            "toLowerCase" => return jBytesCase(sb, false),
            "toUpperCase" => return jBytesCase(sb, true),
            "trim" | "strip" => {
                let t = trimAscii(jText(recv));
                return jStringPtr(t.as_ptr(), t.len());
            }
            "charAt" => {
                let i = jIntValue(args.first().copied().unwrap_or(jInt(0)));
                if i < 0 || i as usize >= sb.len() { return jChar(0); }
                return jChar(sb[i as usize] as u32);
            }
            "substring" => {
                let s = jText(recv);
                let start = jIntValue(args.first().copied().unwrap_or(jInt(0))).max(0) as usize;
                let end = args.get(1).map(|v| jIntValue(*v).max(0) as usize).unwrap_or(sb.len());
                let start = start.min(sb.len());
                let end = end.min(sb.len()).max(start);
                let sub = unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(sb.as_ptr().add(start), end - start)) };
                return jStringPtr(sub.as_ptr(), sub.len());
            }
            "concat" => {
                let other = args.first().copied().unwrap_or(jStr(""));
                let ob = jText(other).as_bytes();
                let dst = unsafe { scratchAlloc(sb.len() + ob.len()) };
                if dst.is_null() { return jStr(""); }
                unsafe { copyBytes(dst, sb.as_ptr(), sb.len()); copyBytes(dst.add(sb.len()), ob.as_ptr(), ob.len()); }
                return jStringPtr(dst, sb.len() + ob.len());
            }
            "replace" | "replaceAll" | "replaceFirst" => {
                let from = args.first().copied().unwrap_or(jStr(""));
                let to = args.get(1).copied().unwrap_or(jStr(""));
                let fb = if from.tag == TAG_CHAR || from.tag == TAG_INT {
                    let c = (jIntValue(from) & 0xFF) as u8;
                    let mut one = [c];
                    return jBytesReplace(sb, &one, jText(to).as_bytes());
                } else { jText(from).as_bytes() };
                if method == "replaceFirst" {
                    let p = jBytesIndexOf(sb, fb, 0);
                    if p < 0 { return recv; }
                    let p = p as usize;
                    let tb = jText(to).as_bytes();
                    let total = p + tb.len() + (sb.len() - p - fb.len());
                    let dst = unsafe { scratchAlloc(total) };
                    if dst.is_null() { return jStr(""); }
                    unsafe {
                        copyBytes(dst, sb.as_ptr(), p);
                        copyBytes(dst.add(p), tb.as_ptr(), tb.len());
                        copyBytes(dst.add(p + tb.len()), sb.as_ptr().add(p + fb.len()), sb.len() - p - fb.len());
                    }
                    return jStringPtr(dst, total);
                }
                return jBytesReplace(sb, fb, jText(to).as_bytes());
            }
            "split" => {
                let sep = jText(args.first().copied().unwrap_or(jStr(" "))).as_bytes();
                return jBytesSplit(sb, sep);
            }
            "repeat" => {
                let count = jIntValue(args.first().copied().unwrap_or(jInt(0))).max(0) as usize;
                let total = sb.len().saturating_mul(count).min(1 << 20);
                let dst = unsafe { scratchAlloc(total) };
                if dst.is_null() { return jStr(""); }
                let mut k = 0usize;
                while k < count && k * sb.len() < total {
                    unsafe { copyBytes(dst.add(k * sb.len()), sb.as_ptr(), sb.len()); }
                    k += 1;
                }
                return jStringPtr(dst, total);
            }
            "compareTo" | "compareToIgnoreCase" => {
                let other = jText(args.first().copied().unwrap_or(jStr(""))).as_bytes();
                let ign = method == "compareToIgnoreCase";
                let minlen = sb.len().min(other.len());
                let mut i = 0usize;
                while i < minlen {
                    let mut a = sb[i];
                    let mut b = other[i];
                    if ign {
                        if a >= b'A' && a <= b'Z' { a += 32; }
                        if b >= b'A' && b <= b'Z' { b += 32; }
                    }
                    if a != b { return jInt(a as i32 - b as i32); }
                    i += 1;
                }
                return jInt(sb.len() as i32 - other.len() as i32);
            }
            "hashCode" => return jInt(jHashCode(recv)),
            "toCharArray" => {
                let out = allocArray(sb.len());
                let mut i = 0usize;
                while i < sb.len() { jArraySet(out, jInt(i as i32), jChar(sb[i] as u32)); i += 1; }
                return out;
            }
            "getBytes" => {
                let out = allocArray(sb.len());
                let mut i = 0usize;
                while i < sb.len() { jArraySet(out, jInt(i as i32), jInt(sb[i] as i32)); i += 1; }
                return out;
            }
            "toString" | "intern" => return recv,
            _ => return JVal::NULL,
        }
    }
    if class == "java.util.Map" {
        let mid = jIntValue(jGet(recv, "__map__")) as u32;
        match method {
            "put" => {
                let k = args.first().copied().unwrap_or(JVal::NULL);
                let v = args.get(1).copied().unwrap_or(JVal::NULL);
                let old = mapGet(mid, k);
                mapSet(mid, k, v);
                return old;
            }
            "putIfAbsent" => {
                let k = args.first().copied().unwrap_or(JVal::NULL);
                let v = args.get(1).copied().unwrap_or(JVal::NULL);
                let old = mapGet(mid, k);
                if old.tag == TAG_NULL { mapSet(mid, k, v); }
                return old;
            }
            "putAll" => {
                let other = args.first().copied().unwrap_or(jNull());
                let omid = jGetMapId(other);
                if omid != u32::MAX {
                    unsafe {
                        let base = core::ptr::addr_of!(MAPS) as *const MapSlot;
                        let s = &*base.add(omid as usize);
                        let entries = core::ptr::addr_of!(s.entries) as *const MapEntry;
                        let n = s.count.min(MAP_ELEMS);
                        let mut i = 0usize;
                        while i < n {
                            mapSet(mid, (*entries.add(i)).key, (*entries.add(i)).val);
                            i += 1;
                        }
                    }
                }
                return JVal::NULL;
            }
            "get" | "getOrDefault" => {
                let k = args.first().copied().unwrap_or(JVal::NULL);
                let got = mapGet(mid, k);
                if got.tag == TAG_NULL { return args.get(1).copied().unwrap_or(JVal::NULL); }
                return got;
            }
            "containsKey" => return jBool(mapGet(mid, args.first().copied().unwrap_or(JVal::NULL)).tag != TAG_NULL),
            "containsValue" => {
                let needle = args.first().copied().unwrap_or(JVal::NULL);
                if mid as usize >= MAX_MAPS { return jBool(false); }
                unsafe {
                    let base = core::ptr::addr_of!(MAPS) as *const MapSlot;
                    let s = &*base.add(mid as usize);
                    let entries = core::ptr::addr_of!(s.entries) as *const MapEntry;
                    let n = s.count.min(MAP_ELEMS);
                    let mut i = 0usize;
                    while i < n {
                        if jEquals((*entries.add(i)).val, needle) { return jBool(true); }
                        i += 1;
                    }
                }
                return jBool(false);
            }
            "remove" => {
                let k = args.first().copied().unwrap_or(JVal::NULL);
                let old = mapGet(mid, k);
                if args.len() >= 2 && !jEquals(old, args[1]) { return jBool(false); }
                mapSet(mid, k, JVal::NULL);
                if args.len() >= 2 { return jBool(old.tag != TAG_NULL); }
                return old;
            }
            "size" => return jInt(mapSize(mid) as i32),
            "isEmpty" => return jBool(mapSize(mid) == 0),
            "clear" => {
                if (mid as usize) < MAX_MAPS {
                    unsafe {
                        let base = core::ptr::addr_of_mut!(MAPS) as *mut MapSlot;
                        (*base.add(mid as usize)).count = 0;
                    }
                }
                return JVal::NULL;
            }
            "keySet" => return jArrayToList(recv, 0),
            "values" => return jArrayToList(recv, 1),
            "entrySet" => return jArrayToList(recv, 2),
            "forEach" => {
                let cb = args.first().copied().unwrap_or(jNull());
                jMapForEach(recv, cb);
                return JVal::NULL;
            }
            "computeIfAbsent" => {
                let k = args.first().copied().unwrap_or(JVal::NULL);
                let f = args.get(1).copied().unwrap_or(jNull());
                let mut old = mapGet(mid, k);
                if old.tag == TAG_NULL {
                    old = jInvoke(f, &[k, recv]);
                    if old.tag != TAG_NULL { mapSet(mid, k, old); }
                }
                return old;
            }
            "computeIfPresent" => {
                let k = args.first().copied().unwrap_or(JVal::NULL);
                let f = args.get(1).copied().unwrap_or(jNull());
                let old = mapGet(mid, k);
                if old.tag == TAG_NULL { return JVal::NULL; }
                let nv = jInvoke(f, &[k, old]);
                mapSet(mid, k, nv);
                if nv.tag == TAG_NULL { mapSet(mid, k, JVal::NULL); }
                return nv;
            }
            "compute" => {
                let k = args.first().copied().unwrap_or(JVal::NULL);
                let f = args.get(1).copied().unwrap_or(jNull());
                let old = mapGet(mid, k);
                let nv = jInvoke(f, &[k, old]);
                mapSet(mid, k, nv);
                return nv;
            }
            "merge" => {
                let k = args.first().copied().unwrap_or(JVal::NULL);
                let v = args.get(1).copied().unwrap_or(JVal::NULL);
                let f = args.get(2).copied().unwrap_or(jNull());
                let old = mapGet(mid, k);
                let nv = if old.tag == TAG_NULL { v } else { jInvoke(f, &[old, v]) };
                mapSet(mid, k, nv);
                return nv;
            }
            "replace" => {
                let k = args.first().copied().unwrap_or(JVal::NULL);
                let old = mapGet(mid, k);
                if args.len() >= 3 {
                    if jEquals(old, args[1]) { mapSet(mid, k, args[2]); return jBool(true); }
                    return jBool(false);
                }
                let nv = args.get(1).copied().unwrap_or(JVal::NULL);
                mapSet(mid, k, nv);
                return old;
            }
            "replaceAll" => {
                let f = args.first().copied().unwrap_or(jNull());
                if (mid as usize) < MAX_MAPS {
                    unsafe {
                        let base = core::ptr::addr_of_mut!(MAPS) as *mut MapSlot;
                        let s = &mut *base.add(mid as usize);
                        let entries = core::ptr::addr_of_mut!(s.entries) as *mut MapEntry;
                        let n = s.count.min(MAP_ELEMS);
                        let mut i = 0usize;
                        while i < n {
                            let e = &mut *entries.add(i);
                            e.val = jInvoke(f, &[e.key, e.val]);
                            i += 1;
                        }
                    }
                }
                return JVal::NULL;
            }
            "getOrCreate" | "getOrPut" => {
                let k = args.first().copied().unwrap_or(JVal::NULL);
                let mut old = mapGet(mid, k);
                if old.tag == TAG_NULL {
                    old = jInvoke(args.get(1).copied().unwrap_or(jNull()), &[k, recv]);
                    if old.tag != TAG_NULL { mapSet(mid, k, old); }
                }
                return old;
            }
            "equals" => {
                let other = args.first().copied().unwrap_or(jNull());
                let omid = jGetMapId(other);
                if omid == u32::MAX || mapSize(mid) != mapSize(omid) { return jBool(false); }
                unsafe {
                    let base = core::ptr::addr_of!(MAPS) as *const MapSlot;
                    let s = &*base.add(mid as usize);
                    let entries = core::ptr::addr_of!(s.entries) as *const MapEntry;
                    let mut i = 0usize;
                    while i < s.count.min(MAP_ELEMS) {
                        let e = &*entries.add(i);
                        if e.val.tag != TAG_NULL && !jEquals(mapGet(omid, e.key), e.val) { return jBool(false); }
                        i += 1;
                    }
                }
                return jBool(true);
            }
            "hashCode" => return jInt((mapSize(mid) as i32).wrapping_mul(31)),
            _ => {}
        }
    }
    if class == "java.util.Optional" {
        let present = jTruthy(jGet(recv, "__present__"));
        let val = jGet(recv, "__value__");
        match method {
            "isPresent" => return jBool(present),
            "isEmpty" => return jBool(!present),
            "get" | "orElseThrow" => {
                if !present {
                    let ex = jNew("java.util.NoSuchElementException", &[jStr("No value present")]);
                    jSetException(ex);
                    return JVal::NULL;
                }
                return val;
            }
            "orElse" => return if present { val } else { args.first().copied().unwrap_or(JVal::NULL) },
            "orElseGet" => {
                if present { return val; }
                return jInvoke(args.first().copied().unwrap_or(jNull()), &[]);
            }
            "ifPresent" => {
                if present { let _ = jInvoke(args.first().copied().unwrap_or(jNull()), &[val]); }
                return JVal::NULL;
            }
            "filter" => {
                if !present { return recv; }
                let keep = jTruthy(jInvoke(args.first().copied().unwrap_or(jNull()), &[val]));
                return if keep { recv } else { jMakeOptional(JVal::NULL, false) };
            }
            "map" => {
                if !present { return jMakeOptional(JVal::NULL, false); }
                let r = jInvoke(args.first().copied().unwrap_or(jNull()), &[val]);
                return jMakeOptional(r, r.tag != TAG_NULL);
            }
            "flatMap" => {
                if !present { return jMakeOptional(JVal::NULL, false); }
                return jInvoke(args.first().copied().unwrap_or(jNull()), &[val]);
            }
            "or" => {
                if present { return recv; }
                return args.first().copied().unwrap_or_else(|| jMakeOptional(JVal::NULL, false));
            }
            "toString" => {
                if present { return jConcat(jStr("Optional["), jConcat(jStringOf(val), jStr("]"))); }
                return jStr("Optional.empty");
            }
            "equals" => {
                let other = args.first().copied().unwrap_or(jNull());
                if classOf(other) != "java.util.Optional" { return jBool(false); }
                let op = jTruthy(jGet(other, "__present__"));
                if present != op { return jBool(false); }
                if !present { return jBool(true); }
                return jEq(val, jGet(other, "__value__"));
            }
            "hashCode" => return jInt(if present { jHashCode(val) } else { 0 }),
            _ => {}
        }
    }
    if class == "java.util.Iterator" {
        let src = jGet(recv, "__src__");
        match method {
            "hasNext" => {
                let pos = jIntValue(jGet(recv, "__pos__")) as i32;
                let len = jIntValue(jIterLen(src)) as i32;
                return jBool(pos < len);
            }
            "next" => return jIteratorNext(recv, true),
            "remove" => return JVal::NULL,
            "forEachRemaining" => {
                let cb = args.first().copied().unwrap_or(jNull());
                loop {
                    let v = jIteratorNext(recv, true);
                    if v.tag == TAG_NULL { break; }
                    let _ = jInvoke(cb, &[v]);
                }
                return JVal::NULL;
            }
            _ => {}
        }
    }
    if class == "java.util.Map$Entry" {
        match method {
            "getKey" => return jGet(recv, "key"),
            "getValue" => return jGet(recv, "value"),
            "setValue" => {
                let old = jGet(recv, "value");
                jSet(recv, "value", args.first().copied().unwrap_or(JVal::NULL));
                return old;
            }
            "toString" => return jConcat(jStringOf(jGet(recv, "key")), jConcat(jStr("="), jStringOf(jGet(recv, "value")))),
            "equals" => {
                let other = args.first().copied().unwrap_or(jNull());
                return jBool(jEquals(jGet(recv, "key"), jGet(other, "key")) && jEquals(jGet(recv, "value"), jGet(other, "value")));
            }
            "hashCode" => return jInt(jHashCode(jGet(recv, "key")) ^ jHashCode(jGet(recv, "value"))),
            _ => {}
        }
    }
    if class == "Pair" || class == "com.google.common.base.Pair" || class == "com.mojang.datafixers.util.Pair" {
        match method {
            "getLeft" | "getFirst" | "left" | "first" => return jGet(recv, "first"),
            "getRight" | "getSecond" | "right" | "second" => return jGet(recv, "second"),
            "toString" => return jConcat(jStr("("), jConcat(jStringOf(jGet(recv, "first")), jConcat(jStr(", "), jConcat(jStringOf(jGet(recv, "second")), jStr(")"))))),
            "equals" => {
                let o = args.first().copied().unwrap_or(jNull());
                return jBool(jEquals(jGet(recv, "first"), jGet(o, "first")) && jEquals(jGet(recv, "second"), jGet(o, "second")));
            }
            "hashCode" => return jInt(jHashCode(jGet(recv, "first")).wrapping_mul(31).wrapping_add(jHashCode(jGet(recv, "second")))),
            _ => {}
        }
    }
    if class == "java.util.Random" {
        match method {
            "nextInt" => {
                let bound = args.first().map(|v| jIntValue(*v).max(0)).unwrap_or(0);
                return jInt(jRandomNext(recv, bound) as i32);
            }
            "nextLong" => return jLong(jRandomNext(recv, 0)),
            "nextDouble" | "nextFloat" => {
                let r = jRandomNext(recv, 0) & 0x7FFF;
                return if method == "nextDouble" { jDouble(r as f64 / 32768.0) } else { jFloat(r as f32 / 32768.0) };
            }
            "nextBoolean" => return jBool((jRandomNext(recv, 0) & 1) != 0),
            _ => {}
        }
    }
    if class == "ItemStack" {
        match method {
            "isEmpty" | "isBlank" => return jBool(jGet(recv, "item").tag == TAG_NULL || jText(jGet(recv, "__id__")) == "minecraft:air"),
            "getItem" | "item" => return jGet(recv, "item"),
            "getCount" | "count" => return jInt(jIntValue(jGet(recv, "count")).max(0) as i32),
            "setCount" => { jSet(recv, "count", jInt(jIntValue(args.first().copied().unwrap_or(jInt(0))) as i32)); return JVal::NULL; }
            "is" | "isOf" => {
                let what = args.first().copied().unwrap_or(jNull());
                if classOf(what) == "ItemStack" || classOf(what) == "Item" {
                    let a = jGet(recv, "__id__");
                    let b = jGet(what, "__id__");
                    if b.tag != TAG_NULL { return jEq(a, b); }
                    let ai = jGet(recv, "item");
                    return jEq(ai, what);
                }
                return jBool(false);
            }
            "copy" | "copyWithCount" => {
                let c = jNew("ItemStack", &[]);
                jSet(c, "item", jGet(recv, "item"));
                jSet(c, "__id__", jGet(recv, "__id__"));
                jSet(c, "count", if method == "copyWithCount" { args.first().copied().unwrap_or(jInt(1)) } else { jGet(recv, "count") });
                return c;
            }
            "getHoverName" | "getName" => {
                let id = jText(jGet(recv, "__id__"));
                let (_ns, path) = splitColon(id);
                return jStringOf(jStr(path.unwrap_or(id)));
            }
            "getDescriptionId" => return jConcat(jStr("item."), jStringOf(jGet(recv, "__id__"))),
            "toString" => return jConcat(jStringOf(jGet(recv, "count")), jConcat(jStr(" "), jStringOf(jGet(recv, "__id__")))),
            "equals" => {
                let o = args.first().copied().unwrap_or(jNull());
                return jBool(jEquals(jGet(recv, "__id__"), jGet(o, "__id__")) && jEquals(jGet(recv, "count"), jGet(o, "count")));
            }
            "hashCode" => return jInt(jHashCode(jGet(recv, "__id__"))),
            _ => {}
        }
    }
    if class == "Item" {
        match method {
            "toString" | "getDescriptionId" => return jConcat(jStr("item."), jStringOf(jGet(recv, "__id__"))),
            "getName" => return jStringOf(jGet(recv, "__id__")),
            "equals" => return jEq(jGet(recv, "__id__"), jGet(args.first().copied().unwrap_or(jNull()), "__id__")),
            "hashCode" => return jInt(jHashCode(jGet(recv, "__id__"))),
            _ => {}
        }
    }
    if class == "KeyMapping" || class == "KeyBinding" {
        match method {
            "isDown" | "isPressed" => {
                let id = jIntValue(jGet(recv, "__graft_id__"));
                return jBool(id > 0 && input::is_pressed(graft::KeyBindingId { id: id as u32 }));
            }
            "wasPressed" | "consumeClick" => {
                let id = jIntValue(jGet(recv, "__graft_id__"));
                let now = id > 0 && input::is_pressed(graft::KeyBindingId { id: id as u32 });
                let prev = jTruthy(jGet(recv, "__last_pressed__"));
                jSet(recv, "__last_pressed__", jBool(now));
                return jBool(now && !prev);
            }
            "matchesMouse" => {
                let ev = args.first().copied().unwrap_or(jNull());
                let mut btn = jIntValue(jGet(ev, "button"));
                if jGet(ev, "button").tag == TAG_NULL {
                    let f = jCall(ev, "button", &[]);
                    if f.tag != TAG_NULL { btn = jIntValue(f); } else { btn = jIntValue(jGet(ev, "mouseButton")); }
                }
                let want = jIntValue(jGet(recv, "__mouse__"));
                if want >= 0 { return jBool(btn == want); }
                return jBool(false);
            }
            "matches" => {
                let ev = args.first().copied().unwrap_or(jNull());
                let want_key = jIntValue(jGet(recv, "__key__"));
                let mut key = jIntValue(jGet(ev, "keyCode"));
                if jGet(ev, "keyCode").tag == TAG_NULL { key = jIntValue(jGet(ev, "key")); }
                if key == 0 && ev.tag == TAG_INT { key = jIntValue(ev); }
                if key != 0 { return jBool(key == want_key); }
                let mouse = jIntValue(jGet(recv, "__mouse__"));
                if mouse >= 0 {
                    let btn = jIntValue(jGet(ev, "button"));
                    return jBool(btn == mouse);
                }
                return jBool(false);
            }
            "matchesKey" => {
                let a = jIntValue(args.first().copied().unwrap_or(jInt(0)));
                let a = if a == 0 { jIntValue(jGet(args.first().copied().unwrap_or(jNull()), "keyCode")) } else { a };
                return jBool(a != 0 && a == jIntValue(jGet(recv, "__key__")));
            }
            "getKey" => {
                let k = jObj("InputConstants$Key");
                jSet(k, "keyCode", jGet(recv, "__key__"));
                jSet(k, "mouse", jGet(recv, "__mouse__"));
                return k;
            }
            "getTranslatedKeyMessage" | "getDisplayName" | "getKeyName" => return jGet(recv, "__translation__"),
            "getCategory" => return jGet(recv, "__category__"),
            "setKey" => { jSet(recv, "__key__", args.first().copied().unwrap_or(jInt(0))); return JVal::NULL; }
            "toString" => return jGet(recv, "__translation__"),
            _ => {}
        }
    }
    // Minecraft component / identifier conveniences.
    if class == "Identifier" || class == "net.minecraft.resources.Identifier" || class == "net.minecraft.util.Identifier" {
        match method {
            "toString" | "getPath" | "getNamespace" => {
                let ix = recv.a as usize;
                let ident = unsafe {
                    let p = core::ptr::addr_of!(IDENTS) as *const Ident;
                    core::ptr::read(p.add(ix))
                };
                if method == "getPath" {
                    let s = unsafe { core::str::from_utf8_unchecked(ident.path_bytes()) };
                    return jStr(unsafe { core::mem::transmute::<&str, &'static str>(s) });
                }
                if method == "getNamespace" {
                    let s = unsafe { core::str::from_utf8_unchecked(ident.namespace_bytes()) };
                    return jStr(unsafe { core::mem::transmute::<&str, &'static str>(s) });
                }
                return jStr(unsafe {
                    let p = core::ptr::addr_of!(IDENT_TEXTS) as *const &'static str;
                    core::mem::transmute::<&str, &'static str>(core::ptr::read(p.add(ix)))
                });
            }
            "equals" => return jEq(recv, args.first().copied().unwrap_or(JVal::NULL)),
            "withPath" | "withSuffix" | "withPrefix" => return recv,
            _ => {}
        }
    }
    let cls_simple = simpleName(class);
    if looksLikeException(class)
        || cls_simple == "Throwable"
        || cls_simple == "Exception"
        || cls_simple == "RuntimeException"
    {
        match method {
            "getMessage" | "getLocalizedMessage" => return jGet(recv, exceptionMessageField()),
            "toString" => {
                let msg = jGet(recv, exceptionMessageField());
                if msg.tag == TAG_NULL {
                    return jStr(class);
                }
                return jConcat(jStr(cls_simple), jConcat(jStr(": "), msg));
            }
            "getCause" => return jGet(recv, "cause"),
            "printStackTrace" => return JVal::NULL,
            _ => {}
        }
    }
    if let Some(v) = dispatchCall(class, method, recv, args) {
        return v;
    }
    JVal::NULL
}

fn atan_approx(x: f64) -> f64 {
    let ax = if x < 0.0 { -x } else { x };
    let mut z = if ax > 1.0 { 1.5707963267948966 - atan_approx(1.0 / ax) } else {
        let x2 = ax * ax;
        ax * (0.99997726 + x2 * (-0.33262347 + x2 * (0.19354346 + x2 * (-0.11643287 + x2 * (0.05265332 - x2 * 0.01172120)))))
    };
    if x < 0.0 { z = -z; }
    z
}

static mut FAKE_MILLIS: i64 = 1_790_000_000_000;

pub fn jStaticCall(class: &'static str, method: &'static str, args: &[JVal]) -> JVal {
    // JDK math / parsing / common utility methods.
    let simple = simpleName(class);
    if simple == "String" {
        match method {
            "valueOf" => {
                if args.len() <= 1 { return jStringOf(args.first().copied().unwrap_or(jStr(""))); }
                let mut s = jStr("");
                for a in args { s = jConcat(s, *a); }
                return s;
            }
            "format" => {
                if args.is_empty() { return jStr(""); }
                return jStringFormat(jText(args[0]), &args[1..]);
            }
            "join" => {
                if args.is_empty() { return jStr(""); }
                let delim = jText(args[0]);
                let mut s = jStr("");
                let mut first = true;
                if args.len() == 2 && args[1].tag == TAG_ARRAY {
                    let arr = args[1];
                    let mut i = 0usize;
                    while i < arrayLen(arr) {
                        if !first { s = jConcat(s, jStr(delim)); }
                        s = jConcat(s, jStringOf(jArrayGet(arr, jInt(i as i32))));
                        first = false;
                        i += 1;
                    }
                } else {
                    for a in &args[1..] {
                        if !first { s = jConcat(s, jStr(delim)); }
                        s = jConcat(s, jStringOf(*a));
                        first = false;
                    }
                }
                return s;
            }
            "copyValueOf" => return args.first().copied().unwrap_or(jStr("")),
            _ => {}
        }
    }
    if simple == "Objects" {
        match method {
            "equals" | "deepEquals" => return jEq(args.first().copied().unwrap_or(JVal::NULL), args.get(1).copied().unwrap_or(JVal::NULL)),
            "hashCode" => return jInt(args.first().map(|v| jHashCode(*v)).unwrap_or(0)),
            "hash" => {
                let mut h: i32 = 1;
                for a in args { h = h.wrapping_mul(31).wrapping_add(jHashCode(*a)); }
                return jInt(h);
            }
            "isNull" => return jBool(args.first().map(|v| v.tag == TAG_NULL).unwrap_or(true)),
            "nonNull" => return jBool(args.first().map(|v| v.tag != TAG_NULL).unwrap_or(false)),
            "requireNonNull" | "requireNonNullElseGet" => {
                let v = args.first().copied().unwrap_or(JVal::NULL);
                if v.tag == TAG_NULL {
                    let ex = jNew("java.lang.NullPointerException", &[args.get(1).copied().unwrap_or(jStr("required value was null"))]);
                    jSetException(ex);
                    return JVal::NULL;
                }
                return v;
            }
            "requireNonNullElse" => {
                let v = args.first().copied().unwrap_or(JVal::NULL);
                return if v.tag == TAG_NULL { args.get(1).copied().unwrap_or(JVal::NULL) } else { v };
            }
            "toString" => {
                let v = args.first().copied().unwrap_or(jNull());
                return if v.tag == TAG_NULL { jStr(jText(args.get(1).copied().unwrap_or(jStr("null")))) } else { jStringOf(v) };
            }
            _ => {}
        }
    }
    if simple == "Arrays" {
        match method {
            "asList" => {
                if args.len() == 1 && args[0].tag == TAG_ARRAY { return args[0]; }
                return jArrayFrom(args);
            }
            "copyOf" | "copyOfRange" => {
                let src = args.first().copied().unwrap_or(jNull());
                let new_len = args.get(1).map(|v| jIntValue(*v).max(0) as usize).unwrap_or(arrayLen(src));
                let out = allocArray(new_len);
                let from = if method == "copyOfRange" { args.get(1).map(|v| jIntValue(*v).max(0) as usize).unwrap_or(0) } else { 0 };
                let n = if method == "copyOfRange" { args.get(2).map(|v| jIntValue(*v).max(0) as usize).unwrap_or(0).saturating_sub(from) } else { new_len };
                let mut i = 0usize;
                while i < n && from + i < arrayLen(src) && i < new_len {
                    jArraySet(out, jInt(i as i32), jArrayGet(src, jInt((from + i) as i32)));
                    i += 1;
                }
                return out;
            }
            "fill" => {
                let arr = args.first().copied().unwrap_or(jNull());
                let val = args.get(1).copied().unwrap_or(jNull());
                let mut i = 0usize;
                while i < arrayLen(arr) { jArraySet(arr, jInt(i as i32), val); i += 1; }
                return JVal::NULL;
            }
            "equals" => return jEq(args.first().copied().unwrap_or(jNull()), args.get(1).copied().unwrap_or(jNull())),
            "stream" => {
                let a = args.first().copied().unwrap_or(jNull());
                let s = jObj("java.util.stream.Stream");
                jSet(s, "__src__", a);
                return s;
            }
            "toString" => return jStr("[Ljava.lang.Object;"),
            _ => {}
        }
    }
    if simple == "List" || simple == "ImmutableList" || simple == "Sets" || simple == "ImmutableSet"
        || simple == "Lists" || simple == "Set" || simple == "Collection"
    {
        match method {
            "of" | "copyOf" => {
                if args.len() == 1 && args[0].tag == TAG_ARRAY { return args[0]; }
                return jArrayFrom(args);
            }
            "newArrayList" | "newHashSet" | "newLinkedHashSet" | "newLinkedList" => {
                let arr = allocArray(0);
                if let Some(a) = args.first().copied() {
                    if a.tag == TAG_ARRAY { let _ = jArrayAddAll(arr, a); }
                    else if a.tag != TAG_NULL { let _ = jCall(arr, "add", &[a]); }
                }
                return arr;
            }
            "newArrayListWithCapacity" => return allocArray(0),
            "reverse" => {
                let a = args.first().copied().unwrap_or(jNull());
                let _ = jCall(a, "reverse", &[]);
                return JVal::NULL;
            }
            "emptyList" | "emptySet" => return allocArray(0),
            "singletonList" | "singleton" => return jArrayFrom(&args[..args.len().min(1)]),
            _ => {}
        }
    }
    if simple == "Collections" {
        match method {
            "emptyList" | "emptySet" => return allocArray(0),
            "emptyMap" => return jNew("java.util.HashMap", &[]),
            "singletonList" => return jArrayFrom(&args[..args.len().min(1)]),
            "singleton" => return jArrayFrom(&args[..args.len().min(1)]),
            "singletonMap" => {
                let m = jNew("java.util.HashMap", &[]);
                let _ = jCall(m, "put", &[args.first().copied().unwrap_or(jNull()), args.get(1).copied().unwrap_or(jNull())]);
                return m;
            }
            "unmodifiableList" | "unmodifiableSet" | "unmodifiableCollection" | "unmodifiableMap"
            | "synchronizedList" | "synchronizedMap" => return args.first().copied().unwrap_or(jNull()),
            "sort" | "reverse" | "shuffle" => {
                let a = args.first().copied().unwrap_or(jNull());
                return match method {
                    "sort" => jCall(a, "sort", &args[1..]),
                    "reverse" => jCall(a, "reverse", &[]),
                    _ => JVal::NULL,
                };
            }
            "swap" => {
                let a = args.first().copied().unwrap_or(jNull());
                let i = args.get(1).copied().unwrap_or(jInt(0));
                let j = args.get(2).copied().unwrap_or(jInt(0));
                let vi = jArrayGet(a, i);
                let vj = jArrayGet(a, j);
                jArraySet(a, i, vj);
                jArraySet(a, j, vi);
                return JVal::NULL;
            }
            "addAll" => {
                let a = args.first().copied().unwrap_or(jNull());
                let mut ok = true;
                for v in &args[1..] { ok &= jTruthy(jCall(a, "add", &[*v])); }
                return jBool(ok);
            }
            "copy" => {
                let dst = args.first().copied().unwrap_or(jNull());
                let src = args.get(1).copied().unwrap_or(jNull());
                let mut i = 0usize;
                while i < arrayLen(src) {
                    let v = jArrayGet(src, jInt(i as i32));
                    jArraySet(dst, jInt(i as i32), v);
                    i += 1;
                }
                return JVal::NULL;
            }
            "min" | "max" => {
                let a = args.first().copied().unwrap_or(jNull());
                let len = arrayLen(a);
                if len == 0 { return JVal::NULL; }
                let mut best = jArrayGet(a, jInt(0));
                let mut i = 1usize;
                while i < len {
                    let cur = jArrayGet(a, jInt(i as i32));
                    let better = if method == "min" { jTruthy(jLt(cur, best)) } else { jTruthy(jGt(cur, best)) };
                    if better { best = cur; }
                    i += 1;
                }
                return best;
            }
            "frequency" => {
                let a = args.first().copied().unwrap_or(jNull());
                let want = args.get(1).copied().unwrap_or(jNull());
                let mut n = 0i32;
                let mut i = 0usize;
                while i < arrayLen(a) { if jEquals(jArrayGet(a, jInt(i as i32)), want) { n += 1; } i += 1; }
                return jInt(n);
            }
            _ => {}
        }
    }
    if simple == "ImmutableMap" || simple == "Maps" || simple == "Map" || simple == "HashMap" {
        match method {
            "of" | "newHashMap" | "newLinkedHashMap" | "newTreeMap" => {
                let m = if simple == "ImmutableMap" || simple == "Map" {
                    // ImmutableMap.of(k, v, ...)
                    jNew("java.util.HashMap", &[])
                } else {
                    jNew("java.util.HashMap", &[])
                };
                let mut i = 0usize;
                while i + 1 < args.len() {
                    let _ = jCall(m, "put", &[args[i], args[i + 1]]);
                    i += 2;
                }
                return m;
            }
            "copyOf" => {
                if let Some(a) = args.first().copied() { return jNew("java.util.HashMap", &[a]); }
                return jNew("java.util.HashMap", &[]);
            }
            "newHashMapWithExpectedSize" | "builder" => return jNew("java.util.HashMap", &[]),
            "entry" => {
                let e = jObj("java.util.Map$Entry");
                jSet(e, "key", args.first().copied().unwrap_or(jNull()));
                jSet(e, "value", args.get(1).copied().unwrap_or(jNull()));
                return e;
            }
            _ => {}
        }
    }
    if simple == "Optional" {
        match method {
            "of" => return jMakeOptional(args.first().copied().unwrap_or(JVal::NULL), true),
            "ofNullable" => {
                let v = args.first().copied().unwrap_or(JVal::NULL);
                return jMakeOptional(v, v.tag != TAG_NULL);
            }
            "empty" => return jMakeOptional(JVal::NULL, false),
            _ => {}
        }
    }
    if simple == "Pair" && method == "of" {
        let p = jObj("Pair");
        jSet(p, "first", args.first().copied().unwrap_or(JVal::NULL));
        jSet(p, "second", args.get(1).copied().unwrap_or(JVal::NULL));
        return p;
    }
    if simple == "System" {
        match method {
            "currentTimeMillis" => {
                let v = unsafe { FAKE_MILLIS = FAKE_MILLIS.wrapping_add(7); FAKE_MILLIS };
                return jLong(v);
            }
            "nanoTime" => {
                let v = unsafe { FAKE_MILLIS = FAKE_MILLIS.wrapping_add(1); FAKE_MILLIS.wrapping_mul(1_000_000) };
                return jLong(v);
            }
            "arraycopy" => {
                let src = args.first().copied().unwrap_or(jNull());
                let sp = jIntValue(args.get(1).copied().unwrap_or(jInt(0))).max(0) as usize;
                let dst = args.get(2).copied().unwrap_or(jNull());
                let dp = jIntValue(args.get(3).copied().unwrap_or(jInt(0))).max(0) as usize;
                let len = jIntValue(args.get(4).copied().unwrap_or(jInt(0))).max(0) as usize;
                let mut i = 0usize;
                while i < len {
                    let v = jArrayGet(src, jInt((sp + i) as i32));
                    jArraySet(dst, jInt((dp + i) as i32), v);
                    i += 1;
                }
                return JVal::NULL;
            }
            "lineSeparator" => return jStr("\n"),
            "getProperty" | "getenv" => return JVal::NULL,
            "exit" | "gc" => return JVal::NULL,
            _ => {}
        }
    }
    if simple == "Thread" {
        match method {
            "currentThread" => { return jObj("Thread"); }
            "sleep" | "yield" => return JVal::NULL,
            _ => {}
        }
    }
    if simple == "Runtime" && method == "getRuntime" { return jObj("Runtime"); }
    if simple == "Integer" {
        match method {
            "toHexString" => {
                let mut buf = [0u8; 32];
                let mut n = 0usize;
                jPushHex(buf.as_mut_ptr(), &mut n, 32, jIntValue(args.first().copied().unwrap_or(jInt(0))) as u64, false);
                return jBytesToVal(&buf[..n]);
            }
            "compare" => {
                let a = jIntValue(args.first().copied().unwrap_or(jInt(0))) as i32;
                let b = jIntValue(args.get(1).copied().unwrap_or(jInt(0))) as i32;
                return jInt(if a < b { -1 } else if a > b { 1 } else { 0 });
            }
            "compareUnsigned" => {
                let a = jIntValue(args.first().copied().unwrap_or(jInt(0))) as u32;
                let b = jIntValue(args.get(1).copied().unwrap_or(jInt(0))) as u32;
                return jInt(if a < b { -1 } else if a > b { 1 } else { 0 });
            }
            "sum" => return jInt((jIntValue(args.first().copied().unwrap_or(jInt(0))) + jIntValue(args.get(1).copied().unwrap_or(jInt(0)))) as i32),
            "signum" => {
                let a = jIntValue(args.first().copied().unwrap_or(jInt(0)));
                return jInt(if a < 0 { -1 } else if a > 0 { 1 } else { 0 });
            }
            "bitCount" => return jInt((jIntValue(args.first().copied().unwrap_or(jInt(0))) as u32).count_ones() as i32),
            "numberOfLeadingZeros" => return jInt((jIntValue(args.first().copied().unwrap_or(jInt(0))) as u32).leading_zeros() as i32),
            "numberOfTrailingZeros" => return jInt((jIntValue(args.first().copied().unwrap_or(jInt(0))) as u32).trailing_zeros() as i32),
            "toUnsignedString" | "toBinaryString" => return jStringOf(args.first().copied().unwrap_or(jInt(0))),
            "max" | "min" => return jStaticCall("Math", method, args),
            "parseInt" | "valueOf" => {
                let s = trimAscii(jText(args.first().copied().unwrap_or(jInt(0))));
                let mut v = 0i64;
                let mut neg = false;
                let mut i = 0usize;
                let b = s.as_bytes();
                if i < b.len() && (b[i] == b'-' || b[i] == b'+') { neg = b[i] == b'-'; i += 1; }
                // Optional radix from Integer.parseInt(s, radix).
                let radix = args.get(1).map(|x| jIntValue(*x).clamp(2, 36) as u32).unwrap_or(10);
                while i < b.len() {
                    let c = b[i];
                    let d = if c >= b'0' && c <= b'9' { (c - b'0') as u32 }
                        else if c >= b'a' && c <= b'z' { (c - b'a' + 10) as u32 }
                        else if c >= b'A' && c <= b'Z' { (c - b'A' + 10) as u32 } else { break };
                    if d >= radix { break; }
                    v = v.wrapping_mul(radix as i64).wrapping_add(d as i64);
                    i += 1;
                }
                if neg { v = -v; }
                return jInt(v as i32);
            }
            "toString" => return jStringOf(args.first().copied().unwrap_or(jInt(0))),
            _ => {}
        }
    }
    if simple == "Long" {
        match method {
            "compare" => {
                let a = jIntValue(args.first().copied().unwrap_or(jLong(0)));
                let b = jIntValue(args.get(1).copied().unwrap_or(jLong(0)));
                return jInt(if a < b { -1 } else if a > b { 1 } else { 0 });
            }
            "sum" => return jLong(jIntValue(args.first().copied().unwrap_or(jLong(0))).wrapping_add(jIntValue(args.get(1).copied().unwrap_or(jLong(0))))),
            "max" | "min" => return jStaticCall("Math", method, args),
            "toString" => return jStringOf(args.first().copied().unwrap_or(jLong(0))),
            "valueOf" | "parseLong" => {
                let s = trimAscii(jText(args.first().copied().unwrap_or(jLong(0))));
                return jLong(parseI64(s));
            }
            _ => {}
        }
    }
    if simple == "Double" || simple == "Float" {
        match method {
            "isNaN" => return jBool(jDoubleValue(args.first().copied().unwrap_or(jDouble(0.0))).is_nan()),
            "isInfinite" => return jBool(jDoubleValue(args.first().copied().unwrap_or(jDouble(0.0))).is_infinite()),
            "isFinite" => return jBool(jDoubleValue(args.first().copied().unwrap_or(jDouble(0.0))).is_finite()),
            "compare" => {
                let a = jDoubleValue(args.first().copied().unwrap_or(jDouble(0.0)));
                let b = jDoubleValue(args.get(1).copied().unwrap_or(jDouble(0.0)));
                return jInt(if a < b { -1 } else if a > b { 1 } else { 0 });
            }
            "max" | "min" => return jStaticCall("Math", method, args),
            "toString" => return jStringOf(args.first().copied().unwrap_or(jDouble(0.0))),
            "valueOf" | "parseDouble" | "parseFloat" => {
                return jDouble(parseF64(trimAscii(jText(args.first().copied().unwrap_or(jDouble(0.0))))));
            }
            _ => {}
        }
    }
    if simple == "Boolean" {
        match method {
            "logicalAnd" => return jBool(jTruthy(args.first().copied().unwrap_or(jBool(false))) && jTruthy(args.get(1).copied().unwrap_or(jBool(false)))),
            "logicalOr" => return jBool(jTruthy(args.first().copied().unwrap_or(jBool(false))) || jTruthy(args.get(1).copied().unwrap_or(jBool(false)))),
            "logicalXor" => return jBool(jTruthy(args.first().copied().unwrap_or(jBool(false))) ^ jTruthy(args.get(1).copied().unwrap_or(jBool(false)))),
            "compare" => {
                let a = jTruthy(args.first().copied().unwrap_or(jBool(false)));
                let b = jTruthy(args.get(1).copied().unwrap_or(jBool(false)));
                return jInt(if a == b { 0 } else if a { 1 } else { -1 });
            }
            _ => {}
        }
    }
    if simple == "Character" {
        let c = jIntValue(args.first().copied().unwrap_or(jChar(0))) as u32;
        let ch = if c < 128 { c as u8 as char } else { '\0' };
        match method {
            "isDigit" => return jBool(ch.is_ascii_digit()),
            "isLetter" => return jBool(ch.is_ascii_alphabetic()),
            "isLetterOrDigit" => return jBool(ch.is_ascii_alphanumeric()),
            "isWhitespace" | "isSpaceChar" => return jBool(ch.is_ascii_whitespace()),
            "isUpperCase" => return jBool(ch.is_ascii_uppercase()),
            "isLowerCase" => return jBool(ch.is_ascii_lowercase()),
            "toLowerCase" => return jChar(ch.to_ascii_lowercase() as u32),
            "toUpperCase" => return jChar(ch.to_ascii_uppercase() as u32),
            "toString" => {
                let mut b = [ch as u8];
                return jBytesToVal(&mut b);
            }
            _ => {}
        }
    }
    if simple == "Direction" {
        match method {
            "byName" => {
                let name = jText(args.first().copied().unwrap_or(jStr("")));
                let idx = if name == "down" { 0 } else if name == "up" { 1 } else if name == "north" { 2 }
                    else if name == "south" { 3 } else if name == "west" { 4 } else { 5 };
                return jDirObj(idx);
            }
            "values" => {
                let out = allocArray(6);
                let mut i = 0i32;
                while i < 6 { jArraySet(out, jInt(i), jDirObj(i)); i += 1; }
                return out;
            }
            "fromYRot" => {
                let y = jDoubleValue(args.first().copied().unwrap_or(jDouble(0.0)));
                let idx = if y >= -45.0 && y < 45.0 { 3 } else if y >= 45.0 && y < 135.0 { 4 }
                    else if y >= 135.0 || y < -135.0 { 2 } else { 5 };
                return jDirObj(idx);
            }
            "fromDelta" => {
                let dx = jDoubleValue(args.first().copied().unwrap_or(jDouble(0.0)));
                let dy = jDoubleValue(args.get(1).copied().unwrap_or(jDouble(0.0)));
                let dz = jDoubleValue(args.get(2).copied().unwrap_or(jDouble(0.0)));
                let ax = if dx < 0.0 { -dx } else { dx };
                let ay = if dy < 0.0 { -dy } else { dy };
                let az = if dz < 0.0 { -dz } else { dz };
                if ax >= ay && ax >= az { return jDirObj(if dx > 0.0 { 5 } else { 4 }); }
                if ay >= az { return jDirObj(if dy > 0.0 { 1 } else { 0 }); }
                return jDirObj(if dz > 0.0 { 3 } else { 2 });
            }
            "by2DDataValue" => return jDirObj(jIntValue(args.first().copied().unwrap_or(jInt(0))) as i32 + 2),
            "by3DDataValue" => return jDirObj(jIntValue(args.first().copied().unwrap_or(jInt(0))) as i32),
            _ => {}
        }
    }
    if simple == "Minecraft" || simple == "MinecraftClient" {
        if method == "getInstance" { return jClient(); }
    }
    if simple == "Stream" {
        match method {
            "of" => {
                if args.len() == 1 && args[0].tag == TAG_ARRAY { return jMakeStream(args[0], 0); }
                return jMakeStream(jArrayFrom(args), 0);
            }
            "ofNullable" => {
                let v = args.first().copied().unwrap_or(jNull());
                return jMakeStream(if v.tag == TAG_NULL { allocArray(0) } else { jArrayFrom(&[v]) }, 0);
            }
            "empty" => return jMakeStream(allocArray(0), 0),
            "concat" => {
                let out = allocArray(0);
                for a in args {
                    let inner = if classOf(*a) == "java.util.stream.Stream" { jGet(*a, "__src__") } else { *a };
                    let _ = jArrayAddAll(out, inner);
                }
                return jMakeStream(out, 0);
            }
            "iterate" => {
                let seed = args.first().copied().unwrap_or(jInt(0));
                let f = args.get(1).copied().unwrap_or(jNull());
                let out = allocArray(0);
                let mut cur = seed;
                let mut i = 0usize;
                while i < 64 { jArraySet(out, jInt(i as i32), cur); cur = jInvoke(f, &[cur]); i += 1; }
                return jMakeStream(out, 0);
            }
            "generate" => {
                let f = args.first().copied().unwrap_or(jNull());
                let out = allocArray(0);
                let mut i = 0usize;
                while i < 64 { jArraySet(out, jInt(i as i32), jInvoke(f, &[])); i += 1; }
                return jMakeStream(out, 0);
            }
            _ => {}
        }
    }
    if simple == "IntStream" || simple == "LongStream" || simple == "DoubleStream" {
        match method {
            "range" | "rangeClosed" => {
                let a = jIntValue(args.first().copied().unwrap_or(jInt(0)));
                let mut b = jIntValue(args.get(1).copied().unwrap_or(jInt(0)));
                if method == "rangeClosed" { b += 1; }
                let out = allocArray(0);
                let mut x = a;
                let mut i = 0i32;
                while x < b && (i as usize) < ARRAY_ELEMS {
                    jArraySet(out, jInt(i), if simple == "IntStream" { jInt(x as i32) } else { jLong(x) });
                    x += 1; i += 1;
                }
                return jMakeStream(out, 0);
            }
            "of" => return jMakeStream(jArrayFrom(args), 0),
            "empty" => return jMakeStream(allocArray(0), 0),
            _ => {}
        }
    }
    if simple == "Collectors" {
        let c = jObj("Collector");
        if method == "toSet" {
            jSet(c, "__collector__", jStr("toSet"));
        } else if method == "toMap" {
            jSet(c, "__collector__", jStr("toMap"));
            jSet(c, "__kf__", args.first().copied().unwrap_or(jNull()));
            jSet(c, "__vf__", args.get(1).copied().unwrap_or(jNull()));
        } else if method == "joining" {
            jSet(c, "__collector__", jStr("joining"));
            jSet(c, "__delim__", args.first().copied().unwrap_or(jStr("")));
        } else {
            jSet(c, "__collector__", jStr("toList"));
        }
        return c;
    }
    if simple == "Math" {
        let a = args.first().copied().unwrap_or(jDouble(0.0));
        let b = args.get(1).copied().unwrap_or(jDouble(0.0));
        match method {
            "max" => return if isFloat(a) || isFloat(b) { jDouble(jDoubleValue(a).max(jDoubleValue(b))) } else { jLong(jIntValue(a).max(jIntValue(b))) },
            "min" => return if isFloat(a) || isFloat(b) { jDouble(jDoubleValue(a).min(jDoubleValue(b))) } else { jLong(jIntValue(a).min(jIntValue(b))) },
            "abs" => return if isFloat(a) { jDouble(jDoubleValue(a).abs()) } else if a.tag == TAG_LONG { jLong(jIntValue(a).abs()) } else { jInt(jIntValue(a).abs() as i32) },
            "floor" => return jDouble(libm_floor(jDoubleValue(a))),
            "ceil" => return jDouble(libm_ceil(jDoubleValue(a))),
            "round" => return jLong(jDoubleValue(a).round_compat() as i64),
            "sqrt" => return jDouble(sqrt_approx(jDoubleValue(a))),
            "pow" => return jDouble(pow_approx(jDoubleValue(a), jDoubleValue(b))),
            "signum" => {
                let x = jDoubleValue(a);
                return if isFloat(a) { jDouble(if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { x }) }
                    else if a.tag == TAG_LONG { jLong(jIntValue(a).signum()) } else { jInt((jIntValue(a) as i32).signum()) };
            }
            "floorMod" => {
                let x = jIntValue(a);
                let y = jIntValue(b);
                if y == 0 { return jInt(0); }
                let mut r = x % y;
                if (r != 0) && ((r < 0) != (y < 0)) { r += y; }
                return if isLong(a) || isLong(b) { jLong(r) } else { jInt(r as i32) };
            }
            "clamp" => {
                let v = jDoubleValue(a);
                let lo = args.get(1).map(|x| jDoubleValue(*x)).unwrap_or(0.0);
                let hi = args.get(2).map(|x| jDoubleValue(*x)).unwrap_or(0.0);
                let r = if v < lo { lo } else if v > hi { hi } else { v };
                return if isFloat(a) || isFloat(b) { jDouble(r) } else if a.tag == TAG_LONG { jLong(r as i64) } else { jInt(r as i32) };
            }
            "toRadians" => return jDouble(jDoubleValue(a) * 0.017453292519943295),
            "toDegrees" => return jDouble(jDoubleValue(a) * 57.29577951308232),
            "hypot" => {
                let x = jDoubleValue(a); let y = jDoubleValue(b);
                return jDouble(sqrt_approx(x * x + y * y));
            }
            "sin" => {
                let x = jDoubleValue(a);
                let mut t = x % 6.283185307179586;
                if t > 3.141592653589793 { t -= 6.283185307179586; }
                let x2 = t * t;
                return jDouble(t * (1.0 - x2 / 6.0 + x2 * x2 / 120.0 - x2 * x2 * x2 / 5040.0 + x2 * x2 * x2 * x2 / 362880.0));
            }
            "cos" => {
                let x = jDoubleValue(a);
                let mut t = x % 6.283185307179586;
                if t > 3.141592653589793 { t -= 6.283185307179586; }
                let x2 = t * t;
                return jDouble(1.0 - x2 / 2.0 + x2 * x2 / 24.0 - x2 * x2 * x2 / 720.0 + x2 * x2 * x2 * x2 / 40320.0);
            }
            "atan2" => {
                let y = jDoubleValue(a); let x = jDoubleValue(b);
                // Fast approximation good enough for HUD angle math.
                let ax = if x < 0.0 { -x } else { x };
                let ay = if y < 0.0 { -y } else { y };
                let z = if ax < 1e-12 { 1.5707963267948966 } else { atan_approx(ay / ax) };
                let r = if x < 0.0 { 3.141592653589793 - z } else { z };
                return jDouble(if y < 0.0 { -r } else { r });
            }
            _ => {}
        }
    }
    if simple == "Integer" {
        match method {
            "parseInt" | "valueOf" => return jInt(parseI64(trimAscii(jText(args.first().copied().unwrap_or(jInt(0))))) as i32),
            "max" | "min" => return jStaticCall("Math", method, args),
            "toString" => return jStringOf(args.first().copied().unwrap_or(jInt(0))),
            _ => {}
        }
    }
    if simple == "Long" {
        match method {
            "parseLong" | "valueOf" => return jLong(parseI64(trimAscii(jText(args.first().copied().unwrap_or(jLong(0)))))),
            "toString" => return jStringOf(args.first().copied().unwrap_or(jLong(0))),
            _ => {}
        }
    }
    if simple == "Double" || simple == "Float" {
        match method {
            "parseDouble" | "parseFloat" | "valueOf" => return jDouble(parseF64(trimAscii(jText(args.first().copied().unwrap_or(jDouble(0.0)))))),
            "toString" => return jStringOf(args.first().copied().unwrap_or(jDouble(0.0))),
            _ => {}
        }
    }
    if simple == "Boolean" {
        match method {
            "parseBoolean" | "valueOf" => {
                let s = jText(args.first().copied().unwrap_or(jBool(false)));
                return jBool(s.eq_ignore_ascii_case("true"));
            }
            "toString" => return jStringOf(args.first().copied().unwrap_or(jBool(false))),
            _ => {}
        }
    }
    if simple == "String" {
        match method {
            "valueOf" | "format" => return jStringOf(args.first().copied().unwrap_or(jStr(""))),
            _ => {}
        }
    }
    if simple == "Objects" && method == "equals" {
        return jEq(args.first().copied().unwrap_or(JVal::NULL), args.get(1).copied().unwrap_or(JVal::NULL));
    }
    if simple == "System" && method == "currentTimeMillis" {
        return jLong(0);
    }
    if simple == "Identifier" || class.ends_with(".Identifier") {
        match method {
            "of" | "fromNamespaceAndPath" | "tryParse" => {
                let a = args.first().copied().unwrap_or(jStr("minecraft"));
                let b = args.get(1).copied().unwrap_or(jStr(""));
                if args.len() >= 2 {
                    return jIdentVal(jText(a), jText(b));
                }
                // single-string `Identifier.of("ns:path")`
                let s = jText(a);
                let (ns_raw, path_opt) = splitColon(s);
                let ns = if ns_raw.is_empty() { "minecraft" } else { ns_raw };
                let path = path_opt.unwrap_or(s);
                return jIdentVal(ns, path);
            }
            _ => {}
        }
    }
    if simple == "Minecraft" && method == "getInstance" {
        return jClient();
    }
    if simple == "FabricLoader" && method == "getInstance" {
        return jObj("FabricLoader");
    }
    if simple == "Component" || simple == "Text" {
        match method {
            "literal" | "translatable" | "empty" | "nullToEmpty" => {
                let v = args.first().copied().unwrap_or(jStr(""));
                return jStringOf(v);
            }
            _ => {}
        }
    }
    if simple == "KeyBindingHelper" && method == "registerKeyBinding" {
        return jRegisterKeyBinding(args.first().copied().unwrap_or(JVal::NULL));
    }
    if simple == "HudElementRegistry" {
        // descriptor registration; kept as metadata call
        return jBool(true);
    }
    if simple == "ClientTickEvents" || simple == "ServerTickEvents" {
        return jBool(true);
    }
    if class == "FabricLoader" || simple == "FabricLoader" {
        if method == "isModLoaded" {
            return jBool(false);
        }
        if method == "getInstance" {
            return jObj("FabricLoader");
        }
    }
    if let Some(v) = dispatchCall(class, method, JVal::NULL, args) {
        return v;
    }
    JVal::NULL
}

fn jEmitText(v: JVal, overlay: bool) {
    let s = jText(v);
    if overlay {
        let _ = debug::overlay_line(s);
    } else {
        let _ = chat::send_str(s);
    }
}

pub fn jSendChat(v: JVal) -> JVal {
    let _ = chat::send_str(jText(v));
    jBool(true)
}

pub fn jOverlayLine(v: JVal) -> JVal {
    let _ = debug::overlay_line(jText(v));
    jBool(true)
}

pub fn jEmitComponent(v: JVal, overlay: bool) -> JVal {
    jEmitText(v, overlay);
    JVal::NULL
}

// ---------------------------------------------------------------------------
// Identifiers
// ---------------------------------------------------------------------------

const MAX_IDENTS: usize = 1024;
static mut IDENTS: [Ident; MAX_IDENTS] = [Ident::empty(); MAX_IDENTS];
static mut IDENT_TEXTS: [&'static str; MAX_IDENTS] = [""; MAX_IDENTS];
static mut IDENT_NEXT: usize = 0;

pub fn jIdentVal(namespace: &'static str, path: &'static str) -> JVal {
    unsafe {
        let idx = IDENT_NEXT % MAX_IDENTS;
        IDENT_NEXT = IDENT_NEXT.wrapping_add(1);
        let ip = core::ptr::addr_of_mut!(IDENTS) as *mut Ident;
        core::ptr::write(ip.add(idx), Ident::new(namespace, path));
        let tp = core::ptr::addr_of_mut!(IDENT_TEXTS) as *mut &'static str;
        core::ptr::write(tp.add(idx), jConcatStrs(namespace, ":", path));
        JVal { tag: TAG_IDENT, flags: 0, a: idx as u64, b: 0 }
    }
}

fn jConcatStrs(a: &'static str, sep: &'static str, b: &'static str) -> &'static str {
    let mut tmp = [0u8; 128];
    let tp = tmp.as_mut_ptr();
    let mut n = 0usize;
    for s in [a, sep, b] {
        for &x in s.as_bytes() {
            if n < 128 { unsafe { core::ptr::write(tp.add(n), x); } n += 1; }
        }
    }
    unsafe { storeScratch(core::slice::from_raw_parts(tp, n)) }
}

// ---------------------------------------------------------------------------
// Static fields, maps, host handles, callbacks
// ---------------------------------------------------------------------------

const MAX_STATICS: usize = 4096;
#[derive(Clone, Copy)]
struct StaticSlot {
    key_hash: u64,
    val: JVal,
}
const EMPTY_STATIC: StaticSlot = StaticSlot { key_hash: 0, val: JVal::NULL };
static mut STATICS: [StaticSlot; MAX_STATICS] = [EMPTY_STATIC; MAX_STATICS];

fn staticKeyHash(class: &str, field: &str) -> u64 {
    // FNV-1a over class + '#' + field; avoids consuming the temporary string arena.
    let mut h: u64 = 0xcbf29ce484222325;
    let mut i = 0usize;
    for &b in class.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
        i += 1;
    }
    h ^= b'#' as u64;
    h = h.wrapping_mul(0x100000001b3);
    let _ = i;
    for &b in field.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    if h == 0 { 1 } else { h }
}

fn jDirObj(idx: i32) -> JVal {
    let o = jObj("Direction");
    jSet(o, "__dir__", jInt(idx % 6));
    o
}

fn jDirName(idx: i32) -> &'static str {
    match idx % 6 {
        0 => "down",
        1 => "up",
        2 => "north",
        3 => "south",
        4 => "west",
        _ => "east",
    }
}

pub fn jStaticGet(class: &'static str, field: &'static str) -> JVal {
    let key = staticKeyHash(class, field);
    unsafe {
        let base = core::ptr::addr_of!(STATICS) as *const StaticSlot;
        for i in 0..MAX_STATICS {
            if (*base.add(i)).key_hash == key {
                return (*base.add(i)).val;
            }
        }
    }
    let simple = simpleName(class);
    if simple == "Integer" {
        match field {
            "MAX_VALUE" => return jInt(i32::MAX),
            "MIN_VALUE" => return jInt(i32::MIN),
            "SIZE" => return jInt(32),
            _ => {}
        }
    }
    if simple == "Long" {
        match field {
            "MAX_VALUE" => return jLong(i64::MAX),
            "MIN_VALUE" => return jLong(i64::MIN),
            _ => {}
        }
    }
    if simple == "Double" || simple == "Float" {
        match field {
            "MAX_VALUE" => return jDouble(f64::MAX),
            "MIN_VALUE" => return jDouble(f64::MIN_POSITIVE),
            "POSITIVE_INFINITY" => return jDouble(f64::INFINITY),
            "NEGATIVE_INFINITY" => return jDouble(f64::NEG_INFINITY),
            "NaN" => return jDouble(f64::NAN),
            _ => {}
        }
    }
    if simple == "Boolean" {
        if field == "TRUE" { return jBool(true); }
        if field == "FALSE" { return jBool(false); }
    }
    if simple == "Character" {
        match field {
            "MAX_VALUE" => return jChar(0xFFFF),
            "MIN_VALUE" => return jChar(0),
            _ => {}
        }
    }
    if simple == "Items" || simple == "Item" && field == "EMPTY" {
        let id_text = jBytesToVal(field.as_bytes());
        let lower = jText(jBytesCase(jText(id_text).as_bytes(), false));
        let item = jObj("Item");
        jSet(item, "__id__", jIdentVal("minecraft", lower));
        jSet(item, "toString", jStringPtr(lower.as_ptr(), lower.len()));
        return item;
    }
    if simple == "Blocks" {
        let lower = jText(jBytesCase(field.as_bytes(), false));
        let b = jObj("Block");
        jSet(b, "__id__", jIdentVal("minecraft", lower));
        return b;
    }
    if simple == "ItemStack" && field == "EMPTY" {
        let st = jObj("ItemStack");
        jSet(st, "__id__", jStr(""));
        jSet(st, "count", jInt(0));
        return st;
    }
    if simple == "BuiltInRegistries" {
        let reg = jObj("Registry");
        jSet(reg, "__registry__", jStr(field));
        return reg;
    }
    if simple == "Direction" || class == "Direction" {
        let idx = match field {
            "DOWN" => Some(0), "UP" => Some(1), "NORTH" => Some(2),
            "SOUTH" => Some(3), "WEST" => Some(4), "EAST" => Some(5),
            _ => None,
        };
        if let Some(i) = idx { return jDirObj(i); }
    }
    if field == "EMPTY" {
        return jObj(class);
    }
    jNull()
}

pub fn jStaticSet(class: &'static str, field: &'static str, val: JVal) -> JVal {
    let key = staticKeyHash(class, field);
    unsafe {
        let base = core::ptr::addr_of_mut!(STATICS) as *mut StaticSlot;
        for i in 0..MAX_STATICS {
            if (*base.add(i)).key_hash == key {
                (*base.add(i)).val = val;
                return val;
            }
        }
        for i in 0..MAX_STATICS {
            if (*base.add(i)).key_hash == 0 {
                (*base.add(i)).key_hash = key;
                (*base.add(i)).val = val;
                break;
            }
        }
    }
    val
}

const MAX_MAPS: usize = 384;
const MAP_ELEMS: usize = 96;
#[derive(Clone, Copy)]
struct MapEntry {
    key: JVal,
    val: JVal,
}
const EMPTY_MAP_ENTRY: MapEntry = MapEntry { key: JVal::NULL, val: JVal::NULL };
#[derive(Clone, Copy)]
struct MapSlot {
    used: bool,
    count: usize,
    entries: [MapEntry; MAP_ELEMS],
}
const EMPTY_MAP: MapSlot = MapSlot { used: false, count: 0, entries: [EMPTY_MAP_ENTRY; MAP_ELEMS] };
static mut MAPS: [MapSlot; MAX_MAPS] = [EMPTY_MAP; MAX_MAPS];

fn allocMap() -> i32 {
    unsafe {
        let base = core::ptr::addr_of_mut!(MAPS) as *mut MapSlot;
        for i in 0..MAX_MAPS {
            if !(*base.add(i)).used {
                (*base.add(i)).used = true;
                (*base.add(i)).count = 0;
                let entries = core::ptr::addr_of_mut!((*base.add(i)).entries) as *mut MapEntry;
                for j in 0..MAP_ELEMS { core::ptr::write(entries.add(j), EMPTY_MAP_ENTRY); }
                return i as i32;
            }
        }
    }
    0
}

fn mapGet(id: u32, key: JVal) -> JVal {
    if id as usize >= MAX_MAPS { return JVal::NULL; }
    unsafe {
        let base = core::ptr::addr_of!(MAPS) as *const MapSlot;
        let s = &*base.add(id as usize);
        let entries = core::ptr::addr_of!(s.entries) as *const MapEntry;
        for i in 0..s.count {
            let e = &*entries.add(i);
            if jEquals(e.key, key) { return e.val; }
        }
    }
    JVal::NULL
}

fn mapSet(id: u32, key: JVal, val: JVal) {
    if id as usize >= MAX_MAPS { return; }
    unsafe {
        let base = core::ptr::addr_of_mut!(MAPS) as *mut MapSlot;
        let s = &mut *base.add(id as usize);
        let entries = core::ptr::addr_of_mut!(s.entries) as *mut MapEntry;
        for i in 0..s.count {
            let e = &mut *entries.add(i);
            if jEquals(e.key, key) {
                e.val = val;
                return;
            }
        }
        if s.count < MAP_ELEMS {
            core::ptr::write(entries.add(s.count), MapEntry { key, val });
            s.count += 1;
        }
    }
}

fn mapSize(id: u32) -> usize {
    if id as usize >= MAX_MAPS { return 0; }
    unsafe {
        let base = core::ptr::addr_of!(MAPS) as *const MapSlot;
        (*base.add(id as usize)).count
    }
}

pub fn jClient() -> JVal { jObj("Minecraft") }

fn jKeyMapping(mouse: i32, key: i32, translation: &'static str) -> JVal {
    let kb = jObj("KeyMapping");
    jSet(kb, "__translation__", jStr(translation));
    jSet(kb, "__category__", jStr("key.categories.movement"));
    jSet(kb, "__key__", jInt(key));
    jSet(kb, "__mouse__", jInt(mouse));
    kb
}

fn jMinecraftOptions() -> JVal {
    let o = jObj("Options");
    jSet(o, "keyUse", jKeyMapping(1, 0, "key.use"));
    jSet(o, "keyAttack", jKeyMapping(0, 0, "key.attack"));
    jSet(o, "keyPickItem", jKeyMapping(2, 0, "key.pickItem"));
    jSet(o, "keyScreenshot", jKeyMapping(-1, 291, "key.screenshot"));
    jSet(o, "keyInventory", jKeyMapping(-1, 69, "key.inventory"));
    jSet(o, "keyChat", jKeyMapping(-1, 84, "key.chat"));
    jSet(o, "keyCommand", jKeyMapping(-1, 47, "key.command"));
    jSet(o, "keyJump", jKeyMapping(-1, 32, "key.jump"));
    jSet(o, "keySneak", jKeyMapping(-1, 340, "key.sneak"));
    jSet(o, "keySprint", jKeyMapping(-1, 341, "key.sprint"));
    jSet(o, "keyForward", jKeyMapping(-1, 87, "key.forward"));
    jSet(o, "keyLeft", jKeyMapping(-1, 65, "key.left"));
    jSet(o, "keyBack", jKeyMapping(-1, 83, "key.back"));
    jSet(o, "keyRight", jKeyMapping(-1, 68, "key.right"));
    o
}

fn jHandItem() -> JVal {
    // The Graft ABI currently exposes no held-item query.  Return an empty
    // stack rather than inventing an item, so `ItemStack.isEmpty()` stays
    // truthful until a host API exists for this.
    let st = jNew("ItemStack", &[]);
    jSet(st, "item", JVal::NULL);
    jSet(st, "__id__", jStr(""));
    jSet(st, "count", jInt(0));
    st
}

pub fn jPlayer() -> JVal {
    let obj = jObj("Player");
    if let Ok(p) = graft::player::current() {
        jSet(obj, "__player_id__", jLong(p.entity.id as i64));
        jSet(obj, "__player_gen__", jInt(p.entity.generation as i32));
    }
    obj
}

pub fn jWorld() -> JVal {
    let obj = jObj("World");
    if let Ok(w) = graft::world::current() {
        jSet(obj, "__world_id__", jLong(w.id as i64));
        jSet(obj, "__world_gen__", jInt(w.generation as i32));
    }
    obj
}

fn jPlayerCoord(method: &str) -> JVal {
    if let Ok(p) = graft::player::current() {
        if let Ok(info) = p.info() {
            return match method {
                "getX" => jDouble(info.x),
                "getY" => jDouble(info.y),
                "getZ" => jDouble(info.z),
                "getHealth" => jFloat(info.health),
                _ => jDouble(0.0),
            };
        }
    }
    jDouble(0.0)
}

pub fn jModLoaded(_name: &'static str) -> JVal { jBool(false) }

static mut KEY_BIND_SEQ: u32 = 0;

pub fn jRegisterKeyBinding(kb: JVal) -> JVal {
    if kb.tag != TAG_OBJ { return kb; }
    let desc = jText(jGet(kb, "__translation__"));
    let cat = jText(jGet(kb, "__category__"));
    let key = jIntValue(jGet(kb, "__key__")).max(0) as u32;
    let seq = unsafe { KEY_BIND_SEQ = KEY_BIND_SEQ.wrapping_add(1); KEY_BIND_SEQ };
    let path_text = jConcat(jStr("kb_"), jInt(seq as i32));
    let path = sanitizePath(jText(path_text));
    let _ = desc;
    let _ = cat;
    match input::KeyBinding::new("java2rs", path, "key.java2rs.binding", "category.java2rs", key).register() {
        Ok(id) => jSet(kb, "__graft_id__", jInt(id.id as i32)),
        Err(_) => jSet(kb, "__graft_id__", jInt(0)),
    };
    kb
}

fn sanitizePath(s: &str) -> &'static str {
    let mut tmp = [b'_'; 48];
    let tp = tmp.as_mut_ptr();
    let mut n = 0usize;
    for &b in s.as_bytes() {
        if n >= 48 { break; }
        let ok = b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.' || b == b'/';
        unsafe { core::ptr::write(tp.add(n), if ok { b } else { b'_' }); }
        n += 1;
    }
    if n == 0 { unsafe { core::ptr::write(tp, b'k'); } n = 1; }
    unsafe { storeScratch(core::slice::from_raw_parts(tp, n)) }
}

pub fn jNewKeyBinding(translation: JVal, category: JVal, key: JVal) -> JVal {
    let obj = jObj("KeyBinding");
    jSet(obj, "__translation__", jStringOf(translation));
    jSet(obj, "__category__", jStringOf(category));
    jSet(obj, "__key__", jInt(jIntValue(key) as i32));
    obj
}

// Tick callbacks routed through graft-api's real event subscription.
const MAX_TICK_CALLBACKS: usize = 64;
static mut TICK_CALLBACKS: [JVal; MAX_TICK_CALLBACKS] = [JVal::NULL; MAX_TICK_CALLBACKS];
static mut TICK_COUNT: usize = 0;

unsafe extern "C" fn tickTrampoline(_payload: *const EventPayload, _user: *mut c_void) {
    unsafe {
        let base = core::ptr::addr_of!(TICK_CALLBACKS) as *const JVal;
        for i in 0..TICK_COUNT {
            let cb = *base.add(i);
            if cb.tag != TAG_NULL {
                let _ = jInvoke(cb, &[jClient()]);
            }
        }
    }
}

fn installTick(cb: JVal, server: bool) {
    unsafe {
        if TICK_COUNT < MAX_TICK_CALLBACKS {
            let base = core::ptr::addr_of_mut!(TICK_CALLBACKS) as *mut JVal;
            *base.add(TICK_COUNT) = cb;
            TICK_COUNT += 1;
        }
    }
    let f: EventCallback = tickTrampoline;
    if server {
        let _ = event::on_server_tick_end(0, f, null_mut());
    } else {
        let _ = event::on_client_tick_end(0, f, null_mut());
    }
}

pub fn jOnClientTick(cb: JVal) -> JVal {
    installTick(cb, false);
    jBool(true)
}

pub fn jOnServerTick(cb: JVal) -> JVal {
    installTick(cb, true);
    jBool(true)
}

const MAX_LIFECYCLE_CALLBACKS: usize = 24;
static mut STARTED_CBS: [JVal; MAX_LIFECYCLE_CALLBACKS] = [JVal::NULL; MAX_LIFECYCLE_CALLBACKS];
static mut STARTED_COUNT: usize = 0;
static mut STOPPING_CBS: [JVal; MAX_LIFECYCLE_CALLBACKS] = [JVal::NULL; MAX_LIFECYCLE_CALLBACKS];
static mut STOPPING_COUNT: usize = 0;
static mut CHAT_CBS: [JVal; MAX_LIFECYCLE_CALLBACKS] = [JVal::NULL; MAX_LIFECYCLE_CALLBACKS];
static mut CHAT_COUNT: usize = 0;
static mut LIFECYCLE_SUBSCRIBED: bool = false;

unsafe extern "C" fn startedTrampoline(_payload: *const EventPayload, _user: *mut c_void) {
    let base = core::ptr::addr_of!(STARTED_CBS) as *const JVal;
    let n = unsafe { STARTED_COUNT };
    let mut i = 0usize;
    while i < n {
        let cb = unsafe { *base.add(i) };
        if cb.tag != TAG_NULL {
            let _ = jInvoke(cb, &[jClient()]);
        }
        i += 1;
    }
}

unsafe extern "C" fn stoppingTrampoline(_payload: *const EventPayload, _user: *mut c_void) {
    let base = core::ptr::addr_of!(STOPPING_CBS) as *const JVal;
    let n = unsafe { STOPPING_COUNT };
    let mut i = 0usize;
    while i < n {
        let cb = unsafe { *base.add(i) };
        if cb.tag != TAG_NULL {
            let _ = jInvoke(cb, &[jClient()]);
        }
        i += 1;
    }
}

unsafe extern "C" fn chatTrampoline(payload: *const EventPayload, _user: *mut c_void) {
    if payload.is_null() { return; }
    let p = unsafe { &*payload };
    let len = (p.text_len as usize).min(p.text.len());
    let text = jStringPtr(p.text.as_ptr(), len);
    let base = core::ptr::addr_of!(CHAT_CBS) as *const JVal;
    let n = unsafe { CHAT_COUNT };
    let mut i = 0usize;
    while i < n {
        let cb = unsafe { *base.add(i) };
        if cb.tag != TAG_NULL {
            let _ = jInvoke(cb, &[text, jBool(false)]);
        }
        i += 1;
    }
}

fn ensureLifecycleSubscribed() {
    unsafe {
        if !LIFECYCLE_SUBSCRIBED {
            LIFECYCLE_SUBSCRIBED = true;
            let _ = event::subscribe(graft::EventKind::ClientStarted, 0, startedTrampoline, null_mut());
            let _ = event::subscribe(graft::EventKind::ClientStopping, 0, stoppingTrampoline, null_mut());
            let _ = event::subscribe(graft::EventKind::ChatMessage, 0, chatTrampoline, null_mut());
        }
    }
}

pub fn jOnClientStarted(cb: JVal) -> JVal {
    unsafe {
        if STARTED_COUNT < MAX_LIFECYCLE_CALLBACKS {
            (core::ptr::addr_of_mut!(STARTED_CBS) as *mut JVal).add(STARTED_COUNT).write(cb);
            STARTED_COUNT += 1;
        }
    }
    ensureLifecycleSubscribed();
    jBool(true)
}

pub fn jOnClientStopping(cb: JVal) -> JVal {
    unsafe {
        if STOPPING_COUNT < MAX_LIFECYCLE_CALLBACKS {
            (core::ptr::addr_of_mut!(STOPPING_CBS) as *mut JVal).add(STOPPING_COUNT).write(cb);
            STOPPING_COUNT += 1;
        }
    }
    ensureLifecycleSubscribed();
    jBool(true)
}

pub fn jOnChatReceived(cb: JVal) -> JVal {
    unsafe {
        if CHAT_COUNT < MAX_LIFECYCLE_CALLBACKS {
            (core::ptr::addr_of_mut!(CHAT_CBS) as *mut JVal).add(CHAT_COUNT).write(cb);
            CHAT_COUNT += 1;
        }
    }
    ensureLifecycleSubscribed();
    jBool(true)
}

// ---------------------------------------------------------------------------
// Casts / instanceof / misc
// ---------------------------------------------------------------------------

pub fn jInstanceOf(v: JVal, ty: &'static str) -> JVal {
    if v.tag == TAG_NULL { return jBool(false); }
    let simple = simpleName(ty);
    let cls = classOf(v);
    if ty == "Object" || ty == "java.lang.Object" { return jBool(true); }
    if cls == ty || simpleName(cls) == simple { return jBool(true); }
    match simple {
        "String" => jBool(v.tag == TAG_STR),
        "Integer" | "Number" => jBool(v.tag == TAG_INT || v.tag == TAG_LONG || v.tag == TAG_FLOAT || v.tag == TAG_DOUBLE),
        "Double" | "Float" => jBool(v.tag == TAG_DOUBLE || v.tag == TAG_FLOAT),
        "Long" => jBool(v.tag == TAG_LONG),
        "Boolean" => jBool(v.tag == TAG_BOOL),
        "List" | "Collection" | "Iterable" | "ArrayList" => jBool(v.tag == TAG_ARRAY),
        "Map" => jBool(v.tag == TAG_OBJ && cls == "java.util.Map"),
        _ => jBool(false),
    }
}

pub fn jCast(v: JVal, ty: &'static str) -> JVal {
    let simple = simpleName(ty);
    match simple {
        "int" | "Integer" | "short" | "Short" | "byte" | "Byte" => jAsInt(v),
        "long" | "Long" => jAsLong(v),
        "float" | "Float" => jAsFloat(v),
        "double" | "Double" => jAsDouble(v),
        "boolean" | "Boolean" => jAsBool(v),
        "char" | "Character" => jAsChar(v),
        "String" => jStringOf(v),
        _ => v,
    }
}

pub fn jName(n: &'static str) -> JVal {
    jStaticGet("", n)
}

pub fn jCaseEq(a: JVal, b: JVal) -> bool {
    jEquals(a, b)
}

// --- tiny f64 helpers (avoid pulling libm symbols into a single-object mod) ---

trait RoundCompat {
    fn round_compat(self) -> f64;
}
impl RoundCompat for f64 {
    fn round_compat(self) -> f64 {
        if self >= 0.0 { (self + 0.5) as i64 as f64 } else { (self - 0.5) as i64 as f64 }
    }
}

fn libm_floor(x: f64) -> f64 {
    let i = x as i64 as f64;
    if x < 0.0 && i != x { i - 1.0 } else { i }
}
fn libm_ceil(x: f64) -> f64 {
    let i = x as i64 as f64;
    if x > 0.0 && i != x { i + 1.0 } else { i }
}
fn sqrt_approx(x: f64) -> f64 {
    if x <= 0.0 { return 0.0; }
    // Newton iteration starting from a coarse exponent guess.
    let mut g = x * 0.5 + 0.5;
    for _ in 0..24 {
        g = 0.5 * (g + x / g);
    }
    g
}
fn pow_approx(mut a: f64, b: f64) -> f64 {
    if b == 0.0 { return 1.0; }
    let neg = b < 0.0;
    let mut e = if neg { -b } else { b } as i64;
    let mut r = 1.0;
    while e > 0 {
        if e & 1 == 1 { r *= a; }
        a *= a;
        e >>= 1;
    }
    if neg { 1.0 / r } else { r }
}

