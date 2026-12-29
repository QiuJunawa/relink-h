> **名称说明**：本加载器的正式名称尚未定稿。仓库名、命令行工具名及本文暂以项目代号 **Relink-H** 指代，最终名称以正式发布为准。
>
> **源码仓库**：<https://github.com/QiuJunawa/relink-h>  
> **开发包（Release）**：<https://github.com/QiuJunawa/relink-h/releases/tag/v0.1.2>

# Relink-H — 面向 Horizon 的深层模组加载器（v0 可运行实现）

Horizon 是 Minecraft Java 26.3 的 Rust 重写版。官方 Rust 模组 API 只能在启动时注册钩子，能力强但覆盖面受官方接口限制。Relink-H 走另一条路：**把模组编译成机器码，织入一份自建基线 exe 的新节里，让游戏代码直接调用模组函数**，从而支持源码级注入点、跨模组互引和依赖排序。

当前版本：**v0（已实现、已在云主机端到端验证；真实 Horizon 基线的构建待 8 GB Windows 机器执行）**

---

## 1. 它怎么工作（一条流水线）

```
Horizon 源码（钉死 commit）
   │  注入 relink-site 槽位（define_site! + call0）
   ▼
horizon-baseline.exe + horizon-baseline.map (+ .pdb)      ← 在 Windows 8GB 机器上构建一次
   │
   │  模组：relink.mod.toml（[[export]] / [[hook]] / [[require]] / [order]）
   │        src/lib.rs（#[no_mangle] extern "C" 函数）
   ▼
relink-h build
   ├─ rustc --edition 2024 --crate-type lib --target x86_64-pc-windows-msvc -O -C panic=abort --emit=obj
   ├─ resolve：依赖/版本/冲突/加载顺序 → 拓扑序 + relink.lock
   ├─ pack：把各模组 COFF 目标文件排进一个新节（.relink），解析符号（对象内 / 跨模组导出 / 基线符号表），
   │        应用重定位（REL32 / ADDR64 / ADDR32NB），合并 .pdata 异常表与 .reloc 基址重定位表
   └─ 输出 <mod>.hpatch（自包含 JSON：基线 SHA-256、新节机器码、槽位补丁、目录更新、可重链接对象）
   ▼
relink-h apply
   ├─ 校验基线 SHA-256 / 大小 / image base / 节布局
   ├─ 逐槽位校验 RLHSLOT1 记录与 expected_old 字节
   ├─ 追加 .relink 节、改写槽位 target 指针（image_base + 新函数 RVA）
   ├─ 重定向 Exception / BaseReloc 数据目录，清 DYNAMIC_BASE + CFG GuardFlags（默认），重算 PE 校验和
   └─ 输出 horizon-moded.exe（原版 exe 不动）
   ▼
运行 horizon-moded.exe：基线代码经过槽位 → 直接 call 进 .relink 里的模组函数
```

**为什么不是"diff 原版机器码"**：已实查官方 exe（107 MB）：无符号表、无公开 PDB、每次 commit 代码/偏移都会变，Rust 连锁重排会让盲 diff 失效。所以改为**自建基线 + 源码级稳定槽位**：槽位用 72 字节固定布局的记录（魔数 `RLHSLOT1`），补丁器扫描魔数找到它，只改其中 `target` 一个 8 字节字段；模组机器码整体放进独立新节，不需要在基线指令里找洞。

---

## 2. 目录结构

```
relink-h/
├─ Cargo.toml                          workspace（crates/relink-h + crates/relink-site）
├─ crates/
│  ├─ relink-site/                     基线侧槽位 SDK（no_std 可用；std 时 relink_site_log 写 stderr）
│  └─ relink-h/                        CLI + 库
│     └─ src/
│        ├─ util.rs                    hex / sha256 / 对齐 / 读写辅助
│        ├─ version.rs                 简化 semver 与约束（* = > >= < <= ^）
│        ├─ manifest.rs                relink.mod.toml 解析+校验；官方 horizon-mod.toml 只读回退
│        ├─ resolve.rs                 依赖/冲突/顺序 → 拓扑序 + relink.lock
│        ├─ site.rs                    扫描 exe 里的 RLHSLOT1 槽位
│        ├─ pe.rs                      PE32+ 解析、追加节、数据目录、清 ASLR/CFG、校验和
│        ├─ coff.rs                    AMD64 COFF 目标文件解析（节/符号/重定位/COMDAT 信息）
│        ├─ symbols.rs                 基线符号表：MSVC/lld-link /MAP 或 JSON → name→RVA
│        ├─ patch.rs                   .hpatch 格式定义 + 自校验
│        ├─ pack.rs                    布局/符号解析/重定位/表合并/生成 .hpatch
│        ├─ merge.rs                   多个 linkable .hpatch 的对象级重新链接合并
│        ├─ apply.rs                   应用补丁（apply_to_bytes / apply_patch_file / verify_applied）
│        └─ main.rs                    CLI（doctor/inspect/sites/resolve/new-mod/build/merge/apply）
├─ templates/
│  ├─ mod-hello/                       模板模组：hook client.tick.pre，写日志，返回 42
│  ├─ mod-extra/                       第二模板：require hello，调用 hello 的导出，hook client.tick.post，含 ADDR64 静态表
│  ├─ mod-sounds/                      Sounds 2.6.0 的 Relink-H 移植（17 hook + 数据表 + 原生测试）
│  ├─ synthetic-sounds-baseline/       自测用 17 槽位 + 15 主机函数合成基线
│  └─ synthetic-baseline/              自测用合成基线（no_std，定义 2 个槽位，rust-lld 链成真 PE32+）
├─ tools/java2rs/                      Java 21 → Graft no_std Rust 自动转译器（Python CLI）
│  ├─ main.py                          CLI 入口：解析 Java 源码 → 生成 Graft 模组骨架与报告
│  ├─ lexer.py / parser.py / jast.py   Java 21 词法、语法与 AST
│  ├─ translator.py                    转译器：JVal 运行时、异常流、匿名类捕获、Mixin YAML
│  ├─ stress_suite.py                  9 模组转译 + rustc metadata 编译压测驱动
│  └─ README.md                        用法、自动转译范围与压测报告
├─ scripts/
│  ├─ selftest.sh                      端到端自测（32 项断言，云主机 Linux 可跑）
│  ├─ selftest-sounds.sh               Sounds 移植端到端自测（原生测试 + 17 槽位基线 + 打包 + 校验）
│  └─ verify_moded.py                  独立 Python 校验器（不复用 Rust 代码，重新解析 PE 验证产物）
└─ baseline/
   ├─ windows-build.md                 8 GB Windows 机器构建 Horizon 基线完整指南（含内存设置、注入示例）
   └─ build-baseline.ps1               构建/归档/校验基线的 PowerShell 脚本
```

