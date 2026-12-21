# 在 Windows（8 GB 内存）上构建 Horizon 基线

云主机只有 3 GB 内存，跑不了 Horizon 的全量编译（约 95 个 workspace crate）。这一步必须在你那台 8 GB 的 Windows 机器上做。**只需要做一次**（或每次改槽位 / 升级 Horizon commit 时再做）；以后改模组只跑 `relink-h build`，秒级完成，不再碰 Horizon 源码。

> 结论先说：8 GB 能编译，但要靠页面文件"用时间换空间"：内存不够时 Windows 把冷页换到 SSD，速度慢但不崩。关键是**页面文件要够大 + 并行度压到 1 + 用 `fast` 档**。

---

## 1. 机器准备（8 GB 内存版）

| 项 | 要求 | 说明 |
|---|---|---|
| 空闲磁盘 | ≥ 60 GB（SSD） | target 目录 + 页面文件；机械盘换页会慢到不可用 |
| 虚拟内存（页面文件） | 初始 16 GB / 最大 32 GB，放在 SSD | 系统属性 → 高级 → 性能设置 → 高级 → 虚拟内存 → 更改；不要选"系统管理" |
| 内存占用 | 构建前关掉浏览器/游戏等 | 留尽可能多的物理内存给 rustc/link.exe |
| 工具链 | Rust stable（官方要求 1.90+，云主机实测 1.100.0）MSVC 版 | `rustup show` 里 host 应为 `x86_64-pc-windows-msvc`；需要 VS Build Tools 2022（MSVC + Windows SDK）提供 `link.exe` |
| Git | 任意较新版本 | 用 `--filter=blob:none` 减少克隆体积 |
| JDK 25 | 仅 `horizon-prepare` 需要 | 只构建 `horizon-official` 不需要 |

判断是否"吃得消"：构建时看任务管理器 → 性能 → 内存 → **已提交（Committed）** 峰值。峰值只要不超过"物理内存 + 页面文件"，就不会因内存不足失败，只是变慢。

---

## 2. 获取 Horizon 源码（钉死 commit）

```powershell
git clone --filter=blob:none https://github.com/horizon-rust/horizon.git D:\src\horizon
cd D:\src\horizon
git checkout --detach aa3b2806e9b0b857774d1360fae760c90649a315
```

（`build-baseline.ps1` 会自动做这一步；钉死 commit 是因为基线变了、补丁包的 SHA-256 就不匹配。）

---

## 3. 注入 relink-site（基线侧唯一的手改步骤）

官方 exe 的入口极其简单（实查 `crates/horizon-official/src/main.rs`，整个 `main` 只有几行）：

```rust
static GAME_IDENTITY: [u8; horizon_game::GAME_IDENTITY.len()] = horizon_game::GAME_IDENTITY;

fn main() {
    horizon_game::run_main(|| {
        std::hint::black_box(&GAME_IDENTITY);
        horizon_official::register();
        horizon_game::main();
    });
}
```

### 3.1 加依赖

`crates\horizon-official\Cargo.toml` 的 `[dependencies]` 里加一行（路径改成你机器的 relink-h 位置）：

```toml
relink-site = { path = "C:/path/to/relink-h/crates/relink-site" }
```

`relink-site` 默认开 `std` feature：`relink_site_log` 把模组日志写到 stderr 并 flush。官方 exe 是 windows 子系统、没有控制台，stderr 默认不可见——基线跑通后可以把 `relink-site/src/lib.rs` 里的 `relink_site_log` 改成调用 Horizon 的日志宏（或写到 exe 同目录的 `relink.log` 文件），模组侧代码不用动。

### 3.2 声明槽位并调用

把下面这段加到 `crates\horizon-official\src\main.rs`（**示例起点**：只证明"槽位能被扫到、能被改指、能被调起来"）：

```rust
// 槽位的默认实现：无模组时走它。返回类型就是该 site 的契约。
fn relink_default_tick_pre() -> u32 {
    0
}

relink_site::define_site! {
    /// Relink-H 注入点：客户端每帧 tick 之前。契约：extern "C" fn() -> u32
    pub static CLIENT_TICK_PRE = "client.tick.pre", relink_default_tick_pre;
}

fn main() {
    horizon_game::run_main(|| {
        std::hint::black_box(&GAME_IDENTITY);
        horizon_official::register();
        // 示例调用点：这里只调一次。真正的每帧调用点见 3.3。
        let _ = std::hint::black_box(CLIENT_TICK_PRE.call0::<u32>());
        horizon_game::main();
    });
}
```

要点：

- `define_site!` 生成一个 72 字节的 `RelinkSlot` 静态记录，`#[used]` + 被 `call0` 引用 → 链接器（`/OPT:REF`）不会把它丢掉；`relink-h sites` 靠扫描文件里的 `RLHSLOT1` 魔数找到它，**不依赖符号名**。
- `call0::<R>()` 是 `relink-site` 提供的安全包装（内部才用 `unsafe`），所以 `horizon-official` 的 `#![forbid(unsafe_code)]` 不用动。
- 槽位定义在哪个 crate 都行，只要该 crate 被链进同一个 exe 且槽位确实被调用（否则可能被优化掉）。

