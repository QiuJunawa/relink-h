//! Minimal PE32+ x86-64 reader / editor: parse headers, append one section, patch data
//! directories, clear DYNAMIC_BASE/CFG guard flags, recompute the PE checksum.

use crate::util::{align_up, cstr_from_field, read_u16, read_u32, read_u64, write_u16, write_u32};

pub const PE_MAGIC_PE32_PLUS: u16 = 0x20b;
pub const MACHINE_AMD64: u16 = 0x8664;
pub const SECTION_HEADER_SIZE: usize = 40;

/// Data directory indices.
pub const DIR_EXPORT: usize = 0;
pub const DIR_EXCEPTION: usize = 3;
pub const DIR_BASERELOC: usize = 5;
pub const DIR_LOAD_CONFIG: usize = 10;

/// Section characteristics.
pub const SCN_CNT_CODE: u32 = 0x0000_0020;
pub const SCN_CNT_INITIALIZED_DATA: u32 = 0x0000_0040;
pub const SCN_MEM_EXECUTE: u32 = 0x2000_0000;
pub const SCN_MEM_READ: u32 = 0x4000_0000;
pub const SCN_MEM_WRITE: u32 = 0x8000_0000;
/// Code + initialized data, RWX: holds mod code, read-only data, bss and relink tables.
pub const SCN_RELINK: u32 = SCN_CNT_CODE | SCN_CNT_INITIALIZED_DATA | SCN_MEM_EXECUTE | SCN_MEM_READ | SCN_MEM_WRITE;

pub const DLLCHAR_DYNAMIC_BASE: u16 = 0x0040;
pub const DLLCHAR_HIGH_ENTROPY_VA: u16 = 0x0020;
/// `IMAGE_GUARD_CF_INSTRUMENTED`
pub const GUARD_CF_INSTRUMENTED: u32 = 0x0000_0100;

/// Optional header field offsets (PE32+).
const OPT_ADDR_ENTRY: usize = 0x10;
const OPT_IMAGE_BASE: usize = 0x18;
const OPT_SECTION_ALIGN: usize = 0x20;
const OPT_FILE_ALIGN: usize = 0x24;
const OPT_SIZE_OF_IMAGE: usize = 0x38;
const OPT_SIZE_OF_HEADERS: usize = 0x3C;
const OPT_CHECKSUM: usize = 0x40;
const OPT_SUBSYSTEM: usize = 0x44;
const OPT_DLL_CHARACTERISTICS: usize = 0x46;
const OPT_NUM_DIRS: usize = 0x6C;
const OPT_DATA_DIRS: usize = 0x70;

#[derive(Debug, Clone)]
pub struct SectionInfo {
    pub name: String,
    pub virtual_size: u32,
    pub virtual_address: u32,
    pub size_of_raw_data: u32,
    pub pointer_to_raw_data: u32,
    pub characteristics: u32,
    pub header_offset: usize,
}

#[derive(Debug, Clone)]
pub struct PeInfo {
    pub machine: u16,
    pub num_sections: u16,
    pub timestamp: u32,
    pub size_of_optional_header: u16,
    pub characteristics: u16,
    pub magic: u16,
    pub entry_point: u32,
    pub image_base: u64,
    pub section_alignment: u32,
    pub file_alignment: u32,
    pub size_of_image: u32,
    pub size_of_headers: u32,
    pub checksum: u32,
    pub subsystem: u16,
    pub dll_characteristics: u16,
    pub num_dirs: u32,
    pub dirs: Vec<(u32, u32)>,
    pub sections: Vec<SectionInfo>,
    pub opt_header_offset: usize,
    pub pe_header_offset: usize,
}

impl PeInfo {
    pub fn section_table_offset(&self) -> usize {
        self.opt_header_offset + self.size_of_optional_header as usize
    }

    pub fn data_dir(&self, idx: usize) -> (u32, u32) {
        self.dirs.get(idx).copied().unwrap_or((0, 0))
    }

    pub fn checksum_offset(&self) -> usize {
        self.opt_header_offset + OPT_CHECKSUM
    }

    /// Translates an RVA to a file offset. Only bytes backed by raw file data resolve.
    pub fn rva_to_offset(&self, rva: u32) -> Option<usize> {
        for s in &self.sections {
            let span = s.virtual_size.max(s.size_of_raw_data);
            if rva >= s.virtual_address && rva < s.virtual_address.saturating_add(span) {
                let delta = rva - s.virtual_address;
                if delta < s.size_of_raw_data {
                    return Some(s.pointer_to_raw_data as usize + delta as usize);
                }
                return None; // zero-filled virtual tail
            }
        }
        None
    }