---

## 3. 快速开始

### 3.1 云主机 / Linux：跑端到端自测（无需 Windows / Horizon 源码）

前置：Rust stable（云主机实测 1.100.0）、`rustup target add x86_64-pc-windows-msvc`、python3（可选，用于独立校验）、objdump（可选，用于反汇编断言）。

```bash
cd relink-h
./scripts/selftest.sh
```

脚本流程：编 `relink-h` + `relink-site`（no_std rlib）→ `rustc --emit=obj` 编合成基线 → `rust-lld -flavor link` 链出带 `.pdata/.reloc/DYNAMIC_BASE` 的 PE32+ → `sites`/`inspect`/`doctor` → 编译 `mod-hello` → `build` 生成 `hello.hpatch` 并 `apply` 出 `baseline-hello.exe` → `verify` + `verify_moded.py` + `objdump` 检查调用目标 → 两模组（`extra` 依赖 `hello`，故意反序传入）→ 跨模组调用修正为 `call 0x140006000`、异常表/重定位表合并校验、`--keep-aslr` 校验 → `new-mod` → 13 个负例（错误基线、已改过的 exe、槽位字节被改、未知 site；同 site 双订阅会生成 ABI v2 分发表；其余覆盖缺依赖、版本不匹配、环、冲突、导出未定义、未解析外部符号、重复导出、清单缺 export）。

### 3.2 Windows：构建真实 Horizon 基线并跑第一个模组

见 **[baseline/windows-build.md](baseline/windows-build.md)**。摘要：

```powershell
# 1) 注入 relink-site（源码改动，见文档第 3 节）
# 2) 构建基线（页面文件 16–32 GB、SSD、8GB 内存）
powershell -ExecutionPolicy Bypass -File baseline\build-baseline.ps1 -HorizonDir D:\src\horizon -OutDir D:\relink-dist
# 3) 构建模组 + 生成 moded exe
.\target\release\relink-h.exe build --baseline D:\relink-dist\horizon-baseline.exe --map D:\relink-dist\horizon-baseline.map --mod templates\mod-hello --out D:\relink-dist\hello.hpatch --apply-out D:\relink-dist\horizon-moded.exe --verify
# 4) 把 horizon-moded.exe 放到原版 exe 旁边运行
```

---

## 4. CLI 参考

| 命令 | 作用 |
|---|---|
| `relink-h doctor [--baseline <exe>] [--map <file>] [--rustc <path>]` | 环境体检：rustc 版本、Windows target 是否安装；基线的 PE 信息/节/目录/槽位数量；符号表能否解析 |
| `relink-h inspect <exe \| patch.hpatch>` | 自动识别：exe 显示 PE 头、节表、数据目录、槽位清单；`.hpatch` 显示摘要并做格式校验 |
| `relink-h sites <baseline.exe>` | 只列槽位：site id、slot RVA、当前 target/default RVA、是否已改指 |
| `relink-h resolve --mod <dir>... [--baseline <exe>] [--lock <relink.lock>]` | 只做依赖/版本/冲突/顺序求解，打印加载顺序；可写 `relink.lock` |
| `relink-h new-mod <id> [--dir <parent>] [--template <dir>]` | 从 `templates/mod-hello` 生成新模组目录并改写 id/name |
| `relink-h build --baseline <exe> --mod <dir>... --out <patch.hpatch> [--map <file>] [--apply-out <moded.exe>] [--keep-aslr] [--verify] [--rustc <path>] [--target <triple>] [--edition 2024] [--obj-dir <dir>]` | 一站式：求解顺序 → 逐个 `rustc --emit=obj` → pack → 写 `.hpatch` →（可选）立即 apply + verify。obj 默认放 `<mod>/.relink/obj/<id>.obj` |
| `relink-h apply --patch <patch.hpatch> --baseline <exe> --out <moded.exe> [--keep-aslr] [--launch] [--verify]` | 校验并应用补丁生成 moded exe；`--launch` 运行它（在 Windows 上即启动游戏） |
| `relink-h merge --baseline <exe> --patch <a.hpatch> --patch <b.hpatch> --out <bundle.hpatch> [--apply-out <moded.exe>] [--verify]` | 合并多个新版 linkable 补丁；启动器在 `mods/` 发现多个补丁时执行同一套对象级重链接 |

