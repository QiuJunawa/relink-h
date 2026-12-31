//! AMD64 COFF object reader (the `.obj` files produced by `rustc --emit=obj` / MSVC / clang-cl).
//!
//! Handles: section table, raw data, relocation tables, the symbol table with auxiliary
//! records, and the string table (long names).

use crate::util::{cstr_from_field, read_u16, read_u32};

pub const MACHINE_AMD64: u16 = 0x8664;
pub const SECTION_HEADER_SIZE: usize = 40;
pub const SYMBOL_SIZE: usize = 18;
pub const RELOC_SIZE: usize = 10;

/// COFF section characteristics.
pub const SCN_CNT_CODE: u32 = 0x0000_0020;
pub const SCN_CNT_INITIALIZED_DATA: u32 = 0x0000_0040;
pub const SCN_CNT_UNINITIALIZED_DATA: u32 = 0x0000_0080;
pub const SCN_LNK_INFO: u32 = 0x0000_0200;
pub const SCN_LNK_REMOVE: u32 = 0x0000_0800;
pub const SCN_LNK_COMDAT: u32 = 0x0000_1000;

/// COFF storage classes.
pub const CLASS_EXTERNAL: u8 = 2;
pub const CLASS_STATIC: u8 = 3;
pub const CLASS_LABEL: u8 = 6;
pub const CLASS_SECTION: u8 = 104;
pub const CLASS_WEAK_EXTERNAL: u8 = 105;

/// AMD64 relocation types.
pub const REL_AMD64_ABSOLUTE: u16 = 0;
pub const REL_AMD64_ADDR64: u16 = 1;
pub const REL_AMD64_ADDR32: u16 = 2;
pub const REL_AMD64_ADDR32NB: u16 = 3;
pub const REL_AMD64_REL32: u16 = 4;
pub const REL_AMD64_REL32_1: u16 = 5;
pub const REL_AMD64_REL32_2: u16 = 6;
pub const REL_AMD64_REL32_3: u16 = 7;
pub const REL_AMD64_REL32_4: u16 = 8;
pub const REL_AMD64_REL32_5: u16 = 9;
pub const REL_AMD64_SECTION: u16 = 10;
pub const REL_AMD64_SECREL: u16 = 11;

#[derive(Debug, Clone)]
pub struct CoffSection {
    pub name: String,
    pub virtual_size: u32,
    pub virtual_address: u32,
    pub size_of_raw_data: u32,
    pub pointer_to_raw_data: u32,
    pub pointer_to_relocations: u32,
    pub number_of_relocations: u16,
    pub characteristics: u32,
}

impl CoffSection {
    /// Alignment in bytes encoded in the section characteristics.
    /// COFF encodes `IMAGE_SCN_ALIGN_1BYTES = 0x0010_0000` → bits=1 → 1 byte,
    /// `ALIGN_2BYTES` → bits=2 → 2 bytes, ..., i.e. `1 << (bits - 1)`.
    pub fn alignment(&self) -> u32 {
        let bits = (self.characteristics >> 20) & 0xF;
        if bits == 0 {
            1
        } else {
            1u32 << (bits.min(13) - 1)
        }
    }

    pub fn is_comdat(&self) -> bool {
        self.characteristics & SCN_LNK_COMDAT != 0
    }

    /// Sections we never place into the patch: linker directives, debug info, LTO metadata.
    pub fn is_skippable(&self) -> bool {
        let n = self.name.as_str();
        self.characteristics & (SCN_LNK_INFO | SCN_LNK_REMOVE) != 0
            || n.starts_with(".drectve")
            || n.starts_with(".debug")
            || n.starts_with(".llvm_addrsig")
            || n.starts_with(".llvm")
            || n == ".chks64"
            || n == ".sxdata"
    }

    pub fn is_bss(&self) -> bool {
        self.characteristics & SCN_CNT_UNINITIALIZED_DATA != 0
            || (self.virtual_size > 0 && self.pointer_to_raw_data == 0)
    }
}

#[derive(Debug, Clone)]
pub struct CoffReloc {
    /// Offset inside the section's data.
    pub offset: u32,
    /// Index into `CoffObject::symbols`.
    pub symbol: u32,
    pub kind: u16,
}

