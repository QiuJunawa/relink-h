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

use core::ffi::c_void;
use core::ptr::null_mut;

use crate::player::PlayerExt;
use crate::{chat, debug, event, input, EventCallback, EventPayload, GraftStatus, Ident};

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
        _ => formatScratch(v),
    }
}

fn formatScratch(v: JVal) -> &'static str {
    let mut buf = [0u8; 48];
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
            buf[..s.len()].copy_from_slice(s);
            len = s.len();
        }
    }
    unsafe { storeScratch(&buf[..len]) }
}

fn writeI64(buf: &mut [u8; 48], n: i64) -> usize {
    let mut tmp = [0u8; 24];
    let neg = n < 0;
    let mut x: u64 = if neg { (n as i128).unsigned_abs() as u64 } else { n as u64 };
    let mut i = 0usize;
    if x == 0 {
        tmp[0] = b'0';
        i = 1;
    } else {
        while x > 0 {
            tmp[i] = b'0' + (x % 10) as u8;
            x /= 10;
            i += 1;
        }
    }
    let mut out = 0usize;
    if neg {
        buf[out] = b'-';
        out += 1;
    }
    while i > 0 {
        i -= 1;
        buf[out] = tmp[i];
        out += 1;
    }
    out
}

fn writeFloat(buf: &mut [u8; 48], n: f64) -> usize {
    if n.is_nan() {
        buf[..3].copy_from_slice(b"NaN");
        return 3;
    }
    if n.is_infinite() {
        let s: &[u8] = if n < 0.0 { b"-inf" } else { b"inf" };
        buf[..s.len()].copy_from_slice(s);
        return s.len();
    }
    let whole = n as i64;
    let mut len = writeI64(buf, whole);
    let frac = (n - whole as f64).abs();
    if frac > 1e-9 {
        let mut tmp = [0u8; 10];
        let f = ((frac * 1_000_000_000.0) as u64).min(999_999_999);
        let mut i = 0usize;
        let mut x = f;
        while x > 0 && i < 9 {
            tmp[i] = b'0' + (x % 10) as u8;
            x /= 10;
            i += 1;
        }
        // strip trailing zeros
        let digits_start = len;
        while i > 0 && tmp[i - 1] == b'0' {
            i -= 1;
        }
        if i > 0 {
            buf[len] = b'.';
            len += 1;
            let mut k = i;
            while k > 0 {
                k -= 1;
                buf[len] = tmp[k];
                len += 1;
            }
        }
        let _ = digits_start;
    } else if len == 0 {
        buf[0] = b'0';
        len = 1;
    }
    len
}

const SCRATCH_LEN: usize = 256;
static mut SCRATCH: [u8; SCRATCH_LEN] = [0; SCRATCH_LEN];
static mut SCRATCH_POS: usize = 0;

unsafe fn storeScratch(bytes: &[u8]) -> &'static str {
    let n = bytes.len().min(64);
    let start = if unsafe { SCRATCH_POS } + n > SCRATCH_LEN {
        0
    } else {
        unsafe { SCRATCH_POS }
    };
    unsafe {
        let dst = core::ptr::addr_of_mut!(SCRATCH) as *mut u8;
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), dst.add(start), n);
        SCRATCH_POS = start + n + 1;
        if SCRATCH_POS >= SCRATCH_LEN {
            SCRATCH_POS = 0;
        }
        core::str::from_utf8_unchecked(core::slice::from_raw_parts(dst.add(start), n))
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

fn parseI64(s: &str) -> i64 {
    let b = s.as_bytes();
    let mut i = 0usize;
    let mut neg = false;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        neg = b[i] == b'-';
        i += 1;
    }
    let mut n: i64 = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        n = n.saturating_mul(10).saturating_add((b[i] - b'0') as i64);
        i += 1;
    }
    if neg { -n } else { n }
}