退出码：0 成功，1 失败（错误信息以 `error:` 开头写到 stderr）。`--map` 可给 MSVC `link.exe /MAP`、`lld-link /MAP` 的文本 map，或 JSON（`{"name": rva}` / `{"symbols": {...}}` / `[{"name": ..., "rva": ...}]`）。

---

## 5. 模组清单 `relink.mod.toml`

```toml
id = "extra"                   # 必填，ASCII 字母/数字/_/-；最多 32 字符
name = "Extra Mod"             # 可选（显示名）
version = "0.2.0"              # 必填，x.y.z（可带 -pre 后缀，比较时忽略）
description = "..."            # 可选
side = "both"                  # 可选：client / server / both
api = "0.2"                    # 可选：对应官方 horizon-mod.toml 的 api 版本（仅记录）

[[require]]                    # 依赖：必须存在且满足版本；被依赖者先加载
id = "hello"
version = "^0.1"               # 可选，默认 *
optional = false               # 可选，默认 false；true 时缺失不报错也不加边

[[conflict]]                   # 冲突：若对方存在且满足版本 → 求解失败
id = "baz"
version = "<2.0.0"             # 可选

[[export]]                     # 本模组向其他模组公开的符号（必须是对象文件里的外部符号）
symbol = "extra_on_tick"
signature = "extern \"C\" fn() -> u32"   # 可选，仅文档用途

[[hook]]                       # 订阅基线槽位
site = "client.tick.post"      # 基线里 define_site! 声明的 site id（ASCII ≤ 31 字节）
symbol = "extra_on_tick"       # 必须是本模组 [[export]] 里的符号
priority = 0                   # 可选，同槽位多订阅时越小越先执行
dispatch = "all"               # 可选：all（默认）或 first_handled（非零短路，否则回退默认）
before = []                    # 可选，钩子级排序暂未启用；当前用 priority/模组依赖顺序
after = []                     # 可选，同上

[order]                        # 显式加载顺序约束（引用的模组必须存在）
before = ["foo"]
after = ["hello"]
```

回退：目录里没有 `relink.mod.toml` 但有官方 `horizon-mod.toml` 时，`resolve` 能识别它（标 `official_only`），但 `build` 会明确报错——官方清单模组没有 relink 钩子/导出，应交给官方 mod host，或给它补一份 `relink.mod.toml`。

### 5.1 加载顺序规则

- 边方向 = "先加载 → 后加载"：`A require B` ⇒ `B → A`；`A.order.after += B` ⇒ `B → A`；`A.order.before += B` ⇒ `A → B`。
- 拓扑排序，同层按 id 字典序（确定性）；`order.after/before` 指向未加载模组 → 报错。
- 有环 → 报错并打印环路径（`load-order cycle: a -> b -> a`）。**v0 不支持模组间环形互调**：两个模组要互相调函数，请把公共部分抽成第三个模组（双方都 require 它），或后续用计划 3.6 的服务/事件解耦。

### 5.2 跨模组引用（import / 调用）

- `extra` 在 Rust 源码里写 `unsafe extern "C" { fn hello_on_tick() -> u32; }` 直接调；`extra` 的清单 `[[require]] hello`，`hello` 的清单 `[[export]] symbol = "hello_on_tick"`。
- pack 时未定义外部符号的解析顺序：**已加载模组的声明导出** → **基线符号表** → 报错（给出模组、节、偏移、符号名）。
- 跨模组调用就是一条普通的 REL32 `call`，由打包器修正到目标模组函数在 `.relink` 节里的 RVA——没有运行时查表，没有额外开销。
- 约束：跨模组 ABI 只用 `extern "C"` + 按值传整数/指针/`#[repr(C)]` 结构体；不要跨边界传 Rust `&mut T`/`String`/泛型/trait 对象（两个模组各自独立单态化，没有共享的泛型实例）。需要共享复杂类型就约定 `#[repr(C)]` 布局并把指针传过去。
- 同一符号被两个模组 [[export]] → 报错；COMDAT 语义：`NO_DUPLICATES` 的符号重复定义 → 报错；`ANY/SAME_SIZE/EXACT_MATCH/LARGEST` 且大小一致 → 去重共享一份；`ASSOCIATIVE`（如 `.xdata`/`.pdata`）不参与去重。

---

## 6. 槽位与 Hook 约定

