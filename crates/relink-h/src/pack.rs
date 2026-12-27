//! Pack stage: lay out mod COFF objects inside one new PE section, resolve symbols
//! (object-local, cross-mod exports, baseline symbol map), apply relocations, merge unwind
//! and base-relocation tables, and emit the `.hpatch` package.
//!
//! Layout of the new section (`planned_rva` = first page after the baseline image):
//!
//! ```text
//! +0                      mod sections, each at its COFF alignment
//!                         (.text / .rdata / .xdata / .pdata copies / .bss ...)
//! align 4                 merged RUNTIME_FUNCTION table  -> Exception directory (index 3)
//! align 4                 baseline .reloc blocks + new DIR64 block -> BaseReloc directory (5)
//! ```

use crate::coff::{
    CoffObject, CLASS_EXTERNAL, CLASS_WEAK_EXTERNAL, COMDAT_ANY, COMDAT_EXACT_MATCH,
    COMDAT_LARGEST, COMDAT_NO_DUPLICATES, COMDAT_SAME_SIZE,
};
use crate::coff::{
    REL_AMD64_ABSOLUTE, REL_AMD64_ADDR32, REL_AMD64_ADDR32NB, REL_AMD64_ADDR64, REL_AMD64_REL32,
    REL_AMD64_REL32_1, REL_AMD64_REL32_2, REL_AMD64_REL32_3, REL_AMD64_REL32_4, REL_AMD64_REL32_5,
};
use crate::manifest::ModManifest;
use crate::patch::{
    BaselineRef, DirEntry, ExportInfo, HookInfo, Hpatch, LinkBundle, LinkObject, ModInfo, NewSection,
    SlotPatch, HPATCH_FORMAT,
};
use crate::pe::{self, DIR_BASERELOC, DIR_EXCEPTION, SCN_RELINK};
use crate::site::{self, SlotInfo};
use crate::symbols::SymbolMap;
use crate::util::{align_up, hex_encode, read_u32, sha256_bytes, write_u32, write_u64};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

pub struct ModObject {
    pub manifest: ModManifest,
    /// Path of the compiled `.obj` (for messages).
    pub obj_path: PathBuf,
    /// Raw COFF object bytes.
    pub obj_bytes: Vec<u8>,
}

pub struct PackedPatch {
    pub patch: Hpatch,
    /// Unused padding in `new_section.bytes` beyond `virtual_size` (diagnostics only).
    pub planned_rva: u32,
}

struct Placement {
    mod_idx: usize,
    sec_idx: usize,
    name: String,
    /// Offset inside the new section blob.
    offset: u32,
    size: u32,
    /// RVA = planned_rva + offset.
    rva: u32,
    is_pdata: bool,
}

struct ParsedMod {
    obj: CoffObject,
    obj_sha256: String,
    /// 1-based section index -> placement id (None when skipped or empty).
    sec_map: Vec<Option<usize>>,
}

struct HookSubscription {
    mod_idx: usize,
    symbol: String,
    fn_rva: u32,
    priority: i32,
    dispatch: Option<String>,
    before: Vec<String>,
    after: Vec<String>,
    arity: Option<u32>,
}

struct PlannedSite {
    slot: SlotInfo,
    subscribers: Vec<HookSubscription>,
    table_rva: Option<u32>,
}

/// Counts top-level parameters in a documented `extern "C" fn(...)` signature.
/// Returns `None` when the optional signature is absent or not parseable.
fn infer_signature_arity(signature: Option<&str>) -> Option<u32> {
    let signature = signature?;
    let open = signature.find('(')?;
    let close = signature.rfind(')')?;
    if close <= open {
        return None;
    }
    let args = signature[open + 1..close].trim();
    if args.is_empty() {
        return Some(0);
    }
    let mut depth = 0i32;
    let mut commas = 0u32;
    for c in args.chars() {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' => depth -= 1,
            ',' if depth == 0 => commas += 1,
            _ => {}
        }
    }
    Some(commas + 1)
}