### 3.3 把 site 放到真正的游戏位置（Phase 2，需在本机做）

示例里槽位在启动时调一次；要变成"每个客户端 tick 都经过"，需要把调用行插进 `crates\horizon-client\src\` 里对应帧循环/tick 入口（云主机没有全量构建过 Horizon，无法离线确认具体函数名与 `&mut World` 借用上下文，请在 Windows 本机用 `rg` 定位后手工插入）：

1. 在 `horizon-client` 里 `rg -n "fn tick|fn frame|fn run_frame|fn update" crates\horizon-client\src` 找到每帧/每 tick 的入口；
2. 把 slot 的**定义**挪到 `horizon-client` 里调用点所在的模块（或留在上层并 `pub use`），在 tick 入口最早处插入 `let _ = CLIENT_TICK_PRE.call0::<u32>();`；
3. 重新跑 `build-baseline.ps1`（增量编译，只有改动过的 crate 及其下游重编）。

site 的 ABI 契约越简单越好（`extern "C" fn() -> u32`、`extern "C" fn(u32) -> u32` 这类按值传整数/指针的参数最稳；不要跨 ABI 传 Rust 的 `&mut` 引用、`String`、trait 对象——模组是用 `rustc --emit=obj` 单独编译的，没有同一套泛型单态化）。

---

## 4. 构建基线

```powershell
cd C:\path\to\relink-h
powershell -ExecutionPolicy Bypass -File baseline\build-baseline.ps1 -HorizonDir D:\src\horizon -OutDir D:\relink-dist
```

脚本做的事（等价手动命令见下）：

1. 检查 `git / cargo / rustc`，确认是 MSVC 工具链；切到钉死的 commit；
2. 确认源码里已有 relink-site 注入（没有就报错并提示看本文第 3 节）；
3. 在 `relink-h` 里编译 `relink-h.exe`（如果还没有）；
4. 以 `CARGO_BUILD_JOBS=1`、`--profile fast`、`/MAP:` + `/DEBUG` + `/PDB:` 链接参数构建 `horizon-official`；
5. 把 exe、map、pdb 复制到 `D:\relink-dist\`（PDB 归档在 `symbols\`）；
6. 跑 `relink-h doctor` 和 `relink-h sites`，确认能扫到槽位。

手动等价命令（PowerShell）：

```powershell
cd D:\src\horizon
$env:CARGO_BUILD_JOBS = "1"
$env:CARGO_INCREMENTAL = "0"
$env:RUSTFLAGS = "-C link-arg=/MAP:D:\relink-dist\horizon-baseline.map -C link-arg=/DEBUG -C link-arg=/PDB:D:\relink-dist\horizon-baseline.pdb"
cargo build --locked --profile fast -p horizon-official --bin horizon-official
copy target\fast\horizon-official.exe D:\relink-dist\horizon-baseline.exe
```

说明：

- `--profile fast` 是 Horizon 根 `Cargo.toml` 里官方自带的档（`lto=false, codegen-units=16, incremental`），比 `release`（thin LTO、cgu=1）省内存也快得多。基线用 `fast` 完全可用；模组是独立编译的，优化级别不受基线档位影响（`relink-h build` 固定 `-O`）。
- 如果一定要 `release` 又内存告急：`$env:CARGO_PROFILE_RELEASE_LTO="off"; $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS="16"` 临时降档。
- **改了 `RUSTFLAGS` 会让 cargo 认为所有 crate 都要重编**（指纹变了）。所以第一次构建前就带上 `/MAP`，别等编完再加。
- 首次全量编译耗时长（小时级，取决于 CPU 和换页），失败了直接重跑 `cargo build` 会从已编好的 crate 继续。
- 构建成功后 `D:\relink-dist` 里应有：`horizon-baseline.exe`、`horizon-baseline.map`、`horizon-baseline.pdb`、`symbols\`。

---

## 5. 验证基线

```powershell
D:\relink-h\target\release\relink-h.exe doctor --baseline D:\relink-dist\horizon-baseline.exe --map D:\relink-dist\horizon-baseline.map
D:\relink-h\target\release\relink-h.exe sites  D:\relink-dist\horizon-baseline.exe
```

预期：`doctor` 里能看到 PE32+、`DYNAMIC_BASE`、LoadConfig、`relink slots: N found`；`sites` 列出 `client.tick.pre  slot_rva=0x... target_rva=0x... patched=false`。

---

## 6. 编译模组并生成 moded exe

```powershell
cd C:\path\to\relink-h
.\target\release\relink-h.exe build `
  --baseline D:\relink-dist\horizon-baseline.exe `
  --map      D:\relink-dist\horizon-baseline.map `
  --mod      templates\mod-hello `
  --out      D:\relink-dist\hello.hpatch `
  --apply-out D:\relink-dist\horizon-moded.exe `
  --verify