#[derive(Debug, Clone)]
pub struct CoffSymbol {
    pub name: String,
    pub value: u32,
    /// 1-based section index; 0 = undefined; -1 = absolute; -2 = debug.
    /// COFF stores this in 16 bits: 0xFFFF/0xFFFE are the signed special values,
    /// while real section numbers above 32767 are unsigned (large rustc objects
    /// routinely have 40k+ COMDAT sections), so widen to i32 before comparing.
    pub section: i32,
    pub sym_type: u16,
    pub storage_class: u8,
    pub num_aux: u8,
    /// True for the section-definition auxiliary symbol itself (name is the section name).
    pub is_section_def: bool,
}

impl CoffSymbol {
    pub fn is_defined(&self) -> bool {
        self.section > 0
    }
    pub fn is_undefined_external(&self) -> bool {
        self.section == 0 && (self.storage_class == CLASS_EXTERNAL || self.storage_class == CLASS_WEAK_EXTERNAL)
    }
}

/// COMDAT selection kinds (auxiliary record of the section symbol, byte 14).
pub const COMDAT_NO_DUPLICATES: u8 = 1;
pub const COMDAT_ANY: u8 = 2;
pub const COMDAT_SAME_SIZE: u8 = 3;
pub const COMDAT_EXACT_MATCH: u8 = 4;
pub const COMDAT_ASSOCIATIVE: u8 = 5;
pub const COMDAT_LARGEST: u8 = 6;
pub const COMDAT_NEWEST: u8 = 7;

/// COMDAT metadata read from a section symbol's auxiliary record.
#[derive(Debug, Clone)]
pub struct ComdatInfo {
    pub selection: u8,
    /// For `ASSOCIATIVE`: the section this section is associated with.
    pub associated_section: u16,
    /// Name of the COMDAT key symbol (the symbol table entry right after the aux record).
    pub key_name: String,
    /// Raw symbol-table index of the key symbol (usize::MAX if none).
    pub key_raw_index: usize,
}

#[derive(Debug, Clone)]
pub struct CoffObject {
    pub machine: u16,
    pub timestamp: u32,
    pub sections: Vec<CoffSection>,
    pub symbols: Vec<CoffSymbol>,
    /// Maps raw symbol-table indices (what relocations reference, counting auxiliary records)
    /// to indices into `symbols` (logical symbols only).
    raw_to_logical: Vec<u32>,
    /// COMDAT info per section (index = section number - 1), when the section is a COMDAT.
    pub comdat: Vec<Option<ComdatInfo>>,
    /// Raw file bytes (data is read through helper methods).
    pub data: Vec<u8>,
}

