//! Graft command-line launcher.
//!
//! Reads a prebuilt runtime (`runtime.json` + baseline exe), merges the patch in
//! `mods/*.hpatch` into a cached moded exe, mounts dev-mod asset packs, and launches Horizon.
//! No Horizon rebuild and no Rust toolchain are needed on the player's machine.

use relink_h::apply::{apply_patch_file, verify_applied};
use relink_h::merge::merge_link_patches;
use relink_h::patch::Hpatch;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const CACHE_SCHEME: &str = "graft-launcher-cache-v1";

const USAGE: &str = "\
graft-launcher — Graft / Relink-H command-line launcher

USAGE:
  graft-launcher [run] [OPTIONS] [-- <game args>...]
  graft-launcher status [OPTIONS]
  graft-launcher init [--dir <dir>]
  graft-launcher --help | --version

RUN OPTIONS:
  --runtime <dir>       Runtime folder containing runtime.json
                        (default: current directory, or the exe's directory)
  --mods <dir>          Mods folder (default: <runtime>/mods)
                        *.hpatch          merged into the cached moded exe
                        <dir>/horizon-mod.toml  mounted with --dev-mod
  --resources <dir>     Override the Horizon 26.3 resources path
  --dev-mod <dir>       Extra dev-mod resource pack to mount (repeatable)
  --force               Re-merge even when the cache is fresh
  --keep-aslr           Pass --keep-aslr to apply
  --verify              Run the full verify pass after applying (always on by default)
  --dry-run             Print what would happen without writing or launching
  --no-launch           Prepare the moded exe, do not start Horizon
  --verbose             Print extra details

GAME ARGS:
  Everything after `--` is forwarded to Horizon unchanged.

CACHE BEHAVIOUR:
  The merged exe lives in <runtime>/cache/horizon-moded-<fingerprint>.exe.
  Cache key = baseline SHA-256 + sorted patch SHA-256 list + keep-aslr flag.
  When the cache is written, <cached exe>.relink-fresh is created once, so the
  in-game merge loading screen appears only on starts that actually re-merge.
";

#[derive(Debug, Clone, Deserialize)]
struct RuntimeManifest {
    #[serde(default = "default_format")]
    format: u32,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    horizon: Option<String>,
    #[serde(default)]
    commit: Option<String>,
    #[serde(default = "default_baseline_file", alias = "baseline")]
    baseline_file: String,
    #[serde(default)]
    baseline_sha256: Option<String>,
    #[serde(default)]
    baseline_size: Option<u64>,
    #[serde(default)]
    resources: Option<String>,
    #[serde(default)]
    dev_mods: Vec<String>,
}

fn default_format() -> u32 {
    1
}
fn default_baseline_file() -> String {
    "horizon-baseline.exe".to_string()
}

#[derive(Debug)]
struct Options {
    command: String,
    runtime: Option<PathBuf>,
    mods: Option<PathBuf>,
    resources: Option<PathBuf>,
    dev_mods: Vec<PathBuf>,
    force: bool,
    keep_aslr: bool,
    verify: bool,
    dry_run: bool,
    no_launch: bool,
    verbose: bool,
    game_args: Vec<OsString>,
}

fn fail(msg: impl AsRef<str>) -> ! {
    eprintln!("graft-launcher: 错误: {}", msg.as_ref());
    std::process::exit(1);
}

fn parse_args() -> Options {
    let argv: Vec<String> = env::args().skip(1).collect();
    let mut opts = Options {
        command: String::new(),
        runtime: None,
        mods: None,
        resources: None,
        dev_mods: Vec::new(),
        force: false,
        keep_aslr: false,
        verify: true,
        dry_run: false,
        no_launch: false,
        verbose: false,
        game_args: Vec::new(),
    };

    let mut i = 0usize;
    let mut command_seen = false;
    while i < argv.len() {
        let a = &argv[i];
        if a == "--" {
            opts.game_args.extend(argv[i + 1..].iter().map(OsString::from));
            break;
        }
        if a == "-h" || a == "--help" || a == "help" {
            print!("{USAGE}");
            std::process::exit(0);
        }
        if a == "-V" || a == "--version" {
            println!("graft-launcher {VERSION}");
            std::process::exit(0);
        }
        if !command_seen && !a.starts_with('-') && matches!(a.as_str(), "run" | "status" | "init") {
            opts.command = a.clone();
            command_seen = true;
            i += 1;
            continue;
        }
        if !command_seen && !a.starts_with('-') {
            fail(format!("未知命令 {a:?}；可用命令: run, status, init"));
        }

        let (key, inline_val) = match a.strip_prefix("--") {
            Some(rest) => match rest.split_once('=') {
                Some((k, v)) => (format!("--{k}"), Some(v.to_string())),
                None => (a.clone(), None),
            },
            None => fail(format!("未知参数 {a:?}")),
        };
        let mut take_value = |name: &str| -> String {
            if let Some(v) = inline_val.clone() {
                return v;
            }
            i += 1;
            argv.get(i)
                .cloned()
                .unwrap_or_else(|| fail(format!("{name} 需要一个值")))
        };
        match key.as_str() {
            "--runtime" => opts.runtime = Some(PathBuf::from(take_value("--runtime"))),
            "--mods" => opts.mods = Some(PathBuf::from(take_value("--mods"))),
            "--resources" => opts.resources = Some(PathBuf::from(take_value("--resources"))),
            "--dev-mod" => opts.dev_mods.push(PathBuf::from(take_value("--dev-mod"))),
            "--dir" => {
                if opts.command != "init" {
                    fail("--dir 只用于 graft-launcher init");
                }
                opts.runtime = Some(PathBuf::from(take_value("--dir")));
            }
            "--force" => opts.force = true,
            "--keep-aslr" => opts.keep_aslr = true,
            "--verify" => opts.verify = true,
            "--no-verify" => opts.verify = false,
            "--dry-run" => opts.dry_run = true,
            "--no-launch" => opts.no_launch = true,
            "--verbose" | "-v" => opts.verbose = true,
            _ => fail(format!("未知选项 {key}")),
        }
        i += 1;
    }

    if opts.command.is_empty() {
        opts.command = "run".to_string();
    }
    opts
}

fn sha256_file(path: &Path) -> Result<String, String> {
    relink_h::util::sha256_file_hex(path).map_err(|e| format!("无法计算 SHA-256 {}: {e}", path.display()))
}

fn resolve_under(base: &Path, p: &str) -> PathBuf {
    let path = PathBuf::from(p);
    if path.is_absolute() {
        path
    } else {
        base.join(path)
    }
}

fn find_runtime_dir(opts: &Options) -> PathBuf {
    if let Some(dir) = &opts.runtime {
        if !dir.is_dir() {
            fail(format!("runtime 目录不存在: {}", dir.display()));
        }
        return dir.clone();
    }
    if let Ok(cwd) = env::current_dir() {
        if cwd.join("runtime.json").is_file() {
            return cwd;
        }
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("runtime.json").is_file() {
                return dir.to_path_buf();
            }
        }
    }
    fail(
        "找不到 runtime.json。请把 graft-launcher 放在 runtime 目录（含 runtime.json 和基线 exe）旁边，或用 --runtime <dir> 指定。",
    );
}