### 6.1 `RelinkSlot` 72 字节布局（补丁格式的一部分，编译期断言）

| 偏移 | 大小 | 字段 | 说明 |
|---|---|---|---|
| 0 | 8 | `magic` | `RLHSLOT1` |
| 8 | 32 | `site_id` | ASCII，NUL 填充，≤ 31 字节；字符限定可打印且不含 `"` `\` |
| 40 | 4 | `kind` | 1 = 调用槽（`target` 是 `extern "C"` 函数指针） |
| 44 | 4 | `abi_version` | 1 或 2；多订阅表需要 2 |
| 48 | 8 | `target` | 当前目标函数指针；多订阅时指向第一个处理器，完整表由 `flags` 给出 |
| 56 | 8 | `default_target` | 原始实现指针，永不改 |
| 64 | 8 | `flags` | 单订阅为 0；ABI v2 多订阅时存分发表绝对 VA |

`relink-h sites` 扫描全文找魔数并校验 `kind/abi/site_id/零填充`，同一个 site id 出现两次报错；无效魔数命中（比如代码里的字符串常量）计入 `rejected` 忽略。

### 6.2 基线侧用法

```rust
fn default_tick() -> u32 { 7 }
relink_site::define_site! {
    /// client tick 之前调用；契约 extern "C" fn() -> u32
    pub static CLIENT_TICK_PRE = "client.tick.pre", default_tick;
}
// 调用点（安全包装，基线可保持 #![forbid(unsafe_code)]）
let v: u32 = CLIENT_TICK_PRE.call0();
```

`relink-site` 用 `AtomicPtr<()>` 存指针（`static` 初始化不能把函数指针转整数，裸指针又不是 `Sync`）。无 mod 时 `target == default_target`；单订阅补丁把 `target` 改成模组函数 RVA。

多订阅时，打包器在 `.relink` 节生成 `GRAFTSUB` 表（策略、参数数、处理器 RVA、默认函数 RVA），把表 VA 写入 `flags`，并为该字段追加 DIR64 重定位。基线调用点使用对应元数的方法：

```rust
CLIENT_TICK_POST.call0::<()>();                 // all：依次通知
BLOCK_HIT.call_first_u32_4(a, b, c, d);        // first_handled：非零短路，全零回退默认
```

`call0..call8` 用泛型保留整数/指针/浮点参数的 Windows x64 寄存器类别；复杂结构仍按 `#[repr(C)]` 指针传递。旧基线 ABI v1 只能单订阅，多订阅打包会明确要求重编基线。

### 6.3 模组侧用法

```rust
#![no_std]
unsafe extern "C" { fn relink_site_log(ptr: *const u8, len: usize); }

#[unsafe(no_mangle)]
pub extern "C" fn hello_on_tick() -> u32 { /* ... */ 42 }
```

- 用 `relink-h build` 编译时默认参数：`--edition 2024 --crate-type lib --target x86_64-pc-windows-msvc -O -C panic=abort -C debuginfo=0 -C opt-level=2 --emit=obj`，crate 名 `relink_mod_<id>`。
- 模板是 `no_std`（不链 std，因为基线没有可用的 Rust std 运行时符号）；需要 `core` 的原子类型等没问题。用 std 的功能（分配、格式化等）会在 pack 阶段报"未解析符号"。
- 若要调用 Horizon 自己的函数：先确保它在基线 map 里，用 `#[link_name = "<map 里的准确符号名>"]` 声明，并自行保证签名/ABI 与之一致。

---

## 7. `.hpatch` 补丁包格式（`format: 1`）

JSON，自包含：

```jsonc
{
  "format": 1,
  "generator": "relink-h 0.1.0",
  "created_unix": 1797...,
  "baseline": { "sha256": "<64 hex>", "size": 107256320, "image_base": 5368709120 },
  "mods": [                        // 按加载顺序
    { "id": "hello", "version": "0.1.0", "order_index": 0, "obj_sha256": "...",
      "hooks":   [ { "site": "client.tick.pre", "symbol": "hello_on_tick", "fn_rva": 24576 } ],
      "exports": [ { "symbol": "hello_on_tick", "rva": 24576 } ] }
  ],
  "new_section": {
    "name": ".relink", "planned_rva": 24576, "virtual_size": 340,
    "characteristics": 3758096480,  // 0xE0000060 = CODE|INITIALIZED_DATA|EXECUTE|READ|WRITE
    "bytes_hex": "…"                // 完整新节内容：模组各节 + 合并后的异常表 + 合并后的基址重定位表
  },
  "patches": [
    { "kind": "slot", "site": "client.tick.pre", "mod_id": "hello", "symbol": "hello_on_tick",
      "field_rva": 12336,           // = slot_rva + 48
      "expected_old_hex": "0010004001000000",   // 应用前必须是这 8 字节
      "new_target_rva": 24576 }     // 写入 image_base + 此值
  ],
  "directories": [                  // 需要改指的数据目录（3=Exception，5=BaseReloc）
    { "index": 3, "name": "exception", "rva": 24852, "size": 36 },
    { "index": 5, "name": "basereloc", "rva": 24888, "size": 28 }
  ],
  "notes": [ "…" ]
}
```