    /// Translates a file offset to an RVA if it lies inside a section's raw data.
    pub fn offset_to_rva(&self, offset: usize) -> Option<u32> {
        for s in &self.sections {
            let start = s.pointer_to_raw_data as usize;
            let end = start + s.size_of_raw_data as usize;
            if offset >= start && offset < end {
                return Some(s.virtual_address + (offset - start) as u32);
            }
        }
        None
    }

    /// Highest `virtual_address + max(virtual_size, size_of_raw_data)` over all sections.
    pub fn max_section_end(&self) -> u64 {
        self.sections
            .iter()
            .map(|s| {
                s.virtual_address as u64
                    + s.virtual_size.max(s.size_of_raw_data) as u64
            })
            .max()
            .unwrap_or(0)
    }

    pub fn section_by_name(&self, name: &str) -> Option<&SectionInfo> {
        self.sections.iter().find(|s| s.name == name)
    }

    /// RVA the next appended section will receive (page aligned after the current image).
    pub fn next_section_rva(&self) -> u64 {
        align_up(
            self.max_section_end().max(self.size_of_image as u64),
            self.section_alignment as u64,
        )
    }
}

/// Parses and validates the PE32+ headers of a baseline executable.
pub fn parse(data: &[u8]) -> Result<PeInfo, String> {
    if data.len() < 0x40 || &data[0..2] != b"MZ" {
        return Err("not a PE file: missing MZ header".into());
    }
    let e_lfanew = read_u32(data, 0x3C)? as usize;
    if e_lfanew + 24 > data.len() || &data[e_lfanew..e_lfanew + 4] != b"PE\0\0" {
        return Err("not a PE file: missing PE signature".into());
    }
    let fh = e_lfanew + 4;
    let machine = read_u16(data, fh)?;
    if machine != MACHINE_AMD64 {
        return Err(format!(
            "unsupported machine 0x{machine:04x}: Relink-H v0 only handles x86-64 (0x8664)"
        ));
    }
    let num_sections = read_u16(data, fh + 2)?;
    let timestamp = read_u32(data, fh + 4)?;
    let size_of_optional_header = read_u16(data, fh + 16)?;
    let characteristics = read_u16(data, fh + 18)?;
    let opt = fh + 20;
    if opt + size_of_optional_header as usize > data.len() || size_of_optional_header < 0x70 {
        return Err("truncated optional header".into());
    }
    let magic = read_u16(data, opt)?;
    if magic != PE_MAGIC_PE32_PLUS {
        return Err(format!(
            "unsupported optional header magic 0x{magic:04x}: Relink-H v0 only handles PE32+"
        ));
    }
    let entry_point = read_u32(data, opt + OPT_ADDR_ENTRY)?;
    let image_base = read_u64(data, opt + OPT_IMAGE_BASE)?;
    let section_alignment = read_u32(data, opt + OPT_SECTION_ALIGN)?;
    let file_alignment = read_u32(data, opt + OPT_FILE_ALIGN)?;
    let size_of_image = read_u32(data, opt + OPT_SIZE_OF_IMAGE)?;
    let size_of_headers = read_u32(data, opt + OPT_SIZE_OF_HEADERS)?;
    let checksum = read_u32(data, opt + OPT_CHECKSUM)?;
    let subsystem = read_u16(data, opt + OPT_SUBSYSTEM)?;
    let dll_characteristics = read_u16(data, opt + OPT_DLL_CHARACTERISTICS)?;
    let num_dirs = read_u32(data, opt + OPT_NUM_DIRS)?;

    if !section_alignment.is_power_of_two()
        || !file_alignment.is_power_of_two()
        || section_alignment < file_alignment
    {
        return Err(format!(
            "invalid alignment: SectionAlignment=0x{section_alignment:x} FileAlignment=0x{file_alignment:x}"
        ));
    }

    let dir_count = num_dirs.min(16) as usize;
    let mut dirs = Vec::with_capacity(dir_count);
    for i in 0..dir_count {
        let off = opt + OPT_DATA_DIRS + i * 8;
        if off + 8 > opt + size_of_optional_header as usize {
            dirs.push((0, 0));
            continue;
        }
        dirs.push((read_u32(data, off)?, read_u32(data, off + 4)?));
    }

    let sec_table = opt + size_of_optional_header as usize;
    if sec_table + num_sections as usize * SECTION_HEADER_SIZE > data.len() {
        return Err("truncated section table".into());
    }
    let mut sections = Vec::with_capacity(num_sections as usize);
    for i in 0..num_sections as usize {
        let h = sec_table + i * SECTION_HEADER_SIZE;
        let name = cstr_from_field(&data[h..h + 8]);
        let virtual_size = read_u32(data, h + 8)?;
        let virtual_address = read_u32(data, h + 12)?;
        let size_of_raw_data = read_u32(data, h + 16)?;
        let pointer_to_raw_data = read_u32(data, h + 20)?;
        let characteristics = read_u32(data, h + 36)?;
        if size_of_raw_data > 0
            && (pointer_to_raw_data as usize)
                .checked_add(size_of_raw_data as usize)
                .map(|e| e > data.len())
                .unwrap_or(true)
        {
            return Err(format!(
                "section {name:?} raw data (0x{pointer_to_raw_data:x}+0x{size_of_raw_data:x}) exceeds file size 0x{:x}",
                data.len()
            ));
        }
        sections.push(SectionInfo {
            name,
            virtual_size,
            virtual_address,
            size_of_raw_data,
            pointer_to_raw_data,
            characteristics,
            header_offset: h,
        });
    }

    Ok(PeInfo {
        machine,
        num_sections,
        timestamp,
        size_of_optional_header,
        characteristics,
        magic,
        entry_point,
        image_base,
        section_alignment,
        file_alignment,
        size_of_image,
        size_of_headers,
        checksum,
        subsystem,
        dll_characteristics,
        num_dirs,
        dirs,
        sections,
        opt_header_offset: opt,
        pe_header_offset: e_lfanew,
    })
}