/// How a COMDAT section must be treated when another object already placed the same key.
enum ComdatRule {
    /// Not a COMDAT, or an ASSOCIATIVE/SECTION/unknown one: always place, never dedupe.
    PlaceAlways,
    /// NO_DUPLICATES: a second definition of the key in another mod is a hard error.
    Unique(String),
    /// ANY / SAME_SIZE / EXACT_MATCH / LARGEST: identical definitions may share one copy.
    Dedupe(String),
}

fn comdat_rule(obj: &CoffObject, sec_idx1: usize) -> ComdatRule {
    let Some(info) = obj.comdat.get(sec_idx1 - 1).and_then(|c| c.as_ref()) else {
        return ComdatRule::PlaceAlways;
    };
    match info.selection {
        COMDAT_NO_DUPLICATES => ComdatRule::Unique(info.key_name.clone()),
        COMDAT_ANY | COMDAT_SAME_SIZE | COMDAT_EXACT_MATCH | COMDAT_LARGEST => {
            ComdatRule::Dedupe(info.key_name.clone())
        }
        _ => ComdatRule::PlaceAlways,
    }
}

/// Builds the patch package for `mods` (already in resolved load order).
pub fn build_patch(
    baseline_path: &std::path::Path,
    baseline_data: &[u8],
    baseline_symbols: &SymbolMap,
    mods: &[ModObject],
    generator: &str,
    now_unix: u64,
) -> Result<PackedPatch, String> {
    if mods.is_empty() {
        return Err("no mods to pack".into());
    }
    let pe_info = pe::parse(baseline_data)?;
    let (_, scan) = site::scan_exe(baseline_data)?;
    let slots: BTreeMap<String, SlotInfo> =
        scan.slots.iter().map(|s| (s.site_id.clone(), s.clone())).collect();
    let planned_rva = u32::try_from(pe_info.next_section_rva())
        .map_err(|_| "planned section RVA overflows 32 bits".to_string())?;
    let image_base = pe_info.image_base;

    // ---- 0. Validate hook site ids against the baseline before heavy work. ----
    for m in mods {
        for h in &m.manifest.hook {
            if !slots.contains_key(&h.site) {
                let mut avail: Vec<&str> = slots.keys().map(|s| s.as_str()).collect();
                avail.sort();
                return Err(format!(
                    "mod {:?} hooks site {:?}, but the baseline declares no such site. Available sites: {}",
                    m.manifest.id,
                    h.site,
                    if avail.is_empty() { "(none — was the baseline built with relink-site?)".to_string() } else { avail.join(", ") }
                ));
            }
        }
    }

    // ---- 1. Parse objects. ----
    let mut parsed: Vec<ParsedMod> = Vec::with_capacity(mods.len());
    for m in mods {
        let obj = CoffObject::parse(&m.obj_bytes, &m.obj_path.display().to_string())?;
        parsed.push(ParsedMod {
            obj,
            obj_sha256: hex_encode(&sha256_bytes(&m.obj_bytes)),
            sec_map: Vec::new(),
        });
    }

    // ---- 2. Lay out sections in the new section blob. ----
    let mut blob: Vec<u8> = Vec::new();
    let mut placements: Vec<Placement> = Vec::new();
    let mut comdat_seen: BTreeMap<String, (usize, u32)> = BTreeMap::new(); // key -> (placement, size)
    let mut unique_seen: BTreeMap<String, usize> = BTreeMap::new(); // NO_DUPLICATES key -> mod_idx
    for (mi, pm) in parsed.iter_mut().enumerate() {
        let nsec = pm.obj.sections.len();
        pm.sec_map = vec![None; nsec + 1];
        for si in 1..=nsec {
            let sec = pm.obj.sections[si - 1].clone();
            if sec.is_skippable() {
                continue;
            }
            let data = pm.obj.section_data(si).map_err(|e| format!("mod {:?}: {e}", mods[mi].manifest.id))?;
            if data.is_empty() {
                continue;
            }
            let key = match comdat_rule(&pm.obj, si) {
                ComdatRule::PlaceAlways => None,
                ComdatRule::Unique(name) => {
                    if let Some(&first_mod) = unique_seen.get(&name) {
                        return Err(format!(
                            "COMDAT symbol {name:?} is defined by both mod {:?} and mod {:?}, but it is marked \
                             NO_DUPLICATES; two mods cannot both define the same symbol",
                            mods[first_mod].manifest.id, mods[mi].manifest.id
                        ));
                    }
                    unique_seen.insert(name, mi);
                    None
                }
                ComdatRule::Dedupe(name) => Some(name),
            };
            if let Some(k) = &key {
                if let Some(&(pid, size)) = comdat_seen.get(k) {
                    if size != data.len() as u32 {
                        return Err(format!(
                            "COMDAT {k:?} appears with different sizes ({size} vs {} bytes) in mods {:?} and {:?}; \
                             cannot deduplicate",
                            data.len(), mods[placements[pid].mod_idx].manifest.id, mods[mi].manifest.id
                        ));
                    }
                    pm.sec_map[si] = Some(pid);
                    continue;
                }
            }
            let align = sec.alignment().max(1) as u64;
            let off = align_up(blob.len() as u64, align) as u32;
            if off > blob.len() as u32 {
                blob.resize(off as usize, 0);
            }
            let pid = placements.len();
            let is_pdata = sec.name == ".pdata";
            placements.push(Placement {
                mod_idx: mi,
                sec_idx: si,
                name: sec.name.clone(),
                offset: off,
                size: data.len() as u32,
                rva: planned_rva + off,
                is_pdata,
            });
            blob.extend_from_slice(&data);
            pm.sec_map[si] = Some(pid);
            if let Some(k) = key {
                comdat_seen.insert(k, (pid, data.len() as u32));
            }
        }
    }

    // ---- 3. Collect defined symbols and declared exports. ----
    // declared_exports: symbol -> (mod_idx, rva)
    let mut declared_exports: BTreeMap<String, (usize, u32)> = BTreeMap::new();
    let mut per_mod_exports: Vec<Vec<ExportInfo>> = Vec::with_capacity(parsed.len());
    for (mi, pm) in parsed.iter().enumerate() {
        let mut defs: BTreeMap<String, u32> = BTreeMap::new();
        for sym in &pm.obj.symbols {
            if sym.section <= 0 || sym.is_section_def {
                continue;
            }
            if sym.storage_class != CLASS_EXTERNAL && sym.storage_class != CLASS_WEAK_EXTERNAL {
                continue;
            }
            let si = sym.section as usize;
            let Some(Some(pid)) = pm.sec_map.get(si) else { continue };
            let p = &placements[*pid];
            let rva = p
                .rva
                .checked_add(sym.value)
                .ok_or_else(|| format!("symbol {:?}: RVA overflow", sym.name))?;
            if let Some(prev) = defs.insert(sym.name.clone(), rva) {
                if prev != rva {
                    return Err(format!(
                        "mod {:?} defines symbol {:?} twice at different addresses (0x{prev:x}, 0x{rva:x})",
                        mods[mi].manifest.id, sym.name
                    ));
                }
            }
        }
        // Verify each declared export exists in this mod's object.
        let mut exports = Vec::new();
        for e in &mods[mi].manifest.export {
            let Some(&rva) = defs.get(&e.symbol) else {
                let mut candidates: Vec<&String> = defs.keys().collect();
                candidates.sort();
                return Err(format!(
                    "mod {:?} declares export {:?}, but its object does not define that symbol. \
                     Defined external symbols in {}: {}",
                    mods[mi].manifest.id,
                    e.symbol,
                    mods[mi].obj_path.display(),
                    if candidates.is_empty() { "(none)".to_string() } else { candidates.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ") }
                ));
            };
            if let Some((other, _)) = declared_exports.get(&e.symbol) {
                return Err(format!(
                    "export {:?} is declared by both {:?} and {:?}",
                    e.symbol, mods[*other].manifest.id, mods[mi].manifest.id
                ));
            }
            declared_exports.insert(e.symbol.clone(), (mi, rva));
            exports.push(ExportInfo {
                symbol: e.symbol.clone(),
                rva,
            });
        }
        per_mod_exports.push(exports);
        let _ = &defs;
    }

    // ---- 4. Apply relocations. ----
    let mut new_reloc_rvas: Vec<u32> = Vec::new(); // absolute RVAs in the new section needing DIR64
    let mut referenced_baseline_symbols = BTreeMap::new();
    let mut reloc_count = 0usize;
    for (mi, pm) in parsed.iter().enumerate() {
        let mod_id = &mods[mi].manifest.id;
        for si in 1..=pm.obj.sections.len() {
            let Some(Some(pid)) = pm.sec_map.get(si).copied() else { continue };
            let p = &placements[pid];
            if p.mod_idx != mi || p.sec_idx != si {
                continue; // COMDAT alias: its relocations belong to the kept copy
            }
            let relocs = pm.obj.section_relocs(si).map_err(|e| format!("mod {mod_id:?}: {e}"))?;
            for rel in relocs {
                let loc = p.offset as usize + rel.offset as usize;
                let width: usize = match rel.kind {
                    REL_AMD64_ADDR64 => 8,
                    REL_AMD64_ABSOLUTE => 0,
                    _ => 4,
                };
                if (rel.offset as u64) + width as u64 > p.size as u64 || loc + width > blob.len() {
                    return Err(format!(
                        "mod {mod_id:?} section {:?}: relocation at offset 0x{:x} exceeds section size {}",
                        p.name, rel.offset, p.size
                    ));
                }
                let sym = &pm.obj.symbols[rel.symbol as usize];
                let (s_rva, target_desc): (u64, String) = if sym.section > 0 {
                    let tsi = sym.section as usize;
                    let Some(Some(tpid)) = pm.sec_map.get(tsi).copied() else {
                        return Err(format!(
                            "mod {mod_id:?} section {:?}: relocation at 0x{:x} references symbol {:?} in section #{tsi}, which was not placed",
                            p.name, rel.offset, sym.name
                        ));
                    };
                    (
                        placements[tpid].rva as u64 + sym.value as u64,
                        format!("{}::{:?}+0x{:x}", mod_id, sym.name, sym.value),
                    )
                } else if sym.section == -1 {
                    (sym.value as u64, format!("absolute {:?}", sym.name))
                } else {
                    // Undefined symbol: must be a declared export of a loaded mod or a baseline symbol.
                    if let Some(&(owner, rva)) = declared_exports.get(&sym.name) {
                        (
                            rva as u64,
                            format!("{}::{} (export)", mods[owner].manifest.id, sym.name),
                        )
                    } else if let Some(&rva) = baseline_symbols.get(&sym.name) {
                        referenced_baseline_symbols.insert(sym.name.clone(), rva);
                        (rva, format!("baseline:{}(0x{rva:x})", sym.name))
                    } else {
                        let mut hint = String::new();
                        if sym.name.starts_with("_ZN") || sym.name.starts_with("_RN") || sym.name.contains("..") {
                            hint = " (this looks like a mangled Rust symbol: either it is missing from the baseline symbol map or the mod uses std/core functionality the baseline does not export)".to_string();
                        }
                        return Err(format!(
                            "unresolved symbol {:?} referenced by mod {mod_id:?} (section {:?}, offset 0x{:x}). \
                             It is neither exported by another loaded mod (declare it under [[export]] and add a \
                             [[require]]), nor present in the baseline symbol map{hint}",
                            sym.name, p.name, rel.offset
                        ));
                    }
                };
                let p_rva = p.rva as u64 + rel.offset as u64;
                match rel.kind {
                    REL_AMD64_ABSOLUTE => {}
                    REL_AMD64_ADDR64 => {
                        let a = u64::from_le_bytes(blob[loc..loc + 8].try_into().unwrap());
                        let val = image_base
                            .wrapping_add(s_rva)
                            .wrapping_add(a);
                        write_u64(&mut blob, loc, val)?;
                        new_reloc_rvas.push(p_rva as u32);
                    }
                    REL_AMD64_ADDR32 => {
                        return Err(format!(
                            "mod {mod_id:?}: relocation ADDR32 at {target_desc} is not supported on x86-64 PE32+"
                        ));
                    }
                    REL_AMD64_ADDR32NB => {
                        let a = u32::from_le_bytes(blob[loc..loc + 4].try_into().unwrap()) as u64;
                        let val = s_rva + a;
                        if val > u32::MAX as u64 {
                            return Err(format!("mod {mod_id:?}: ADDR32NB overflow for {target_desc}"));
                        }
                        write_u32(&mut blob, loc, val as u32)?;
                    }
                    REL_AMD64_REL32
                    | REL_AMD64_REL32_1
                    | REL_AMD64_REL32_2
                    | REL_AMD64_REL32_3
                    | REL_AMD64_REL32_4
                    | REL_AMD64_REL32_5 => {
                        let a = i32::from_le_bytes(blob[loc..loc + 4].try_into().unwrap()) as i64;
                        let k = (rel.kind - REL_AMD64_REL32) as i64; // 0..=5 extra bytes
                        let next = p_rva as i64 + 4 + k;
                        let val = s_rva as i64 + a - next;
                        if val < i32::MIN as i64 || val > i32::MAX as i64 {
                            return Err(format!(
                                "mod {mod_id:?}: REL32 out of range for {target_desc} (value {val})"
                            ));
                        }
                        write_u32(&mut blob, loc, (val as i32) as u32)?;
                    }
                    other => {
                        return Err(format!(
                            "mod {mod_id:?} section {:?}: relocation type {other} at 0x{:x} ({target_desc}) is not supported",
                            p.name, rel.offset
                        ));
                    }
                }
                reloc_count += 1;
            }
        }
    }

    // ---- 4.5 Group same-site hooks, order them and emit dispatch tables. ----
    let mut hooks_by_site: BTreeMap<String, Vec<HookSubscription>> = BTreeMap::new();
    for (mi, m) in mods.iter().enumerate() {
        for h in &m.manifest.hook {
            let Some(&(owner, fn_rva)) = declared_exports.get(&h.symbol) else {
                return Err(format!(
                    "mod {:?}: hook symbol {:?} is not a declared export",
                    m.manifest.id, h.symbol
                ));
            };
            if owner != mi {
                return Err(format!(
                    "mod {:?}: hook symbol {:?} resolves to an export of another mod",
                    m.manifest.id, h.symbol
                ));
            }
            let signature = m
                .manifest
                .export
                .iter()
                .find(|e| e.symbol == h.symbol)
                .and_then(|e| e.signature.as_deref());
            hooks_by_site.entry(h.site.clone()).or_default().push(HookSubscription {
                mod_idx: mi,
                symbol: h.symbol.clone(),
                fn_rva,
                priority: h.priority,
                dispatch: h.dispatch.clone(),
                before: h.before.clone(),
                after: h.after.clone(),
                arity: infer_signature_arity(signature),
            });
        }
    }

    let mut planned_sites: BTreeMap<String, PlannedSite> = BTreeMap::new();
    let mut flag_reloc_rvas: Vec<u32> = Vec::new();
    for (site_id, mut subscribers) in hooks_by_site {
        let slot = slots[&site_id].clone();
        if slot.target_ptr != slot.default_ptr {
            return Err(format!(
                "baseline slot {site_id:?} is already redirected (target 0x{:x} != default 0x{:x}); \
                 is this baseline already a moded executable?",
                slot.target_ptr, slot.default_ptr
            ));
        }
        subscribers.sort_by_key(|s| (s.priority, s.mod_idx, s.symbol.clone()));

        let mut policy = site::DISPATCH_POLICY_ALL;
        let mut arity = 0u32;
        let mut table_rva = None;
        if subscribers.len() > 1 {
            if slot.abi_version < site::SLOT_ABI_VERSION_DISPATCH {
                return Err(format!(
                    "site {site_id:?} has {} subscribers, but this baseline uses relink-site ABI v{}; \
                     rebuild the baseline with the current Graft/relink-site to enable same-slot dispatch",
                    subscribers.len(),
                    slot.abi_version
                ));
            }
            if subscribers.iter().any(|s| !s.before.is_empty() || !s.after.is_empty()) {
                return Err(format!(
                    "site {site_id:?}: per-hook before/after ordering is parsed but not implemented yet; \
                     use integer `priority` (lower runs first) for v0 multi-subscriber ordering"
                ));
            }
            let wants_first = subscribers
                .iter()
                .any(|s| s.dispatch.as_deref() == Some("first_handled"));
            let wants_all = subscribers.iter().any(|s| s.dispatch.as_deref() == Some("all"));
            if wants_first && wants_all {
                return Err(format!(
                    "site {site_id:?}: subscribers disagree on dispatch policy; \"all\" and \
                     \"first_handled\" cannot be mixed on one slot"
                ));
            }
            if wants_first {
                policy = site::DISPATCH_POLICY_FIRST_HANDLED;
            }
            let known_arities: Vec<u32> = subscribers.iter().filter_map(|s| s.arity).collect();
            if let Some(&first_arity) = known_arities.first() {
                if known_arities.iter().any(|a| *a != first_arity) {
                    return Err(format!(
                        "site {site_id:?}: hook signatures have different parameter counts {known_arities:?}"
                    ));
                }
                arity = first_arity;
            }
            let default_rva = slot.default_rva.ok_or_else(|| {
                format!("site {site_id:?}: default target is outside the baseline image")
            })?;

            let table_off = align_up(blob.len() as u64, 4) as usize;
            blob.resize(table_off, 0);
            let this_table_rva = planned_rva + table_off as u32;
            let mut table = Vec::with_capacity(28 + subscribers.len() * 4);
            table.extend_from_slice(site::DISPATCH_MAGIC);
            for value in [
                site::DISPATCH_VERSION,
                policy,
                arity,
                subscribers.len() as u32,
                this_table_rva,
                default_rva,
            ] {
                table.extend_from_slice(&value.to_le_bytes());
            }
            for sub in &subscribers {
                table.extend_from_slice(&sub.fn_rva.to_le_bytes());
            }
            blob.extend_from_slice(&table);
            table_rva = Some(this_table_rva);
            flag_reloc_rvas.push(slot.rva + 64);
        }

        let _ = (policy, arity); // Values were encoded in the table bytes above.
        planned_sites.insert(site_id, PlannedSite { slot, subscribers, table_rva });
    }

    // ---- 5. Merge exception table (.pdata). ----
    let mut rf_entries: Vec<[u32; 3]> = Vec::new();
    let (orig_pd_rva, orig_pd_size) = pe_info.data_dir(DIR_EXCEPTION);
    if orig_pd_rva != 0 && orig_pd_size > 0 {
        let Some(off) = pe_info.rva_to_offset(orig_pd_rva) else {
            return Err(format!(
                "baseline exception directory (rva 0x{orig_pd_rva:x}) does not map to file data"
            ));
        };
        let size = orig_pd_size as usize / 12 * 12;
        if off + size > baseline_data.len() {
            return Err("baseline exception directory exceeds file size".into());
        }
        for c in baseline_data[off..off + size].chunks_exact(12) {
            rf_entries.push([
                read_u32(c, 0)?,
                read_u32(c, 4)?,
                read_u32(c, 8)?,
            ]);
        }
    }
    let orig_pd_count = rf_entries.len();
    for p in &placements {
        if !p.is_pdata {
            continue;
        }
        let start = p.offset as usize;
        let end = start + p.size as usize;
        if p.size % 12 != 0 {
            return Err(format!(
                "mod {:?}: .pdata size {} is not a multiple of 12",
                mods[p.mod_idx].manifest.id, p.size
            ));
        }
        for c in blob[start..end].chunks_exact(12) {
            let e = [read_u32(c, 0)?, read_u32(c, 4)?, read_u32(c, 8)?];
            if e != [0, 0, 0] {
                rf_entries.push(e);
            }
        }
    }
    // Assign new-section function RVAs (>= planned_rva) sort after baseline entries.
    // Sort by BeginAddress; baseline and new entries never collide.
    rf_entries.sort_by_key(|e| e[0]);
    let mut directories: Vec<DirEntry> = Vec::new();
    if !rf_entries.is_empty() {
        let table_off = align_up(blob.len() as u64, 4);
        blob.resize(table_off as usize, 0);
        for e in &rf_entries {
            blob.extend_from_slice(&e[0].to_le_bytes());
            blob.extend_from_slice(&e[1].to_le_bytes());
            blob.extend_from_slice(&e[2].to_le_bytes());
        }
        directories.push(DirEntry {
            index: DIR_EXCEPTION as u32,
            name: "exception".into(),
            rva: planned_rva + table_off as u32,
            size: (rf_entries.len() * 12) as u32,
        });
    }

    // ---- 6. Merge base relocation table. ----
    // Rebuild page blocks so a slot-flags relocation joins the baseline block for its existing
    // page instead of emitting a second block with the same page RVA.
    let mut reloc_pages: BTreeMap<u32, BTreeSet<u16>> = BTreeMap::new();
    let (orig_rel_rva, orig_rel_size) = pe_info.data_dir(DIR_BASERELOC);
    if orig_rel_rva != 0 && orig_rel_size > 0 {
        let Some(off) = pe_info.rva_to_offset(orig_rel_rva) else {
            return Err(format!(
                "baseline base-relocation directory (rva 0x{orig_rel_rva:x}) does not map to file data"
            ));
        };
        let size = orig_rel_size as usize;
        if off + size > baseline_data.len() {
            return Err("baseline base-relocation directory exceeds file size".into());
        }
        let mut pos = 0usize;
        while pos + 8 <= size {
            let page = read_u32(baseline_data, off + pos)?;
            let bsize = read_u32(baseline_data, off + pos + 4)? as usize;
            if page == 0 && bsize == 0 {
                break; // trailing padding
            }
            if bsize < 8 || bsize % 4 != 0 || pos + bsize > size {
                return Err(format!(
                    "baseline .reloc has a malformed block at offset 0x{pos:x} (page 0x{page:x}, size 0x{bsize:x})"
                ));
            }
            let entries = reloc_pages.entry(page).or_default();
            let count = (bsize - 8) / 2;
            for i in 0..count {
                let raw = u16::from_le_bytes([
                    baseline_data[off + pos + 8 + i * 2],
                    baseline_data[off + pos + 9 + i * 2],
                ]);
                if raw >> 12 == 0 {
                    continue; // padding
                }
                entries.insert(raw);
            }
            pos += bsize;
        }
    }
    for rva in new_reloc_rvas.iter().copied().chain(flag_reloc_rvas.iter().copied()) {
        let entry = (10u16 << 12) | ((rva & 0x0FFF) as u16); // IMAGE_REL_BASED_DIR64
        reloc_pages.entry(rva & !0xFFF).or_default().insert(entry);
    }
    if !reloc_pages.is_empty() {
        let table_off = align_up(blob.len() as u64, 4);
        blob.resize(table_off as usize, 0);
        let mut table: Vec<u8> = Vec::new();
        for (page, offsets) in &reloc_pages {
            let count = offsets.len();
            let padded = if count % 2 == 1 { count + 1 } else { count };
            let block_size = (8 + padded * 2) as u32;
            table.extend_from_slice(&page.to_le_bytes());
            table.extend_from_slice(&block_size.to_le_bytes());
            for entry in offsets {
                table.extend_from_slice(&entry.to_le_bytes());
            }
            if padded > count {
                table.extend_from_slice(&0u16.to_le_bytes()); // ABSOLUTE padding
            }
        }
        blob.extend_from_slice(&table);
        directories.push(DirEntry {
            index: DIR_BASERELOC as u32,
            name: "basereloc".into(),
            rva: planned_rva + table_off as u32,
            size: table.len() as u32,
        });
    }

    // ---- 7. Slot patches and per-mod hook metadata. ----
    let mut patches: Vec<SlotPatch> = Vec::new();
    for (site_id, planned) in &planned_sites {
        let slot = &planned.slot;
        let field_off = slot.file_offset + 48;
        let expected_old = &baseline_data[field_off..field_off + 8];
        let first = &planned.subscribers[0];
        let (mod_id, symbol) = if planned.subscribers.len() == 1 {
            (
                mods[first.mod_idx].manifest.id.clone(),
                first.symbol.clone(),
            )
        } else {
            (
                "graft:dispatch".to_string(),
                format!(
                    "{}+{}",
                    first.symbol,
                    planned.subscribers.len() - 1
                ),
            )
        };
        let expected_flags_hex = if planned.table_rva.is_some() {
            Some(hex_encode(
                &baseline_data[slot.file_offset + 64..slot.file_offset + 72],
            ))
        } else {
            None
        };
        let new_flags_value = planned
            .table_rva
            .map(|rva| image_base.wrapping_add(rva as u64));
        patches.push(SlotPatch {
            kind: "slot".into(),
            site: site_id.clone(),
            mod_id,
            symbol,
            field_rva: slot.target_field_rva(),
            expected_old_hex: hex_encode(expected_old),
            new_target_rva: first.fn_rva,
            expected_flags_hex,
            new_flags_value,
        });
    }

    let mut mod_infos: Vec<ModInfo> = Vec::with_capacity(mods.len());
    for (mi, m) in mods.iter().enumerate() {
        let mut hooks = Vec::new();
        for h in &m.manifest.hook {
            let Some(&(owner, fn_rva)) = declared_exports.get(&h.symbol) else {
                return Err(format!(
                    "mod {:?}: hook symbol {:?} is not a declared export",
                    m.manifest.id, h.symbol
                ));
            };
            if owner != mi {
                return Err(format!(
                    "mod {:?}: hook symbol {:?} resolves to an export of another mod",
                    m.manifest.id, h.symbol
                ));
            }
            hooks.push(HookInfo {
                site: h.site.clone(),
                symbol: h.symbol.clone(),
                fn_rva,
            });
        }
        mod_infos.push(ModInfo {
            id: m.manifest.id.clone(),
            version: m.manifest.version.clone(),
            order_index: mi,
            obj_sha256: parsed[mi].obj_sha256.clone(),
            hooks,
            exports: per_mod_exports[mi].clone(),
        });
    }

    // ---- 8. Assemble the patch. ----
    let mut link_objects = Vec::with_capacity(mods.len());
    for m in mods {
        let manifest_toml = toml::to_string(&m.manifest)
            .map_err(|e| format!("mod {:?}: cannot serialize manifest for link bundle: {e}", m.manifest.id))?;
        link_objects.push(LinkObject {
            mod_id: m.manifest.id.clone(),
            version: m.manifest.version.clone(),
            manifest_toml,
            object_hex: hex_encode(&m.obj_bytes),
        });
    }

    let mut notes = Vec::new();
    notes.push(format!(
        "{} relocations applied across {} placed sections ({} COMDAT aliases deduplicated)",
        reloc_count,
        placements.len(),
        parsed
            .iter()
            .map(|pm| pm.sec_map.iter().filter(|s| s.is_some()).count())
            .sum::<usize>()
            .saturating_sub(placements.len())
    ));
    if orig_pd_count > 0 {
        notes.push(format!(
            "exception table: {orig_pd_count} baseline entries + {} new entries",
            rf_entries.len() - orig_pd_count
        ));
    } else if !rf_entries.is_empty() {
        notes.push(format!("exception table: {} new entries (baseline had none)", rf_entries.len()));
    }
    if !new_reloc_rvas.is_empty() {
        notes.push(format!(
            "base relocations: {} DIR64 entries added in the new section (keeps ASLR working if DYNAMIC_BASE is kept)",
            new_reloc_rvas.len()
        ));
    }

    let patch = Hpatch {
        format: HPATCH_FORMAT,
        generator: generator.to_string(),
        created_unix: now_unix,
        baseline: BaselineRef {
            sha256: hex_encode(&sha256_bytes(baseline_data)),
            size: baseline_data.len() as u64,
            image_base,
        },
        mods: mod_infos,
        new_section: NewSection {
            name: ".relink".into(),
            planned_rva,
            virtual_size: blob.len() as u32,
            characteristics: SCN_RELINK,
            bytes_hex: hex_encode(&blob),
        },
        patches,
        directories,
        notes,
        link_bundle: Some(LinkBundle {
            baseline_symbols: referenced_baseline_symbols,
            objects: link_objects,
        }),
    };
    patch.validate().map_err(|e| format!("internal error: generated patch is invalid: {}", e.join("; ")))?;
    let _ = baseline_path;
    Ok(PackedPatch {
        patch,
        planned_rva,
    })
}