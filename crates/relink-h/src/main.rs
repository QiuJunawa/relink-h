//! `relink-h` command line tool.
//!
//! Subcommands: `doctor`, `inspect`, `sites`, `resolve`, `new-mod`, `build`, `apply`.

use relink_h::apply::{apply_patch_file, verify_applied};
use relink_h::manifest::ModManifest;
use relink_h::merge::merge_link_patches;
use relink_h::pack::{build_patch, ModObject};
use relink_h::patch::Hpatch;
use relink_h::pe;
use relink_h::resolve::resolve;
use relink_h::site;
use relink_h::symbols::{load_symbols, SymbolMap};
use relink_h::util::sha256_file_hex;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn usage() -> &'static str {
    "relink-h — deep mod loader toolchain for Horizon (Minecraft Java 26.3 Rust rewrite)\n\
\n\
USAGE:\n\
  relink-h doctor [--baseline <exe>] [--map <symbols>] [--rustc <path>]\n\
  relink-h inspect <baseline.exe | patch.hpatch>\n\
  relink-h sites <baseline.exe>\n\
  relink-h resolve --mod <dir>... [--baseline <exe>] [--lock <relink.lock>]\n\
  relink-h new-mod <id> [--dir <parent>] [--template <dir>]\n\
  relink-h build --baseline <exe> --mod <dir>... --out <patch.hpatch> [options]\n\
      [--map <symbols.json|linker.map>] [--apply-out <moded.exe>] [--keep-aslr] [--verify]\n\
      [--rustc <path>] [--target <triple>] [--obj-dir <dir>] [--edition 2024]\n\
      [--api-lib-dir <dir containing libgraft.rlib + libgraft_abi.rlib>]\n\
  relink-h apply --patch <patch.hpatch> --baseline <exe> --out <moded.exe>\n\
      [--keep-aslr] [--launch] [--verify]\n\
  relink-h merge --baseline <exe> --patch <a.hpatch> --patch <b.hpatch> --out <bundle.hpatch>\n\
      [--apply-out <moded.exe>] [--verify] [--keep-aslr]\n\
\n\
Workflow:\n\
  1. relink-h build   compiles each mod (rustc --emit=obj), resolves deps/load order,\n\
                      links objects inside one new .relink section and writes a .hpatch\n\
  2. relink-h apply   verifies the baseline hash, appends the section, redirects slot\n\
                      targets, writes <exe>-moded.exe (used by relink-launch at startup)\n"
}

struct ArgParser {
    positional: Vec<String>,
    values: Vec<(String, String)>,
    flags: Vec<String>,
}

impl ArgParser {
    fn parse(argv: &[String]) -> Result<Self, String> {
        let mut p = ArgParser {
            positional: Vec::new(),
            values: Vec::new(),
            flags: Vec::new(),
        };
        let mut i = 0usize;
        while i < argv.len() {
            let a = &argv[i];
            if let Some(rest) = a.strip_prefix("--") {
                if let Some((k, v)) = rest.split_once('=') {
                    p.values.push((k.to_string(), v.to_string()));
                } else if matches!(rest, "help" | "keep-aslr" | "launch" | "verify") {
                    p.flags.push(rest.to_string());
                } else {
                    let v = argv
                        .get(i + 1)
                        .ok_or_else(|| format!("option --{rest} needs a value"))?;
                    p.values.push((rest.to_string(), v.clone()));
                    i += 1;
                }
            } else {
                p.positional.push(a.clone());
            }
            i += 1;
        }
        Ok(p)
    }

    fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }

    fn one(&self, name: &str) -> Result<Option<String>, String> {
        let mut found: Vec<&String> = self
            .values
            .iter()
            .filter(|(k, _)| k == name)
            .map(|(_, v)| v)
            .collect();
        match found.len() {
            0 => Ok(None),
            1 => Ok(Some(found.remove(0).clone())),
            _ => Err(format!("option --{name} was given more than once")),
        }
    }

    fn many(&self, name: &str) -> Vec<String> {
        self.values
            .iter()
            .filter(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
            .collect()
    }

    fn required(&self, name: &str) -> Result<String, String> {
        self.one(name)?
            .ok_or_else(|| format!("missing required option --{name}"))
    }
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.is_empty() || argv[0] == "--help" || argv[0] == "-h" || argv[0] == "help" {
        print!("{}", usage());
        return;
    }
    let cmd = argv[0].clone();
    let rest = &argv[1..];
    let result = match cmd.as_str() {
        "doctor" => cmd_doctor(rest),
        "inspect" => cmd_inspect(rest),
        "sites" => cmd_sites(rest),
        "resolve" => cmd_resolve(rest),
        "new-mod" => cmd_new_mod(rest),
        "build" => cmd_build(rest),
        "apply" => cmd_apply(rest),
        "merge" => cmd_merge(rest),
        other => Err(format!("unknown subcommand {other:?} (try `relink-h --help`)")),
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

// ---------------------------------------------------------------------------------------------
// doctor
// ---------------------------------------------------------------------------------------------

fn rustc_version(rustc: &str) -> Option<String> {
    let out = Command::new(rustc).arg("--version").output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn rustc_target_installed(rustc: &str, target: &str) -> Option<bool> {
    // `rustc --print sysroot` then check lib/rustlib/<target> exists.
    let out = Command::new(rustc).args(["--print", "sysroot"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let sysroot = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Some(Path::new(&sysroot).join("lib/rustlib").join(target).is_dir())
}

fn cmd_doctor(args: &[String]) -> Result<(), String> {
    let p = ArgParser::parse(args)?;
    let rustc = p.one("rustc")?.unwrap_or_else(|| "rustc".to_string());
    println!("relink-h {VERSION} doctor");
    match rustc_version(&rustc) {
        Some(v) => println!("  rustc {:?}: {v}", rustc),
        None => println!("  rustc {:?}: NOT FOUND (mods cannot be compiled without it)", rustc),
    }
    for t in ["x86_64-pc-windows-msvc", "x86_64-pc-windows-gnu"] {
        match rustc_target_installed(&rustc, t) {
            Some(true) => println!("  target {t}: installed"),
            Some(false) => println!("  target {t}: not installed (rustup target add {t})"),
            None => {}
        }
    }
    if let Some(b) = p.one("baseline")? {
        let path = Path::new(&b);
        match fs::read(path) {
            Err(e) => println!("  baseline {}: cannot read ({e})", path.display()),
            Ok(data) => match pe::parse(&data) {
                Err(e) => println!("  baseline {}: not usable ({e})", path.display()),
                Ok(info) => {
                    println!(
                        "  baseline {}: PE32+ x86-64, {} bytes, sha256 {}",
                        path.display(),
                        data.len(),
                        &sha256_file_hex(path).unwrap_or_default()[..16]
                    );
                    println!(
                        "    image_base 0x{:x}, entry rva 0x{:x}, {} sections, SizeOfImage 0x{:x}",
                        info.image_base,
                        info.entry_point,
                        info.sections.len(),
                        info.size_of_image
                    );
                    println!(
                        "    section align 0x{:x}, file align 0x{:x}, DYNAMIC_BASE={}, HIGH_ENTROPY_VA={}",
                        info.section_alignment,
                        info.file_alignment,
                        info.dll_characteristics & pe::DLLCHAR_DYNAMIC_BASE != 0,
                        info.dll_characteristics & pe::DLLCHAR_HIGH_ENTROPY_VA != 0
                    );
                    for s in &info.sections {
                        println!(
                            "    {:<8} rva 0x{:08x} vsize 0x{:08x} raw 0x{:08x}@0x{:08x} chars 0x{:08x}",
                            s.name, s.virtual_address, s.virtual_size, s.size_of_raw_data, s.pointer_to_raw_data, s.characteristics
                        );
                    }
                    let (ex_rva, ex_size) = info.data_dir(pe::DIR_EXCEPTION);
                    let (rel_rva, rel_size) = info.data_dir(pe::DIR_BASERELOC);
                    let (lc_rva, lc_size) = info.data_dir(pe::DIR_LOAD_CONFIG);
                    println!("    dirs: exception 0x{ex_rva:x}+{ex_size}, basereloc 0x{rel_rva:x}+{rel_size}, loadconfig 0x{lc_rva:x}+{lc_size}");
                    match site::scan(&data, &info) {
                        Ok(scan) => println!(
                            "    relink slots: {} found, {} magic hits rejected; next section rva would be 0x{:x}",
                            scan.slots.len(), scan.rejected, info.next_section_rva()
                        ),
                        Err(e) => println!("    relink slots: scan failed: {e}"),
                    }
                }
            },
        }
    }
    if let Some(m) = p.one("map")? {
        match fs::read(Path::new(&m)) {
            Err(e) => println!("  symbol map {}: cannot read ({e})", m),
            Ok(data) => {
                let base = p
                    .one("baseline")?
                    .and_then(|b| fs::read(b).ok())
                    .and_then(|d| pe::parse(&d).ok())
                    .map(|i| (i.image_base, i.size_of_image));
                let (base_addr, size) = base.unwrap_or((0x1_4000_0000, 0));
                let _ = data;
                match load_symbols(Path::new(&m), base_addr, size) {
                    Ok(syms) => {
                        println!("  symbol map {}: {} symbols", m, syms.len());
                        for probe in ["relink_site_log", "memcpy", "memset", "mainCRTStartup"] {
                            if let Some(rva) = syms.get(probe) {
                                println!("    contains {probe} @ rva 0x{rva:x}");
                            }
                        }
                    }
                    Err(e) => println!("  symbol map {}: parse error: {e}", m),
                }
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// inspect / sites
// ---------------------------------------------------------------------------------------------

fn cmd_inspect(args: &[String]) -> Result<(), String> {
    let p = ArgParser::parse(args)?;
    let path = p
        .positional
        .first()
        .ok_or_else(|| "usage: relink-h inspect <baseline.exe | patch.hpatch>".to_string())?;
    let path = Path::new(path);
    let data = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if data.len() >= 2 && &data[0..2] == b"MZ" {
        let info = pe::parse(&data)?;
        println!("== PE32+ image {} ==", path.display());
        println!(
            "size {} bytes, sha256 {}, image base 0x{:x}, entry rva 0x{:x}",
            data.len(),
            sha256_file_hex(path).map_err(|e| e.to_string())?,
            info.image_base,
            info.entry_point
        );
        println!(
            "{} sections, SizeOfHeaders 0x{:x}, SizeOfImage 0x{:x}, checksum 0x{:08x} (computed 0x{:08x}), subsystem {}",
            info.sections.len(),
            info.size_of_headers,
            info.size_of_image,
            info.checksum,
            pe::compute_checksum(&data, &info),
            info.subsystem
        );
        println!(
            "DllCharacteristics 0x{:04x}: DYNAMIC_BASE={} HIGH_ENTROPY_VA={} NX_COMPAT={} GUARD_CF={}",
            info.dll_characteristics,
            info.dll_characteristics & pe::DLLCHAR_DYNAMIC_BASE != 0,
            info.dll_characteristics & pe::DLLCHAR_HIGH_ENTROPY_VA != 0,
            info.dll_characteristics & 0x0100 != 0,
            info.dll_characteristics & 0x4000 != 0
        );
        println!("{:<10} {:>10} {:>10} {:>10} {:>10}  {}", "name", "rva", "vsize", "rawsize", "rawptr", "chars");
        for s in &info.sections {
            println!(
                "{:<10} 0x{:08x} 0x{:08x} 0x{:08x} 0x{:08x}  0x{:08x}",
                s.name, s.virtual_address, s.virtual_size, s.size_of_raw_data, s.pointer_to_raw_data, s.characteristics
            );
        }
        let names: [(usize, &str); 6] = [
            (pe::DIR_EXPORT, "export"),
            (pe::DIR_EXCEPTION, "exception(.pdata)"),
            (pe::DIR_BASERELOC, "basereloc(.reloc)"),
            (6, "debug"),
            (pe::DIR_LOAD_CONFIG, "loadconfig"),
            (14, "clr"),
        ];
        for (idx, name) in names {
            let (rva, size) = info.data_dir(idx);
            if rva != 0 || size != 0 {
                println!("dir[{idx:>2}] {name:<20} rva 0x{rva:x} size {size}");
            }
        }
        let scan = site::scan(&data, &info)?;
        println!("relink slots: {} valid, {} rejected magic hits", scan.slots.len(), scan.rejected);
        for s in &scan.slots {
            println!(
                "  site {:<24} slot rva 0x{:08x} file 0x{:x} target 0x{:x} (rva {:?}) default 0x{:x}",
                s.site_id,
                s.rva,
                s.file_offset,
                s.target_ptr,
                s.target_rva.map(|r| format!("0x{r:x}")),
                s.default_ptr
            );
        }
        println!("next section would be placed at rva 0x{:x}", info.next_section_rva());
        return Ok(());
    }
    // Otherwise: try to parse as a .hpatch JSON.
    let text = String::from_utf8_lossy(&data);
    match serde_json::from_str::<Hpatch>(&text) {
        Ok(patch) => {
            print!("{}", patch.summary());
            match patch.validate() {
                Ok(()) => println!("validation: OK"),
                Err(errs) => {
                    println!("validation: FAILED");
                    for e in errs {
                        println!("  - {e}");
                    }
                    return Err("patch package failed validation".into());
                }
            }
            Ok(())
        }
        Err(e) => Err(format!(
            "{} is neither a PE executable nor a valid .hpatch package ({e})",
            path.display()
        )),
    }
}

fn cmd_sites(args: &[String]) -> Result<(), String> {
    let p = ArgParser::parse(args)?;
    let path = p
        .positional
        .first()
        .ok_or_else(|| "usage: relink-h sites <baseline.exe>".to_string())?;
    let data = fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let (info, scan) = site::scan_exe(&data)?;
    println!(
        "{} slot(s) in {} ({} rejected magic hits), image base 0x{:x}",
        scan.slots.len(), path, scan.rejected, info.image_base
    );
    for s in &scan.slots {
        println!(
            "  {:<28} slot_rva=0x{:08x} target_rva={} default_rva={} patched={}",
            s.site_id,
            s.rva,
            s.target_rva.map(|r| format!("0x{r:x}")).unwrap_or_else(|| "?".into()),
            s.default_rva.map(|r| format!("0x{r:x}")).unwrap_or_else(|| "?".into()),
            !s.is_default()
        );
    }
    if scan.slots.is_empty() && scan.rejected > 0 {
        println!("hint: magic hits were rejected (bad kind/abi/site id) — unrelated string or corrupted slot record");
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// resolve
// ---------------------------------------------------------------------------------------------

fn load_all_manifests(mod_dirs: &[String]) -> Result<Vec<ModManifest>, String> {
    if mod_dirs.is_empty() {
        return Err("at least one --mod <dir> is required".into());
    }
    let mut out = Vec::new();
    for d in mod_dirs {
        let dir = Path::new(d);
        let loaded = ModManifest::load_dir(dir).map_err(|e| e.to_string())?;
        out.push(loaded.manifest);
    }
    Ok(out)
}

fn cmd_resolve(args: &[String]) -> Result<(), String> {
    let p = ArgParser::parse(args)?;
    let mods = load_all_manifests(&p.many("mod"))?;
    let plan = resolve(&mods).map_err(|errs| format!("cannot resolve mods:\n  - {}", errs.join("\n  - ")))?;
    print!("load order:\n{}", plan.describe());
    if let Some(lock_path) = p.one("lock")? {
        let baseline_sha = match p.one("baseline")? {
            Some(b) => sha256_file_hex(Path::new(&b)).map_err(|e| format!("cannot hash {b}: {e}"))?,
            None => "unknown".to_string(),
        };
        fs::write(&lock_path, plan.to_lock_toml(&baseline_sha))
            .map_err(|e| format!("cannot write {lock_path}: {e}"))?;
        println!("wrote {lock_path}");
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// new-mod
// ---------------------------------------------------------------------------------------------

fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("cannot create {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("cannot list {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_tree(&from, &to)?;
        } else {
            fs::copy(&from, &to).map_err(|e| format!("cannot copy {}: {e}", from.display()))?;
        }
    }
    Ok(())
}

fn cmd_new_mod(args: &[String]) -> Result<(), String> {
    let p = ArgParser::parse(args)?;
    let raw_id = p
        .positional
        .first()
        .ok_or_else(|| "usage: relink-h new-mod <id> [--dir <parent>] [--template <dir>]".to_string())?;
    let id = raw_id.trim().to_ascii_lowercase();
    if id.is_empty()
        || id.len() > 32
        || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!(
            "invalid mod id {raw_id:?}: use 1-32 ASCII letters, digits, `_` or `-`"
        ));
    }
    let template = match p.one("template")? {
        Some(t) => PathBuf::from(t),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../templates/mod-hello"),
    };
    if !template.is_dir() {
        return Err(format!(
            "template directory {} not found (pass --template <dir>)",
            template.display()
        ));
    }
    let parent = match p.one("dir")? {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from("."),
    };
    let dest = parent.join(format!("mod-{id}"));
    if dest.exists() {
        return Err(format!("{} already exists", dest.display()));
    }
    copy_tree(&template, &dest)?;
    // Patch the manifest id (and name).
    let manifest_path = dest.join("relink.mod.toml");
    let text = fs::read_to_string(&manifest_path).map_err(|e| format!("cannot read template manifest: {e}"))?;
    let mut replaced_id = false;
    let mut out_lines = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("id =") && !replaced_id {
            out_lines.push(format!("id = \"{id}\""));
            replaced_id = true;
        } else if trimmed.starts_with("name =") {
            out_lines.push(format!("name = \"Mod {id}\""));
        } else {
            out_lines.push(line.to_string());
        }
    }
    if !replaced_id {
        return Err("template manifest has no `id =` line".into());
    }
    fs::write(&manifest_path, out_lines.join("\n") + "\n").map_err(|e| e.to_string())?;
    println!("created {}", dest.display());
    println!("  manifest: {}", manifest_path.display());
    println!("  source:   {}", dest.join("src/lib.rs").display());
    println!("next: edit the hook, then `relink-h build --baseline <exe> --mod {} --out <patch>`", dest.display());
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// build
// ---------------------------------------------------------------------------------------------

fn compile_mod_object(
    rustc: &str,
    target: &str,
    edition: &str,
    mod_dir: &Path,
    id: &str,
    obj_dir: &Path,
    api_lib_dir: Option<&Path>,
) -> Result<PathBuf, String> {
    let mod_dir = fs::canonicalize(mod_dir)
        .map_err(|e| format!("mod {id:?}: cannot resolve directory {}: {e}", mod_dir.display()))?;
    let src = mod_dir.join("src").join("lib.rs");
    if !src.is_file() {
        return Err(format!("mod {id:?}: source {} not found", src.display()));
    }
    fs::create_dir_all(obj_dir).map_err(|e| format!("cannot create {}: {e}", obj_dir.display()))?;
    // rustc runs with cwd = mod_dir, so the output path must be absolute.
    let obj_dir = fs::canonicalize(obj_dir).map_err(|e| format!("cannot resolve {}: {e}", obj_dir.display()))?;
    let obj = obj_dir.join(format!("{id}.obj"));
    let mut args = vec![
        "--edition".to_string(),
        edition.to_string(),
        "--crate-type".to_string(),
        "lib".to_string(),
        "--crate-name".to_string(),
        format!("relink_mod_{}", id.replace('-', "_")),
        "--target".to_string(),
        target.to_string(),
        "-O".to_string(),
        "-C".to_string(),
        "panic=abort".to_string(),
        "-C".to_string(),
        "debuginfo=0".to_string(),
        "-C".to_string(),
        "opt-level=2".to_string(),
        "--emit=obj".to_string(),
        src.display().to_string(),
        "-o".to_string(),
        obj.display().to_string(),
    ];
    if let Some(api_dir) = api_lib_dir {
        let api_dir = fs::canonicalize(api_dir)
            .map_err(|e| format!("cannot resolve --api-lib-dir {}: {e}", api_dir.display()))?;
        let graft = api_dir.join("libgraft.rlib");
        let graft_abi = api_dir.join("libgraft_abi.rlib");
        if !graft.is_file() || !graft_abi.is_file() {
            return Err(format!(
                "--api-lib-dir {} must contain libgraft.rlib and libgraft_abi.rlib (build graft-api/graft-abi for {target} first)",
                api_dir.display()
            ));
        }
        args.push("--extern".to_string());
        args.push(format!("graft={}", graft.display()));
        args.push("--extern".to_string());
        args.push(format!("graft_abi={}", graft_abi.display()));
        args.push("-L".to_string());
        args.push(format!("dependency={}", api_dir.display()));
        let deps = api_dir.join("deps");
        if deps.is_dir() {
            args.push("-L".to_string());
            args.push(format!("dependency={}", deps.display()));
        }
    }
    let out = Command::new(rustc)
        .args(&args)
        .current_dir(&mod_dir)
        .output()
        .map_err(|e| format!("failed to run {rustc:?}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "compiling mod {id:?} failed (rustc exit {:?}):\n{}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    // Surface warnings only when something looks suspicious.
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !stderr.trim().is_empty() {
        eprintln!("[rustc {id}] {stderr}");
    }
    Ok(obj)
}

fn cmd_build(args: &[String]) -> Result<(), String> {
    let p = ArgParser::parse(args)?;
    let baseline_path = PathBuf::from(p.required("baseline")?);
    let out_path = PathBuf::from(p.required("out")?);
    let mod_dirs = p.many("mod");
    let rustc = p.one("rustc")?.unwrap_or_else(|| "rustc".to_string());
    let target = p.one("target")?.unwrap_or_else(|| "x86_64-pc-windows-msvc".to_string());
    let edition = p.one("edition")?.unwrap_or_else(|| "2024".to_string());
    let api_lib_dir = p.one("api-lib-dir")?;
    let api_lib_dir = api_lib_dir.as_deref().map(Path::new);
    let apply_out = p.one("apply-out")?;
    let do_verify = p.flag("verify") || apply_out.is_some();
    let keep_aslr = p.flag("keep-aslr");

    let baseline_data = fs::read(&baseline_path)
        .map_err(|e| format!("cannot read baseline {}: {e}", baseline_path.display()))?;
    let pe_info = pe::parse(&baseline_data).map_err(|e| format!("baseline {}: {e}", baseline_path.display()))?;

    let manifests = load_all_manifests(&mod_dirs)?;
    let plan = resolve(&manifests).map_err(|errs| format!("cannot resolve mods:\n  - {}", errs.join("\n  - ")))?;
    // For v0 only mods with relink.mod.toml (hooks/exports) can be packed; official-only mods
    // have nothing to link into the executable.
    for m in &manifests {
        if m.official_only {
            return Err(format!(
                "mod {:?} ({}) only has an official horizon-mod.toml: it has no relink.mod.toml hooks/exports. \
                 Official mods are loaded by Horizon's own mod host; add a relink.mod.toml with [[export]]/[[hook]] \
                 to make it a Relink-H mod (see `relink-h new-mod`).",
                m.id,
                m.dir.display()
            ));
        }
    }
    let by_id: std::collections::BTreeMap<String, ModManifest> =
        manifests.into_iter().map(|m| (m.id.clone(), m)).collect();

    let baseline_symbols: SymbolMap = match p.one("map")? {
        Some(map_path) => load_symbols(Path::new(&map_path), pe_info.image_base, pe_info.size_of_image)?,
        None => SymbolMap::new(),
    };

    println!("relink-h build: {} mod(s) in load order:", plan.order.len());
    for (i, id) in plan.order.iter().enumerate() {
        println!("  {:>2}. {} {}", i + 1, id, by_id[id].version);
    }

    let mut objects: Vec<ModObject> = Vec::new();
    for id in &plan.order {
        let m = &by_id[id];
        let obj_dir = match p.one("obj-dir")? {
            Some(d) => PathBuf::from(d),
            None => m.dir.join(".relink").join("obj"),
        };
        let obj_path = compile_mod_object(&rustc, &target, &edition, &m.dir, id, &obj_dir, api_lib_dir)?;
        let obj_bytes = fs::read(&obj_path).map_err(|e| format!("cannot read {}: {e}", obj_path.display()))?;
        println!("  compiled {} -> {} ({} bytes)", id, obj_path.display(), obj_bytes.len());
        objects.push(ModObject {
            manifest: m.clone(),
            obj_path,
            obj_bytes,
        });
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let generator = format!("relink-h {VERSION}");
    let packed = build_patch(&baseline_path, &baseline_data, &baseline_symbols, &objects, &generator, now)?;
    let mut patch = packed.patch;

    // Record baseline identity + symbol map hint in notes (self-describing package).
    patch.notes.push(format!(
        "baseline file name: {}",
        baseline_path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
    ));
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
    }
    let json = serde_json::to_string_pretty(&patch).map_err(|e| format!("cannot serialize patch: {e}"))?;
    fs::write(&out_path, json).map_err(|e| format!("cannot write {}: {e}", out_path.display()))?;
    println!();
    print!("{}", patch.summary());
    println!("wrote {} ({} bytes)", out_path.display(), fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0));

    if let Some(out_exe) = apply_out {
        let out_exe = PathBuf::from(out_exe);
        let report = apply_patch_file(&baseline_path, &patch, &out_exe, keep_aslr)?;
        print_apply_report(&report);
        if do_verify {
            verify_file(&out_exe, &patch)?;
        }
        let marker = write_fresh_marker(&out_exe)?;
        println!(
            "  fresh marker -> {} (next launch shows the Relink boot screen once)",
            marker.display()
        );
    }
    Ok(())
}

/// Sidecar consumed by Horizon's `relink_boot::take_fresh_marker`: the same
/// `<exe>` full-path append (`horizon-moded.exe.relink-fresh`).
fn relink_fresh_marker_path(exe: &Path) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(".relink-fresh");
    PathBuf::from(name)
}

fn write_fresh_marker(exe: &Path) -> Result<PathBuf, String> {
    let marker = relink_fresh_marker_path(exe);
    if let Some(parent) = marker.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
    }
    fs::write(&marker, b"fresh\n")
        .map_err(|e| format!("cannot write fresh marker {}: {e}", marker.display()))?;
    Ok(marker)
}

fn print_apply_report(r: &relink_h::apply::ApplyReport) {
    println!("applied -> {}", r.out_path);
    println!(
        "  size {} bytes, sha256 {}, checksum 0x{:08x}",
        r.size, r.sha256, r.checksum
    );
    println!(
        "  new section at rva 0x{:x} ({} bytes), {} slot(s) redirected, {} data director{} updated",
        r.new_section_rva,
        r.new_section_size,
        r.patched_slots,
        r.directories_updated,
        if r.directories_updated == 1 { "y" } else { "ies" }
    );
    println!(
        "  ASLR: {}, CFG GuardFlags scrubbed: {}",
        if r.aslr_cleared { "cleared (loads at preferred image base)" } else { "kept" },
        r.cfg_guard_scrubbed
    );
    for w in &r.warnings {
        println!("  note: {w}");
    }
}

fn verify_file(exe: &Path, patch: &Hpatch) -> Result<(), String> {
    let data = fs::read(exe).map_err(|e| format!("cannot read {}: {e}", exe.display()))?;
    let rep = verify_applied(&data, patch)?;
    println!(
        "verify {}: {} — section rva 0x{:x} ({} bytes), slots ok {}/{}, checksum ok {}, aslr {}",
        exe.display(),
        if rep.ok { "OK" } else { "FAILED" },
        rep.section_rva,
        rep.section_size,
        rep.slots_ok,
        patch.patches.len(),
        rep.checksum_ok,
        if rep.aslr_cleared { "cleared" } else { "kept" }
    );
    if !rep.ok {
        return Err(format!("verification failed:\n  - {}", rep.problems.join("\n  - ")));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// apply
// ---------------------------------------------------------------------------------------------

fn cmd_apply(args: &[String]) -> Result<(), String> {
    let p = ArgParser::parse(args)?;
    let patch_path = PathBuf::from(p.required("patch")?);
    let baseline_path = PathBuf::from(p.required("baseline")?);
    let out_path = PathBuf::from(p.required("out")?);
    let keep_aslr = p.flag("keep-aslr");
    let do_verify = p.flag("verify");
    let launch = p.flag("launch");

    let text = fs::read_to_string(&patch_path)
        .map_err(|e| format!("cannot read patch {}: {e}", patch_path.display()))?;
    let patch: Hpatch = serde_json::from_str(&text)
        .map_err(|e| format!("{} is not a valid .hpatch package: {e}", patch_path.display()))?;

    let report = apply_patch_file(&baseline_path, &patch, &out_path, keep_aslr)?;
    print_apply_report(&report);
    if do_verify || launch {
        verify_file(&out_path, &patch)?;
    }
    let marker = write_fresh_marker(&out_path)?;
    println!(
        "  fresh marker -> {} (next launch shows the Relink boot screen once)",
        marker.display()
    );
    if launch {
        // Best effort: hand over to the moded executable. On Windows this replaces the starter
        // once the child exits; on other hosts it just fails gracefully.
        let status = Command::new(&out_path)
            .args(p.positional.iter())
            .status()
            .map_err(|e| format!("cannot launch {}: {e}", out_path.display()))?;
        if !status.success() {
            return Err(format!("{} exited with {status}", out_path.display()));
        }
        println!("{} exited successfully", out_path.display());
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// merge
// ---------------------------------------------------------------------------------------------

fn cmd_merge(args: &[String]) -> Result<(), String> {
    let p = ArgParser::parse(args)?;
    let baseline_path = PathBuf::from(p.required("baseline")?);
    let out_path = PathBuf::from(p.required("out")?);
    let patch_paths = p.many("patch");
    if patch_paths.is_empty() {
        return Err("merge requires at least one --patch <file.hpatch>".into());
    }
    let keep_aslr = p.flag("keep-aslr");
    let do_verify = p.flag("verify");

    let baseline_data = fs::read(&baseline_path)
        .map_err(|e| format!("cannot read baseline {}: {e}", baseline_path.display()))?;

    let mut patches = Vec::with_capacity(patch_paths.len());
    for raw in &patch_paths {
        let path = PathBuf::from(raw);
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("cannot read patch {}: {e}", path.display()))?;
        let patch: Hpatch = serde_json::from_str(&text)
            .map_err(|e| format!("{} is not a valid .hpatch package: {e}", path.display()))?;
        println!("loaded {}", path.display());
        patches.push(patch);
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let generator = format!("relink-h {VERSION} merge");
    let packed = merge_link_patches(
        &baseline_path,
        &baseline_data,
        &patches,
        &generator,
        now,
    )?;
    let patch = packed.patch;

    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
    }
    let json = serde_json::to_string_pretty(&patch).map_err(|e| format!("cannot serialize patch: {e}"))?;
    fs::write(&out_path, json).map_err(|e| format!("cannot write {}: {e}", out_path.display()))?;
    println!();
    print!("{}", patch.summary());
    println!(
        "wrote merged bundle {} ({} bytes)",
        out_path.display(),
        fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0)
    );

    if let Some(out_exe) = p.one("apply-out")? {
        let out_exe = PathBuf::from(out_exe);
        let report = apply_patch_file(&baseline_path, &patch, &out_exe, keep_aslr)?;
        print_apply_report(&report);
        if do_verify {
            verify_file(&out_exe, &patch)?;
        }
        write_fresh_marker(&out_exe)?;
    }
    Ok(())
}