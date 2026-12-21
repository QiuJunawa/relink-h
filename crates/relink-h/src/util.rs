//! Small shared helpers: hex, hashing, alignment.

use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::path::Path;

pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    let out = h.finalize();
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&out);
    arr
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex_encode(&sha256_bytes(data))
}

pub fn sha256_file_hex(path: &Path) -> io::Result<String> {
    Ok(sha256_hex(&fs::read(path)?))
}

pub fn hex_encode(data: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(data.len() * 2);
    for &b in data {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0xF) as usize] as char);
    }
    s
}

pub fn hex_decode(s: &str) -> Result<Vec<u8>, String> {
    let bytes = s.as_bytes();
    if bytes.len() % 2 != 0 {
        return Err(format!("hex string has odd length {}", bytes.len()));
    }
    let val = |c: u8| -> Result<u8, String> {
        match c {
            b'0'..=b'9' => Ok(c - b'0'),
            b'a'..=b'f' => Ok(c - b'a' + 10),
            b'A'..=b'F' => Ok(c - b'A' + 10),
            _ => Err(format!("invalid hex character {:?}", c as char)),
        }
    };
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks(2) {
        out.push((val(pair[0])? << 4) | val(pair[1])?);
    }
    Ok(out)
}

pub fn align_up(value: u64, align: u64) -> u64 {
    debug_assert!(align != 0 && align.is_power_of_two());
    (value + align - 1) & !(align - 1)
}

pub fn align_up_u32(value: u32, align: u32) -> u32 {
    align_up(value as u64, align as u64) as u32
}

pub fn read_u16(data: &[u8], off: usize) -> Result<u16, String> {
    data.get(off..off + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| format!("read_u16 out of bounds at 0x{off:x}"))
}

pub fn read_u32(data: &[u8], off: usize) -> Result<u32, String> {
    data.get(off..off + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| format!("read_u32 out of bounds at 0x{off:x}"))
}

pub fn read_u64(data: &[u8], off: usize) -> Result<u64, String> {
    data.get(off..off + 8)
        .map(|b| u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
        .ok_or_else(|| format!("read_u64 out of bounds at 0x{off:x}"))
}

pub fn write_u16(data: &mut [u8], off: usize, v: u16) -> Result<(), String> {
    data.get_mut(off..off + 2)
        .map(|b| b.copy_from_slice(&v.to_le_bytes()))
        .ok_or_else(|| format!("write_u16 out of bounds at 0x{off:x}"))
}

pub fn write_u32(data: &mut [u8], off: usize, v: u32) -> Result<(), String> {
    data.get_mut(off..off + 4)
        .map(|b| b.copy_from_slice(&v.to_le_bytes()))
        .ok_or_else(|| format!("write_u32 out of bounds at 0x{off:x}"))
}

pub fn write_u64(data: &mut [u8], off: usize, v: u64) -> Result<(), String> {
    data.get_mut(off..off + 8)
        .map(|b| b.copy_from_slice(&v.to_le_bytes()))
        .ok_or_else(|| format!("write_u64 out of bounds at 0x{off:x}"))
}

/// Reads a NUL-terminated or length-bounded ASCII field.
pub fn cstr_from_field(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        let data = [0u8, 1, 0xab, 0xff, 16];
        let s = hex_encode(&data);
        assert_eq!(s, "0001abff10");
        assert_eq!(hex_decode(&s).unwrap(), data);
        assert!(hex_decode("abc").is_err());
        assert!(hex_decode("zz").is_err());
    }

    #[test]
    fn alignment() {
        assert_eq!(align_up(0, 16), 0);
        assert_eq!(align_up(1, 16), 16);
        assert_eq!(align_up(16, 16), 16);
        assert_eq!(align_up(0x1234, 0x1000), 0x2000);
    }
}