impl CoffObject {
    /// Parses an AMD64 COFF object file. `name` is only used for error messages.
    pub fn parse(data: &[u8], name: &str) -> Result<Self, String> {
        let err = |m: String| format!("{name}: {m}");
        if data.len() < 20 {
            return Err(err("file too small to be a COFF object".into()));
        }
        let machine = read_u32(data, 0).map_err(&err)? as u16;
        let machine_full = read_u32(data, 0).map_err(&err)?;
        let num_sections = read_u16(data, 2).map_err(&err)? as usize;
        let timestamp = read_u32(data, 4).map_err(&err)?;
        let sym_off = read_u32(data, 8).map_err(&err)? as usize;
        let num_symbols = read_u32(data, 12).map_err(&err)? as usize;
        let opt_size = read_u16(data, 16).map_err(&err)? as usize;
        // Bigobj ("ANON_OBJECT_HEADER_BIGOBJ") is not supported; report clearly.
        if machine_full == 0 {
            return Err(err("bigobj COFF is not supported; rebuild with the default object format".into()));
        }
        if machine != MACHINE_AMD64 {
            return Err(err(format!(
                "machine 0x{machine:04x} is not x86-64 (0x8664); compile mods with --target x86_64-pc-windows-msvc"
            )));
        }
        if num_symbols > 20_000_000 || num_sections > 65_000 {
            return Err(err("unreasonable COFF header counts".into()));
        }

        let sec_table = 20 + opt_size;
        if sec_table + num_sections * SECTION_HEADER_SIZE > data.len() {
            return Err(err("section table exceeds file size".into()));
        }
        let mut sections = Vec::with_capacity(num_sections);
        for i in 0..num_sections {
            let o = sec_table + i * SECTION_HEADER_SIZE;
            let sname = cstr_from_field(&data[o..o + 8]);
            let s = CoffSection {
                name: sname,
                virtual_size: read_u32(data, o + 8).map_err(&err)?,
                virtual_address: 0,
                size_of_raw_data: read_u32(data, o + 16).map_err(&err)?,
                pointer_to_raw_data: read_u32(data, o + 20).map_err(&err)?,
                pointer_to_relocations: read_u32(data, o + 24).map_err(&err)?,
                number_of_relocations: read_u16(data, o + 32).map_err(&err)?,
                characteristics: read_u32(data, o + 36).map_err(&err)?,
            };
            if s.size_of_raw_data > 0
                && (s.pointer_to_raw_data as usize)
                    .checked_add(s.size_of_raw_data as usize)
                    .map(|e| e > data.len())
                    .unwrap_or(true)
            {
                return Err(err(format!("section {:?} raw data exceeds file size", s.name)));
            }
            if s.number_of_relocations > 0
                && (s.pointer_to_relocations as usize)
                    .checked_add(s.number_of_relocations as usize * RELOC_SIZE)
                    .map(|e| e > data.len())
                    .unwrap_or(true)
            {
                return Err(err(format!("section {:?} relocation table exceeds file size", s.name)));
            }
            sections.push(s);
        }

        // String table follows the symbol table.
        let strtab_off = sym_off + num_symbols * SYMBOL_SIZE;
        if num_symbols > 0 && (sym_off >= data.len() || strtab_off > data.len()) {
            return Err(err("symbol table exceeds file size".into()));
        }
        let mut symbols = Vec::new();
        let mut raw_to_logical: Vec<u32> = vec![u32::MAX; num_symbols];
        // (selection, associated_section, key_raw_index) per section, if COMDAT.
        let mut comdat_raw: Vec<Option<(u8, u16, usize)>> = vec![None; num_sections];
        let mut i = 0usize;
        while i < num_symbols {
            let o = sym_off + i * SYMBOL_SIZE;
            let raw_name = &data[o..o + 8];
            let sname = if raw_name[0..4] == [0, 0, 0, 0] {
                let off = u32::from_le_bytes([raw_name[4], raw_name[5], raw_name[6], raw_name[7]]) as usize;
                if strtab_off + off >= data.len() {
                    return Err(err(format!("symbol {i}: string table offset out of bounds")));
                }
                let start = strtab_off + off;
                let end = data[start..]
                    .iter()
                    .position(|&b| b == 0)
                    .map(|p| start + p)
                    .unwrap_or(data.len());
                String::from_utf8_lossy(&data[start..end]).into_owned()
            } else {
                cstr_from_field(raw_name)
            };
            let value = read_u32(data, o + 8).map_err(&err)?;
            let raw_section = read_u16(data, o + 12).map_err(&err)?;
            let section: i32 = match raw_section {
                0xFFFF => -1,
                0xFFFE => -2,
                other => other as i32,
            };
            let sym_type = read_u16(data, o + 14).map_err(&err)?;
            let storage_class = data[o + 16];
            let num_aux = data[o + 17];
            if i + num_aux as usize >= num_symbols + 1 {
                return Err(err(format!("symbol {i} ({sname}): auxiliary records exceed symbol table")));
            }
            // Section auxiliary record layout (18 bytes): Length(4) Relocs(2) Linenums(2)
            // Checksum(4) Number(2) Selection(1) unused(3). For ASSOCIATIVE COMDATs the
            // `Number` field holds the associated section number; otherwise the COMDAT key
            // is the symbol table entry that follows the auxiliary record(s).
            if storage_class == CLASS_STATIC && num_aux > 0 && sym_type == 0 && section >= 1 {
                let s_idx = (section - 1) as usize;
                if let Some(sec) = sections.get(s_idx) {
                    if sec.name == sname && value == 0 && sec.is_comdat() {
                        let aux = o + SYMBOL_SIZE;
                        if aux + 18 * num_aux as usize <= data.len() {
                            let selection = data[aux + 14];
                            let associated = read_u16(data, aux + 12).map_err(&err)?;
                            comdat_raw[s_idx] = Some((selection, associated, i + 1 + num_aux as usize));
                        }
                    }
                }
            }
            let is_section_def = storage_class == CLASS_STATIC
                && num_aux > 0
                && sym_type == 0
                && section >= 1
                && sections
                    .get((section - 1) as usize)
                    .map(|s| s.name == sname)
                    .unwrap_or(false)
                && value == 0;
            symbols.push(CoffSymbol {
                name: sname,
                value,
                section,
                sym_type,
                storage_class,
                num_aux,
                is_section_def,
            });
            let logical = (symbols.len() - 1) as u32;
            for r in i..=i + num_aux as usize {
                raw_to_logical[r] = logical;
            }
            i += 1 + num_aux as usize;
        }
        if i != num_symbols {
            return Err(err("symbol table ended inside auxiliary records".into()));
        }

        // Resolve COMDAT key symbol names now that all symbols are parsed.
        let mut comdat: Vec<Option<ComdatInfo>> = vec![None; num_sections];
        for (s_idx, raw) in comdat_raw.iter().enumerate() {
            if let Some((selection, associated, key_raw)) = *raw {
                let key_name = raw_to_logical
                    .get(key_raw)
                    .copied()
                    .filter(|&l| l != u32::MAX)
                    .and_then(|l| symbols.get(l as usize))
                    .map(|s| s.name.clone())
                    .unwrap_or_default();
                comdat[s_idx] = Some(ComdatInfo {
                    selection,
                    associated_section: associated,
                    key_name,
                    key_raw_index: key_raw,
                });
            }
        }

        Ok(CoffObject {
            machine,
            timestamp,
            sections,
            symbols,
            raw_to_logical,
            comdat,
            data: data.to_vec(),
        })
    }