fn parseF64(s: &str) -> f64 {
    let b = s.as_bytes();
    let mut i = 0usize;
    let mut neg = false;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        neg = b[i] == b'-';
        i += 1;
    }
    let mut whole: f64 = 0.0;
    while i < b.len() && b[i].is_ascii_digit() {
        whole = whole * 10.0 + (b[i] - b'0') as f64;
        i += 1;
    }
    let mut frac: f64 = 0.0;
    let mut scale: f64 = 0.1;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            frac += (b[i] - b'0') as f64 * scale;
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
    let v = if d == 0 { 0 } else { jIntValue(a) / d };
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
    let v = if d == 0 { 0 } else { jIntValue(a) % d };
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
    let mut tmp = [0u8; 192];
    let mut n = 0usize;
    for &x in sa.as_bytes() {
        if n < tmp.len() { tmp[n] = x; n += 1; }
    }
    for &x in sb.as_bytes() {
        if n < tmp.len() { tmp[n] = x; n += 1; }
    }
    unsafe { jStringPtr(storeScratch(&tmp[..n]).as_ptr(), n) }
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

const MAX_ARRAYS: usize = 24;
const ARRAY_ELEMS: usize = 64;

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
                for j in 0..ARRAY_ELEMS { (*base.add(i)).vals[j] = JVal::NULL; }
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
        for (i, v) in vals.iter().enumerate().take(ARRAY_ELEMS) {
            (*base.add(idx)).vals[i] = *v;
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
        if i < s.len { s.vals[i] } else { JVal::NULL }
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
        if i < s.len { s.vals[i] = val; } else if i == s.len && s.len < ARRAY_ELEMS {
            s.vals[i] = val;
            s.len += 1;
        }
    }
    val
}

pub fn jIter(v: JVal) -> JVal { v }