fn load_runtime(runtime_dir: &Path) -> Result<RuntimeManifest, String> {
    let manifest_path = runtime_dir.join("runtime.json");
    let text = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("无法读取 {}: {e}", manifest_path.display()))?;
    let manifest: RuntimeManifest = serde_json::from_str(&text)
        .map_err(|e| format!("{} 不是合法的 runtime.json: {e}", manifest_path.display()))?;
    if manifest.format != 1 {
        return Err(format!(
            "{} format = {}，当前启动器只支持 format 1",
            manifest_path.display(),
            manifest.format
        ));
    }
    Ok(manifest)
}

#[derive(Debug, Default)]
struct ModScan {
    patches: Vec<PathBuf>,
    dev_mods: Vec<PathBuf>,
    source_dirs: Vec<PathBuf>,
}

fn scan_mods(mods_dir: &Path) -> Result<ModScan, String> {
    let mut scan = ModScan::default();
    if !mods_dir.is_dir() {
        return Ok(scan);
    }
    let mut entries: Vec<PathBuf> = fs::read_dir(mods_dir)
        .map_err(|e| format!("无法读取 mods 目录 {}: {e}", mods_dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();

    for path in entries {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name.starts_with('.') {
            continue;
        }
        if path.is_file() {
            if path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("hpatch"))
            {
                scan.patches.push(path);
            }
            continue;
        }
        if path.is_dir() {
            if path.join("relink.mod.toml").is_file() {
                scan.source_dirs.push(path);
            } else if path.join("horizon-mod.toml").is_file() {
                scan.dev_mods.push(path);
            } else {
                // Also accept a folder holding exactly one .hpatch (one-mod-per-folder layout).
                if let Ok(read) = fs::read_dir(&path) {
                    let mut inner: Vec<PathBuf> = read
                        .filter_map(|e| e.ok().map(|e| e.path()))
                        .filter(|p| {
                            p.extension()
                                .and_then(|s| s.to_str())
                                .is_some_and(|e| e.eq_ignore_ascii_case("hpatch"))
                        })
                        .collect();
                    inner.sort();
                    if inner.len() == 1 {
                        scan.patches.push(inner.remove(0));
                    } else if inner.len() > 1 {
                        return Err(format!(
                            "mods/{}/ 里有多个 .hpatch，无法确定加载哪一个",
                            name
                        ));
                    }
                }
            }
        }
    }
    Ok(scan)
}

fn read_patch(path: &Path) -> Result<(Hpatch, String), String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("无法读取补丁 {}: {e}", path.display()))?;
    let patch: Hpatch = serde_json::from_str(&text)
        .map_err(|e| format!("{} 不是合法的 .hpatch: {e}", path.display()))?;
    let sha = sha256_file(path)?;
    Ok((patch, sha))
}

