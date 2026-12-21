//! Byte-wise string helpers.
//!
//! `str`'s `==`, `contains` and `strip_prefix` lower to `memcmp`/`bcmp`, which a single-object
//! no_std mod cannot link (no CRT, no core rlib). These loops compare bytes directly.

pub fn eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

pub fn contains(list: &[&str], item: &str) -> bool {
    for &x in list {
        if eq(x, item) {
            return true;
        }
    }
    false
}

pub fn starts_with(s: &str, prefix: &str) -> bool {
    let (s, p) = (s.as_bytes(), prefix.as_bytes());
    if s.len() < p.len() {
        return false;
    }
    let mut i = 0;
    while i < p.len() {
        if s[i] != p[i] {
            return false;
        }
        i += 1;
    }
    true
}

pub fn strip_prefix<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if !starts_with(s, prefix) {
        return None;
    }
    // Prefixes in this mod are ASCII ids, so the boundary is a valid UTF-8 boundary.
    match s.as_bytes().get(prefix.len()..) {
        Some(rest) => unsafe { Some(core::str::from_utf8_unchecked(rest)) },
        None => None,
    }
}

pub fn ends_with_bytes(s: &str, suffix: &[u8]) -> bool {
    let b = s.as_bytes();
    if b.len() < suffix.len() {
        return false;
    }
    let start = b.len() - suffix.len();
    let mut i = 0;
    while i < suffix.len() {
        // SAFETY: `start + i < b.len()` and `i < suffix.len()` by the loop and the length check.
        let (x, y) = unsafe { (*b.get_unchecked(start + i), *suffix.get_unchecked(i)) };
        if x != y {
            return false;
        }
        i += 1;
    }
    true
}