```

- `templates\mod-hello` 的 hook 写的是 `client.tick.pre`；如果第 3 节你起的 site 名不同，改 `relink.mod.toml` 里的 `site` 即可（`relink-h build` 的报错会列出基线里所有可用 site）。
- 模组里引用的基线函数（如 `relink_site_log`）必须出现在 `horizon-baseline.map` 里；Rust 符号是 mangled 名时，在模组里用 `#[link_name = "..."]` 写 map 里的准确名字。
- 生成 `horizon-moded.exe` 后，把它放到**原来游戏 exe 所在的目录**（旁边要有 `dxcompiler.dll`、`mods\` 等），直接运行它即可；原版 exe 不改动。
- 启动失败排查顺序：
  1. 用 `--keep-aslr` 重新 `apply` 试一次（保留 ASLR 时新节自带 DIR64 重定位；若基线开了 GuardCF 且被强制，默认模式会清 GuardFlags，`--keep-aslr` 不会）；
  2. 看槽位是否真的被调用（第 3.3 节）；
  3. 用 `relink-h inspect horizon-moded.exe` 确认 `.relink` 节和槽位 target 已改指。

---

## 7. 日常节奏（对应项目规则"每次模组有变动就重编译，然后转化为 .exe 文件"）

| 改了什么 | 要做什么 | 耗时 |
|---|---|---|
| 模组源码（`src\lib.rs`、`relink.mod.toml`） | `relink-h build ... --apply-out ... --verify` | 秒级（只编译模组 obj + 打包 + 补丁） |
| 加/删模组、改依赖或加载顺序 | 同上（先 `relink-h resolve` 可单独检查并生成 `relink.lock`） | 秒级 |
| 基线槽位 / 升级 Horizon commit | 重新 `build-baseline.ps1`（增量）+ 重新 build 所有模组 | 分钟~小时级，很少做 |

`.hpatch` 里记录了基线 SHA-256；把模组包发给同一基线的机器可以直接 `relink-h apply`，基线不同的机器会被拒绝并提示重新构建。

---

## 3.4 Sounds 桥接层 `relink-bridge`（适配最新 commit `aa3b280`，2026-12-20 核对）

`templates/mod-sounds` 是 Sounds 2.6.0 的 Relink-H 移植版（no_std、C ABI、由 `relink-h build` 编成 `.relink` 机器码）。它需要的 17 个槽位和 15 个 `relink_sounds_*` 主机函数由 **`baseline/relink-bridge`** 提供——这是一个用最新 `horizon-mod-api` 写的 Horizon 内置 mod（与 `extras/mods/inventory` 同一 `register_builtin_mod` 机制），实现 Sounds 用到的官方 `Hooks` + `BlockPart`，再把事件转发给 Relink 槽位。

1. 把 `baseline/relink-bridge` 复制到 Horizon 的 `extras/mods/relink-bridge`，并把 `crates/relink-site` 复制进该目录（`Cargo.toml` 的 `relink-site` path 指向它）；
2. 根 `Cargo.toml` 的 `members` 加 `"extras/mods/relink-bridge",`；
3. `crates/horizon-official/Cargo.toml` 加 `relink-bridge = { path = "../../extras/mods/relink-bridge" }`；
4. `crates/horizon-official/src/lib.rs` 的 `register()` 里、现有 `register_builtin_mod(.. horizon_inventory ..)` 之后加：

```rust
horizon_game::register_builtin_mod(horizon_game::BuiltinMod {
    built: relink_bridge::BUILT,
    manifest_toml: relink_bridge::MANIFEST_TOML,
    entry: relink_bridge::entry,
    legacy_preferences: relink_bridge::legacy_preferences,
});
```

5. 重新构建基线并确认：
   `relink-h.exe sites D:\relink-dist\horizon-baseline.exe` 应列出 17 个槽位（`client.register`、`client.tick.post`、`client.screen.opening` … `block.sound_type`、`block.play_hit_sound`）；
   `horizon-baseline.map` 里应有 15 个 `relink_sounds_*` 函数；
6. 构建 Sounds 模组：

```powershell
.\target\release\relink-h.exe build --baseline D:\relink-dist\horizon-baseline.exe ^
  --map D:\relink-dist\horizon-baseline.map --mod templates\mod-sounds ^
  --out D:\relink-dist\sounds.hpatch --apply-out D:\relink-dist\horizon-moded.exe --verify
```

7. 资源：270 个 `.ogg` 与 lang 仍在 `sounds.hnmod` 的 `assets/sounds/`（Relink-H v0 不打包资源），需要把 `assets/sounds` 以资源包/数据包方式装进游戏；事件 id 与官方 native 版一致。

> 说明：`relink-bridge` 只在 Windows 上随 Horizon 一起编译；云主机只能验证 `templates/mod-sounds` + 合成基线的完整打包链路（`scripts/selftest-sounds.sh`）。桥接层用到的 API 已逐项对照 `aa3b280` 的 `horizon-mod-vocab`/`horizon-mod-api` 源码核对。若本机 Horizon 版本比 `aa3b280` 更新，把 `build-baseline.ps1 -Commit <新 sha>` 与 Sounds 模组一起重跑即可；API 变动只影响 `relink-bridge/src/lib.rs`。
