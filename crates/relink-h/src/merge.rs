//! Merge several independently built linkable `.hpatch` files into one packable mod set.
//!
//! Finalized patch sections are not safely concatenated: COFF relocations such as
//! `ADDR32NB` have already become RVAs, and each patch chose the same preferred section RVA.
//! Instead, new patches carry their raw COFF objects plus the baseline symbols they used.
//! This module reconstructs the same inputs `relink-h build` would have received and runs
//! the ordinary packer once, producing one combined patch against the pristine baseline.

use crate::manifest::ModManifest;
use crate::pack::{build_patch, ModObject, PackedPatch};
use crate::patch::Hpatch;
use crate::resolve;
use crate::symbols::SymbolMap;
use crate::util::{hex_decode, sha256_bytes};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

struct ReconstructedMod {
    object: ModObject,
}

/// Re-links all mods contained in `patches` into a single [`Hpatch`].
///
/// `patches` must all target the same pristine baseline. The order of the input slice is
/// used only as a deterministic tie-break; manifest dependencies and `[order]` are solved
/// by the normal resolver.
pub fn merge_link_patches(
    baseline_path: &Path,
    baseline_data: &[u8],
    patches: &[Hpatch],
    generator: &str,
    now_unix: u64,
) -> Result<PackedPatch, String> {
    if patches.is_empty() {
        return Err("no patches to merge".into());
    }

    let baseline_sha = crate::util::hex_encode(&sha256_bytes(baseline_data));
    let baseline_size = baseline_data.len() as u64;
    let image_base = crate::pe::parse(baseline_data)?.image_base;

    let mut symbols = SymbolMap::new();
    let mut reconstructed: Vec<ReconstructedMod> = Vec::new();
    let mut seen_ids = BTreeMap::new();

    for (patch_idx, patch) in patches.iter().enumerate() {
        patch
            .validate()
            .map_err(|e| format!("patch #{} is invalid:\n  - {}", patch_idx + 1, e.join("\n  - ")))?;

        if !patch.baseline.sha256.eq_ignore_ascii_case(&baseline_sha) {
            return Err(format!(
                "patch #{} targets baseline {}, but current baseline is {baseline_sha}",
                patch_idx + 1,
                patch.baseline.sha256
            ));
        }
        if patch.baseline.size != baseline_size {
            return Err(format!(
                "patch #{} targets baseline size {}, but current baseline is {baseline_size}",
                patch_idx + 1,
                patch.baseline.size
            ));
        }
        if patch.baseline.image_base != image_base {
            return Err(format!(
                "patch #{} targets image base 0x{:x}, but current baseline has 0x{image_base:x}",
                patch_idx + 1,
                patch.baseline.image_base
            ));
        }

        let Some(bundle) = &patch.link_bundle else {
            return Err(format!(
                "patch #{} ({}) does not contain relocatable link metadata. \
                 It was built by an older relink-h or distributed as a final-only patch. \
                 Rebuild it with the current relink-h, or combine source mods with \
                 `relink-h build --mod A --mod B`.",
                patch_idx + 1,
                patch.generator
            ));
        };

        if bundle.objects.len() != patch.mods.len() {
            return Err(format!(
                "patch #{} has {} mod metadata entries but {} link objects",
                patch_idx + 1,
                patch.mods.len(),
                bundle.objects.len()
            ));
        }

        for (name, rva) in &bundle.baseline_symbols {
            if let Some(prev) = symbols.get(name) {
                if prev != rva {
                    return Err(format!(
                        "baseline symbol {name:?} has conflicting RVAs 0x{prev:x} and 0x{rva:x}"
                    ));
                }
            } else {
                symbols.insert(name.clone(), *rva);
            }
        }

        for (mod_idx, (info, object)) in patch.mods.iter().zip(bundle.objects.iter()).enumerate() {
            if object.mod_id != info.id {
                return Err(format!(
                    "patch #{} object #{} id {:?} does not match mod metadata id {:?}",
                    patch_idx + 1,
                    mod_idx + 1,
                    object.mod_id,
                    info.id
                ));
            }
            if object.version != info.version {
                return Err(format!(
                    "patch #{} mod {:?}: object version {:?} does not match metadata version {:?}",
                    patch_idx + 1,
                    info.id,
                    object.version,
                    info.version
                ));
            }

            let manifest: ModManifest = toml::from_str(&object.manifest_toml).map_err(|e| {
                format!("patch #{} mod {:?}: embedded manifest is invalid TOML: {e}", patch_idx + 1, info.id)
            })?;
            if manifest.id != info.id || manifest.version != info.version {
                return Err(format!(
                    "patch #{} mod {:?}: embedded manifest identity/version differs from patch metadata",
                    patch_idx + 1,
                    info.id
                ));
            }

            let obj_bytes = hex_decode(&object.object_hex).map_err(|e| {
                format!("patch #{} mod {:?}: invalid object hex: {e}", patch_idx + 1, info.id)
            })?;
            let actual_obj_sha = crate::util::hex_encode(&sha256_bytes(&obj_bytes));
            if !actual_obj_sha.eq_ignore_ascii_case(&info.obj_sha256) {
                return Err(format!(
                    "patch #{} mod {:?}: embedded object SHA-256 mismatch",
                    patch_idx + 1,
                    info.id
                ));
            }

            if let Some(prev_patch) = seen_ids.insert(info.id.clone(), patch_idx + 1) {
                return Err(format!(
                    "duplicate mod id {:?} in patch #{} and patch #{}",
                    info.id, prev_patch, patch_idx + 1
                ));
            }

            reconstructed.push(ReconstructedMod {
                object: ModObject {
                    manifest,
                    obj_path: PathBuf::from(format!(
                        "<merged-patch-{}>::{}",
                        patch_idx + 1,
                        info.id
                    )),
                    obj_bytes,
                },
            });
        }
    }

    let manifests: Vec<ModManifest> = reconstructed.iter().map(|m| m.object.manifest.clone()).collect();
    let plan = resolve::resolve(&manifests).map_err(|errs| {
        format!(
            "dependency/load-order resolution failed while merging patches:\n  - {}",
            errs.join("\n  - ")
        )
    })?;

    let mut by_id: BTreeMap<String, ModObject> = BTreeMap::new();
    for item in reconstructed {
        let id = item.object.manifest.id.clone();
        by_id.insert(id, item.object);
    }

    let mut ordered: Vec<ModObject> = Vec::with_capacity(plan.order.len());
    for id in &plan.order {
        ordered.push(by_id.remove(id).ok_or_else(|| {
            format!("internal merge error: resolved mod {id:?} is missing from object map")
        })?);
    }

    build_patch(
        baseline_path,
        baseline_data,
        &symbols,
        &ordered,
        generator,
        now_unix,
    )
}