#[derive(Debug, Clone)]
pub struct AppendedSection {
    pub name: String,
    pub rva: u32,
    pub file_offset: usize,
    pub virtual_size: u32,
    pub raw_size: u32,
    pub header_offset: usize,
}

/// Appends one new section at the end of the image and file, and adds its section header.
///
/// The caller must pass `pe` freshly parsed from `data` (header fields are updated in both).
pub fn append_section(
    data: &mut Vec<u8>,
    pe: &mut PeInfo,
    name: &str,
    bytes: &[u8],
    characteristics: u32,
) -> Result<AppendedSection, String> {
    if name.len() > 8 {
        return Err(format!("section name {name:?} longer than 8 bytes"));
    }
    if bytes.is_empty() {
        return Err("refusing to append an empty section".into());
    }
    if pe.num_sections >= 96 {
        return Err("PE already has the maximum number of sections".into());
    }
    let sec_table = pe.section_table_offset();
    let new_header_off = sec_table + pe.num_sections as usize * SECTION_HEADER_SIZE;
    if new_header_off + SECTION_HEADER_SIZE > pe.size_of_headers as usize {
        return Err(format!(
            "no room for another section header: it would end at 0x{:x}, SizeOfHeaders is 0x{:x}",
            new_header_off + SECTION_HEADER_SIZE,
            pe.size_of_headers
        ));
    }
    if new_header_off + SECTION_HEADER_SIZE > data.len() {
        return Err("section table exceeds file length".into());
    }

    // --- virtual layout ---
    let sec_align = pe.section_alignment as u64;
    let file_align = pe.file_alignment as u64;
    let new_rva = pe.next_section_rva();
    if new_rva + bytes.len() as u64 > u32::MAX as u64 {
        return Err("image too large: new section RVA overflows 32 bits".into());
    }
    let new_rva = new_rva as u32;
    let virtual_size = bytes.len() as u32;
    let raw_size = align_up(virtual_size as u64, file_align) as u32;

    // --- file layout ---
    let new_file_off = align_up(data.len() as u64, file_align) as usize;
    data.resize(new_file_off, 0);
    let mut raw = vec![0u8; raw_size as usize];
    raw[..bytes.len()].copy_from_slice(bytes);
    data.extend_from_slice(&raw);

    // --- section header ---
    let mut hdr = [0u8; SECTION_HEADER_SIZE];
    hdr[..name.len()].copy_from_slice(name.as_bytes());
    write_u32(&mut hdr, 8, virtual_size)?;
    write_u32(&mut hdr, 12, new_rva)?;
    write_u32(&mut hdr, 16, raw_size)?;
    write_u32(&mut hdr, 20, new_file_off as u32)?;
    // PointerToRelocations / PointerToLinenumbers / counts stay zero in images.
    write_u32(&mut hdr, 36, characteristics)?;
    data[new_header_off..new_header_off + SECTION_HEADER_SIZE].copy_from_slice(&hdr);

    // --- header fields ---
    pe.num_sections += 1;
    write_u16(data, pe.pe_header_offset + 4 + 2, pe.num_sections)?;

    let new_size_of_image = align_up(new_rva as u64 + virtual_size as u64, sec_align) as u32;
    pe.size_of_image = new_size_of_image;
    write_u32(data, pe.opt_header_offset + OPT_SIZE_OF_IMAGE, new_size_of_image)?;

    // Informational: initialized data size (not required for loading; keep header tidy).
    // IMAGE_SCN_CNT_INITIALIZED_DATA is set on the new section; nothing else depends on it.

    pe.sections.push(SectionInfo {
        name: name.to_string(),
        virtual_size,
        virtual_address: new_rva,
        size_of_raw_data: raw_size,
        pointer_to_raw_data: new_file_off as u32,
        characteristics,
        header_offset: new_header_off,
    });

    Ok(AppendedSection {
        name: name.to_string(),
        rva: new_rva,
        file_offset: new_file_off,
        virtual_size,
        raw_size,
        header_offset: new_header_off,
    })
}

