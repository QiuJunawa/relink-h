//! Apply stage: verify the pinned baseline, append the packed section, redirect slot targets,
//! update data directories, scrub ASLR/CFG flags (unless `--keep-aslr`), fix the checksum and
//! write the moded executable. Nothing is written unless every check passes.

use crate::patch::Hpatch;
use crate::pe::{self, DIR_BASERELOC, DIR_EXCEPTION, DLLCHAR_DYNAMIC_BASE, DLLCHAR_HIGH_ENTROPY_VA};
use crate::util::{cstr_from_field, hex_encode, sha256_bytes};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct ApplyReport {
    pub out_path: String,
    pub size: usize,
    pub sha256: String,
    pub new_section_rva: u32,
    pub new_section_size: u32,
    pub patched_slots: usize,
    pub directories_updated: usize,
    pub aslr_cleared: bool,
    pub cfg_guard_scrubbed: bool,
    pub checksum: u32,
    pub warnings: Vec<String>,
}

fn hex_preview(b: &[u8]) -> String {
    let n = b.len().min(16);
    hex_encode(&b[..n])
}

/// Applies `patch` to the baseline bytes in memory, returning the moded image bytes.
pub fn apply_to_bytes(
    baseline_data: &[u8],
    patch: &Hpatch,
    keep_aslr: bool,
) -> Result<(Vec<u8>, ApplyReport), String> {
    patch.validate().map_err(|e| format!("invalid patch package:\n  - {}", e.join("\n  - ")))?;

    let actual_sha = hex_encode(&sha256_bytes(baseline_data));
    if actual_sha != patch.baseline.sha256.to_ascii_lowercase() {
        return Err(format!(
            "baseline SHA-256 mismatch: the patch was built for {}, but this executable is {}. \
             Rebuild the patch against this exact baseline (Horizon 26.3 build ids differ per commit).",
            patch.baseline.sha256, actual_sha
        ));
    }
    if baseline_data.len() as u64 != patch.baseline.size {
        return Err(format!(
            "baseline size mismatch: patch expects {} bytes, file has {}",
            patch.baseline.size,
            baseline_data.len()
        ));
    }

    let mut data = baseline_data.to_vec();
    let mut pe_info = pe::parse(&data)?;
    if pe_info.image_base != patch.baseline.image_base {
        return Err(format!(
            "baseline image base mismatch: patch built for 0x{:x}, exe has 0x{:x}",
            patch.baseline.image_base, pe_info.image_base
        ));
    }
    let planned = u32::try_from(pe_info.next_section_rva())
        .map_err(|_| "next section RVA overflows 32 bits".to_string())?;
    if planned != patch.new_section.planned_rva {
        return Err(format!(
            "layout mismatch: patch targets new section rva 0x{:x}, this baseline would place it at 0x{:x}",
            patch.new_section.planned_rva, planned
        ));
    }
    let section_bytes = patch.new_section.bytes()?;
    if section_bytes.len() as u32 != patch.new_section.virtual_size {
        return Err(format!(
            "patch package is inconsistent: new_section has {} bytes but virtual_size is {}",
            section_bytes.len(),
            patch.new_section.virtual_size
        ));
    }
    let mut warnings: Vec<String> = Vec::new();
    if pe_info.section_by_name(&patch.new_section.name).is_some() {
        return Err(format!(
            "baseline already contains a section named {:?} — it looks like an already-moded executable",
            patch.new_section.name
        ));
    }

    // ---- Verify every slot patch before touching anything. ----
    struct SlotWrite {
        target_off: usize,
        target_value: u64,
        flags_off: Option<usize>,
        flags_value: Option<u64>,
    }
    let mut slot_writes: Vec<SlotWrite> = Vec::new();
    for p in &patch.patches {
        if p.kind != "slot" {
            return Err(format!("unsupported patch kind {:?}", p.kind));
        }
        let field_rva = p.field_rva;
        let Some(field_off) = pe_info.rva_to_offset(field_rva) else {
            return Err(format!(
                "site {:?}: field rva 0x{field_rva:x} does not map to file data",
                p.site
            ));
        };
        if field_off < 48 || field_off + 8 > data.len() {
            return Err(format!("site {:?}: field rva 0x{field_rva:x} out of range", p.site));
        }
        // Confirm the surrounding record really is this site's slot.
        let slot_rva = field_rva
            .checked_sub(48)
            .ok_or_else(|| format!("site {:?}: field rva 0x{field_rva:x} underflows", p.site))?;
        let Some(slot_off) = pe_info.rva_to_offset(slot_rva) else {
            return Err(format!("site {:?}: slot rva 0x{slot_rva:x} does not map to file data", p.site));
        };
        if &data[slot_off..slot_off + 8] != b"RLHSLOT1" {
            return Err(format!(
                "site {:?}: no RLHSLOT1 record at rva 0x{slot_rva:x}",
                p.site
            ));
        }
        let id = cstr_from_field(&data[slot_off + 8..slot_off + 40]);
        if id != p.site {
            return Err(format!(
                "site id mismatch at rva 0x{slot_rva:x}: baseline says {id:?}, patch says {:?}",
                p.site
            ));
        }
        let expected_old = crate::util::hex_decode(&p.expected_old_hex)?;
        let current = &data[field_off..field_off + 8];
        if current != expected_old.as_slice() {
            return Err(format!(
                "site {:?}: target field at rva 0x{field_rva:x} is {} but the patch expects {} — \
                 the baseline is not in its pristine state or the patch was built for another build",
                p.site,
                hex_preview(current),
                p.expected_old_hex
            ));
        }
        let new_ptr = pe_info.image_base.wrapping_add(p.new_target_rva as u64);

        let mut flags_off = None;
        let mut flags_value = None;
        if let Some(expected_flags_hex) = &p.expected_flags_hex {
            let expected_flags = crate::util::hex_decode(expected_flags_hex)?;
            let flags_file_off = slot_off + 64;
            let current_flags = &data[flags_file_off..flags_file_off + 8];
            if current_flags != expected_flags.as_slice() {
                return Err(format!(
                    "site {:?}: flags field at rva 0x{:x} is {} but patch expects {}",
                    p.site,
                    slot_rva + 64,
                    hex_preview(current_flags),
                    expected_flags_hex
                ));
            }
            if p.new_flags_value.is_some() {
                let abi = u32::from_le_bytes(data[slot_off + 44..slot_off + 48].try_into().unwrap());
                if abi < 2 {
                    return Err(format!(
                        "site {:?}: multi-subscriber dispatch requires relink-site ABI v2, baseline has v{abi}",
                        p.site
                    ));
                }
                flags_off = Some(flags_file_off);
                flags_value = p.new_flags_value;
            }
        }

        slot_writes.push(SlotWrite {
            target_off: field_off,
            target_value: new_ptr,
            flags_off,
            flags_value,
        });
    }

    // ---- Append the new section. ----
    let appended = pe::append_section(
        &mut data,
        &mut pe_info,
        &patch.new_section.name,
        &section_bytes,
        patch.new_section.characteristics,
    )?;
    if appended.rva != patch.new_section.planned_rva {
        return Err(format!(
            "internal error: appended section at rva 0x{:x}, patch expected 0x{:x}",
            appended.rva, patch.new_section.planned_rva
        ));
    }

    // ---- Redirect slot targets and install dispatch-table pointers. ----
    for write in &slot_writes {
        crate::util::write_u64(&mut data, write.target_off, write.target_value)?;
        if let (Some(off), Some(value)) = (write.flags_off, write.flags_value) {
            crate::util::write_u64(&mut data, off, value)?;
        }
    }

    // ---- Data directories. ----
    for d in &patch.directories {
        if d.index != DIR_EXCEPTION as u32 && d.index != DIR_BASERELOC as u32 {
            warnings.push(format!(
                "patch redirects unexpected data directory {} ({:?}); applying anyway",
                d.index, d.name
            ));
        }
        pe::set_data_dir(&mut data, &mut pe_info, d.index as usize, d.rva, d.size)?;
    }

    // ---- ASLR / CFG. ----
    let aslr_cleared;
    let mut cfg_scrubbed = false;
    if keep_aslr {
        aslr_cleared = false;
        warnings.push(
            "--keep-aslr: DYNAMIC_BASE and CFG guard flags were left untouched. The new section has \
             DIR64 base relocations for its own absolute pointers. If the baseline was linked with \
             GuardCF enforced, calls into the mod may be rejected by the loader — drop --keep-aslr \
             if the moded exe fails to start."
                .into(),
        );
    } else {
        let old_dllchar = pe_info.dll_characteristics;
        if old_dllchar & DLLCHAR_DYNAMIC_BASE != 0 || old_dllchar & DLLCHAR_HIGH_ENTROPY_VA != 0 {
            aslr_cleared = true;
        } else {
            aslr_cleared = false;
        }
        let lc = pe::disable_aslr_and_cfg(&mut data, &mut pe_info)?;
        cfg_scrubbed = lc.map(|g| g != 0).unwrap_or(false);
        if cfg_scrubbed {
            warnings.push(
                "CFG GuardFlags in the LoadConfig directory were cleared so the loader accepts \
                 mod entry points that are not in the baseline's guard table."
                    .into(),
            );
        }
    }

    // ---- Checksum. ----
    let checksum = pe::recompute_checksum(&mut data, &mut pe_info)?;

    let report = ApplyReport {
        out_path: String::new(),
        size: data.len(),
        sha256: hex_encode(&sha256_bytes(&data)),
        new_section_rva: appended.rva,
        new_section_size: appended.virtual_size,
        patched_slots: slot_writes.len(),
        directories_updated: patch.directories.len(),
        aslr_cleared,
        cfg_guard_scrubbed: cfg_scrubbed,
        checksum,
        warnings,
    };
    Ok((data, report))
}