fn fingerprint(baseline_sha: &str, patch_shas: &[(String, String)], keep_aslr: bool) -> String {
    let mut h = Sha256::new();
    h.update(CACHE_SCHEME.as_bytes());
    h.update(b"\nbaseline=");
    h.update(baseline_sha.as_bytes());
    h.update(b"\nkeep_aslr=");
    h.update(if keep_aslr { b"1" } else { b"0" });
    for (name, sha) in patch_shas {
        h.update(b"\npatch=");
        h.update(name.as_bytes());
        h.update(b":");
        h.update(sha.as_bytes());
    }
    let digest = h.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn marker_path_for(exe: &Path) -> PathBuf {
    let mut os: OsString = exe.as_os_str().to_os_string();
    os.push(".relink-fresh");
    PathBuf::from(os)
}

#[derive(Debug)]
struct Resolved {
    runtime_dir: PathBuf,
    manifest: RuntimeManifest,
    baseline_path: PathBuf,
    baseline_sha: String,
    mods_dir: PathBuf,
    patch_paths: Vec<PathBuf>,
    patches: Vec<(Hpatch, String)>,
    dev_mods: Vec<PathBuf>,
    resources: Option<PathBuf>,
    cache_dir: PathBuf,
    fingerprint: String,
    cached_exe: PathBuf,
    cache_hit: bool,
}

fn resolve_all(opts: &Options) -> Result<Resolved, String> {
    let runtime_dir = find_runtime_dir(opts);
    let manifest = load_runtime(&runtime_dir)?;
    let baseline_path = resolve_under(&runtime_dir, &manifest.baseline_file);
    if !baseline_path.is_file() {
        return Err(format!(
            "基线可执行文件不存在: {}\n（runtime.json 的 baseline_file = {:?}）",
            baseline_path.display(),
            manifest.baseline_file
        ));
    }
    let baseline_sha = sha256_file(&baseline_path)?;
    if let Some(want) = &manifest.baseline_sha256 {
        if !want.eq_ignore_ascii_case(&baseline_sha) {
            return Err(format!(
                "基线 SHA-256 不匹配: runtime.json 要求 {}，实际 {}。\n请重新下载/解压运行时，或不要手改 exe。",
                want, baseline_sha
            ));
        }
    }
    let baseline_size = fs::metadata(&baseline_path)
        .map_err(|e| format!("无法读取基线元数据: {e}"))?
        .len();
    if let Some(want) = manifest.baseline_size {
        if want != baseline_size {
            return Err(format!(
                "基线大小不匹配: runtime.json 要求 {} 字节，实际 {} 字节",
                want, baseline_size
            ));
        }
    }

    let mods_dir = opts
        .mods
        .clone()
        .unwrap_or_else(|| runtime_dir.join("mods"));
    let scan = scan_mods(&mods_dir)?;
    if !scan.source_dirs.is_empty() {
        let list = scan
            .source_dirs
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "在 mods/ 中发现源码模组目录: {list}\n当前命令行启动器只加载预编译的 .hpatch；请先用 relink-h build 生成组合 .hpatch 放进 mods/。"
        ));
    }
    let mut patches = Vec::new();
    let mut patch_shas = Vec::new();
    for p in &scan.patches {
        let (patch, sha) = read_patch(p)?;
        if !patch.baseline.sha256.eq_ignore_ascii_case(&baseline_sha) {
            return Err(format!(
                "补丁 {} 不是给这份基线构建的:\n  补丁要求 {}\n  当前基线 {}\n请找匹配此运行时版本的 .hpatch，或用源码模组重新 build。",
                p.display(),
                patch.baseline.sha256,
                baseline_sha
            ));
        }
        if patch.baseline.size != baseline_size {
            return Err(format!(
                "补丁 {} 的基线大小 {} 与当前基线 {} 不一致",
                p.display(),
                patch.baseline.size,
                baseline_size
            ));
        }
        let name = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("patch.hpatch")
            .to_string();
        patch_shas.push((name, sha.clone()));
        patches.push((patch, sha));
    }

    let mut dev_set: BTreeSet<PathBuf> = BTreeSet::new();
    for dm in &manifest.dev_mods {
        dev_set.insert(resolve_under(&runtime_dir, dm));
    }
    for dm in &scan.dev_mods {
        dev_set.insert(dm.clone());
    }
    for dm in &opts.dev_mods {
        dev_set.insert(if dm.is_absolute() {
            dm.clone()
        } else {
            env::current_dir()
                .map(|c| c.join(dm))
                .unwrap_or_else(|_| dm.clone())
        });
    }
    let dev_mods: Vec<PathBuf> = dev_set.into_iter().collect();

    let resources = opts.resources.clone().or_else(|| {
        manifest
            .resources
            .as_ref()
            .map(|s| resolve_under(&runtime_dir, s))
    });

    let fp = fingerprint(&baseline_sha, &patch_shas, opts.keep_aslr);
    let cache_dir = runtime_dir.join("cache");
    let cached_exe = cache_dir.join(format!("horizon-moded-{}.exe", &fp[..16]));
    let cache_hit = cached_exe.is_file() && !opts.force;

    Ok(Resolved {
        runtime_dir,
        manifest,
        baseline_path,
        baseline_sha,
        mods_dir,
        patch_paths: scan.patches,
        patches,
        dev_mods,
        resources,
        cache_dir,
        fingerprint: fp,
        cached_exe,
        cache_hit,
    })
}