新节布局：`+0` 起按各自 COFF 对齐放模组节（`.text`/`.rdata`/`.xdata`/`.pdata` 副本/`.bss` 置零）→ 对齐 4 放**合并后的 `RUNTIME_FUNCTION` 表**（原基线条目 + 新条目，按 BeginAddress 升序）→ 对齐 4 放**合并后的基址重定位表**（原 `.reloc` 块原样保留 + 新页块 DIR64 条目）。因为新节 RVA 大于所有原节，新页块天然排在最后。

### `apply` 的安全检查（任何一步失败都不写文件）

1. 补丁包格式自校验（format、新节范围、目录落在新节内、site 不重复、expected_old 为 8 字节）。
2. 基线 SHA-256、文件大小、image base 完全一致；新节名 `.relink` 不能已存在（拒绝二次打补丁）。
3. 每个槽位：`field_rva` 可映射；`RLHSLOT1` 在 `field_rva-48`；site id 一致；当前 8 字节 == `expected_old`。
4. 追加新节（重算 SizeOfImage，检查节头空间、节数上限、对齐）；改写槽位为 `image_base + new_target_rva`。
5. 重定向数据目录；默认清 `DYNAMIC_BASE|HIGH_ENTROPY_VA` 与 LoadConfig 的 GuardFlags（CF 相关位）；`--keep-aslr` 则保留（此时新节内的绝对指针靠合并进 `.reloc` 的 DIR64 条目重定位，基线槽位字段沿用基线原有的重定位条目）。
6. 重算 PE 校验和；写入输出文件。

`--keep-aslr` 的额外风险：若基线是 MSVC `/guard:cf` 强制校验的，新节里的模组函数不在原始 guard 表中，可能被加载器拒绝——默认模式会清 GuardFlags，遇到启动被拒先去掉 `--keep-aslr`。

---

## 8. v0 已实现 / 未实现（如实清单）

**已实现并已验证（云主机，32 项断言全过）**

- COFF AMD64 解析（长符号名、aux 记录、重定位符号索引映射、COMDAT 选择类型/key 解析）。
- PE32+ 解析/编辑（追加节、SizeOfImage、数据目录、校验和、清 ASLR/CFG）。
- 槽位扫描、`expected_old` 校验、SHA-256 基线绑定、二次打补丁拒绝。
- 符号解析：对象内（含 section 符号、绝对符号、addend）、跨模组声明导出、基线 map/JSON 符号表。
- 重定位：`REL32`/`REL32_1..5`、`ADDR64`（同时登记 DIR64）、`ADDR32NB`、`ABSOLUTE`、`ADDR32`（明确报错不支持）。
- 合并异常表（原+新排序）、合并基址重定位表（原块保留+新块）、多 COMDAT 处理。
- 多模组：`[[require]]`（含 semver 约束 `^ >= > <= < = *`、optional）、`[[conflict]]`、`[order] before/after`、拓扑排序、环报错、`relink.lock`、跨模组直接调用、导出唯一性检查。
- CLI 全套子命令、`new-mod` 脚手架、模板 `mod-hello` / `mod-extra` / `synthetic-baseline`。
- 验证：25 个 Rust 单元测试 + `selftest.sh` 32 项 + 独立 `verify_moded.py` + `objdump` 反汇编目标核对。

**未实现 / 留待后续（不要当成已有能力）**

- **同 site 多订阅分发器**（优先级 / before / after / Flow::Continue/Cancel、`relink-dispatch.json`）：v0 遇到一个 site 被 ≥2 个模组订阅会明确报错；清单里的 `priority/before/after` 字段已能解析但尚未生效。
- **未在真实 Windows 上运行过 moded exe**：云主机无 Wine/Windows，无法执行 PE；执行层验证（真实启动、日志输出、tick 调用、异常展开穿越模组帧）需在 8 GB Windows 机器上完成。`relink_site_log` 在无控制台的 windows 子系统里默认不可见（见 windows-build.md 3.1）。
- **未对真实 Horizon 源码注入过槽位**：注入示例和构建脚本已就绪，实际 tick 调用点位置与借用上下文需本机定位（windows-build.md 3.3）。
- **panic / 展开穿越模组帧**：模组以 `panic=abort` 编译，`.xdata/.pdata` 已复制并重定位、异常表结构校验通过；但没有做"基线 panic 穿过模组帧"的实机压力测试。
- **Windows 下 `.pdb` 离线符号索引**：目前直接消费 `/MAP` 文本（MSVC 与 lld-link 均可）；PDB 由脚本归档备用，尚未写 PDB 解析器。
- **模组编译范围**：每个模组是单个 `src/lib.rs` 的 no_std 编译单元（无外部 crate 依赖、无 build.rs、无多文件 `mod` 语法支持）；不支持链接 Horizon 的 Rust rlib（ABI 不稳定）。
- **官方 `horizon-mod.toml` 模组**：只做识别与报错提示，不能织入；方案 M（dll 装配式加载官方动态库模组）未实现。
- **PE 只支持 AMD64 PE32+**；不支持 `bigobj` COFF、ARM64、32 位。
- **ASLR 默认关闭**（清 DYNAMIC_BASE 固定基址）；`--keep-aslr` 已实现并做了结构校验，但未在真实 Windows 加载器上验证 CFG/ASLR 组合。
- **安全/分发**：补丁包无数字签名；`.hpatch` 以明文 JSON 内嵌机器码（hex，约 2 倍体积）。本机自用为主，不对外分发 Horizon 产物。