    /// Returns the section bytes; uninitialized (BSS) sections come back as zeros.
    pub fn section_data(&self, idx1: usize) -> Result<Vec<u8>, String> {
        let s = self
            .sections
            .get(idx1 - 1)
            .ok_or_else(|| format!("section index {idx1} out of range"))?;
        let size = if s.virtual_size > 0 {
            s.virtual_size
        } else {
            s.size_of_raw_data
        } as usize;
        let mut out = vec![0u8; size];
        if s.pointer_to_raw_data != 0 && s.size_of_raw_data > 0 {
            let start = s.pointer_to_raw_data as usize;
            let n = (s.size_of_raw_data as usize).min(size);
            out[..n].copy_from_slice(&self.data[start..start + n]);
        }
        Ok(out)
    }

    pub fn section_relocs(&self, idx1: usize) -> Result<Vec<CoffReloc>, String> {
        let s = self
            .sections
            .get(idx1 - 1)
            .ok_or_else(|| format!("section index {idx1} out of range"))?;
        let mut out = Vec::with_capacity(s.number_of_relocations as usize);
        for j in 0..s.number_of_relocations as usize {
            let o = s.pointer_to_relocations as usize + j * RELOC_SIZE;
            let offset = read_u32(&self.data, o)?;
            let symbol = read_u32(&self.data, o + 4)?;
            let kind = read_u16(&self.data, o + 8)?;
            let logical = self
                .raw_to_logical
                .get(symbol as usize)
                .copied()
                .filter(|&l| l != u32::MAX)
                .ok_or_else(|| {
                    format!(
                        "section {:?}: relocation {j} references symbol index {symbol} out of range",
                        s.name
                    )
                })?;
            out.push(CoffReloc {
                offset,
                symbol: logical,
                kind,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
pub mod test_util {
    /// Builds a tiny valid AMD64 COFF object in memory for parser tests.
    pub fn make_object() -> Vec<u8> {
        // Header (20) + 2 section headers (80) then data, relocs, symbols, string table.
        let mut b = vec![0u8; 20 + 80];
        b[0..2].copy_from_slice(&0x8664u16.to_le_bytes());
        b[2..4].copy_from_slice(&2u16.to_le_bytes());
        // section 1: .text, 4 bytes of code, 1 reloc
        let s1 = 20;
        b[s1..s1 + 5].copy_from_slice(b".text");
        b[s1 + 16..s1 + 20].copy_from_slice(&4u32.to_le_bytes());
        b[s1 + 20..s1 + 24].copy_from_slice(&100u32.to_le_bytes()); // raw ptr = 100
        b[s1 + 24..s1 + 28].copy_from_slice(&104u32.to_le_bytes()); // reloc ptr = 104
        b[s1 + 32..s1 + 34].copy_from_slice(&1u16.to_le_bytes()); // one reloc
        b[s1 + 36..s1 + 40].copy_from_slice(&0x6050_0020u32.to_le_bytes()); // code, exec, read, align bits=5 -> 16
        // section 2: .rdata, 8 bytes, no relocs
        let s2 = 60;
        b[s2..s2 + 6].copy_from_slice(b".rdata");
        b[s2 + 16..s2 + 20].copy_from_slice(&8u32.to_le_bytes());
        b[s2 + 20..s2 + 24].copy_from_slice(&108u32.to_le_bytes());
        b[s2 + 36..s2 + 40].copy_from_slice(&0x4030_1040u32.to_le_bytes()); // 0x4010_1040 -> align 4
        let mut body = vec![0u8; 96]; // offsets 100..196
        body[0..4].copy_from_slice(&[0xE8, 0, 0, 0]); // call rel32
        // reloc at 104: offset 1, symbol 0, type REL32
        body[4..8].copy_from_slice(&1u32.to_le_bytes());
        body[8..12].copy_from_slice(&0u32.to_le_bytes());
        body[12..14].copy_from_slice(&4u16.to_le_bytes());
        // rdata at 120 (body offset 20): 8 bytes; reloc record lives at 104..114
        body[20..28].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        // symbols start at 120? place sym table after raw data at 140
        // adjust raw ptrs: keep simple, set raw ptrs directly in headers below.
        let _ = &mut body;
        let clean = |b: &mut Vec<u8>, s: usize, raw: u32, rel: u32| {
            b[s + 20..s + 24].copy_from_slice(&raw.to_le_bytes());
            b[s + 24..s + 28].copy_from_slice(&rel.to_le_bytes());
        };
        clean(&mut b, s1, 100, 104);
        clean(&mut b, s2, 120, 0);
        b.extend_from_slice(&body);
        // pad to 140 then symbols
        while b.len() < 140 {
            b.push(0);
        }
        // symbol 0: external `foo` defined in section 1 value 2
        let mut sym = vec![0u8; 18];
        sym[0..3].copy_from_slice(b"foo");
        sym[8..12].copy_from_slice(&2u32.to_le_bytes());
        sym[12..14].copy_from_slice(&1i16.to_le_bytes());
        sym[16] = 2;
        b.extend_from_slice(&sym);
        // symbol 1: long name external defined in section 2 value 0, name at strtab offset 4
        let mut sym2 = vec![0u8; 18];
        sym2[4..8].copy_from_slice(&4u32.to_le_bytes());
        sym2[12..14].copy_from_slice(&2i16.to_le_bytes());
        sym2[16] = 2;
        // fix relocation symbol index to 0 already
        b.extend_from_slice(&sym2);
        // string table: 4-byte size (4 + 8) followed by b"longname\0"
        b.extend_from_slice(&12u32.to_le_bytes());
        b.extend_from_slice(b"longname\0");
        let symoff = 196u32; // header(20) + 2*40 section headers + 96 bytes of body
        b[8..12].copy_from_slice(&symoff.to_le_bytes());
        b[12..16].copy_from_slice(&2u32.to_le_bytes());
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synthetic_object() {
        let data = test_util::make_object();
        let o = CoffObject::parse(&data, "test.obj").unwrap();
        assert_eq!(o.sections.len(), 2);
        assert_eq!(o.sections[0].name, ".text");
        assert_eq!(o.sections[0].alignment(), 16);
        assert_eq!(o.sections[1].alignment(), 4);
        assert_eq!(o.symbols.len(), 2);
        assert_eq!(o.symbols[0].name, "foo");
        assert!(o.symbols[0].is_defined());
        assert_eq!(o.symbols[1].name, "longname");
        assert_eq!(o.symbols[1].value, 0);
        let code = o.section_data(1).unwrap();
        assert_eq!(&code[..4], &[0xE8, 0, 0, 0]);
        let relocs = o.section_relocs(1).unwrap();
        assert_eq!(relocs.len(), 1);
        assert_eq!(relocs[0].offset, 1);
        assert_eq!(relocs[0].kind, REL_AMD64_REL32);
        let rd = o.section_data(2).unwrap();
        assert_eq!(rd, vec![1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn rejects_wrong_machine() {
        let mut data = test_util::make_object();
        data[0..2].copy_from_slice(&0x14cu16.to_le_bytes()); // i386
        let err = CoffObject::parse(&data, "x86.obj").unwrap_err();
        assert!(err.contains("not x86-64"), "{err}");
    }

    #[test]
    fn rejects_garbage() {
        assert!(CoffObject::parse(&[0u8; 4], "tiny.obj").is_err());
        assert!(CoffObject::parse(&[0xFFu8; 40], "junk.obj").is_err());
    }
}