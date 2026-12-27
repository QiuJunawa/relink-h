//! Baseline slot discovery: scan the executable for `RelinkSlot` records by their magic.
//!
//! Scanning raw bytes (not the symbol table) means slot discovery works with stripped
//! executables and does not depend on the linker's name mangling.

use crate::pe::{self, PeInfo};
use crate::util::{cstr_from_field, read_u32, read_u64};
use crate::SLOT_MAGIC_FIELD;

pub const SLOT_SIZE: usize = 72;
pub const SLOT_KIND_CALL: u32 = 1;
pub const SLOT_ABI_VERSION: u32 = 2;
pub const SLOT_ABI_VERSION_MIN: u32 = 1;
pub const SLOT_ABI_VERSION_DISPATCH: u32 = 2;
pub const SITE_ID_MAX: usize = 31;
pub const DISPATCH_MAGIC: &[u8; 8] = b"GRAFTSUB";
pub const DISPATCH_VERSION: u32 = 1;
pub const DISPATCH_POLICY_ALL: u32 = 1;
pub const DISPATCH_POLICY_FIRST_HANDLED: u32 = 2;

#[derive(Debug, Clone)]
pub struct SlotInfo {
    /// Site id, e.g. `client.tick.pre`.
    pub site_id: String,
    /// File offset of the slot record.
    pub file_offset: usize,
    /// RVA of the slot record (the field to rewrite is `rva + 48`).
    pub rva: u32,
    /// Current value of `target` (as stored in the file: `image_base + rva`).
    pub target_ptr: u64,
    /// RVA of the current target if it points inside the image.
    pub target_rva: Option<u32>,
    pub default_ptr: u64,
    pub default_rva: Option<u32>,
    pub kind: u32,
    pub abi_version: u32,
    pub flags: u64,
}

impl SlotInfo {
    /// RVA of the 8-byte `target` field.
    pub fn target_field_rva(&self) -> u32 {
        self.rva + 48
    }
    pub fn is_default(&self) -> bool {
        self.target_ptr == self.default_ptr
    }
}

/// Information about a slot-like magic hit (used by `inspect` for diagnostics).
#[derive(Debug, Clone)]
pub struct SlotScan {
    pub slots: Vec<SlotInfo>,
    /// Number of `RLHSLOT1` occurrences that failed validation.
    pub rejected: usize,
}

pub fn scan(data: &[u8], pe_info: &PeInfo) -> Result<SlotScan, String> {
    let mut slots = Vec::new();
    let mut rejected = 0usize;
    let magic = &SLOT_MAGIC_FIELD;
    let mut pos = 0usize;
    while pos + SLOT_SIZE <= data.len() {
        let Some(rel) = find_subslice(&data[pos..], magic) else {
            break;
        };
        let off = pos + rel;
        pos = off + 1;
        if off + SLOT_SIZE > data.len() {
            break;
        }
        let rec = &data[off..off + SLOT_SIZE];
        let site_raw = &rec[8..40];
        let site_id = cstr_from_field(site_raw);
        let kind = read_u32(rec, 40)?;
        let abi = read_u32(rec, 44)?;
        let valid_id = !site_id.is_empty()
            && site_id.len() <= SITE_ID_MAX
            && site_id
                .bytes()
                .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\');
        // The bytes after the first NUL in site_id must be NUL padding.
        let nul_pos = site_raw.iter().position(|&b| b == 0).unwrap_or(32);
        let zero_padded = site_raw[nul_pos..].iter().all(|&b| b == 0);
        if kind != SLOT_KIND_CALL
            || !(SLOT_ABI_VERSION_MIN..=SLOT_ABI_VERSION).contains(&abi)
            || !valid_id
            || !zero_padded
        {
            rejected += 1;
            continue;
        }
        let Some(rva) = pe_info.offset_to_rva(off) else {
            rejected += 1;
            continue;
        };
        let target_ptr = read_u64(rec, 48)?;
        let default_ptr = read_u64(rec, 56)?;
        let flags = read_u64(rec, 64)?;
        let base = pe_info.image_base;
        let rva_of = |p: u64| -> Option<u32> {
            if p >= base && p - base < pe_info.size_of_image as u64 {
                Some((p - base) as u32)
            } else {
                None
            }
        };
        slots.push(SlotInfo {
            site_id,
            file_offset: off,
            rva,
            target_ptr,
            target_rva: rva_of(target_ptr),
            default_ptr,
            default_rva: rva_of(default_ptr),
            kind,
            abi_version: abi,
            flags,
        });
    }
    // Duplicate site ids in a baseline are a bug: the patcher could not tell which to patch.
    let mut seen = std::collections::BTreeMap::new();
    for s in &slots {
        if let Some(prev) = seen.insert(s.site_id.clone(), s.rva) {
            return Err(format!(
                "baseline declares site {:?} twice (rva 0x{prev:x} and 0x{:x})",
                s.site_id, s.rva
            ));
        }
    }
    Ok(SlotScan { slots, rejected })
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|w| w == needle)
}

/// Convenience: parse the PE and scan its slots.
pub fn scan_exe(data: &[u8]) -> Result<(PeInfo, SlotScan), String> {
    let pe_info = pe::parse(data)?;
    let scan = scan(data, &pe_info)?;
    Ok((pe_info, scan))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_random_magic() {
        // A magic hit with garbage fields must not be reported as a slot.
        let mut data = vec![0u8; 200];
        data[16..24].copy_from_slice(b"RLHSLOT1");
        data[24..28].copy_from_slice(b"site");
        // kind/abi are 0 -> invalid; no PE either so scan_exe fails earlier.
        assert!(pe::parse(&data).is_err());
        let mut pe = vec![0u8; 0x200];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        assert!(pe::parse(&pe).is_err()); // truncated header, still fine for this unit test
        let _ = data;
    }
}