fn print_plan(r: &Resolved, opts: &Options) {
    println!("Graft 启动器 {VERSION}");
    println!("  运行时目录 : {}", r.runtime_dir.display());
    if let Some(id) = &r.manifest.id {
        println!("  运行时版本 : {id}");
    }
    if let Some(h) = &r.manifest.horizon {
        println!("  Horizon    : {h}");
    }
    if let Some(c) = &r.manifest.commit {
        println!("  Commit     : {c}");
    }
    println!(
        "  基线       : {} (sha256 {})",
        r.baseline_path.display(),
        &r.baseline_sha[..16]
    );
    println!("  模组目录   : {}", r.mods_dir.display());
    if r.patch_paths.is_empty() {
        println!("  补丁       : (无，直接启动基线)");
    } else {
        for (path, (patch, _)) in r.patch_paths.iter().zip(r.patches.iter()) {
            println!("  补丁       : {}", path.display());
            for m in &patch.mods {
                println!("      - {} {} ({} hooks)", m.id, m.version, m.hooks.len());
            }
        }
    }
    if r.dev_mods.is_empty() {
        println!("  资源包     : (无)");
    } else {
        println!("  资源包     :");
        for dm in &r.dev_mods {
            println!("      - {}", dm.display());
        }
    }
    println!(
        "  缓存       : {} ({})",
        r.cached_exe.display(),
        if r.cache_hit {
            "命中，跳过合并"
        } else {
            "需要合并"
        }
    );
    if opts.verbose {
        println!("  缓存键     : {}", r.fingerprint);
    }
}