/// Applies the patch and writes the result to `out_path`.
pub fn apply_patch_file(
    baseline_path: &Path,
    patch: &Hpatch,
    out_path: &Path,
    keep_aslr: bool,
) -> Result<ApplyReport, String> {
    let baseline_data = fs::read(baseline_path)
        .map_err(|e| format!("cannot read baseline {}: {e}", baseline_path.display()))?;
    let (data, mut report) = apply_to_bytes(&baseline_data, patch, keep_aslr)?;
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
    }
    fs::write(out_path, &data).map_err(|e| format!("cannot write {}: {e}", out_path.display()))?;
    report.out_path = out_path.display().to_string();
    Ok(report)
}

#[derive(Debug, Clone)]
pub struct VerifyReport {
    pub ok: bool,
    pub section_rva: u32,
    pub section_size: u32,
    pub slots_ok: usize,
    pub checksum_ok: bool,
    pub aslr_cleared: bool,
    pub problems: Vec<String>,
}

/// Independently checks that `data` looks like `patch` applied to the baseline:
/// section bytes, directories, slot targets and PE checksum.
pub fn verify_applied(data: &[u8], patch: &Hpatch) -> Result<VerifyReport, String> {
    patch.validate().map_err(|e| e.join("; "))?;
    let pe_info = pe::parse(data)?;
    let mut problems = Vec::new();
    let section_bytes = patch.new_section.bytes()?;

    let mut section_rva = 0u32;
    let mut section_size = 0u32;
    match pe_info.section_by_name(&patch.new_section.name) {
        None => problems.push(format!("section {:?} not found", patch.new_section.name)),
        Some(s) => {
            section_rva = s.virtual_address;
            section_size = s.virtual_size;
            if s.virtual_address != patch.new_section.planned_rva {
                problems.push(format!(
                    "section rva 0x{:x} != planned 0x{:x}",
                    s.virtual_address, patch.new_section.planned_rva
                ));
            }
            if s.virtual_size as usize != section_bytes.len() {
                problems.push(format!(
                    "section virtual size {} != packed {}",
                    s.virtual_size,
                    section_bytes.len()
                ));
            }
            let start = s.pointer_to_raw_data as usize;
            let end = start + s.virtual_size as usize;
            if end > data.len() {
                problems.push("section raw data is truncated".into());
            } else if &data[start..end] != section_bytes.as_slice() {
                problems.push("section bytes differ from the patch package".into());
            }
        }
    }

    for d in &patch.directories {
        let (rva, size) = pe_info.data_dir(d.index as usize);
        if rva != d.rva || size != d.size {
            problems.push(format!(
                "directory {} is (0x{rva:x}, {size}), expected (0x{:x}, {})",
                d.index, d.rva, d.size
            ));
        }
        // The table must lie inside the new section and match the packed bytes.
        if rva >= section_rva {
            let rel = (rva - section_rva) as usize;
            if rel + size as usize <= section_bytes.len() {
                let Some(off) = pe_info.rva_to_offset(rva) else {
                    problems.push(format!("directory {} does not map to file data", d.index));
                    continue;
                };
                if &data[off..off + size as usize] != &section_bytes[rel..rel + size as usize] {
                    problems.push(format!("directory {} table bytes differ from the patch package", d.index));
                }
            }
        }
    }

    let mut slots_ok = 0usize;
    for p in &patch.patches {
        let Some(off) = pe_info.rva_to_offset(p.field_rva) else {
            problems.push(format!("site {:?}: field rva does not map to file data", p.site));
            continue;
        };
        if off + 8 > data.len() {
            problems.push(format!("site {:?}: field offset out of range", p.site));
            continue;
        }
        let val = u64::from_le_bytes(data[off..off + 8].try_into().unwrap());
        let want = pe_info.image_base.wrapping_add(p.new_target_rva as u64);
        let mut slot_ok = val == want;
        if val != want {
            problems.push(format!(
                "site {:?}: target is 0x{val:x}, expected 0x{want:x}",
                p.site
            ));
        }
        if let Some(want_flags) = p.new_flags_value {
            let flags_off = off + 16; // target (48) -> flags (64)
            if flags_off + 8 > data.len() {
                problems.push(format!("site {:?}: flags field out of range", p.site));
                slot_ok = false;
            } else {
                let flags = u64::from_le_bytes(data[flags_off..flags_off + 8].try_into().unwrap());
                if flags != want_flags {
                    problems.push(format!(
                        "site {:?}: flags is 0x{flags:x}, expected 0x{want_flags:x}",
                        p.site
                    ));
                    slot_ok = false;
                }
            }
        }
        if slot_ok {
            slots_ok += 1;
        }
    }

    let stored = pe_info.checksum;
    let computed = pe::compute_checksum(data, &pe_info);
    let checksum_ok = stored == computed;
    if !checksum_ok {
        problems.push(format!("PE checksum 0x{stored:08x} != computed 0x{computed:08x}"));
    }
    if stored == 0 {
        // A zero checksum is accepted by Windows, but our apply always writes a real one.
        problems.push("PE checksum is zero".into());
    }
    let aslr_cleared = pe_info.dll_characteristics & (DLLCHAR_DYNAMIC_BASE | DLLCHAR_HIGH_ENTROPY_VA) == 0;

    Ok(VerifyReport {
        ok: problems.is_empty(),
        section_rva,
        section_size,
        slots_ok,
        checksum_ok,
        aslr_cleared,
        problems,
    })
}