/// Updates (or creates) a data directory entry.
pub fn set_data_dir(data: &mut [u8], pe: &mut PeInfo, idx: usize, rva: u32, size: u32) -> Result<(), String> {
    if idx >= 16 {
        return Err(format!("data directory index {idx} out of range"));
    }
    let off = pe.opt_header_offset + OPT_DATA_DIRS + idx * 8;
    if off + 8 > pe.opt_header_offset + pe.size_of_optional_header as usize {
        return Err(format!("optional header has no slot for data directory {idx}"));
    }
    write_u32(data, off, rva)?;
    write_u32(data, off + 4, size)?;
    while pe.dirs.len() <= idx {
        pe.dirs.push((0, 0));
    }
    pe.dirs[idx] = (rva, size);
    let needed_dirs = (pe.dirs.len() as u32).max(idx as u32 + 1);
    if pe.num_dirs < needed_dirs {
        pe.num_dirs = needed_dirs;
        write_u32(data, pe.opt_header_offset + OPT_NUM_DIRS, needed_dirs)?;
    }
    Ok(())
}

/// Clears DYNAMIC_BASE (and HIGH_ENTROPY_VA) so Windows loads the image at `ImageBase`,
/// and clears CFG guard instrumentation flags in the LoadConfig directory (if any).
/// Returns the old guard flags when a LoadConfig table was found.
pub fn disable_aslr_and_cfg(data: &mut [u8], pe: &mut PeInfo) -> Result<Option<u32>, String> {
    let old = pe.dll_characteristics;
    pe.dll_characteristics = old & !(DLLCHAR_DYNAMIC_BASE | DLLCHAR_HIGH_ENTROPY_VA);
    write_u16(data, pe.opt_header_offset + OPT_DLL_CHARACTERISTICS, pe.dll_characteristics)?;

    let (lc_rva, lc_size) = pe.data_dir(DIR_LOAD_CONFIG);
    if lc_rva == 0 || lc_size < 0x94 {
        return Ok(None);
    }
    let off = match pe.rva_to_offset(lc_rva) {
        Some(o) => o,
        None => return Ok(None),
    };
    if off + 0x94 > data.len() {
        return Ok(None);
    }
    let guard = read_u32(data, off + 0x90)?;
    let cleared = guard & !(0x0000_0100 | 0x0000_0200 | 0x0000_0400); // CF instrumented / function table / long jump
    write_u32(data, off + 0x90, cleared)?;
    Ok(Some(guard))
}

/// Recomputes and stores the PE checksum. Returns the new value.
pub fn recompute_checksum(data: &mut [u8], pe: &mut PeInfo) -> Result<u32, String> {
    let cks_off = pe.checksum_offset();
    let mut sum: u64 = 0;
    let mut i = 0usize;
    while i < data.len() {
        if i == cks_off || i == cks_off + 2 {
            // Treat the checksum field as zero.
            sum = fold(sum);
            i += 2;
            continue;
        }
        let w = if i + 1 < data.len() {
            u16::from_le_bytes([data[i], data[i + 1]])
        } else {
            data[i] as u16
        };
        sum += w as u64;
        sum = fold(sum);
        i += 2;
    }
    sum = fold(sum);
    let cks = (sum + data.len() as u64) as u32;
    pe.checksum = cks;
    write_u32(data, cks_off, cks)?;
    Ok(cks)
}

fn fold(mut s: u64) -> u64 {
    s = (s & 0xFFFF) + (s >> 16);
    s
}

/// Computes the checksum a file *should* have, without trusting the stored one.
pub fn compute_checksum(data: &[u8], pe: &PeInfo) -> u32 {
    let cks_off = pe.checksum_offset();
    let mut sum: u64 = 0;
    let mut i = 0usize;
    while i < data.len() {
        if i == cks_off || i == cks_off + 2 {
            sum = fold(sum);
            i += 2;
            continue;
        }
        let w = if i + 1 < data.len() {
            u16::from_le_bytes([data[i], data[i + 1]])
        } else {
            data[i] as u16
        };
        sum += w as u64;
        sum = fold(sum);
        i += 2;
    }
    sum = fold(sum);
    (sum + data.len() as u64) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_pe() {
        assert!(parse(b"not a pe file at all, just some text that is long enough..........").is_err());
    }
}