---

## 9. 自测覆盖与最近一次结果

`./scripts/selftest.sh` 在云主机（Linux x86_64，2 vCPU/3 GB，rustc 1.100.0，无 wine）最近一次结果：**32 项 PASS，0 FAIL**。关键证据：

- 合成基线：3584 字节 PE32+，5 节（`.text/.rdata/.data/.pdata/.reloc`），`DYNAMIC_BASE=true`，扫到 2 个槽位（`slot_rva=0x3000`、`0x3048`）。
- `mod-hello`：`.relink` 在 RVA `0x6000`（144 字节）；`objdump` 显示模组代码 `call 0x1400010f0`（基线 `relink_site_log`，地址取自 baseline.map）、`lock xadd` 命中 `.relink` 内的计数变量、`lea` 命中 `.relink` 内的消息字节；槽位 target 改为 `0x140006000`。
- `mod-extra + mod-hello`（反序传入）：求解为 `hello → extra`；`multi.hpatch` 340 字节新节，2 个 hook，2 个目录更新（Exception 36 字节=3 条、BaseReloc 28 字节=原 16 + 新 12）；`objdump` 显示 extra 的代码 `call 0x140006000`（hello 的 `hello_on_tick`）；静态胖指针表触发 2 条 DIR64。
- `--keep-aslr`：DYNAMIC_BASE 保留，独立校验器确认两个槽位字段都被 DIR64 条目覆盖。
- 13 个负例全部被拒绝且错误信息定位明确（含"同 site 双订阅"显式报错而不是悄悄只挂一个）。
- 独立校验器 `scripts/verify_moded.py`：解析出 3 条异常表项（2 条在新节）、6 条 DIR64 重定位、页面升序、校验和一致。

---

## 10. 已知环境备注

- 云主机：`PATH="$HOME/.cargo/bin:$PATH"`；`rust-lld` 在 `$(rustc --print sysroot)/lib/rustlib/<host>/bin/rust-lld`。
- `rustc` 编译 Windows 目标只需要 `rustup target add x86_64-pc-windows-msvc`（只用于生成 COFF，不需要 MSVC 链接器）；链接 PE 用 `rust-lld -flavor link`。
- 修改 `relink-site` 的槽位布局会破坏补丁格式兼容性（72 字节断言会先在编译期拦住）；改布局请同时升 `SLOT_ABI_VERSION` 与 `HPATCH_FORMAT`。
- 计划文档：`../Relink-H Horizon 深层模组加载器 可行性与实施计划 v3.md`（第八节为本次落地状态）。

---

## 11. Sounds 2.6.0 的 Relink-H 移植（v1 追加）

**位置**：`templates/mod-sounds`（真实移植，no_std、C ABI、17 个 hook）；`templates/synthetic-sounds-baseline`（自测用 17 槽位基线）；`baseline/relink-bridge`（Horizon 侧桥接内置 mod）；`docs/relink-sounds-abi.md`（ABI 表）；`scripts/selftest-sounds.sh`（云主机端到端自测）。

**做了什么**：把官方 native 版 Sounds（`horizon-mod.toml` + `horizon-mod-api` SDK，钉在 `0a875da`）转译为 Relink-H 模组：

- `src/data.rs`（57 方块组 / 49 物品 / 14 界面 / 270 事件，原样搬入）；`config.rs`（11 设置 + 原子缓存）；`audio.rs`；`ui.rs`；`chat.rs`；`blocks.rs`；`ffi.rs`（`relink_sounds_*` 主机函数 + `SoundDefOut`）；`util.rs`（字节级字符串，避免 `memcmp`/panic 路径）；`mock_host.rs` + `tests.rs`（Linux 原生测试）。
- 官方 `Hooks`/`BlockPart` 的 trait object 调用改为：基线里编译一个内置 mod `relink-bridge`（按最新 commit `aa3b280` 的 `horizon-mod-api` 写，对齐 `horizon-mod-vocab` 源码），它持有官方签名，把事件拍平成 C 参数调用 17 个 Relink 槽位，并导出 15 个 `relink_sounds_*` 主机函数。
- 需要特别注意的移植细节：单对象 no_std 编译没有 core rlib/CRT → 不用 `from_utf8`/`str ==`/动态下标（改用 `from_utf8_unchecked`、`util` 字节循环、`get_unchecked`），否则 pack 阶段会报 `core::str::from_utf8` / `panic_bounds_check` / `memcpy` 未解析。
- 资源（270 个 ogg、lang）不在 Relink 包里，仍用 `sounds.hnmod` 的 `assets/sounds`（作为资源包安装）。
- 已知差异与完整 ABI 见 `docs/relink-sounds-abi.md`。

**云主机验证**（`./scripts/selftest-sounds.sh`）：

