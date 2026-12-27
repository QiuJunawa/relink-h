//! The `.hpatch` patch package: a self-contained JSON description of everything the launcher
//! needs to turn the pinned baseline executable into `Horizon-moded.exe`.
//!
//! ```json
//! {
//!   "format": 1,
//!   "baseline": { "sha256": "...", "size": 123, "image_base": 5368709120 },
//!   "mods": [ { "id": "hello", "version": "0.1.0", "obj_sha256": "...",
//!               "hooks": [ { "site": "client.tick.pre", "symbol": "hello_on_tick", "fn_rva": 1234 } ],
//!               "exports": [ { "symbol": "hello_on_tick", "rva": 1234 } ] } ],
//!   "new_section": { "name": ".relink", "planned_rva": 8192, "virtual_size": 4096,
//!                    "characteristics": 3758096480, "bytes_hex": "..." },
//!   "patches": [ { "kind": "slot", "site": "client.tick.pre", "mod_id": "hello",
//!                  "symbol": "hello_on_tick", "field_rva": 5000,
//!                  "expected_old_hex": "0000000000000000", "new_target_rva": 1234 } ],
//!   "directories": [ { "index": 3, "name": "exception", "rva": 8500, "size": 36 } ]
//! }
//! ```
//!
//! `new_section.bytes_hex` already contains the mod code/data, the merged exception table
//! (`.pdata`) and the merged base relocation table (`.reloc`), laid out for `planned_rva`.
//! Applying a patch to a different image layout is refused (the baseline SHA-256 must match).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const HPATCH_FORMAT: u32 = 1;
pub const HPATCH_EXTENSION: &str = "hpatch";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hpatch {
    pub format: u32,
    pub generator: String,
    pub created_unix: u64,
    pub baseline: BaselineRef,
    pub mods: Vec<ModInfo>,
    pub new_section: NewSection,
    pub patches: Vec<SlotPatch>,
    /// Data directories to redirect into the new section (index 3 = exception, 5 = base reloc).
    #[serde(default)]
    pub directories: Vec<DirEntry>,
    #[serde(default)]
    pub notes: Vec<String>,
    /// Relocatable object/link metadata. Present in patches built by relink-h versions
    /// that allow the launcher to merge several `.hpatch` files at load time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_bundle: Option<LinkBundle>,
}