pub fn jIterLen(v: JVal) -> JVal {
    if v.tag == TAG_ARRAY { jInt(arrayLen(v) as i32) }
    else if v.tag == TAG_OBJ {
        // Iterate fields "0".."15" for objects used as lists by anonymous code.
        let mut n = 0i32;
        for i in 0..16 {
            let f = FIELD_NAMES[i];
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
        if i >= 0 && (i as usize) < FIELD_NAMES.len() { jGet(v, FIELD_NAMES[i as usize]) } else { JVal::NULL }
    }
}

const FIELD_NAMES: [&'static str; 16] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15",
];

// ---------------------------------------------------------------------------
// Objects and dynamic dispatch
// ---------------------------------------------------------------------------

const MAX_OBJS: usize = 128;
const MAX_FIELDS: usize = 16;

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
                for j in 0..MAX_FIELDS {
                    (*base.add(i)).fields[j] = EMPTY_FIELD;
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
    let simple = class.rsplit('.').next().unwrap_or(class);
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
        return if args.is_empty() { jStr("") } else { jStringOf(args[0]) };
    }
    if class.ends_with("StringBuilder") || class.ends_with("StringBuffer") {
        let id = allocObj("java.lang.StringBuilder");
        let init = if args.is_empty() { jStr("") } else { jStringOf(args[0]) };
        let v = JVal { tag: TAG_OBJ, flags: 0, a: id as u64, b: 0 };
        jSet(v, "value", init);
        return v;
    }
    if class.ends_with("ArrayList") || class.ends_with("LinkedList") || class.ends_with("HashSet") || class.ends_with("ArrayDeque") {
        let arr = allocArray(0);
        return arr;
    }
    if class.ends_with("HashMap") || class.ends_with("LinkedHashMap") || class.ends_with("TreeMap") || class.ends_with("ConcurrentHashMap") {
        let id = allocObj("java.util.Map");
        let v = JVal { tag: TAG_OBJ, flags: 0, a: id as u64, b: 0 };
        let mid = allocMap();
        jSet(v, "__map__", jInt(mid));
        return v;
    }
    if class.ends_with("ArrayList") {
        return allocArray(0);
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
    c.contains("__Anonymous") || c.starts_with("__")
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
                if c == "Minecraft" && (field == "player" || field == "playerEntity") {
                    return jPlayer();
                }
                if c == "Minecraft" && (field == "level" || field == "world" || field == "clientLevel") {
                    return jWorld();
                }
                if c == "Player" && (field == "level" || field == "world") {
                    return jWorld();
                }
                for i in 0..MAX_FIELDS {
                    if (*p).fields[i].name == field && !(&(*p).fields[i].name).is_empty() {
                        return (*p).fields[i].val;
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
                for i in 0..MAX_FIELDS {
                    if (*p).fields[i].name == field {
                        (*p).fields[i].val = val;
                        return val;
                    }
                }
                for i in 0..MAX_FIELDS {
                    if (&(*p).fields[i].name).is_empty() {
                        (*p).fields[i].name = field;
                        (*p).fields[i].val = val;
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
    let simple = ty.rsplit('.').next().unwrap_or(ty);
    if simple == "Throwable" || simple == "Object" {
        return jBool(true);
    }
    let class = classOf(exc);
    let cls_simple = class.rsplit('.').next().unwrap_or(class);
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
                if let Some(v) = args.first() {
                    let len = arrayLen(recv);
                    jArraySet(recv, jInt(len as i32), *v);
                    return jBool(true);
                }
            }
            "get" => return jArrayGet(recv, args.first().copied().unwrap_or(jInt(0))),
            "set" => {
                let idx = args.first().copied().unwrap_or(jInt(0));
                let val = args.get(1).copied().unwrap_or(JVal::NULL);
                return jArraySet(recv, idx, val);
            }
            "size" | "length" => return jInt(arrayLen(recv) as i32),
            "isEmpty" => return jBool(arrayLen(recv) == 0),
            "clear" => { unsafe { let base = core::ptr::addr_of_mut!(ARRAYS) as *mut ArraySlot; (*base.add(recv.a as usize)).len = 0; } return JVal::NULL; }
            "contains" => {
                let needle = args.first().copied().unwrap_or(JVal::NULL);
                for i in 0..arrayLen(recv) {
                    if jEquals(jArrayGet(recv, jInt(i as i32)), needle) { return jBool(true); }
                }
                return jBool(false);
            }
            "remove" => {
                let idx = jIntValue(args.first().copied().unwrap_or(jInt(0))).max(0) as usize;
                let len = arrayLen(recv);
                if idx < len {
                    let removed = jArrayGet(recv, jInt(idx as i32));
                    unsafe {
                        let base = core::ptr::addr_of_mut!(ARRAYS) as *mut ArraySlot;
                        let s = &mut *base.add(recv.a as usize);
                        for k in idx..s.len - 1 { s.vals[k] = s.vals[k + 1]; }
                        s.len -= 1;
                    }
                    return removed;
                }
                return JVal::NULL;
            }
            "toString" => return jStringOf(recv),
            _ => {}
        }
    }
    let class = classOf(recv);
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
            "isCreative" | "isSpectator" => return jBool(false),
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
                let nv = jConcat(val, args.first().copied().unwrap_or(jStr("")));
                jSet(recv, "value", nv);
                return recv;
            }
            "toString" => return jStringOf(jGet(recv, "value")),
            "length" => return jInt(jText(jGet(recv, "value")).len() as i32),
            _ => {}
        }
    }
    if class == "java.lang.String" {
        match method {
            "length" => return jInt(recv.b as i32),
            "isEmpty" => return jBool(recv.b == 0),
            "equals" | "equalsIgnoreCase" => return jEq(recv, args.first().copied().unwrap_or(JVal::NULL)),
            "contains" => {
                let hay = jText(recv);
                let needle = jText(args.first().copied().unwrap_or(jStr("")));
                return jBool(hay.contains(needle));
            }
            "toLowerCase" | "toUpperCase" => return recv,
            "trim" | "strip" => return recv,
            "charAt" => {
                let i = jIntValue(args.first().copied().unwrap_or(jInt(0))).max(0) as usize;
                let b = jText(recv).as_bytes();
                return if i < b.len() { jChar(b[i] as u32) } else { jChar(0) };
            }
            "substring" => {
                let s = jText(recv);
                let start = jIntValue(args.first().copied().unwrap_or(jInt(0))).max(0) as usize;
                let end = args.get(1).map(|v| jIntValue(*v).max(0) as usize).unwrap_or(s.len());
                let b = s.as_bytes();
                let start = start.min(b.len());
                let end = end.min(b.len()).max(start);
                let sub = unsafe { core::str::from_utf8_unchecked(&b[start..end]) };
                return jStringPtr(sub.as_ptr(), sub.len());
            }
            "toString" => return recv,
            _ => {}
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
            "get" | "getOrDefault" => {
                let k = args.first().copied().unwrap_or(JVal::NULL);
                let got = mapGet(mid, k);
                if got.tag == TAG_NULL { return args.get(1).copied().unwrap_or(JVal::NULL); }
                return got;
            }
            "containsKey" => return jBool(mapGet(mid, args.first().copied().unwrap_or(JVal::NULL)).tag != TAG_NULL),
            "remove" => {
                let k = args.first().copied().unwrap_or(JVal::NULL);
                let old = mapGet(mid, k);
                mapSet(mid, k, JVal::NULL);
                return old;
            }
            "size" => return jInt(mapSize(mid) as i32),
            "isEmpty" => return jBool(mapSize(mid) == 0),
            _ => {}
        }
    }
    // Minecraft component / identifier conveniences.
    if class == "Identifier" || class == "net.minecraft.resources.Identifier" || class == "net.minecraft.util.Identifier" {
        match method {
            "toString" | "getPath" | "getNamespace" => {
                let ix = recv.a as usize;
                let ident = unsafe { IDENTS[ix] };
                if method == "getPath" {
                    let s = unsafe { core::str::from_utf8_unchecked(ident.path_bytes()) };
                    return jStr(unsafe { core::mem::transmute::<&str, &'static str>(s) });
                }
                if method == "getNamespace" {
                    let s = unsafe { core::str::from_utf8_unchecked(ident.namespace_bytes()) };
                    return jStr(unsafe { core::mem::transmute::<&str, &'static str>(s) });
                }
                return jStr(unsafe { core::mem::transmute::<&str, &'static str>(IDENT_TEXTS[ix]) });
            }
            "equals" => return jEq(recv, args.first().copied().unwrap_or(JVal::NULL)),
            "withPath" | "withSuffix" | "withPrefix" => return recv,
            _ => {}
        }
    }
    let cls_simple = class.rsplit('.').next().unwrap_or(class);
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

pub fn jStaticCall(class: &'static str, method: &'static str, args: &[JVal]) -> JVal {
    // JDK math / parsing / common utility methods.
    let simple = class.rsplit('.').next().unwrap_or(class);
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
            _ => {}
        }
    }
    if simple == "Integer" {
        match method {
            "parseInt" | "valueOf" => return jInt(parseI64(jText(args.first().copied().unwrap_or(jInt(0))).trim()) as i32),
            "max" | "min" => return jStaticCall("Math", method, args),
            "toString" => return jStringOf(args.first().copied().unwrap_or(jInt(0))),
            _ => {}
        }
    }
    if simple == "Long" {
        match method {
            "parseLong" | "valueOf" => return jLong(parseI64(jText(args.first().copied().unwrap_or(jLong(0))).trim())),
            "toString" => return jStringOf(args.first().copied().unwrap_or(jLong(0))),
            _ => {}
        }
    }
    if simple == "Double" || simple == "Float" {
        match method {
            "parseDouble" | "parseFloat" | "valueOf" => return jDouble(parseF64(jText(args.first().copied().unwrap_or(jDouble(0.0))).trim())),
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
                let mut split = s.splitn(2, ':');
                let ns = split.next().unwrap_or("minecraft");
                let path = split.next().unwrap_or(s);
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

const MAX_IDENTS: usize = 16;
static mut IDENTS: [Ident; MAX_IDENTS] = [Ident::empty(); MAX_IDENTS];
static mut IDENT_TEXTS: [&'static str; MAX_IDENTS] = [""; MAX_IDENTS];
static mut IDENT_NEXT: usize = 0;

pub fn jIdentVal(namespace: &'static str, path: &'static str) -> JVal {
    unsafe {
        let idx = IDENT_NEXT % MAX_IDENTS;
        IDENT_NEXT = IDENT_NEXT.wrapping_add(1);
        IDENTS[idx] = Ident::new(namespace, path);
        IDENT_TEXTS[idx] = jConcatStrs(namespace, ":", path);
        JVal { tag: TAG_IDENT, flags: 0, a: idx as u64, b: 0 }
    }
}

fn jConcatStrs(a: &'static str, sep: &'static str, b: &'static str) -> &'static str {
    let mut tmp = [0u8; 128];
    let mut n = 0usize;
    for s in [a, sep, b] {
        for &x in s.as_bytes() {
            if n < tmp.len() { tmp[n] = x; n += 1; }
        }
    }
    unsafe { storeScratch(&tmp[..n]) }
}

// ---------------------------------------------------------------------------
// Static fields, maps, host handles, callbacks
// ---------------------------------------------------------------------------

const MAX_STATICS: usize = 64;
#[derive(Clone, Copy)]
struct StaticSlot {
    key: &'static str,
    val: JVal,
}
const EMPTY_STATIC: StaticSlot = StaticSlot { key: "", val: JVal::NULL };
static mut STATICS: [StaticSlot; MAX_STATICS] = [EMPTY_STATIC; MAX_STATICS];

pub fn jStaticGet(class: &'static str, field: &'static str) -> JVal {
    let key = jConcatStrs(class, "#", field);
    unsafe {
        let base = core::ptr::addr_of!(STATICS) as *const StaticSlot;
        for i in 0..MAX_STATICS {
            if (*base.add(i)).key == key {
                return (*base.add(i)).val;
            }
        }
    }
    if field == "EMPTY" {
        return jObj("ItemStack");
    }
    jNull()
}

pub fn jStaticSet(class: &'static str, field: &'static str, val: JVal) -> JVal {
    let key = jConcatStrs(class, "#", field);
    unsafe {
        let base = core::ptr::addr_of_mut!(STATICS) as *mut StaticSlot;
        for i in 0..MAX_STATICS {
            if (*base.add(i)).key == key {
                (*base.add(i)).val = val;
                return val;
            }
        }
        for i in 0..MAX_STATICS {
            if (&(*base.add(i)).key).is_empty() {
                (*base.add(i)).key = key;
                (*base.add(i)).val = val;
                break;
            }
        }
    }
    val
}

const MAX_MAPS: usize = 16;
const MAP_ELEMS: usize = 32;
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
                for j in 0..MAP_ELEMS { (*base.add(i)).entries[j] = EMPTY_MAP_ENTRY; }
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
        for i in 0..s.count {
            if jEquals(s.entries[i].key, key) { return s.entries[i].val; }
        }
    }
    JVal::NULL
}

fn mapSet(id: u32, key: JVal, val: JVal) {
    if id as usize >= MAX_MAPS { return; }
    unsafe {
        let base = core::ptr::addr_of_mut!(MAPS) as *mut MapSlot;
        let s = &mut *base.add(id as usize);
        for i in 0..s.count {
            if jEquals(s.entries[i].key, key) {
                s.entries[i].val = val;
                return;
            }
        }
        if s.count < MAP_ELEMS {
            s.entries[s.count] = MapEntry { key, val };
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

pub fn jPlayer() -> JVal {
    let obj = jObj("Player");
    if let Ok(p) = crate::player::current() {
        jSet(obj, "__player_id__", jLong(p.entity.id as i64));
        jSet(obj, "__player_gen__", jInt(p.entity.generation as i32));
    }
    obj
}

pub fn jWorld() -> JVal {
    let obj = jObj("World");
    if let Ok(w) = crate::world::current() {
        jSet(obj, "__world_id__", jLong(w.id as i64));
        jSet(obj, "__world_gen__", jInt(w.generation as i32));
    }
    obj
}

fn jPlayerCoord(method: &str) -> JVal {
    if let Ok(p) = crate::player::current() {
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

pub fn jRegisterKeyBinding(kb: JVal) -> JVal {
    if kb.tag != TAG_OBJ { return jBool(false); }
    let mut buf_desc = [0u8; 64];
    let desc = jText(jGet(kb, "__translation__"));
    let cat = jText(jGet(kb, "__category__"));
    let key = jIntValue(jGet(kb, "__key__")).max(0) as u32;
    let mut n = 0usize;
    for &b in desc.as_bytes() {
        if n < buf_desc.len() { buf_desc[n] = b; n += 1; }
    }
    let s = unsafe { core::str::from_utf8_unchecked(&buf_desc[..n]) };
    let _ = cat;
    let ns = "java2rs";
    let path = sanitizePath(s);
    match input::KeyBinding::new(ns, path, "key.java2rs.binding", "category.java2rs", key).register() {
        Ok(id) => jInt(id.id as i32),
        Err(_) => jInt(0),
    }
}

fn sanitizePath(s: &str) -> &'static str {
    let mut tmp = [b'_'; 48];
    let mut n = 0usize;
    for &b in s.as_bytes() {
        if n >= tmp.len() { break; }
        let ok = b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.' || b == b'/';
        tmp[n] = if ok { b } else { b'_' };
        n += 1;
    }
    if n == 0 { tmp[0] = b'k'; n = 1; }
    unsafe { storeScratch(&tmp[..n]) }
}

pub fn jNewKeyBinding(translation: JVal, category: JVal, key: JVal) -> JVal {
    let obj = jObj("KeyBinding");
    jSet(obj, "__translation__", jStringOf(translation));
    jSet(obj, "__category__", jStringOf(category));
    jSet(obj, "__key__", jInt(jIntValue(key) as i32));
    obj
}

// Tick callbacks routed through graft-api's real event subscription.
const MAX_TICK_CALLBACKS: usize = 16;
static mut TICK_CALLBACKS: [JVal; MAX_TICK_CALLBACKS] = [JVal::NULL; MAX_TICK_CALLBACKS];
static mut TICK_COUNT: usize = 0;

unsafe extern "C" fn tickTrampoline(_payload: *const EventPayload, _user: *mut c_void) {
    unsafe {
        let base = core::ptr::addr_of!(TICK_CALLBACKS) as *const JVal;
        for i in 0..TICK_COUNT {
            let cb = *base.add(i);
            if cb.tag != TAG_NULL {
                let _ = jInvoke(cb, &[JVal::NULL]);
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

// ---------------------------------------------------------------------------
// Casts / instanceof / misc
// ---------------------------------------------------------------------------

pub fn jInstanceOf(v: JVal, ty: &'static str) -> JVal {
    if v.tag == TAG_NULL { return jBool(false); }
    let simple = ty.rsplit('.').next().unwrap_or(ty);
    let cls = classOf(v);
    if ty == "Object" || ty == "java.lang.Object" { return jBool(true); }
    if cls == ty || cls.rsplit('.').next() == Some(simple) { return jBool(true); }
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
    let simple = ty.rsplit('.').next().unwrap_or(ty);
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

// Silence unused warning for GraftStatus import on paths where only error results are inspected.
const _: Option<GraftStatus> = None;
#[cfg(test)]
mod tests {
    use super::*;

    fn testDispatch(class: &str, method: &str, this: JVal, args: &[JVal]) -> Option<JVal> {
        match (class, method) {
            ("test.Point", "<init>") => {
                jSet(this, "x", args.get(0).copied().unwrap_or(jInt(0)));
                jSet(this, "y", args.get(1).copied().unwrap_or(jInt(0)));
                Some(this)
            }
            ("test.Point", "sum") => Some(jAdd(jGet(this, "x"), jGet(this, "y"))),
            ("__test_lambda", "call") => Some(jAdd(jGet(this, "bias"), args.get(0).copied().unwrap_or(jInt(0)))),
            _ => None,
        }
    }

    #[test]
    fn values_arithmetic_strings_and_truthiness() {
        assert_eq!(jIntValue(jAdd(jInt(2), jInt(3))), 5);
        assert_eq!(jDoubleValue(jMul(jDouble(1.5), jInt(2))), 3.0);
        assert!(jTruthy(jStr("x")));
        assert!(!jTruthy(jNull()));
        assert_eq!(jText(jConcat(jStr("ab"), jInt(12))), "ab12");
        assert!(jTruthy(jEq(jStr("same"), jStr("same"))));
        assert!(!jTruthy(jLt(jInt(5), jInt(2))));
    }

    #[test]
    fn arrays_and_iteration() {
        let arr = jArrayFrom(&[jInt(1), jInt(2), jInt(3)]);
        assert_eq!(jIntValue(jIterLen(arr)), 3);
        assert_eq!(jIntValue(jArrayGet(arr, jInt(1))), 2);
        jArraySet(arr, jInt(2), jInt(9));
        assert_eq!(jIntValue(jIterGet(arr, jInt(2))), 9);
        let list = jNew("java.util.ArrayList", &[]);
        assert!(jTruthy(jCall(list, "add", &[jStr("a")])));
        assert_eq!(jText(jCall(list, "get", &[jInt(0)])), "a");
        assert_eq!(jIntValue(jCall(list, "size", &[])), 1);
    }

    #[test]
    fn objects_dispatch_and_lambdas() {
        jSetDispatch(testDispatch);
        let p = jNew("test.Point", &[jInt(4), jInt(6)]);
        assert_eq!(jIntValue(jCall(p, "sum", &[])), 10);
        jSet(p, "x", jInt(20));
        assert_eq!(jIntValue(jCall(p, "sum", &[])), 26);
        let lam = jLambda("__test_lambda", &[("bias", jInt(5))]);
        assert_eq!(jIntValue(jInvoke(lam, &[jInt(7)])), 12);
        assert_eq!(classOf(lam), "__test_lambda");
    }

    #[test]
    fn maps_strings_and_identifiers() {
        let m = jNew("java.util.HashMap", &[]);
        jCall(m, "put", &[jStr("k"), jInt(42)]);
        assert_eq!(jIntValue(jCall(m, "get", &[jStr("k")])), 42);
        assert!(jTruthy(jCall(m, "containsKey", &[jStr("k")])));
        assert_eq!(jText(jCall(jStr("abcdef"), "substring", &[jInt(1), jInt(3)])), "bc");
        let id = jIdentVal("minihud", "toggle");
        assert_eq!(jText(jCall(id, "toString", &[])), "minihud:toggle");
        assert!(jTruthy(jInstanceOf(jStr("x"), "String")));
        assert_eq!(jIntValue(jCast(jDouble(3.9), "int")), 3);
    }

    #[test]
    fn exception_slot_throw_catch_and_messages() {
        jClearException();
        assert!(!jExceptionPending());
        let e = jNew("java.lang.IllegalArgumentException", &[jStr("bad arg")]);
        assert!(jTruthy(jExceptionMatches(e, "IllegalArgumentException")));
        assert!(jTruthy(jExceptionMatches(e, "RuntimeException")));
        assert!(!jTruthy(jExceptionMatches(e, "java.io.IOException")));
        assert_eq!(jText(jCall(e, "getMessage", &[])), "bad arg");
        jThrow(e);
        assert!(jExceptionPending());
        let taken = jTakeException();
        assert!(!jExceptionPending());
        assert_eq!(jText(jCall(taken, "getMessage", &[])), "bad arg");
        jThrow(JVal::NULL);
        assert!(jExceptionPending());
        let npe = jTakeException();
        assert!(jTruthy(jExceptionMatches(npe, "NullPointerException")));
    }

    #[test]
    fn raw_object_init_runs_constructor_with_captures_installed() {
        jSetDispatch(testDispatch);
        let p = jRawObj("test.Point");
        assert_eq!(classOf(p), "test.Point");
        jSet(p, "seed", jInt(7));
        assert!(jExceptionPending() == false);
        jInit(p, &[jInt(4), jInt(6)]);
        assert_eq!(jIntValue(jCall(p, "sum", &[])), 10);
        assert_eq!(jIntValue(jGet(p, "seed")), 7);
    }
}