- `rustc --edition 2024 --test templates/mod-sounds/src/lib.rs`：**11 项测试全过**（4 项数据完整性 + 7 项模拟桥行为：注册 11 设置/挂接组、注册表过滤、开关/关闭/滚动/打字/点击/创造模式/拖拽、快捷栏/挥剑冷却/拉弓、聊天@提及/冷却/overlay、方块 sound_type + 标签查找 + hit 音取消）。
- `synthetic-sounds-baseline`：17 槽位 + 15 主机函数 + CRT 桩，PE32+ 4608 字节；
- `relink-h build --mod templates/mod-sounds`：`rustc --target x86_64-pc-windows-msvc --emit=obj` 编出 243 KB COFF → `.relink` **63,472 字节**，17 个槽位补丁，`apply` 出 68,608 字节 moded exe，`verify_moded.py` 通过（17/17 槽位改指、异常表 20 项、重定位 1500 条/1493 DIR64、校验和 OK）。

**未在云主机验证的**：`relink-bridge` 无法在 3 GB 云主机上随完整 Horizon workspace 编译；已按 `aa3b280` 的 mod API 源码逐项核对签名（`Hooks` 15 个方法、`BlockPart::{sound_type, play_hit_sound}`、`Registrar::{register_setting, block_key, block_part, block_part_tag}`、`ClientHost` 11 个方法、`LivingRef::hand_item`、`SettingSpec`；`sound_type_v2` 为新增回调，旧 `sound_type` 仍在）。接入步骤见 `baseline/windows-build.md` §3.4 与 `baseline/relink-bridge/README.md`。

---

## 12. Graft 接口层（Fabric 形状 API，ABI v2 / Fabric API 0.170.0 全模块覆盖）

**定位**：`graft-abi`（稳定 C ABI）+ `graft-api`（库名 `graft`，Fabric 语义封装）。目标不是做 Java/Fabric 二进制兼容，而是让 Java 转译建议器与 Rust 模组共享同一套 Fabric 形状的接口映射。完整设计见 `docs/graft-api-fabric-design.md`，机器可读映射表见 `docs/graft-fabric-api-map.yaml`，Fabric 模块清单见 `docs/fabric-api-inventory.yaml`。

**基线（2026-12-24）**

- Fabric API `0.170.0` / Minecraft `26.3`，26.3 分支 commit `d70742fc2078992e3848a3a4263267896c09a4a0`。
- `docs/fabric-api-inventory.yaml`：49 个模块（含 deprecated `fabric-resource-loader-v0`）、431 个 API Java 文件、620 个公开 API 类型。
- ABI v2 追加模拟类 `HostOp`：`EntitySpawn=121` 至 `WorldBorderGet=127`，以及实体标签/查询 `128–131`、二进制附件 `132–133`；旧编号不变。
- `docs/graft-fabric-api-map.yaml`：134 条映射（49 个模块全部有映射；adapted=96 / direct=5 / partial=27 / manual=6），并通过 `runtime_overrides` 区分 `facade`、`mock`、`bridged`、`method_level`；缺口清单见 `docs/graft-api-gap.md`。
- ABI v2：保留旧 25 个 `graft_*` 符号，新增唯一通用分发器 `graft_host_call`；34 个连续运行期 `HostOp`（100–133）加 `RegisterEntry=200`、60 种 `RegistryKind`、60 种事件类型。

**目录与文件**

- `crates/graft-abi`：`#[repr(C)]` 句柄、`Ident`、扩展事件、`HostCall`/`HostOp`/`RegistryEntry` 与全部请求/响应载荷；布局带编译期断言，`GRAFT_ABI_VERSION = 2`。
- `crates/graft-api`（lib `graft`）：
  - `fabric_core.rs`：`api_base`、`lifecycle`、`entity_events`、`interaction`、`message`、`command`、`networking`（含 `PayloadTypeRegistry` 与 global receiver）、`game_rule`、`permission`、`data_attachment`、`mod_protocol`、`registry_sync`、`resource_loader`、`resource_condition`、`crash_report`、`debug_api`、`serialization`、`menu`。
  - `fabric_content.rs`：`block`、`block_getter`、`biome`、`dimensions`、`object_builder`、`content_registries`、`tag`、`convention_tags`、`creative_tab`、`item`、`lookup`、`loot`、`recipe`、`particles`、`advancement`、`data_generation`、`gametest`、`client_gametest`、`transfer`。
  - `fabric_client.rs`：`key_mapping`、`screen`、`rendering`（HUD/实体/方块实体/颜色/世界/精灵）、`renderer`、`rendering_fluids`、`model_loading`、`sound`、`shader`。
  - 旧 Phase A 模块（`player`/`entity`/`world`/`event`/`input`/`chat`/`debug`/`settings`/`registry`/`gui`/`render`/`audio`）保持兼容；其中 `entity`/`world` 新增 camelCase 模拟接口：`WorldExt::spawnEntity/getWorldBorder/getBlockState/queryEntities`、`EntityExt::motion/getPosition/getDeltaMovement/setDeltaMovement/addDeltaMovement/getRotation/setRotation/teleportTo/moveTo/discard/isAlive/isOnGround/isInWater/getType/getHalfWidth/getHealth/damage/addTag/removeTag/hasTag`，配套 `world::WorldBorder::{getBounds,contains,distanceTo,clamp}`、`world::EntityQuery` 与 `BlockStateExt`。
  - `data_attachment` 除 `i64` 标量外提供最多 512 字节的 `getBlob/setBlob` 及实体/世界便捷方法，用于基因数组和压缩探索地图；尚不是完整 Codec/NBT/SavedData。