fn prepare_cache(r: &Resolved, opts: &Options) -> Result<(), String> {
    if r.cache_hit {
        return Ok(());
    }
    if opts.dry_run {
        println!("[dry-run] 将合并并写入缓存: {}", r.cached_exe.display());
        return Ok(());
    }
    if r.patches.is_empty() {
        // No mods: launch the baseline directly, no cache copy needed.
        return Ok(());
    }
    let merged_patch = if r.patches.len() > 1 {
        println!(
            "[Graft] 发现 {} 个补丁，正在按依赖/加载顺序重新链接合并...",
            r.patches.len()
        );
        let baseline_data = fs::read(&r.baseline_path)
            .map_err(|e| format!("无法读取基线 {}: {e}", r.baseline_path.display()))?;
        let input: Vec<Hpatch> = r.patches.iter().map(|(p, _)| p.clone()).collect();
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let packed = merge_link_patches(
            &r.baseline_path,
            &baseline_data,
            &input,
            "graft-launcher-merge",
            now_unix,
        )?;
        Some(packed.patch)
    } else {
        None
    };
    let patch = merged_patch.as_ref().unwrap_or(&r.patches[0].0);

    println!("[Graft] 正在把模组合并进基线（首次/模组变化时才会执行）...");
    fs::create_dir_all(&r.cache_dir)
        .map_err(|e| format!("无法创建缓存目录 {}: {e}", r.cache_dir.display()))?;
    let tmp = r
        .cache_dir
        .join(format!(".tmp-{}.exe", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let report = apply_patch_file(&r.baseline_path, patch, &tmp, opts.keep_aslr)?;
    println!(
        "  已应用: 新节 rva 0x{:x}, {} 字节, 重定向 {} 个槽位",
        report.new_section_rva, report.new_section_size, report.patched_slots
    );
    if opts.verify {
        let data = fs::read(&tmp).map_err(|e| format!("无法读取临时输出: {e}"))?;
        verify_applied(&data, patch)?;
        println!("  校验通过");
    }
    if r.cached_exe.exists() {
        let _ = fs::remove_file(&r.cached_exe);
    }
    fs::rename(&tmp, &r.cached_exe)
        .map_err(|e| format!("无法写入缓存 {}: {e}", r.cached_exe.display()))?;
    // One-shot marker: next start of this cached exe shows the merge loading screen once.
    let marker = marker_path_for(&r.cached_exe);
    let _ = fs::remove_file(&marker);
    fs::write(&marker, b"fresh\n")
        .map_err(|e| format!("无法写入合并标记 {}: {e}", marker.display()))?;
    println!(
        "[Graft] 合并完成，已写一次性加载界面标记: {}",
        marker.display()
    );
    Ok(())
}

fn cmd_run(opts: &Options) -> Result<(), String> {
    let r = resolve_all(opts)?;
    print_plan(&r, opts);
    prepare_cache(&r, opts)?;
    if opts.dry_run {
        println!("[dry-run] 不会启动游戏。");
        return Ok(());
    }
    if opts.no_launch {
        println!("[Graft] --no-launch: 缓存已准备，不启动游戏。");
        return Ok(());
    }
    let exe = if r.patches.is_empty() {
        r.baseline_path.clone()
    } else {
        r.cached_exe.clone()
    };
    let mut cmd = Command::new(&exe);
    if let Some(res) = &r.resources {
        if !res.exists() {
            eprintln!(
                "[Graft] 警告: resources 路径不存在: {}",
                res.display()
            );
        }
        cmd.arg("--resources").arg(res);
    }
    for dm in &r.dev_mods {
        if !dm.join("horizon-mod.toml").is_file() {
            return Err(format!(
                "资源包 {} 缺少 horizon-mod.toml，无法作为 --dev-mod 挂载",
                dm.display()
            ));
        }
        cmd.arg("--dev-mod").arg(dm);
    }
    cmd.args(&opts.game_args);
    println!();
    println!("============================================================");
    println!("  Graft 正在启动 Horizon");
    println!("  游戏可执行文件: {}", exe.display());
    println!("  首次/首次合并启动可能需要 30-60 秒，请稍候。");
    println!("============================================================");
    let status = cmd
        .status()
        .map_err(|e| format!("无法启动 {}: {e}", exe.display()))?;
    println!();
    if status.success() {
        println!("[Graft] 游戏已正常退出。");
        Ok(())
    } else {
        Err(format!("游戏异常退出: {status}"))
    }
}

fn cmd_status(opts: &Options) -> Result<(), String> {
    let r = resolve_all(opts)?;
    print_plan(&r, opts);
    if r.cached_exe.is_file() {
        let size = fs::metadata(&r.cached_exe).map(|m| m.len()).unwrap_or(0);
        println!("  缓存文件   : {} 字节", size);
        println!(
            "  合并标记   : {}",
            marker_path_for(&r.cached_exe).is_file()
        );
    }
    if let Some(res) = &r.resources {
        println!("  游戏资源   : {} (存在: {})", res.display(), res.exists());
    }
    Ok(())
}

fn cmd_init(opts: &Options) -> Result<(), String> {
    let dir = opts
        .runtime
        .clone()
        .or_else(|| env::current_dir().ok())
        .ok_or_else(|| "无法确定当前目录".to_string())?;
    fs::create_dir_all(dir.join("mods"))
        .map_err(|e| format!("无法创建 {}: {e}", dir.join("mods").display()))?;
    let manifest_path = dir.join("runtime.json");
    if !manifest_path.exists() {
        let sample = serde_json::json!({
            "format": 1,
            "id": "26.3-r1",
            "horizon": "26.3",
            "commit": "aa3b2806e9b0b857774d1360fae760c90649a315",
            "baseline_file": "horizon-baseline.exe",
            "baseline_sha256": "请替换为基线 exe 的 SHA-256",
            "resources": "D:\\relink-h-work\\hz-latest\\.local\\horizon-client\\26.3",
            "dev_mods": ["sounds-assets"]
        });
        fs::write(
            &manifest_path,
            serde_json::to_string_pretty(&sample).unwrap() + "\n",
        )
        .map_err(|e| format!("无法写入 {}: {e}", manifest_path.display()))?;
    }
    let readme = dir.join("mods").join("README.txt");
    if !readme.exists() {
        fs::write(
            &readme,
            "把一个组合 .hpatch 放进本目录即可加载。\n音效/翻译等资源包目录（含 horizon-mod.toml + assets/）放在本目录下会自动用 --dev-mod 挂载。\n",
        )
        .map_err(|e| format!("无法写入 {}: {e}", readme.display()))?;
    }
    println!("已初始化: {}", dir.display());
    println!("  runtime.json: {}", manifest_path.display());
    println!("  mods/       : {}", dir.join("mods").display());
    Ok(())
}

fn main() {
    let opts = parse_args();
    let result = match opts.command.as_str() {
        "run" => cmd_run(&opts),
        "status" => cmd_status(&opts),
        "init" => cmd_init(&opts),
        other => Err(format!("未知命令 {other:?}")),
    };
    if let Err(e) = result {
        fail(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_is_stable_and_order_sensitive() {
        let a = vec![("a.hpatch".to_string(), "11".to_string())];
        let b = vec![
            ("a.hpatch".to_string(), "11".to_string()),
            ("b.hpatch".to_string(), "22".to_string()),
        ];
        let f1 = fingerprint("abc", &a, false);
        let f2 = fingerprint("abc", &a, false);
        let f3 = fingerprint("abc", &a, true);
        let f4 = fingerprint("abc", &b, false);
        assert_eq!(f1, f2);
        assert_ne!(f1, f3);
        assert_ne!(f1, f4);
    }

    #[test]
    fn marker_path_appends_suffix() {
        let p = marker_path_for(Path::new("D:/dist/cache/horizon-moded-123.exe"));
        assert_eq!(
            p.file_name().unwrap().to_string_lossy(),
            "horizon-moded-123.exe.relink-fresh"
        );
    }

    #[test]
    fn manifest_parses_minimal() {
        let m: RuntimeManifest =
            serde_json::from_str(r#"{"baseline_file":"b.exe"}"#).unwrap();
        assert_eq!(m.format, 1);
        assert_eq!(m.baseline_file, "b.exe");
    }

    #[test]
    fn manifest_accepts_baseline_alias() {
        let m: RuntimeManifest = serde_json::from_str(r#"{"baseline":"base.exe"}"#).unwrap();
        assert_eq!(m.baseline_file, "base.exe");
    }
}