/// Object-level information needed to lay several independently built patches out again
/// as one PE section. The finalized [`NewSection`] bytes alone cannot be shifted because
/// ADDR32NB/RVA fixups and COFF relocations have already been consumed.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LinkBundle {
    /// Baseline symbols actually referenced while linking this patch: name -> RVA.
    #[serde(default)]
    pub baseline_symbols: BTreeMap<String, u64>,
    /// One entry per [`ModInfo`], in the same order.
    #[serde(default)]
    pub objects: Vec<LinkObject>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkObject {
    pub mod_id: String,
    pub version: String,
    /// Complete `relink.mod.toml`, so merge can reconstruct hooks/exports/requirements.
    pub manifest_toml: String,
    /// Raw compiled COFF object, hex encoded.
    pub object_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineRef {
    pub sha256: String,
    pub size: u64,
    pub image_base: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModInfo {
    pub id: String,
    pub version: String,
    /// Position in the resolved load order (0 = first loaded).
    pub order_index: usize,
    pub obj_sha256: String,
    #[serde(default)]
    pub hooks: Vec<HookInfo>,
    #[serde(default)]
    pub exports: Vec<ExportInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookInfo {
    pub site: String,
    pub symbol: String,
    pub fn_rva: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportInfo {
    pub symbol: String,
    pub rva: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewSection {
    pub name: String,
    /// RVA chosen at pack time. Apply recomputes it and refuses a mismatch.
    pub planned_rva: u32,
    pub virtual_size: u32,
    pub characteristics: u32,
    pub bytes_hex: String,
}

impl NewSection {
    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        crate::util::hex_decode(&self.bytes_hex)
    }
}

/// A patch to one slot's `target` field (an 8-byte function pointer).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlotPatch {
    /// Patch kind; v0 only knows `"slot"`.
    pub kind: String,
    pub site: String,
    pub mod_id: String,
    pub symbol: String,
    /// RVA of the 8-byte `target` field inside the baseline (`slot_rva + 48`).
    pub field_rva: u32,
    /// The 8 bytes that must currently be there (hex, 16 chars).
    pub expected_old_hex: String,
    /// RVA of the function to install; the field is written as `image_base + new_target_rva`.
    /// For a multi-subscriber dispatch table this is the first handler RVA; the runtime uses
    /// `flags` to find the complete table.
    #[serde(rename = "new_target_rva")]
    pub new_target_rva: u32,
    /// Optional expected original `flags` qword (usually zero) for ABI v2 dispatch tables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_flags_hex: Option<String>,
    /// Optional absolute VA to write into the slot's `flags` field (`slot_rva + 64`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_flags_value: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirEntry {
    pub index: u32,
    pub name: String,
    pub rva: u32,
    pub size: u32,
}

impl Hpatch {
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut errs = Vec::new();
        if self.format != HPATCH_FORMAT {
            errs.push(format!(
                "unsupported patch format {} (this tool understands format {})",
                self.format, HPATCH_FORMAT
            ));
        }
        if self.baseline.sha256.len() != 64
            || !self.baseline.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            errs.push(format!("baseline.sha256 {:?} is not a 64-char hex digest", self.baseline.sha256));
        }
        if self.new_section.name.is_empty() || self.new_section.name.len() > 8 {
            errs.push(format!("new_section.name {:?} must be 1..=8 bytes", self.new_section.name));
        }
        match self.new_section.bytes() {
            Ok(b) => {
                if b.is_empty() {
                    errs.push("new_section.bytes_hex is empty".into());
                } else if b.len() > self.new_section.virtual_size as usize {
                    errs.push(format!(
                        "new_section.bytes_hex has {} bytes but virtual_size is {}",
                        b.len(),
                        self.new_section.virtual_size
                    ));
                }
            }
            Err(e) => errs.push(format!("new_section.bytes_hex: {e}")),
        }
        let mut seen_sites = std::collections::BTreeSet::new();
        for p in &self.patches {
            if p.kind != "slot" {
                errs.push(format!("patch for site {:?}: unsupported kind {:?}", p.site, p.kind));
            }
            if !seen_sites.insert(p.site.clone()) {
                errs.push(format!("site {:?} is patched more than once", p.site));
            }
            match crate::util::hex_decode(&p.expected_old_hex) {
                Ok(b) if b.len() == 8 => {}
                Ok(b) => errs.push(format!("patch for {:?}: expected_old_hex is {} bytes, want 8", p.site, b.len())),
                Err(e) => errs.push(format!("patch for {:?}: expected_old_hex: {e}", p.site)),
            }
            if let Some(expected_flags) = &p.expected_flags_hex {
                match crate::util::hex_decode(expected_flags) {
                    Ok(b) if b.len() == 8 => {}
                    Ok(b) => errs.push(format!(
                        "patch for {:?}: expected_flags_hex is {} bytes, want 8",
                        p.site,
                        b.len()
                    )),
                    Err(e) => errs.push(format!("patch for {:?}: expected_flags_hex: {e}", p.site)),
                }
            }
            if p.new_flags_value.is_some() && p.expected_flags_hex.is_none() {
                errs.push(format!(
                    "patch for {:?}: new_flags_value requires expected_flags_hex",
                    p.site
                ));
            }
        }
        for d in &self.directories {
            if d.index > 15 {
                errs.push(format!("directory index {} out of range", d.index));
            }
            let end = d.rva as u64 + d.size as u64;
            let sec_end = self.new_section.planned_rva as u64 + self.new_section.virtual_size as u64;
            if (d.rva as u64) < self.new_section.planned_rva as u64 || end > sec_end {
                errs.push(format!(
                    "directory {} ({}) range 0x{:x}..0x{:x} is outside the new section",
                    d.index, d.name, d.rva, end
                ));
            }
        }
        if errs.is_empty() {
            Ok(())
        } else {
            Err(errs)
        }
    }

    /// Short human summary (used by `inspect`, `apply` and the launcher log).
    pub fn summary(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!(
            "hpatch format {} (built by {})\n",
            self.format, self.generator
        ));
        s.push_str(&format!(
            "baseline: {} bytes, sha256 {}, image_base 0x{:x}\n",
            self.baseline.size, self.baseline.sha256, self.baseline.image_base
        ));
        s.push_str(&format!(
            "new section {}: planned rva 0x{:x}, {} bytes of data, characteristics 0x{:08x}\n",
            self.new_section.name,
            self.new_section.planned_rva,
            self.new_section.virtual_size,
            self.new_section.characteristics
        ));
        s.push_str(&format!("mods ({}):\n", self.mods.len()));
        for (i, m) in self.mods.iter().enumerate() {
            s.push_str(&format!(
                "  {:>2}. {} {} (obj sha256 {})\n",
                i + 1,
                m.id,
                m.version,
                &m.obj_sha256[..m.obj_sha256.len().min(12)]
            ));
            for h in &m.hooks {
                s.push_str(&format!(
                    "        hook site {:?} -> {} @ rva 0x{:x}\n",
                    h.site, h.symbol, h.fn_rva
                ));
            }
            for e in &m.exports {
                s.push_str(&format!("        export {} @ rva 0x{:x}\n", e.symbol, e.rva));
            }
        }
        s.push_str(&format!("slot patches ({}):\n", self.patches.len()));
        for p in &self.patches {
            s.push_str(&format!(
                "  site {:?}: field rva 0x{:x}, expect {}, set target rva 0x{:x} ({})\n",
                p.site, p.field_rva, p.expected_old_hex, p.new_target_rva, p.mod_id
            ));
        }
        for d in &self.directories {
            s.push_str(&format!(
                "directory {} ({}): rva 0x{:x}, size {}\n",
                d.index, d.name, d.rva, d.size
            ));
        }
        for n in &self.notes {
            s.push_str(&format!("note: {n}\n"));
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Hpatch {
        Hpatch {
            format: HPATCH_FORMAT,
            generator: "relink-h test".into(),
            created_unix: 0,
            baseline: BaselineRef {
                sha256: "a".repeat(64),
                size: 1024,
                image_base: 0x1_4000_0000,
            },
            mods: vec![ModInfo {
                id: "hello".into(),
                version: "0.1.0".into(),
                order_index: 0,
                obj_sha256: "b".repeat(64),
                hooks: vec![HookInfo {
                    site: "client.tick.pre".into(),
                    symbol: "hello_on_tick".into(),
                    fn_rva: 0x2000,
                }],
                exports: vec![ExportInfo {
                    symbol: "hello_on_tick".into(),
                    rva: 0x2000,
                }],
            }],
            new_section: NewSection {
                name: ".relink".into(),
                planned_rva: 0x2000,
                virtual_size: 4,
                characteristics: crate::pe::SCN_RELINK,
                bytes_hex: "c3c3c3c3".into(),
            },
            patches: vec![SlotPatch {
                kind: "slot".into(),
                site: "client.tick.pre".into(),
                mod_id: "hello".into(),
                symbol: "hello_on_tick".into(),
                field_rva: 0x1100,
                expected_old_hex: "0000000000000000".into(),
                new_target_rva: 0x2000,
                expected_flags_hex: None,
                new_flags_value: None,
            }],
            directories: vec![DirEntry {
                index: 3,
                name: "exception".into(),
                rva: 0x2000,
                size: 4,
            }],
            notes: vec![],
            link_bundle: None,
        }
    }

    #[test]
    fn json_roundtrip() {
        let p = sample();
        assert!(p.validate().is_ok());
        let json = serde_json::to_string_pretty(&p).unwrap();
        let back: Hpatch = serde_json::from_str(&json).unwrap();
        assert_eq!(back.patches[0].field_rva, 0x1100);
        assert_eq!(back.new_section.bytes().unwrap(), vec![0xc3; 4]);
        // The wire key must stay `new_target_rva`.
        assert!(json.contains("\"new_target_rva\""));
    }

    #[test]
    fn validate_catches_bad_format_and_ranges() {
        let mut p = sample();
        p.format = 2;
        p.directories[0].rva = 0x1000;
        p.patches[0].expected_old_hex = "00".into();
        let errs = p.validate().unwrap_err();
        assert!(errs.iter().any(|e| e.contains("unsupported patch format")));
        assert!(errs.iter().any(|e| e.contains("outside the new section")));
        assert!(errs.iter().any(|e| e.contains("want 8")));
    }

    #[test]
    fn rejects_duplicate_site_patches() {
        let mut p = sample();
        let dup = p.patches[0].clone();
        p.patches.push(dup);
        let errs = p.validate().unwrap_err();
        assert!(errs.iter().any(|e| e.contains("more than once")));
    }
}