- `crates/graft-mock-host`：no_std mock 宿主，实现旧 25 个 `graft_*` + `graft_host_call`（固定容量注册表/标量与 blob 附件/实体标签与空间查询/规则/权限/网络 mock），供单测与合成基线链接。
- `templates/graft-demo`：同时调用旧 API 与 ABI v2 `graft_host_call`（网络通道、游戏规则、数据附件、标签）。
- `templates/synthetic-graft-baseline`：带两个槽位与 mock 主机的合成 PE32+ 基线，仅用于自测。
- `scripts/fabric_inventory.py`：从 Fabric 源码生成模块/API 类型清单。
- `scripts/check_graft_map.py`：校验 ABI v2、Fabric API 0.170.0、全部 49 个模块映射与能力清单。
- `scripts/graft-selftest.sh`：Graft API 端到端自测（Linux 云主机可跑）。

**构建带 API 的模组**

```bash
cargo build --release -p graft-abi -p graft-api --target x86_64-pc-windows-msvc
relink-h build --baseline <baseline.exe> --map <baseline.map> \
  --mod <graft-mod-dir> --api-lib-dir target/x86_64-pc-windows-msvc/release \
  --out <mod.hpatch> --apply-out <moded.exe> --verify
```

`--api-lib-dir` 目录需包含 `libgraft.rlib` 与 `libgraft_abi.rlib`；`relink-h` 会把 `--extern graft=...`、`--extern graft_abi=...` 和对应依赖搜索路径传给 `rustc`。模板模组只引用 `graft::*`，宿主函数符号由基线 `.map` 解析。

**云主机已验证（`./scripts/graft-selftest.sh`）**

- `cargo test --workspace`：44 项测试全部通过，其中 `graft-api` 15 项（覆盖 49 模块存在性、网络、命令、标签、游戏规则、权限、标量/blob 附件、实体查询、菜单、进度、配方、粒子、渲染/模型注册、Transfer、序列化等）。
- `check_graft_map.py` 报告 134 条目、49 个模块全部映射（adapted 96 / direct 5 / partial 27 / manual 6），`fabric_api=0.170.0`，`abi=2`。
- `graft-abi`、`graft-api`、`graft-mock-host` 以 `no_std` 编成 `x86_64-pc-windows-msvc` rlib。
- 合成 Graft 基线链接 mock host 的 26 个主机函数（含 `graft_host_call`）；`graft-demo` 通过 `--api-lib-dir` 编译成 COFF，打包 `.hpatch`、应用、`verify` 与独立 Python 校验通过。
- `objdump` 确认 `.relink` 中模组代码调用 `graft_debug_overlay_line`、`graft_chat_send`、`graft_current_player`、`graft_key_register`、`graft_player_info`、`graft_host_call` 的基线地址。

**尚未完成（不要当成已有能力）**

- Horizon 真实 bridge 尚未导出 `graft_*` 或 `graft_host_call`；当前只有 mock host，真实游戏内玩家/世界/方块/实体/网络/聊天/调试/按键/注册表能力需在 Windows 基线工程逐项接入并验证。
- 49 个模块都有可编译 facade，但不等同于 Fabric 每个 Java 重载/内部字段 1:1 支持：自定义渲染管线、Mixin、Access Widener、数据生成执行器、GameTest 运行器仍是 `partial`/`manual`（`fabric-renderer-indigo`、`fabric-transitive-access-wideners-v1` 为 `manual`）。
- `runtime_overrides: mock` 只代表云端 API 编组和 mock host 测试通过；`HostOp 121–133` 尚未接入 Windows 真实 Horizon `relink-bridge`，实机能力以 bridge 和基线验证为准。
- 事件订阅仍为单回调 ABI 与 mock 单订阅者；Horizon 侧多订阅分发器/优先级执行仍需实现。
- `translate_suggestions.exe`、JetBrains 插件与 Gradle 式工作流尚未实现；`docs/fabric-api-inventory.yaml` + 120 条映射已为其准备机器可读输入。

---

## 许可证

Graft / Relink-H 采用 **[GNU Lesser General Public License v3.0 or later](LICENSE)（LGPL-3.0-or-later）**，与 Horizon 官方许可保持一致。完整条款见仓库根目录的 `LICENSE`，随附的 GPL-3.0 文本见 `LICENSES/GPL-3.0.txt`。

- `extras/horizon/` 下源自或改编自 Horizon 的桥接、启动界面覆盖层等代码，同样按 LGPL-3.0-or-later 分发；Horizon 项目的版权归 Horizon Team 及其贡献者所有。
- 第三方依赖保留各自的许可证；Horizon 基线 exe 与 Minecraft 游戏资源属于各自权利人，不在本仓库许可证的授权范围内。
