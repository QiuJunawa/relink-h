# Graft 维基百科

> 面向对象：第一次接触 Graft 的模组开发者、从 Java/Fabric 迁移过来的开发者，以及需要让 AI 帮忙写 Graft 模组的人。
>
> 项目仓库：`QiuJunawa/relink-h`（目录/仓库名暂仍使用 `relink-h`，加载器名称按 **Graft** 称呼）
>
> 当前基线：Horizon（Minecraft Java 26.3 的 Rust 重写版）；Graft API 对齐 Fabric API `0.170.0`（Minecraft `26.3`）；ABI 版本 `2`。
>
> 重要状态说明：本文区分 **“当前已实装”** 和 **“路线 B/计划 API”**。没有标“规划”的接口都是当前仓库 `crates/graft-api` / `crates/graft-abi` 已存在的；标“规划”的内容是已经记录的设计方向，不应假装现在可以编译。

---

## 目录

1. [Graft 是什么](#1-graft-是什么)
2. [为什么选择 Graft，和 Java/Fabric 比怎么样](#2-为什么选择-graft和-javafabric-比怎么样)
3. [核心概念：基线、槽位、补丁、模组](#3-核心概念基线与槽位)
4. [从零开始：第一次构建 Graft 模组工作区](#4-从零开始第一次构建-graft-模组工作区)
5. [让 AI 辅助你写 Graft 模组](#5-让-ai-辅助你写-graft-模组)
6. [代码怎么写：Rust 和 Graft 模组骨架](#6-代码怎么写rust-和-graft-模组骨架)
7. [Graft API 怎么用（当前实装）](#7-graft-api-怎么用当前实装)
8. [注入怎么写：现有 Hook 和路线 B Mixin](#8-注入怎么写现有-hook-和路线-b-mixin)
9. [具体例子：从 Hello 到 AI 鱼边界处理](#9-具体例子从-hello-到-ai-鱼边界处理)
10. [基线、增量编译与 Commit 升级](#10-基线增量编译与-commit-升级)
11. [Fabric → Graft 迁移方式](#11-fabric--graft-迁移方式)
12. [常见问题与排错](#12-常见问题与排错)
13. [发布你的模组：怎么让别人加载](#13-发布你的模组怎么让别人加载)

---

## 1. Graft 是什么

Graft 是面向 Horizon 的**深层模组加载器**。它不只是在游戏启动后注册几个回调，而是把 Rust 模组编译成机器码，织入一份自建的 Horizon 基线可执行文件里：

```text
Horizon 源码（固定 commit）
   │  构建期注入 Graft/Relink site（槽位）
   ▼
horizon-baseline.exe + horizon-baseline.map + horizon-baseline.pdb
   │
   │  模组：relink.mod.toml + src/lib.rs
   ▼
relink-h build
   ├─ 用 rustc 编译模组为 COFF 目标文件（x86_64-pc-windows-msvc）
   ├─ 解析模组依赖、冲突、加载顺序
   ├─ 把机器码排进新节 .relink
   └─ 生成 .hpatch（含基线 SHA-256、槽位补丁、PE 目录更新）
   ▼
relink-h apply
   └─ 生成 horizon-moded.exe（原版 exe 不动）
   ▼
运行 horizon-moded.exe：基线经过槽位直接 call 进模组函数
```

三条主线：

1. **Loader 层**：`relink-h` CLI、基线槽位、`.hpatch`、PE/COFF 解析、重定位、异常表与加载顺序。
2. **API 层**：`graft-abi`（稳定 C ABI）和 `graft-api`（库名 `graft`，Fabric 形状的 Rust 封装）。
3. **注入层**：现有的是基线预先声明的槽位/Hook；**路线 B** 计划在构建期扫描 Horizon 源码并自动插桩，不再要求官方提前埋 Hook。见[第 8 节](#8-注入怎么写现有-hook-和路线-b-mixin)。

### 1.1 目前已经有什么

| 模块 | 状态 | 说明 |
|---|---|---|
| `crates/relink-h` | 已实现 | CLI、COFF/PE、补丁打包/应用/校验、依赖求解 |
| `crates/relink-site` | 已实现 | 基线侧 `RelinkSlot` 槽位 SDK（72 字节固定布局） |
| `crates/graft-abi` | 已实现 | ABI v2：旧 25 个 `graft_*` 符号 + `graft_host_call` 分发器 |
| `crates/graft-api` | 已实现 | 49 个 Fabric API 26.3 模块的 Rust facade + `graft::java` 动态 Java 值运行时 |
| `crates/graft-mock-host` | 已实现 | no_std mock 宿主，用于 Linux 自测和合成基线 |
| `templates/graft-demo` | 已实现 | 使用 Graft API 的最小 `client.tick.pre` 模组 |
| 真实 Horizon bridge | 待 Windows 验证 | Horizon 侧需要把 `graft_*` / `graft_host_call` 接到真实游戏对象 |
| 路线 B `graft-inject` | 设计完成、待实现 | 构建期源码插桩、自动匹配锚点、类型的 Hook 上下文 |
| `tools/java2rs` | 已实现（自动转译器） | Java 21 AST → `no_std` Graft Rust 骨架 + `MANUAL` 诊断 + 报告 |
| `translate_suggestions.exe` | 规划中 | 基于同一份映射表输出交互式迁移建议（java2rs 是其批处理实现） |
| JetBrains 插件 | 规划中 | 使用同一份映射表做补全和跳转 |

### 1.2 对外 API 命名约定

Graft 对外统一采用**类风格 + 驼峰命名**：

- 类型：`Entity`、`Mob`、`Level`、`WorldBorder`、`Navigation`、`Vec3` 等 PascalCase；
- 方法：`getPosition`、`getDeltaMovement`、`setDeltaMovement`、`moveSelf`、`teleportTo`、`moveTo` 等 camelCase；
- 用 `struct + impl` 模拟类，用 `trait` 模拟接口，不使用 Rust 继承；
- 对外 facade 模块可以统一 `#![allow(non_snake_case)]`；
- `graft_abi` 的 `HostOp`、`HostCall`、`graft_*` C 符号、`RelinkSlot`、代码生成符号都是内部实现，不向模组作者暴露。

> 注意：`graft-api` 早期模块仍保留 `snake_case` 兼容入口；实体运动、世界边界、方块状态、实体生成等模拟类 API 已按上面的类风格 + camelCase 实装（方法加 `#[allow(non_snake_case)]`）。第 8 节的 `graft::Mixin` 和 `Goal` 调度器仍属路线 B 规划，见对应标注。

---

## 2. 为什么选择 Graft，和 Java/Fabric 比怎么样

### 2.1 Graft 的定位

Graft 不是“把 JVM 搬进 Horizon”，而是：

- 面向 **Rust 原生模组**的加载器；
- 用**稳定 C ABI + 源码级槽位/插桩**把模组和 Horizon 基线接起来；
- 用**Fabric 形状的 Rust API** 降低迁移和理解成本；
- 用机器可读映射表支撑 `translate_suggestions.exe`、`tools/java2rs` 和 IDE 插件。

### 2.2 对比 Java/Fabric

| 维度 | Java + Fabric | Graft（Horizon） |
|---|---|---|
| 运行环境 | JVM + Fabric Loader；Minecraft Java 版 | 原生 Horizon exe；x86_64 Windows PE |
| 模组语言 | Java（也可 Kotlin 等 JVM 语言） | Rust（`no_std`、`extern "C"` 导出） |
| 注入方式 | Mixin：类加载时改 JVM 字节码 | 现有：基线槽位 Hook；路线 B：构建期源码插桩 + 静态重编译 |
| 注入粒度 | `@Inject`、`@Redirect`、`@ModifyArg`、`@Overwrite` 等 | 规划中：`Inject`、`ModifyArg`、`Accessor`、`WrapCall` 等；现有 Hook 只支持预设点 |
| API 生态 | Fabric API、Quilt、大量第三方模组 | Graft API 覆盖 Fabric API 49 个模块的 facade，但真实宿主桥接和部分能力仍是 `partial`/`manual` |
| 启动/内存 | 需要 JVM、类加载、GC、字节码转换 | 无需 JVM；直接运行原生代码；但需要自建基线 exe |
| 跨平台 | JVM 跨平台，Fabric 生态跨系统 | 目前以 Windows x86_64 MSVC 为主；Linux 只做合成基线自测 |
| 开发工具 | Gradle + Loom、IDE、热重载、成熟调试链 | `cargo` + `relink-h` CLI；工具链早期；无热重载；真实运行需要 Windows 基线 |
| 构建成本 | 改模组增量编译较快 | 首次构建基线较慢（Horizon 全量编译 + 8GB 内存页面文件）；改模组本身秒级/秒级到分钟级 |
| 兼容性 | Java 模组可直接复用；Mixin 依赖混淆映射 | 不运行 Java 字节码；Java 模组需要转译/重写；Mixin 需要重新表达为路线 B |
| 库/生态 | 大量现成库 | 目前只有 `core`/`alloc` 级别的 `no_std` 约束；复杂逻辑需自己写或移植 |
| 安全边界 | 同一 JVM 进程，Mixin 可破坏其他 mod | 同一原生进程，无沙箱；Rust 内存安全在 FFI 之外有效，跨 ABI 仍需手写 `unsafe` |
| 分发 | `.jar` 放进 `mods/` | `.hpatch` 应用到特定基线，生成 `horizon-moded.exe`；基线 SHA 必须匹配 |
| 调试 | 日志、IDE 断点、Mixin 调试 | 目前以 `relink_site_log`/F3 调试行/objdump/PDB 为主；后续可集成调试器 |

### 2.3 优点

1. **没有 JVM 开销**：模组直接成为原生代码，运行路径上没有 Java 类加载、GC 和字节码解释/分层编译。
2. **不受“官方没留 Hook”限制**：路线 B 可以在构建期对任意源码锚点插桩，不必等 Horizon 作者补 API。
3. **基线可自建**：不依赖原版 exe 的符号/PDB，也不需要对 100 MB 原版 exe 做盲 diff。
4. **ABI 稳定**：`graft-abi` 用 `#[repr(C)]` 固定布局，模组独立编译，不共享 Rust 泛型单态化。
5. **Fabric 心智模型**：标识符、注册表、事件阶段、客户端/服务端区分尽量对齐 Fabric，便于 AI 和开发者迁移。
6. **跨模组静态链接**：`extra` 可以直接 `call` `hello` 的导出函数，由打包器修正 REL32，运行时无查表开销。

### 2.4 缺点与风险

1. **早期项目**：真实 Horizon bridge 尚未在 Windows 实测；部分 Fabric 模块只是 facade，实际实现仍是 `partial`/`manual`。
2. **不是 Java 兼容层**：不能直接加载 Fabric `.jar`；Java 的继承、泛型、反射、动态代理需要重写。
3. **基线构建重**：首次构建完整 Horizon 需要数小时，8GB 内存机器要配大页面文件；改 Horizon 源码或槽位需要重建。
4. **Rust 约束**：模组是 `no_std`，跨 FFI 不能 unwind、不能随意传 `String`/trait 对象/泛型；句柄有生命周期。
5. **路线 B 还有工程难点**：宏展开、借用检查、trait impl/泛型、源码锚点漂移、同 site 多 mod 优先级链都需要解决。
6. **工具链不如 Fabric 成熟**：没有 Gradle/Loom 式一键运行、热重载、成熟 Mixin 调试器；但已有 `tools/java2rs` 批量源码转译器和 `graft::java` 运行时，可以把 Java 源码自动转成可编译的 Graft Rust 骨架并列出人工项。

---

## 3. 核心概念：基线、槽位

### 3.1 基线（Baseline）是什么

**基线**是从固定 Horizon commit 构建出来的、带 Graft/Relink 槽位的自建可执行文件，通常叫：

```text
D:\relink-dist\
├─ horizon-baseline.exe     # 基线可执行文件
├─ horizon-baseline.map     # 链接器符号表：name -> RVA
├─ horizon-baseline.pdb     # 调试符号（可选，但建议保留）
└─ symbols\
   ├─ horizon-baseline.map
   └─ horizon-baseline.pdb
```

基线不是原版 Horizon exe，也不是“破解后的 exe”。它做三件事：

1. 钉死 Horizon 源码 commit；
2. 在源码里加入槽位定义（`relink_site::define_site!`）和调用点；
3. 保留 map/PDB，让 `relink-h build` 能找到基线符号和槽位地址。

`.hpatch` 会校验基线的 SHA-256、大小、image base 和节布局；**基线变了，旧补丁全部失效**，必须用新基线重新构建模组补丁。

### 3.2 槽位（Slot）

当前基线侧使用 `relink-site` 的 72 字节固定记录：

```text
偏移  大小  字段
0     8     magic = "RLHSLOT1"
8     32    site_id（ASCII，NUL 填充，最多 31 字节）
40    4     kind（1 = call slot）
44    4     abi_version（1）
48    8     target（当前目标函数指针；补丁只改这个字段）
56    8     default_target（默认实现）
64    8     flags（保留）
```

基线代码通过 `call0` / 生成的调用点调用槽位；默认执行 `default_target`（no-op 或原始实现）。打包器扫描 `RLHSLOT1` 魔数找到槽位，把 `.relink` 节里的模组函数 RVA 写进 `target`。

### 3.3 模组（Mod）和钩子（Hook）

一个模组最少包含：

```text
my-mod/
├─ relink.mod.toml    # 清单：id/version/require/export/hook/order
└─ src/lib.rs         # Rust 源码：导出 extern "C" 函数
```

`relink.mod.toml` 示例：

```toml
id = "my_mod"
name = "My Mod"
version = "0.1.0"
description = "Graft example mod"
side = "client"

[[export]]
symbol = "my_mod_on_tick"
signature = "extern \"C\" fn() -> u32"

[[hook]]
site = "client.tick.pre"
symbol = "my_mod_on_tick"
priority = 0
```

当前阶段一个 `site` 只支持一个 `[[hook]]`（同 site 双订阅会报错）；路线 B 计划支持同 site 多 handler 优先级链。

### 3.4 什么时候必须重新构建基线？

| 改动 | 要重新构建基线吗？ | 说明 |
|---|---|---|
| 只改模组 `src/lib.rs` | **不用** | 重新 `relink-h build` 生成 `.hpatch` 即可 |
| 只改模组清单、依赖、版本 | **不用** | `relink-h build` 重新求解并打包 |
| 只改 Graft API facade 的 Rust 实现 | **一般不用** | 重新编 `libgraft.rlib` / 模组；除非改了宿主符号或 ABI |
| 新增/删除/修改槽位（`define_site!`）或调用点 | **要** | 槽位数量、布局、site id 变化会改变基线代码和 SHA |
| 修改 Horizon 源码（包括 bridge 的 `graft_*` 宿主函数） | **要** | 机器码和符号地址变了 |
| 修改 Graft ABI 的 `#[repr(C)]` 结构或函数签名 | **要** | 必须同步提升 `GRAFT_ABI_VERSION` 并更新基线/模组/映射 |
| 升级 Horizon commit | **要** | 重建基线，所有模组重新打包 |
| 改变 `build-baseline.ps1` 的 `-Profile` / `RUSTFLAGS` / features | **要** | 代码生成不同，基线和符号地址都会变 |
| 只改映射表 YAML、文档、测试脚本 | **不用** | 不影响二进制基线 |

---

## 4. 从零开始：第一次构建 Graft 模组工作区

这一节假设你是**完全新手**：没写过 Rust 模组，也没构建过 Horizon。按顺序做即可。

### 4.1 你需要准备

**硬件/系统：**

- Windows 10/11 x64（构建 Horizon 基线和跑游戏都在 Windows 上）；
- 至少 8 GB 物理内存；建议 SSD 剩余空间 ≥ 60 GB；
- 页面文件（虚拟内存）设为 **初始 16 GB / 最大 32 GB**，放在 SSD；
- 不需要额外硬件；8 GB 机器用页面文件“时间换空间”可以完成基线构建。

**软件：**

| 软件 | 用途 | 备注 |
|---|---|---|
| Rust stable（MSVC 工具链） | 编译 Horizon、模组、`relink-h` | `rustup show` 里 host 应为 `x86_64-pc-windows-msvc` |
| Visual Studio Build Tools 2022 | 提供 `link.exe`、MSVC、Windows SDK | 只装 Build Tools 即可 |
| Git | 拉取 Horizon 和仓库 | 建议用 `--filter=blob:none` 减体积 |
| Python 3 | 运行校验脚本 | 可选，用于 `verify_moded.py` / 映射检查 |
| JDK 25 | 只有 `horizon-prepare` 需要 | 只构建 `horizon-official` 时可不装 |
| 文本编辑器 / IDE | 写 Rust | VS Code + rust-analyzer 或 JetBrains Rust 均可 |

> 本文不教 Rust 语法。Rust 官方资料：
> - The Rust Programming Language（Book）：<https://doc.rust-lang.org/book/>
> - The Rust Reference：<https://doc.rust-lang.org/reference/>
> - Rust by Example：<https://doc.rust-lang.org/rust-by-example/>

### 4.2 第一次构建的总体顺序

```text
1. 放好 Graft/relink-h 仓库
2. 拉 Horizon 源码并钉 commit
3. 在 Horizon 源码里注入 relink-site（或路线 B 生成插桩）
4. 构建 horizon-baseline.exe + map + pdb
5. 构建 relink-h.exe 和 Graft API rlib
6. 用模板创建第一个模组
7. 编译模组 → .hpatch → horizon-moded.exe
8. 把 moded exe 放到原版游戏目录运行
```

### 4.3 步骤 1：获取 Graft 仓库和工具链

```powershell
# 假设你把仓库放在 D:\dev\relink-h
cd D:\dev\relink-h

# 确认 Rust 是 Windows MSVC 工具链
rustup show
rustup target add x86_64-pc-windows-msvc

# 先编译 CLI 和槽位 SDK
cargo build --release -p relink-h
cargo test --workspace
```

生成的 CLI 在：

```text
D:\dev\relink-h\target\release\relink-h.exe
```

### 4.4 步骤 2：准备 Horizon 源码

仓库默认通过 `baseline/build-baseline.ps1` 拉取和切换 Horizon。默认固定 commit 见脚本参数 `-Commit`，当前脚本里是：

```text
aa3b2806e9b0b857774d1360fae760c90649a315
```

手动方式：

```powershell
git clone --filter=blob:none https://github.com/horizon-rust/horizon.git D:\src\horizon
cd D:\src\horizon
git checkout --detach aa3b2806e9b0b857774d1360fae760c90649a315
```

### 4.5 步骤 3：给 Horizon 加 relink-site 槽位

当前 v0 流程需要手动改 `crates/horizon-official`（路线 B 的 `graft-inject` 未来会自动生成这一部分）：

1. 在 `crates\horizon-official\Cargo.toml` 加入路径依赖：

```toml
relink-site = { path = "D:/dev/relink-h/crates/relink-site" }
```

2. 在 `crates\horizon-official\src\main.rs` 声明并调用槽位：

```rust
// 默认实现：没有模组时走这里。返回类型就是该 site 的契约。
fn relink_default_tick_pre() -> u32 {
    0
}

relink_site::define_site! {
    /// 客户端 tick 前调用；契约：extern "C" fn() -> u32
    pub static CLIENT_TICK_PRE = "client.tick.pre", relink_default_tick_pre;
}

fn main() {
    horizon_game::run_main(|| {
        std::hint::black_box(&GAME_IDENTITY);
        horizon_official::register();
        // 示例调用点；真正的每 tick 调用点见 baseline/windows-build.md 第 3.3 节
        let _ = std::hint::black_box(CLIENT_TICK_PRE.call0::<u32>());
        horizon_game::main();
    });
}
```

要点：

- 槽位定义必须实际被调用，否则链接器 `/OPT:REF` 可能把它丢掉；
- `site_id` 必须是 ASCII，≤ 31 字节；
- 槽位 ABI 契约越简单越稳：优先 `extern "C" fn() -> u32`、`fn(u32) -> u32`、按值整数/指针，不要跨 ABI 传 Rust 引用、`String`、trait 对象。

### 4.6 步骤 4：构建基线

```powershell
cd D:\dev\relink-h

powershell -ExecutionPolicy Bypass -File baseline\build-baseline.ps1 `
  -HorizonDir D:\src\horizon `
  -OutDir D:\relink-dist
```

脚本会：

1. 检查 `git / cargo / rustc`，确认 MSVC 工具链；
2. 切到固定 commit；
3. 检查源码中是否有 relink-site 注入；
4. 用 `CARGO_BUILD_JOBS=1`、`--profile fast`、`/MAP`、`/DEBUG`、`/PDB` 构建 `horizon-official`；
5. 复制 exe/map/pdb 到 `D:\relink-dist`；
6. 跑 `relink-h doctor`、`relink-h sites` 确认槽位存在。

首次构建可能需要数小时；失败后直接重跑 `cargo build` 会从已编译的 crate 继续。

手动等价命令（PowerShell）：

```powershell
cd D:\src\horizon
$env:CARGO_BUILD_JOBS = "1"
$env:CARGO_INCREMENTAL = "0"
$env:RUSTFLAGS = "-C link-arg=/MAP:D:\relink-dist\horizon-baseline.map -C link-arg=/DEBUG -C link-arg=/PDB:D:\relink-dist\horizon-baseline.pdb"
cargo build --locked --profile fast -p horizon-official --bin horizon-official
```

检查基线：

```powershell
D:\dev\relink-h\target\release\relink-h.exe doctor `
  --baseline D:\relink-dist\horizon-baseline.exe `
  --map D:\relink-dist\horizon-baseline.map

D:\dev\relink-h\target\release\relink-h.exe sites D:\relink-dist\horizon-baseline.exe
```

### 4.7 步骤 5：构建 Graft API 的 Windows 库

模组使用 `graft`（包名 `graft-api`）和 `graft-abi`，要先为 Windows target 产出 rlib：

```powershell
cd D:\dev\relink-h
cargo build --release -p graft-abi -p graft-api --target x86_64-pc-windows-msvc
```

产物在：

```text
target\x86_64-pc-windows-msvc\release\libgraft_abi.rlib
target\x86_64-pc-windows-msvc\release\libgraft.rlib
```

### 4.8 步骤 6：创建第一个模组

用模板生成：

```powershell
D:\dev\relink-h\target\release\relink-h.exe new-mod my_first_mod `
  --dir D:\mods `
  --template D:\dev\relink-h\templates\graft-demo
```

或者直接复制 `templates\graft-demo` 改 `relink.mod.toml` 的 `id` 和 `src/lib.rs` 的导出符号。

模板自带：

```text
my_first_mod/
├─ relink.mod.toml
└─ src/lib.rs
```

### 4.9 步骤 7：构建模组并生成 moded exe

```powershell
D:\dev\relink-h\target\release\relink-h.exe build `
  --baseline D:\relink-dist\horizon-baseline.exe `
  --map D:\relink-dist\horizon-baseline.map `
  --mod D:\mods\my_first_mod `
  --api-lib-dir D:\dev\relink-h\target\x86_64-pc-windows-msvc\release `
  --out D:\relink-dist\my_first_mod.hpatch `
  --apply-out D:\relink-dist\horizon-moded.exe `
  --verify
```

`relink-h build` 的过程：

1. 解析 `relink.mod.toml`，求解依赖/冲突/顺序；
2. 用 `rustc --edition 2024 --crate-type lib --target x86_64-pc-windows-msvc -O -C panic=abort --emit=obj` 编译模组；
3. 把模组 COFF 目标文件打包进 `.relink` 节；
4. 解析未定义符号：已加载模组导出 → 基线 map；
5. 生成 `.hpatch`，如果给了 `--apply-out` 就直接应用并校验。

### 4.10 步骤 8：运行

把 `horizon-moded.exe` 放到**原版 Horizon 可执行文件所在目录**（旁边要有 `dxcompiler.dll`、`mods\` 等资源），直接运行它。

排查顺序：

1. `relink-h inspect horizon-moded.exe`：确认 `.relink` 节和槽位 target；
2. 看槽位是否真的被调用（`sites`、日志、F3 调试行）；
3. 失败可试 `--keep-aslr` 重新 apply；
4. 确认模组导出的符号名和 `[[hook]] symbol` 完全一致。

---

## 5. 让 AI 辅助你写 Graft 模组

### 5.1 为什么不能让 AI 直接按 Fabric 猜

Fabric 模组通常写：

```java
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerTickEvents;
import net.minecraft.entity.Entity;
```

Graft 里没有这些 Java 类，也不应该假装有。AI 如果不知道 Graft，常见错误是：

- 编造 `graft::entity::set_delta_movement` 之类不存在的函数；
- 直接使用 `std::fs`、`std::net`、`String` 跨 FFI；
- 写 Java 继承/`extends` 或 Mixin 注解；
- 忘记 `#![no_std]`、`#[unsafe(no_mangle)] extern "C"`；
- 在导出回调里 `panic!`/`unwrap()`；
- 把 `graft_abi`、`HostOp`、`Window` 等内部符号当公开 API。

### 5.2 给 AI 的最小上下文包

每次让 AI 写模组时，至少提供：

1. 本文件 `GraftWiki.md`；
2. `docs/graft-fabric-api-map.yaml`（哪些 Fabric API 对应 Graft，支持等级是什么）；
3. `docs/graft-api-26.3-coverage.md`（49 模块覆盖表）；
4. `templates/graft-demo/relink.mod.toml` 和 `src/lib.rs`（可编译模板）；
5. 你当前模组的 `relink.mod.toml`、`src/lib.rs` 和完整编译报错；
6. 技术约束：
   - `#![no_std]`
   - 只能使用 `core` 和 `graft::*` 中**实际存在**的函数
   - 导出函数必须是 `#[unsafe(no_mangle)] pub extern "C" fn ...`
   - 不能跨 FFI unwind，不能 panic
   - 不要使用 `graft_abi` 类型作为模组对外接口（当前模板只通过 `graft::*` 使用）
   - 优先使用 `Result` 和 `match`，不要 `unwrap()`
   - 不要编造 API；找不到就明确说“当前 Graft API 未提供”

### 5.3 推荐提示词

```text
你正在帮我写一个 Graft 模组（不是 Fabric Java 模组）。
只能使用我提供的 GraftWiki.md 和当前仓库 graft-api 中真实存在的函数；
如果找不到需要的 API，请停下来列出缺失项，不要编造函数名。

约束：
- #![no_std]
- 导出 #[unsafe(no_mangle)] pub extern "C" fn ...，禁止 panic/unwind 跨 FFI
- 不直接使用 graft_abi / HostOp / HostCall
- 不假设 Minecraft Java 类存在
- 目标平台 x86_64-pc-windows-msvc，rustc 编译为 COFF 对象
- 先给出改动计划，再给完整 lib.rs 和 relink.mod.toml
- 最后给出编译命令和验证步骤

任务：实现一个在 client.tick.pre 里每 20 tick 检查玩家生命值并写入 F3 调试行的模组。
```

### 5.4 AI 迭代工作流

1. **先让 AI 读模板**：要求它在 `templates/graft-demo` 基础上改，而不是从零猜 API；
2. **让 AI 只改一个文件**：保持 `relink.mod.toml` 的 `id`/`export`/`hook` 一致；
3. **本地编译**：把完整 `rustc`/`relink-h build` 错误贴回去，不要只贴第一行；
4. **检查符号**：`relink-h sites` 看 site 是否存在；`objdump`/map 确认导出符号；
5. **检查 ABI**：不要出现 `std`、`String`、`Box<dyn Trait>` 跨 FFI；不要在回调里 panic；
6. **检查清单**：`relink.mod.toml` 的 `[[hook]] symbol` 必须等于 `[[export]] symbol`，且等于 Rust 导出函数名。

---

## 6. 代码怎么写：Rust 和 Graft 模组骨架

### 6.1 最小骨架

`relink.mod.toml`：

```toml
id = "hello_graft"
name = "Hello Graft"
version = "0.1.0"
side = "client"

[[export]]
symbol = "hello_graft_on_tick"
signature = "extern \"C\" fn() -> u32"

[[hook]]
site = "client.tick.pre"
symbol = "hello_graft_on_tick"
priority = 0
```

`src/lib.rs`：

```rust
#![no_std]

use core::sync::atomic::{AtomicU32, Ordering};
use graft::{chat, debug};

static TICKS: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn hello_graft_on_tick() -> u32 {
    let n = TICKS.fetch_add(1, Ordering::Relaxed);
    if n == 0 {
        let _ = debug::overlay_line("[hello_graft] loaded");
        let _ = chat::send_str("Hello Graft!");
    }
    0
}
```

编译：

```powershell
relink-h build `
  --baseline D:\relink-dist\horizon-baseline.exe `
  --map D:\relink-dist\horizon-baseline.map `
  --mod D:\mods\hello_graft `
  --api-lib-dir D:\dev\relink-h\target\x86_64-pc-windows-msvc\release `
  --out D:\relink-dist\hello_graft.hpatch `
  --apply-out D:\relink-dist\horizon-moded.exe `
  --verify
```

### 6.2 代码规则

1. **`#![no_std]`**：模组是独立目标文件，不链接标准库运行时；用 `core`。
2. **导出函数**：

   ```rust
   #[unsafe(no_mangle)]
   pub extern "C" fn symbol_name() -> u32 { ... }
   ```

   函数名必须是 ASCII，且与 `[[export]] symbol` 一致。当前槽位契约是 `extern "C" fn() -> u32`（模板使用 `client.tick.pre`）。
3. **不要 panic**：`panic=abort` 下 panic 会终止进程；用 `match`/`if let` 处理 `Result`，不要 `unwrap()`。跨 FFI 边界不能 unwind。
4. **不要使用 `std`**：文件、网络、线程、`String`、`Vec` 等如果确实需要，只能走 Graft 宿主 API 或自己实现 `no_std` 内存结构；跨 ABI 不要传 Rust 引用/`String`/泛型/trait 对象。
5. **句柄有生命周期**：`PlayerRef`/`EntityRef`/`WorldRef` 是宿主拥有的句柄，只在当前回调/有效期内使用；跨回调保存前要确认语义，不要解引用不存在对象。
6. **主线程**：Graft 调用都在游戏主线程执行；不要阻塞、不要长循环。
7. **`unsafe`**：只出现在必要的 FFI 边界；不要为了绕开错误乱写 `unsafe`。

### 6.3 公开接口的命名（规划）

路线 B 和后续 Graft facade 的对外 API 目标是：

```rust
pub struct EntityRef { /* opaque */ }

impl EntityRef {
    pub fn getPosition(&self) -> Option<[f64; 3]>;
    pub fn getDeltaMovement(&self) -> Option<[f64; 3]>;
    pub fn setDeltaMovement(&self, velocity: [f64; 3]) -> bool;
    pub fn moveSelf(&self, delta: [f64; 3]) -> bool;
    pub fn teleportTo(&self, pos: [f64; 3]) -> bool;
}

pub struct MobRef { /* opaque */ }

impl MobRef {
    pub fn getNavigation(&self) -> Navigation;
    pub fn moveTo(&self, x: f64, y: f64, z: f64, speed: f64) -> bool;
}
```

内部仍然可以用 `snake_case`，但公开文档、对外类型和 `translate_suggestions` 输出使用 camelCase。当前 `crates/graft-api` 还没有这层完整的类风格包装，第 7 节先用现有函数名。

---

## 7. Graft API 怎么用（当前实装）

> 当前 `graft` API 是模块 + 函数的形状。功能按 Fabric API 26.3 的 49 个模块分组；完整覆盖表见 `docs/graft-api-26.3-coverage.md`，机器可读映射见 `docs/graft-fabric-api-map.yaml`。
>
> 支持等级：
> - `direct`：语义基本一致；
> - `adapted`：语义对应，参数/句柄需包装；
> - `partial`：只实现子集；
> - `manual`：需要人工选槽位/重写；
> - `unsupported`：当前无法表达。

### 7.1 初始化与生命周期

模组没有单独 `main`。最简单的初始化方式是利用 `client.tick.pre` 第一次调用（如第 6 节示例）；复杂模组可以用事件/注册 API 在第一次 tick 里做一次性初始化：

```rust
use graft::event;
use graft::EventKind;
use core::ffi::c_void;

unsafe extern "C" fn on_chat(payload: *const graft::EventPayload, _user: *mut c_void) {
    let p = unsafe { &*payload };
    if p.text_len > 0 {
        // 读取 p.text[..p.text_len as usize]
    }
}

// 初始化一次：
let _ = event::on_chat_message(0, on_chat, core::ptr::null_mut());
```

当前 `EventKind` 覆盖 60 种事件，例如：

| 类别 | EventKind 示例 |
|---|---|
| 生命周期 | `ClientStarted`、`ClientStopping`、`ClientWorldLoad`、`ServerStarting`、`ServerStopped`、`ServerTickStart`、`ClientTickStart` |
| 玩家/实体 | `PlayerJoin`、`PlayerLeave`、`PlayerDeath`、`EntityLoad`、`EntityUnload`、`EntityDamage`、`EntityDeath`、`EntityTeleport` |
| 交互 | `UseBlock`、`AttackEntity`、`UseItem`、`UseEntity`、`BreakBlock`、`ChatMessage`、`ChatSend`、`ChatReceive` |
| 客户端 | `KeyAction`、`ScreenOpen`、`ScreenClose`、`ScreenRender`、`ScreenKey`、`ScreenMouse`、`HudRender`、`WorldRender`、`ItemTooltip` |
| 其它 | `WorldTick`、`Command`、`PermissionCheck`、`LootModify`、`RecipeSync`、`ResourceReload`、`GameRuleUpdate`、`TagsLoaded`、`NetworkReceiveClient/Server` |

优先级数值越小越先执行；部分事件可取消（用 `EventResult::Cancel` 或载荷 `flags` 的 bit0，具体以宿主/映射为准）。

### 7.2 玩家、实体、世界

```rust
use graft::player::PlayerExt;
use graft::world::WorldExt;
use graft::{player, world};

if let Ok(p) = player::current() {
    if let Ok(info) = p.info() {
        // info.name / info.health / info.x / info.y / info.z / info.game_mode
        let _ = graft::debug::overlay_line("player online");
    }
}

if let Ok(w) = world::current() {
    if let Ok(info) = w.info() {
        // info.dimension / info.day_time / info.flags
    }
}
```

实体信息通过 `graft::entity::EntityExt::info(self)` 获取；实体句柄的来源可以是事件载荷里的 `payload.entity` 或后续宿主查询接口。

当前可用的玩家/实体/世界入口：

| 函数 | 说明 |
|---|---|
| `player::current() -> Result<PlayerRef, GraftStatus>` | 当前本地/服务端玩家句柄 |
| `PlayerExt::info(self) -> Result<PlayerInfo, GraftStatus>` | 玩家快照：名字、模式、生命、坐标 |
| `PlayerExt::set_health(self, f32)` | 白名单修改生命值，谨慎使用 |
| `PlayerExt::set_game_mode(self, GameMode)` | 修改游戏模式 |
| `entity::EntityExt::info(self) -> Result<EntityInfo, GraftStatus>` | 实体快照（类型、名字、生命、坐标、状态 flags） |
| `entity::EntityExt::motion(self) -> Result<EntityMotionInfo, GraftStatus>` | 位置、速度、yaw/pitch、半宽、生命、状态 flags |
| `EntityExt::getPosition() / getDeltaMovement() / getRotation() / getHalfWidth()` | 读取位置、速度、朝向、碰撞半宽 |
| `EntityExt::setDeltaMovement([vx,vy,vz]) / addDeltaMovement(delta)` | 设置/累加速度，用于游动、扑腾跳起 |
| `EntityExt::setRotation(yaw, pitch)` | 设置朝向 |
| `EntityExt::teleportTo([x,y,z]) / moveTo([x,y,z])` | 传送/硬夹回位置 |
| `EntityExt::discard()` | 移除实体（无掉落），句柄失效 |
| `EntityExt::isAlive() / isOnGround() / isInWater() / getType() / getHealth()` | 状态查询 |
| `EntityExt::damage(amount, source)` | 造成伤害（死亡后 `isAlive()` 为 false） |
| `EntityExt::addTag(tag) / removeTag(tag) / hasTag(tag)` | 原版命令标签，可跨 tick 保存鱼群编号 |
| `world::queryEntities(world)` | 构造实体查询：`.ofType(id).within(min,max).withTag(tag).collect(&mut buf)` |
| `world::current() -> Result<WorldRef, GraftStatus>` | 当前世界句柄 |
| `world::WorldExt::info(self) -> Result<WorldInfo, GraftStatus>` | 世界快照：维度、时间 |
| `world::WorldExt::getWorldBorder() -> Result<WorldBorder, GraftStatus>` | 世界边界：`getBounds()`、`contains(x,z)`、`distanceTo(x,z)`、`clamp(x,z,margin)` |
| `world::WorldExt::spawnEntity(Ident, x, y, z) -> Result<EntityRef, GraftStatus>` | 生成实体，例如 `Ident::new("minecraft", "tropical_fish")` |
| `world::WorldExt::getBlockState(x,y,z) -> Result<BlockStateInfo, GraftStatus>` | 方块 id + 状态 flags；用 `BlockStateExt::isWater/isLiquid/isAir/isSolid` 判断 |
| `block_getter::get_block(world, x, y, z)` | 读取方块 id（兼容入口） |
| `block_getter::getBlockState(world, x, y, z)` | 读取方块 id + flags（camelCase） |
| `block_getter::set_block(world, x, y, z, block)` | 写方块 id |

> 这些扩展对应 ABI v2 新增的 `HostOp::EntitySpawn/EntityMotionGet/EntitySetVelocity/EntityAddVelocity/EntitySetRotation/EntityRemove/WorldBorderGet`。当前 mock host 已实现并可单测；真实 Horizon bridge 需要在 Windows 基线把 `level_spawn_entity`、`entity_velocity`、`entity_set_velocity`、`entity_set_rotation`、`entity_discard`、`level_world_border`、`getBlockState` 接到这些 `HostOp` 上。

### 7.3 聊天与 F3 调试

```rust
use graft::chat;
use graft::message;

let _ = chat::send("Hello", chat::ChatChannel::Chat);
let _ = chat::send_str("Hello chat");
let _ = chat::send("action bar", chat::ChatChannel::ActionBar);
let _ = message::send_action_bar("action bar");
let _ = message::send_system("system message");
let _ = graft::debug::overlay_line("[my_mod] F3 line");
```

`ChatChannel`：`Chat = 0`、`ActionBar = 1`、`System = 2`。`chat::send` 是底层通道入口，`message` 模块是 Fabric `message-api-v1` 的语义别名。F3 调试行是客户端能力。

### 7.4 热键

```rust
use graft::input::{KeyBinding, is_pressed};

let binding = KeyBinding::new(
    "my_mod",              // namespace
    "toggle",              // path
    "key.my_mod.toggle",   // translation key
    "category.my_mod",     // category
    75,                    // 默认键码，例如 K
);

if let Ok(id) = binding.register() {
    // 在后续 tick 里：
    if is_pressed(id) {
        // 按下状态
    }
}
```

当前 `KeyBinding::register()` 返回 `Result<KeyBindingId, GraftStatus>`；注册必须在客户端初始化阶段完成（模板在第一次 tick 注册，实际宿主应尽早）。

### 7.5 设置、游戏规则、权限、数据附件

```rust
use graft::{Ident, settings, game_rule, permission, data_attachment};

// 白名单设置项
let fov = Ident::new("options", "fov");
let _ = settings::get_bool(fov);
let _ = settings::set_bool(fov, true);

// 游戏规则
let rule = Ident::new("my_mod", "enabled");
let _ = game_rule::register_bool(rule, true);
let _ = game_rule::set_bool(rule, true);
let value = game_rule::get_bool(rule);

// 权限节点
let node = Ident::new("my_mod", "use");
let _ = permission::register_node(node, false);
if let Ok(player_handle) = graft::player::current() {
    let _ = permission::check(player_handle, node);
}

// 数据附件
let charge = Ident::new("my_mod", "charge");
let _ = data_attachment::AttachmentBuilder::new("my_mod", "charge")
    .target(data_attachment::AttachmentTarget::Global)
    .default_value(0)
    .register();
let _ = data_attachment::set_global(charge, 5);
let _ = data_attachment::get_global(charge);
```

基因数组、探索地图位图等小块二进制数据使用 blob 附件（单值最多 512 字节）：

```rust
let memory = Ident::new("graft_fish", "genes_v1");
data_attachment::AttachmentBuilder::new("graft_fish", "genes_v1")
    .target(data_attachment::AttachmentTarget::Entity)
    .register()?;

let genes = [7u8, 3, 9, 1, 4];
data_attachment::setEntityBlob(fish, memory, &genes)?;

let mut buf = [0u8; 512];
if let Some(len) = data_attachment::getEntityBlob(fish, memory, &mut buf)? {
    let loaded = &buf[..len];
}
```

世界探索地图可使用 `setWorldBlob` / `getWorldBlob`。超过 512 字节的数据应拆成多个 key，或等待后续分块 SavedData API。

### 7.6 内容注册：方块、物品、生物群系、维度、职业、音效

当前 `graft::registry` 提供 builder；`graft::block`、`graft::item` 等模块复用同一批 builder。

```rust
use graft::{Ident, registry};

let _ = registry::block::BlockBuilder::new("my_mod", "coral_block")
    .hardness(1.5)
    .resistance(6.0)
    .luminance(0)
    .display_name("Coral Block")
    .register();

let _ = registry::item::ItemBuilder::new("my_mod", "fish_food")
    .max_stack(16)
    .component(Ident::new("minecraft", "food"))
    .register();
```

更多 builder：`registry::entity_type`、`registry::biome`、`registry::dimension`、`registry::villager_profession`、`registry::sound`。注意：

- 注册类调用只能在**启动阶段**；运行期调用应返回 `NotAllowed`；
- 群系、维度属于高风险能力，当前映射为 `partial`/`manual`，真实行为需要宿主槽位；
- `graft_abi` 中 `RegistryKind` 目前有 60 种统一注册记录（通道、命令、标签、规则、附件、权限、粒子、创造栏、菜单、进度、战利品、配方、渲染器等），由 `register_entry` 统一提交。

### 7.7 标签、创造栏、配方、战利品、粒子、进度

```rust
use graft::{Ident, tag, particles, advancement, loot, recipe};

let gems = tag::item("my_mod", "gems");
let _ = gems.register_entry(Ident::new("my_mod", "ruby"));
let _ = gems.contains(Ident::new("my_mod", "ruby"));

let spark = Ident::new("my_mod", "spark");
let _ = particles::register(spark, 0);
let _ = particles::spawn(spark, 0.0, 64.0, 0.0, 8, 0.1, 0.1, 0.1, 0.01);

if let Ok(player) = graft::player::current() {
    let _ = advancement::award(player, Ident::new("my_mod", "first_fish"));
}

let _ = loot::LootTableModifier::new(
    "my_mod",
    "fish_loot",
    Ident::new("minecraft", "fishing"),
)
.priority(0)
.register();

let _ = recipe::RecipeBuilder::new("my_mod", "fish_recipe")
    .category("fish")
    .output(Ident::new("my_mod", "fish_food"), 1)
    .input_count(1)
    .register();
```

`loot::on_modify` / `recipe::on_sync` 还可订阅对应事件；回调类型与第 7.10 节相同。更多函数参数请以 `crates/graft-api/src/fabric_content.rs` 中的签名为准；完整模块对应关系见覆盖表。

### 7.8 网络、命令、Mod 协议、注册表同步

```rust
use graft::{Ident, networking, command, mod_protocol, registry_sync};

let channel = Ident::new("my_mod", "sync");
let _ = networking::register_channel("my_mod", "sync", networking::DIRECTION_BOTH, 1);
let _ = networking::send_to_server(channel, b"hello");

if let Ok(player) = graft::player::current() {
    let _ = networking::send_to_client(player, channel, b"hi");
}

let _ = command::register("my_mod", "fish", 0, 2); // permission_level=0, arg_count=2
if let Ok(player) = graft::player::current() {
    let _ = command::dispatch(player, Ident::new("my_mod", "fish"), &[]);
}

let _ = mod_protocol::register("my_mod", "protocol", 1, true);
let _ = mod_protocol::query(Ident::new("my_mod", "protocol"));

let _ = registry_sync::register_entry(
    Ident::new("minecraft", "item"),
    Ident::new("my_mod", "fish_food"),
    0,
);
```

`networking` 还提供 `PayloadTypeRegistry` 与 `register_global_receiver_client/server`，对应 Fabric 的 `PayloadTypeRegistry` 和全局 receiver 形状；payload 当前 ABI 有固定上限（`NETWORK_PAYLOAD_MAX = 256` 字节），超长数据需要自己分片。

### 7.9 客户端：按键、Screen、HUD/渲染、模型、音效、Shader

```rust
use graft::{Ident, screen, sound, key_mapping};

let _ = key_mapping::register(
    "my_mod", "open", "key.my_mod.open", "category.my_mod", 79,
);

let _ = screen::register("my_mod", "fish_screen", "Fish Screen");
let _ = screen::open(Ident::new("my_mod", "fish_screen"), 0);

let _ = sound::register("my_mod", "fish_bubble", 1.0, 1.0);
let _ = sound::play(Ident::new("my_mod", "fish_bubble"), 1.0, 1.0);
```

当前 `fabric_client.rs` 还包含 `rendering`（HUD/实体/方块实体/颜色/世界/精灵）、`renderer`（方块/物品渲染器、pipeline）、`rendering_fluids`、`model_loading`、`shader`。这些模块的很多能力是注册描述符和回调槽位；真实渲染/模型烘焙/Shader 编译目前仍是 `partial`/`manual`，不要在文档中假设已经完整执行。

### 7.10 事件回调的 ABI 细节

```rust
pub type EventCallback =
    unsafe extern "C" fn(payload: *const EventPayload, user_data: *mut c_void);
```

`EventPayload` 固定布局：

```rust
#[repr(C)]
pub struct EventPayload {
    pub kind: EventKind,
    pub flags: u32,
    pub world: WorldRef,
    pub entity: EntityRef,
    pub key_binding: KeyBindingId,
    pub reserved_u32: u32,
    pub value: i64,
    pub text: [u8; EVENT_TEXT_MAX],
    pub text_len: u32,
    pub reserved_u32_tail: u32,
}
```

- `payload` 只在回调期间有效；不要保存指针；
- `text` 是 UTF-8 字节，长度 `text_len`；
- `flags` 的 bit0 表示 cancelled（具体语义看事件）；
- 回调必须运行在游戏主线程，不能 unwind。

---

## 8. 注入怎么写：现有 Hook 和路线 B Mixin

### 8.1 现在就能用的方式：基线槽位 Hook

这是当前 `relink-h` 已实现的方式：

1. 基线源码里 `relink_site::define_site!` 声明 `site_id`；
2. 模组 `relink.mod.toml` 写 `[[hook]] site = "..." symbol = "..."`；
3. 模组导出同名 `extern "C" fn`；
4. `relink-h build` 把 site 的 target 指向模组函数 RVA。

它简单、稳定，但**只能使用基线预先声明的 site**，这就是“Hook 必须由人想到锚点”。

### 8.2 路线 B：构建期源码插桩（首选）

**路线 B 的核心优势**：不需要 Horizon 作者提前暴露 Hook；构建工具直接读 Horizon 源码，在任意函数、任意调用点、任意字段访问处插桩。你仍然要告诉工具“注入哪里”，但可以用选择器让工具自动匹配所有候选点，而不是等官方加 API。

设计文档：`docs/graft-mixin-route-b-design.md`。

#### 8.2.1 声明方式（规划语法）

Rust 属性风格：

```rust
#[graft::Mixin(
    target = "horizon_client::mobs::living::LivingEntity::move",
    at = "Head",
    cancellable = true
)]
fn onFishMove(ctx: &mut EntityMoveContext) -> Flow {
    // 通过 ctx 读取实体、修改 delta、取消移动
    Flow::Continue
}
```

YAML 清单风格：

```yaml
mixins:
  - id: mymod.fish.border
    target: "horizon_client::mobs::living::LivingEntity::move"
    at: "Head"
    kind: "Inject"
    cancellable: true
    handler: "mymod_hooks::onFishMove"
```

选择器可以写：

- 精确路径：`horizon_client::mobs::living::LivingEntity::move`
- 通配：`horizon_client::mobs::**::aiStep`
- 按调用点：`call = "Entity::setDeltaMovement"`
- 签名哈希过滤：避免同名重载误匹配

#### 8.2.2 支持的注入语义（分阶段）

| Kind | 作用 | 状态 |
|---|---|---|
| `Inject` | 在 `Head`/`Tail`/`Return` 插入回调，可取消 | Phase 1/2 优先 |
| `ModifyArg` | 修改某次调用的实参 | Phase 2 |
| `ModifyLocal` | 修改函数局部变量 | Phase 2 |
| `Accessor` | 生成目标私有字段的受控访问器 | Phase 2 |
| `Invoker` | 生成目标私有方法的受控转发 | Phase 2 |
| `WrapCall` | 包住一次调用，可选择是否执行原调用 | Phase 2/4 |
| `Overwrite` | 替换整个函数体 | 默认拒绝，只允许显式声明 |

#### 8.2.3 构建流水线

```text
graft.mixin.yaml / #[graft::Mixin]
        ↓
graft-inject scan
  - syn 解析 Horizon workspace 源码
  - 建立 item / method / call site / local 索引
  - 输出匹配报告、签名哈希、冲突列表
        ↓
graft-inject apply
  - 复制并改写 Horizon 源码
  - 插入 Hook 调用、上下文结构、类型检查代码
  - 生成 graft_hooks_generated.rs 与 RelinkSlot 定义
        ↓
cargo build（仅改动 crate + 下游 → horizon-baseline.exe）
        ↓
relink-h build --mod <mod>（只重编模组，写 slot target）
```

#### 8.2.4 什么事需要重建基线？

- **新增/修改/删除注入点或选择器**：要；
- **改模组 handler 逻辑**：不要，只重编模组；
- **升级 Horizon commit**：重新 scan，签名哈希变了就构建失败，不能静默插错；
- **只改普通模组 API 调用**：不要。

#### 8.2.5 路线 B 的已知边界

- 必须有 Horizon 源码基线；只有 exe 时只能退回二进制 hook；
- `syn` 看不到宏展开后的代码：第一阶段先支持普通源码，第二阶段接 `cargo expand` 或 rustc 展开结果；
- 借用密集的函数插入 `&mut` 上下文可能触发 borrow conflict：生成器必须编译失败并明确报告，不能静默跳过；
- 泛型函数/方法会按单态化实例展开，第一阶段建议限具体类型方法；
- Rust 没有稳定反射，私有字段通过 `Accessor` 生成同模块访问器，不能像 JVM Mixin 那样任意改字段；
- 同一注入点多 mod 优先级链需要第二阶段补；第一阶段先支持一个注入点一个 handler。

### 8.3 和 JVM Mixin 的对应关系

| Fabric Mixin | Graft 路线 B |
|---|---|
| `@Mixin(Entity.class)` | `target = "horizon_client::...::Entity"` 或按方法路径选择 |
| `@Inject(at = HEAD, cancellable = true)` | `kind = Inject, at = Head, cancellable = true` |
| `@ModifyVariable` / `@ModifyArg` | `kind = ModifyLocal` / `ModifyArg` |
| `@Redirect` / `@WrapOperation` | `kind = WrapCall`（生成调用包装） |
| `@Accessor` / `@Invoker` | `kind = Accessor` / `Invoker`，生成同模块受控访问函数 |
| `@Shadow` | 通过访问器/转发函数间接访问，不能直接复制字段 |
| `@Overwrite` | `kind = Overwrite`，默认禁用，需显式声明 |
| `@Unique` | 生成带 mod namespace 的内部符号，避免冲突 |
| Mixin priority | handler priority + 冲突报告（多 mod 阶段实现） |

---

## 9. 具体例子：从 Hello 到 AI 鱼边界处理

### 9.1 例子 A：客户端 tick + 热键 + F3 + 聊天

完整最小示例（当前 ABI v2 可编译）：

`relink.mod.toml`：

```toml
id = "fish_wiki"
name = "Fish Wiki Demo"
version = "0.1.0"
side = "client"

[[export]]
symbol = "fish_wiki_on_tick"
signature = "extern \"C\" fn() -> u32"

[[hook]]
site = "client.tick.pre"
symbol = "fish_wiki_on_tick"
priority = 0
```

`src/lib.rs`：

```rust
#![no_std]

use core::sync::atomic::{AtomicU32, Ordering};
use graft::player::PlayerExt;
use graft::{chat, debug, input, player};

static TICKS: AtomicU32 = AtomicU32::new(0);
static TOGGLE_KEY: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn fish_wiki_on_tick() -> u32 {
    let n = TICKS.fetch_add(1, Ordering::Relaxed);

    if n == 0 {
        let _ = debug::overlay_line("[fish_wiki] loaded");
        let _ = chat::send_str("fish_wiki loaded");

        if let Ok(id) = input::KeyBinding::new(
            "fish_wiki",
            "toggle",
            "key.fish_wiki.toggle",
            "category.fish_wiki",
            75, // K
        )
        .register()
        {
            TOGGLE_KEY.store(id.id, Ordering::Relaxed);
        }
    }

    if n % 20 == 0 {
        let id = TOGGLE_KEY.load(Ordering::Relaxed);
        if id != 0 && input::is_pressed(graft::KeyBindingId { id }) {
            if let Ok(p) = player::current() {
                if let Ok(info) = p.info() {
                    if info.health > 0.0 {
                        let _ = debug::overlay_line("[fish_wiki] player online");
                    }
                }
            }
        }
    }

    0
}
```

要点：只使用 `graft::*`；`unsafe` 仅在模板导出属性；没有 `std`；没有 `unwrap()`；错误通过 `let _ =` 忽略或 `match` 处理。

### 9.2 例子 B：网络通道 + 游戏规则 + 数据附件

```rust
use graft::{Ident, networking, game_rule, data_attachment};

let channel = Ident::new("fish_wiki", "sync");
let _ = networking::register_channel("fish_wiki", "sync", networking::DIRECTION_BOTH, 1);
let _ = networking::send_to_server(channel, b"ready");

let rule = Ident::new("fish_wiki", "enabled");
let _ = game_rule::register_bool(rule, true);
let _ = game_rule::set_bool(rule, true);
let _ = game_rule::get_bool(rule);

let charge = Ident::new("fish_wiki", "charge");
let _ = data_attachment::AttachmentBuilder::new("fish_wiki", "charge")
    .target(data_attachment::AttachmentTarget::Global)
    .default_value(0)
    .register();
let _ = data_attachment::set_global(charge, 7);
let _ = data_attachment::get_global(charge);
```

### 9.3 例子 C：AI 鱼游到世界边界怎么自动处理

#### 9.3.1 Fabric 侧的原理

Fabric/Minecraft 中实体移动由 `Entity`/`Mob` 本体完成，Fabric API 不提供“移动 API”。关键调用：

- `Entity.setDeltaMovement(Vec3)`：设置速度；
- `Entity.move(MoverType.SELF, delta)`：碰撞解析位移（世界边界也是碰撞墙）；
- `Mob.getNavigation().moveTo(x,y,z,speed)`：寻路（鱼使用 `WaterBoundPathNavigation`）；
- `Mob.getMoveControl().setWantedPosition(...)`：直接操舵；
- `WorldBorder`：`getMinX/getMaxX/getMinZ/getMaxZ`，伤害只作用于玩家，不清理鱼。

所以 AI 鱼撞到边界时，正确做法不是只等碰撞反弹，而是：

1. 计算鱼的安全矩形：`[minX + margin, maxX - margin] × [minZ + margin, maxZ - margin]`，`margin = halfWidth + 0.75`；
2. 生成游动目标时先 clamp 到安全矩形；如果目标不在水里，向边界中心方向找安全水点；
3. 靠近边界时施加向内转向：去掉向外的水平速度分量，保留切向速度；
4. 每 tick 硬兜底：位置越界就夹回；夹回点确认是水，否则搜索最近水域/回出生点；
5. 边界收缩时监听边界变化事件，重新 clamp；鱼不会像玩家一样被边界伤害自动清理。

#### 9.3.2 Graft 当前已实装的写法

> 下面使用当前 `crates/graft-api` 与 `graft-mock-host` 已实现并通过主机单测的 camelCase API：`world.getWorldBorder()`、`EntityRef::getPosition/getDeltaMovement/setDeltaMovement/teleportTo/getHalfWidth/isAlive/addTag/hasTag`、`world.spawnEntity`、`world.queryEntities`、`world.getBlockState` 和 `data_attachment` blob。**这些操作码仍需在 Windows 真实 `relink-bridge` 接入后才能在实机生效。** Horizon 侧候选底层接口是 `level_spawn_entity`、`entity_velocity`、`entity_set_velocity`、`entity_set_rotation`、`entity_discard`、`level_world_border` 与方块状态查询。

```rust
use graft::entity::EntityExt;
use graft::world::{BlockStateExt, WorldExt};
use graft::{world, EntityRef, GraftStatus, Ident, WorldRef};

/// 每 tick 调用：边界夹取 + 向内转向 + 陆地扑腾。
fn tickFish(fish: EntityRef, world: WorldRef, flopGene: bool) -> Result<(), GraftStatus> {
    let border = world.getWorldBorder()?;
    let pos = fish.getPosition()?;
    let margin = fish.getHalfWidth()? as f64 + 0.75;

    // 1) 目标/位置硬夹回安全矩形（留出半宽 + 0.75 格）
    let [x, z] = border.clamp(pos[0], pos[2], margin);
    if x != pos[0] || z != pos[2] {
        fish.teleportTo([x, pos[1], z])?;
    }

    // 2) 靠近边界时去掉向外速度，保留切向速度
    let mut v = fish.getDeltaMovement()?;
    if pos[0] > border.maxX - margin - 1.5 && v[0] > 0.0 { v[0] = 0.0; }
    if pos[0] < border.minX + margin + 1.5 && v[0] < 0.0 { v[0] = 0.0; }
    if pos[2] > border.maxZ - margin - 1.5 && v[2] > 0.0 { v[2] = 0.0; }
    if pos[2] < border.minZ + margin + 1.5 && v[2] < 0.0 { v[2] = 0.0; }

    // 3) 鱼上岸：有扑腾基因就跳一下；没有也要随机跳，避免困在出生点
    let block = world.getBlockState(pos[0] as i32, pos[1] as i32, pos[2] as i32)?;
    if !block.isWater() && fish.isOnGround() {
        if flopGene || randomChanceOneIn(20) {
            fish.addDeltaMovement([0.0, 0.45, 0.0])?;
        }
    }
    fish.setDeltaMovement(v)?;

    // 4) 死亡检测：死亡后由模组把记忆交给同批离边界最近的存活鱼
    if !fish.isAlive() {
        return Ok(());
    }
    let _distanceToBorder = border.distanceTo(pos[0], pos[2]); // 内部为正，外部为负
    Ok(())
}

// 投放：每次从固定投放点生成固定数量、初始记忆相同的热带鱼
fn releaseSchool(world: WorldRef, count: usize) -> Result<(), GraftStatus> {
    let mut i = 0usize;
    while i < count {
        let fish = world.spawnEntity(
            Ident::new("minecraft", "tropical_fish"),
            0.5,
            64.0,
            0.5,
        )?;
        // 把同一份初始记忆（方向基因、已探索集合）绑定到 fish
        let _ = fish;
        i += 1;
    }
    Ok(())
}

// 判断新区域是否可通行：未探索区域一律按水处理，鱼周围 10x10 标记为已探索
fn isWaterForFish(world: WorldRef, explored: &impl Fn(i32, i32) -> bool, x: i32, y: i32, z: i32)
    -> Result<bool, GraftStatus>
{
    if !explored(x, z) {
        return Ok(true);
    }
    Ok(world.getBlockState(x, y, z)?.isWater())
}
```

选择“保留哪条鱼记忆”时直接用 `border.distanceTo(x, z)` 比较即可：所有存活鱼都在边界内时数值越小越靠近边界；越界鱼会得到负数，仍比内部鱼更靠外。

#### 9.3.3 查找同批鱼并保存基因

生成时给鱼写入批次标签，之后可用类型、范围和标签组合查询。查询结果写入调用方提供的固定数组，不在 no_std 边界分配 `Vec`：

```rust
use graft::entity::EntityExt;
use graft::world::WorldExt;
use graft::{data_attachment, EntityRef, GraftStatus, Ident, WorldRef};

const MAX_FISH: usize = 32;

fn rememberGenes(fish: EntityRef, genes: &[u8]) -> Result<(), GraftStatus> {
    fish.addTag("graft:school:fixed-point-1")?;
    let memory = Ident::new("graft_fish", "genes_v1");
    data_attachment::setEntityBlob(fish, memory, genes)
}

fn tickSchool(world: WorldRef) -> Result<(), GraftStatus> {
    let mut fish = [EntityRef::empty(); MAX_FISH];
    let page = world
        .queryEntities()
        .ofType(Ident::new("minecraft", "tropical_fish"))
        .withTag("graft:school:fixed-point-1")
        .collect(&mut fish)?;

    let mut i = 0usize;
    while i < page.count {
        let candidate = fish[i];
        if candidate.isAlive() {
            // 读取基因/记忆，执行 tickFish 和淘汰逻辑。
        }
        i += 1;
    }
    Ok(())
}
```

固定 10×10 探索地图可以打包成 100 bit（13 字节），通过 `setWorldBlob` 保存；长度不固定的基因数组使用实体 blob。单个 blob 上限为 512 字节，更大的记忆应拆 key 或使用后续分块存储。缺氧和上岸脱水伤害仍交给原版机制结算，模组只根据血量/死亡事件决定是否转移记忆。

路线 B 的 Mixin 方案（规划中）可以把上面的兜底挪到 `Entity.move` 的统一拦截点；在 Mixin 落地前，用 `event::on_server_tick_end` / `on_client_tick_end` 每 tick 调用 `tickFish` 就足够覆盖 AI 鱼的移动。

---

## 10. 基线、增量编译与 Commit 升级

### 10.1 基线是什么（再强调一次）

基线 = 固定 Horizon commit + Graft/Relink 槽位 + 构建出的 `horizon-baseline.exe/map/pdb`。`.hpatch` 绑定基线 SHA-256；基线变了，旧补丁全部失效。

### 10.2 能不能只重编 300+ 模块里的一个或几个模块？

要分两层回答：

**Cargo crate 层：可以按依赖图增量重编，不是每次全量。**

- Horizon 是一个 Cargo workspace，包含很多 crate（通常约 95 个，不是 300 个 crate；300+ 可能指源文件/模块数）。
- 修改一个 crate 的源文件后，`cargo build -p horizon-official` 只会重编：
  - 被修改的 crate；
  - 以及所有依赖它的下游 crate；
  - 最后重新链接 `horizon-official.exe`。
- 没有修改、也没有受影响的 crate 会复用 `target` 里的缓存，不会重编。
- 如果修改的是 `horizon-official` 这个顶层 crate（例如只改 main.rs 里的槽位），通常只重编它并重新链接，很快。
- 如果修改的是底层 `horizon-client` / `horizon-world` 等核心 crate，它的下游很多，可能看起来像全量重编；这是依赖关系决定的，不是工具故意全编。
- 脚本设置 `CARGO_INCREMENTAL=0` 关闭的是**crate 内部的增量代码生成**，不会关闭跨 crate 的缓存复用；但 `RUSTFLAGS`/profile/features 变化会让 Cargo 认为指纹变了，从而触发大面积重编。

常用命令：

```powershell
# 只检查/构建某个 crate
cargo build --locked --profile fast -p horizon-client

# 最终必须构建顶层 exe（但只重编变化 crate + 下游）
cargo build --locked --profile fast -p horizon-official --bin horizon-official
```

**源码模块层：不能任意只重编单个 `.rs` 文件。**

- Rust 编译单位是 crate，不是单个 `.rs` 文件；改一个文件会重编它所属的 crate；
- 如果这个文件被宏展开、`include!` 或 feature 改变影响，可能触发更大范围重编；
- 如果修改影响链接符号/布局，最终 exe 必须重新链接，槽位 RVA 和 map 也会变化，所以 `relink-h` 需要新基线。

**模组层：只重编模组，不重编 Horizon。**

- 改 `my_mod/src/lib.rs`、`relink.mod.toml`、依赖关系，只需要 `relink-h build`；
- 不需要动 Cargo 的 Horizon workspace，也不需要重新编译 95 个 crate；
- 只有基线 SHA 变了才需要重新 apply/生成 moded exe（`relink-h build` 会自动带上新基线）。

### 10.3 哪些改动必须重建基线？

见 [3.4 表](#34-什么时候必须重新构建基线)：

- 槽位定义/调用点变化；
- Horizon 源码变化（包括 bridge 的 `graft_*` 实现）；
- ABI `#[repr(C)]` 或函数签名变化；
- 升级 Horizon commit；
- 修改 `-Profile`、`RUSTFLAGS`、features 等影响代码生成/符号的配置；
- 路线 B 新增/修改注入点（`graft-inject apply` 改写了 Horizon 源码）。

不需要重建基线：改模组逻辑、改模组清单、改纯 Rust facade 实现（只要不改宿主符号/ABI）、改文档/映射表。

### 10.4 怎么升级 Horizon Commit

推荐流程：

```powershell
# 1) 保存当前注入改动（如果还是手工 relink-site 注入）
cd D:\src\horizon
git diff > D:\relink-dist\relink-injection.patch

# 2) 拉取并切到新 commit（或用脚本 -Commit）
git fetch origin <new-commit>
git checkout --detach <new-commit>

# 3) 重新应用注入补丁，解决冲突
git apply D:\relink-dist\relink-injection.patch

# 4) 更新 build-baseline.ps1 的默认 -Commit 或显式传 -Commit
cd D:\dev\relink-h
powershell -ExecutionPolicy Bypass -File baseline\build-baseline.ps1 `
  -HorizonDir D:\src\horizon `
  -OutDir D:\relink-dist-new `
  -Commit <new-commit>
```

升级后必须做：

1. `relink-h doctor --baseline ... --map ...`；
2. `relink-h sites` 确认槽位数量和 site id；
3. 对所有已发布模组重新 `relink-h build`（旧 `.hpatch` 因基线 SHA 变化失效）；
4. 实机跑一遍核心路径（热键、聊天、F3、注册、事件）；
5. 如果使用路线 B：重新 `graft-inject scan`，比较签名哈希和匹配报告；校验失败就修选择器，不要强行构建；
6. 保留旧基线 + 旧补丁，确认新基线稳定后再清理。

如果不想手工维护补丁，可以把 `relink-site` 注入做成一个本地 git commit 或 `baseline/inject/` 目录脚本；路线 B 的 `graft-inject apply` 会把这步自动化。

---

## 11. Fabric → Graft 迁移方式

### 11.1 现状

- 已有 `docs/graft-fabric-api-map.yaml`：120 条映射，覆盖 Fabric API 0.170.0 的 49 个模块；
- 支持等级统计：`adapted=85`、`direct=5`、`manual=6`、`partial=24`；
- 已有 `docs/graft-api-26.3-coverage.md` 和 `docs/fabric-api-inventory.yaml`；
- `tools/java2rs` 已实现：Java 21 源码 → `no_std` Graft Rust 自动转译（`graft::java` 动态值模型 + dispatch），并生成 `report.json`/`report.md`、结构化 `graft.mixin.yaml`、`relink.mod.toml`；仅 native/Overwrite/无法解析输入保留 `MANUAL[file:line]`；
- 机器映射表：`docs/graft-java2rs-map.yaml`；
- `translate_suggestions.exe` 交互式 CLI 与 JetBrains 插件尚未实现（`java2rs` 是批处理转译实现）；
- 没有 Java 字节码兼容层，也没有完整 JVM Mixin 等价物（路线 B 还在实施前）；`java2rs` 已自动转译异常流（pending exception 槽）、匿名类捕获和 Mixin 注解抽取，真实 Route B 注入仍需 `graft-inject` 后续实现。

### 11.2 能自动/半自动迁移的部分

| Fabric 代码 | Graft 目标 | 自动化程度 |
|---|---|---|
| `Identifier` | `graft::Ident` | 高，直接替换 |
| `KeyBindingHelper.registerKeyBinding` | `graft::input::KeyBinding::register` | 高，参数适配 |
| `ServerTickEvents` / `ClientTickEvents` | `graft::event::*` / 基线 `client.tick.pre` | 中，需要改事件模型 |
| 聊天/调试文本 | `graft::chat::*` / `graft::debug::*` | 高 |
| 方块/物品注册 | `graft::registry::*Builder` | 中，需要改注册 DSL |
| 网络通道/Payload | `graft::networking::*` | 中，payload 有 256 字节上限 |
| `Entity.getDeltaMovement` / `setDeltaMovement` | 路线 B 后 `EntityRef::getDeltaMovement` / `setDeltaMovement` | 规划中；当前需要补 movement facade |
| `Mob.getNavigation().moveTo` | `MobRef::moveTo` | 规划中；对应 Horizon `mob_move_to` |
| `WorldBorder` | `WorldBorder::getBounds` | 规划中；对应 Horizon `level_world_border` |
| Mixin `@Inject/@ModifyArg` | 路线 B `#[graft::Mixin]` / `graft.mixin.yaml` | 规划中，需重写选择器 |
| 自定义实体继承 `Fish` | `struct` + `EntityPart`/`Goal` 组合 | 必须手工重写 |
| Java 反射/动态代理/内部字段 | 无直接对应；走 Accessor/宿主 API | 手工，可能不支持 |

### 11.3 推荐的迁移流程

1. **先跑映射报告**：用 `docs/graft-fabric-api-map.yaml` 对照原模组用到的每个 Fabric API / Minecraft 类，标记 `direct/adapted/partial/manual`；
2. **拆层**：把 Java 逻辑拆成“注册、事件、数据读写、AI/移动、渲染、网络、Mixin”几块，逐块迁移；
3. **先迁可编译的最小闭环**：`Ident`、热键、聊天、F3、tick、玩家/世界查询；
4. **再迁内容注册和网络**：注意启动期限制和 ABI payload 上限；
5. **AI/移动用 Goal/路线 B**：不要试图把 Java `Mob` 继承树原样搬过来；
6. **Mixin 单独处理**：每个 Mixin 注解改成路线 B 的 `target/at/kind`，不能用就标 `manual`；
7. **AI 辅助**：提供 `GraftWiki.md` + 映射表 + 模板，让 AI 逐文件转写；每步都要求列出“未映射/不支持”的符号，不允许编造 API。

### 11.4 为什么不能一键全自动

- Java 是面向对象、有继承/泛型/反射/JVM 内存模型；Rust 是组合/trait/所有权/`no_std`；
- Fabric Mixin 是运行时字节码改写，Graft 路线 B 是构建期源码插桩，语义不能 1:1 翻译；
- Horizon 的实体、渲染、网络、注册表内部结构和 Minecraft Java 不完全相同；
- 因此 `translate_suggestions` 的目标是“给出确定性建议 + 支持等级 + 缺口列表”，不是保证一键生成可运行模组。

### 11.5 `tools/java2rs` 自动转译器与 `graft::java` 运行时

`tools/java2rs` 现在是仓库内的真实批处理工具（不是文档规划）：

```bash
python3 tools/java2rs/main.py <java-source-root> -o <out-dir>
python3 tools/java2rs/stress_suite.py --repo "$PWD" --src <stress-src> --out <stress-out>
```

- **前端**：`lexer.py` + `parser.py`（Java 21 递归下降解析，含 record/enum/switch 模式/lambda/匿名类/text block），在 9 个压测模组共 **3,212 个 `.java` 文件**上解析成功 0 失败；
- **后端**：`translator.py` 生成 `no_std` Rust：每个类/内部类/匿名类 → `src/classes/<fqcn>.rs`；方法统一 `fn method(this: JVal, __jargs: &[JVal]) -> JVal`；`lib.rs` 提供 `__graft_dispatch`、`graft_mod_init`、`graft_mod_shutdown`，并按 `fabric.mod.json` entrypoints 调用 `onInitializeClient`/`onInitialize`；
- **运行时**：`crates/graft-api/src/java_compat.rs` 影射 `graft::java`，`JVal`（`#[repr(C)]`, `Copy`）承载 Java 基本类型/字符串/对象/数组/lambda/method ref/ident；静态对象/数组/map 表固定容量，无堆分配，适配 `no_std`；
- **自动桥接**（详见 `docs/graft-java2rs-map.yaml`）：`ClientTickEvents`/`ServerTickEvents` → `jOnClientTick`/`jOnServerTick` → `graft::event::*`；`KeyBindingHelper.registerKeyBinding`/`new KeyBinding` → `jRegisterKeyBinding` → `graft::input::KeyBinding`；玩家聊天/overlay → `chat::send_str`/`debug::overlay_line`；`Minecraft.getInstance`/`Identifier`/`Text`/`FabricLoader`/常用 JDK 集合与数学方法；
- **自动语法转译（2026-12-29 扩展）**：
  - `throw` / `try` / `catch`（含 multi-catch）/ `finally` / try-with-resources 自动降级到 `graft::java` pending exception 槽（`jThrow`/`jExceptionPending`/`jTakeException`/`jExceptionMatches`），逐语句插入显式异常传播检查，catch 支持项目异常与 JDK `getMessage`/`toString`；
  - 匿名内部类自动捕获外层 effectively-final 局部变量与外部 `this`（`__cap_*` 字段，`jRawObj` → 装填捕获 → `jInit`），支持外层字段/方法访问与 `Outer.this`；
  - `@Mixin`/`@Inject`/`@Redirect`/`@ModifyArg`/`@ModifyVariable`/`@WrapOperation`/`@Shadow`/`@Accessor`/`@Invoker`/`@Unique` 等注解自动解析为结构化 `graft.mixin.yaml`（`target_classes`/`target_selectors`/`kind`/`method`/`descriptor`/`at`/`handler`/`options`），不再逐条标 `MANUAL`；
- **保留的人工项**：`MANUAL[relative/File.java:line]` + `//   JAVA: <原行>` 只用于真正需要宿主或显式确认的部分。当前压测剩余 346 项：`native-method`（338，全部 MCEF JNI）、`mixin-Overwrite`（8，Baritone 1 + ViaFabricPlus 7，路线 B 默认拒绝需显式启用）；相比上一版 6,088 项减少 94.3%；
- **外部动态调用**：未识别的 Minecraft/Fabric 方法保持 `jCall`/`jStaticCall` 动态桩并计入 `bridge_dynamic_symbols` 与 Top 列表，不阻止编译，待逐项接 Graft bridge 或补人工重写；
- **压测结果（2026-12-29）**：9 个模组（简单组 DynamicCrosshair、MiniHUD、Tweakeroo、Carpet、Baritone、JourneyMap、Jade；困难组 ViaFabricPlus、MCEF）全部转译并 **9/9 通过 `rustc --edition 2024 --crate-type lib --emit=metadata`**：4,152 类型、20,847 方法、615,613 行 Rust、3,067 次 Fabric/Graft 自动映射调用；自动转译 1,768 个 try/catch/finally、1,212 个 throw、210 个匿名类捕获、3,421 条 Mixin YAML 条目；`stress-out/stress-summary.json` 保留逐模组统计；
- **边界**：这是可编译的自动转译骨架，不代表实机可直接运行；Mixin 路线 B 槽位（`graft-inject scan/apply`）、真实 Horizon bridge 仍需后续实现。`cargo test -p graft-api` 共 21 个测试全过（新增异常槽与 `jRawObj`/`jInit` 2 项）。

---

## 12. 常见问题与排错

### 12.1 为什么 `relink-h build` 报“未解析外部符号”？

检查：

- 模组引用的 `graft_*` 宿主符号是否真的在基线 `.map` 中；
- 是否忘了传 `--map`；
- 是否把 `graft_abi` 内部符号直接当宿主函数调用；
- 跨模组调用的函数是否在对方 `[[export]]` 里声明，并且对方已加入 `--mod`。

### 12.2 为什么基线的 `sites` 数量是 0？

- 没在 Horizon 源码里注入 `relink-site`；
- `define_site!` 定义了但没被调用，被链接器 `/OPT:REF` 移除；
- 检查 `baseline\windows-build.md` 第 3 节；
- 可临时加 `-AllowMissingSlots` 只构建未插桩基线，但模组无法挂 Hook。

### 12.3 为什么改模组后旧 `.hpatch` 不能用了？

- 基线 exe 的 SHA-256/大小/image base/节布局变了；
- 必须用当前基线重新 `relink-h build` 生成新 `.hpatch`；
- 如果只是改了模组源码，基线没变，重新 build 即可。

### 12.4 为什么 `cargo build` 重编很多 crate？

- 改了底层 crate，所有依赖它的下游都要重编；
- 改了 `RUSTFLAGS`、profile、features，Cargo 指纹变化，会大面积重编；
- 8 GB 机器内存不足时会用页面文件换时间，看起来“卡住”不等于失败；看任务管理器 Committed 是否接近上限。

### 12.5 能不能只用 `relink-h build` 不构建基线？

- 做合成基线自测（Linux 云主机）可以：`./scripts/selftest.sh` 和 `./scripts/graft-selftest.sh`；
- 真正跑 Horizon 必须先在 Windows 上构建一次真实基线；
- 当前云主机（3 GB 内存）不能完成完整 Horizon workspace 构建。

### 12.6 AI 写的代码编译不过怎么办？

- 把完整错误信息贴给 AI，不要只贴一行；
- 要求它只使用 `templates/graft-demo` 中出现过的 API 和 `docs/graft-api-26.3-coverage.md` 中存在的模块；
- 检查是否误用了 `std`、`unwrap()`、`String`、`Vec`、Java 类名、Fabric API 名；
- 如果 AI 编造了函数，要求它先列出“当前 Graft 缺失的 API”，再决定是否改用现有 API 或走路线 B 注入。

### 12.7 路线 B 现在能用吗？

- 当前仓库已经记录设计文档 `docs/graft-mixin-route-b-design.md`；
- `graft-inject` 工具尚未实现；现在实际可用的注入方式仍然是基线预先声明的 `relink-site` 槽位；
- 等等 Phase 1（scan 匹配报告）和 Phase 2（源码改写 + 合成基线验证）落地后再使用 `#[graft::Mixin]` 语法。

## 13. 发布你的模组：怎么让别人加载

先给结论：普通玩家可以使用预构建的 **Graft 运行时包 + 命令行启动器**，不需要安装 Rust 或现场重建基线；模组作者仍需在开发机构建 `.hpatch`。如果接收者使用自己的 Horizon 基线，则要么拿到与该基线匹配的 `.hpatch` 并执行 `relink-h apply`，要么拿到模组源码后用 `relink-h build` 重新构建。下面分别说明。

### 13.1 先搞清楚别人“拿到什么才能跑”

`relink-h build` 的产物是 **`.hpatch` 补丁文件**，不是独立 exe。`.hpatch` 里存的是：

- 你模组编译出的机器码（放进新节 `.relink`）；
- 补丁要写入的基线槽位与跳转位置；
- **基线的 SHA-256**（用来确认补丁和 exe 是同一份基线）；
- 模组依赖、加载顺序、资源等元数据。

运行时需要三样东西同时在接收者电脑上：

1. 一份**完全相同的基线 `horizon-baseline.exe`**（SHA-256 必须一致，否则 `apply` 会拒绝）；
2. `relink-h.exe`（Windows 上用同一个 CLI 生成 moded exe）；
3. 你的 `.hpatch`（或源码，让对方现场 `build`）。

由 `apply` 生成的 `horizon-moded.exe` 才是最终能启动的游戏。基线 exe 本身不会被修改。

### 13.2 方式 A：直接发 `.hpatch`（最简单，要求同基线）

**适合：** 你确定对方手里有与你完全相同的基线（例如你把自己构建的基线 exe、`.hpatch`、`relink-h.exe` 一起打包发给朋友）。

你这边先生成补丁：

```powershell
cd D:\relink-h-graft
.\target\release\relink-h.exe build `
  --baseline D:\relink-h-work\relink-dist\horizon-baseline.exe `
  --map D:\relink-h-work\relink-dist\horizon-baseline.map `
  --mod templates\graft-demo `
  --api-lib-dir target\x86_64-pc-windows-msvc\release `
  --out dist\my-fish.hpatch `
  --verify
```

接收者拿到 `horizon-baseline.exe`、`relink-h.exe`、`my-fish.hpatch` 后：

```powershell
.\relink-h.exe apply `
  --baseline .\horizon-baseline.exe `
  --patch .\my-fish.hpatch `
  --out .\horizon-moded.exe `
  --verify `
  --launch
```

要点：

- `--verify` 会重新校验补丁与基线；第一次给别人用建议保留；
- 不带 `--launch` 就只生成 `horizon-moded.exe`，让对方自己启动；
- `horizon-moded.exe` 需要和游戏运行目录（`relink-dist` 里原有的资源、DLL 等）放在一起，不能只把这个 exe 单独拷到空目录；
- 如果对方启动后报基线校验失败，99% 是 exe 版本不一致（SHA-256 不同），不是补丁坏了。

### 13.3 方式 B：发源码，让对方针对自己的基线重新 build（最稳）

**适合：** 对方已经按[第 4 节](#4-从零开始第一次构建-graft-模组工作区)搭好了自己的 Horizon 基线，或者你们要长期协作、各自会升级 horizon commit。

因为 `.hpatch` 绑定了基线 SHA，只要对方的基线与你不同，旧补丁就不能用。此时你应该发布**源码包**，而不是只发 `.hpatch`：

```text
my-fish/
  relink.mod.toml        # 模组 id、版本、依赖、声明用到的槽位
  src/
    lib.rs               # 模组源码
  relink.lock            # （可选）由 relink-h resolve 生成的依赖/顺序锁
  README.md              # 说明目标 Horizon commit、槽位要求、构建命令
```

对方构建：

```powershell
.\relink-h.exe build `
  --baseline D:\your-baseline\horizon-baseline.exe `
  --map D:\your-baseline\horizon-baseline.map `
  --mod D:\path\to\my-fish `
  --api-lib-dir D:\relink-h-graft\target\x86_64-pc-windows-msvc\release `
  --out D:\out\my-fish.hpatch `
  --verify
```

如果模组只需要标准的 `client.register` / `client.tick.pre` 等槽位，而对方基线已经声明了这些槽位，就能直接编出来；如果对方基线没有你声明的槽位，`relink-h build` 会明确报错：

```text
error: mod "my_fish" hooks site "client.tick.pre", but the baseline declares no such site.
```

这说明对方需要更新基线（重新构建，包含对应槽位），不是改模组代码能解决的。

### 13.4 发布包目录建议

不管你选哪种方式，给别人的发布包建议长这样，避免对方缺东西：

```text
my-fish-release/
  README.md                  # 版本、目标 Horizon commit、构建/安装步骤
  mod/                       # 源码发布必带
    relink.mod.toml
    src/lib.rs
    relink.lock
  patches/                   # .hpatch 发布时带
    my-fish.hpatch
  SHA256SUMS.txt             # 所有发布文件的 sha256
```

README 里至少写清四件事：

1. 模组 id、版本、作者；
2. 目标 Horizon commit（例如 `aa3b2806e9b0b857774d1360f760c90649a315`）和基线 SHA-256 前 16 位；
3. 需要哪些槽位（看 `relink.mod.toml`）；
4. 构建/安装命令（照抄[13.2](#132-方式-a直接发-hpatch最简单要求同基线)或[13.3](#133-方式-b发源码让对方针对自己的基线重新-build最稳)）。

### 13.5 多个模组一起加载

有两种方式。

**方式一：构建期合成一个 bundle（推荐用于发布整合包）。** 一个 `.hpatch` 可以包含多个模组，构建时重复 `--mod`，`resolve` 会读取各模组的 `relink.mod.toml` 做依赖、冲突和加载顺序求解：

```powershell
.\relink-h.exe build `
  --baseline ...\horizon-baseline.exe `
  --map ...\horizon-baseline.map `
  --mod ...\my-fish `
  --mod ...\my-hud `
  --api-lib-dir ...\release `
  --out ...\bundle.hpatch `
  --verify
```

**方式二：玩家 `mods\` 中放多个独立 `.hpatch`。** 新版启动器会读取每个补丁内嵌的可重链接对象和已解析基线符号，按依赖/加载顺序在本机重新链接成临时 bundle，再写入缓存。也可以在发布前用 CLI 预合并：

```powershell
.\relink-h.exe merge `
  --baseline ...\horizon-baseline.exe `
  --patch ...\fish.hpatch `
  --patch ...\hud.hpatch `
  --out ...\bundle.hpatch `
  --apply-out ...\horizon-moded.exe `
  --verify
```

同一槽位的多订阅规则：

- 清单中的 `priority` 越小越先执行；相同优先级按依赖求解后的模组顺序和符号名稳定排序。
- 普通通知槽位默认使用 `dispatch = "all"`：所有订阅者都会被调用，最后一个返回值作为槽位结果。
- 取消/覆盖类槽位可在 `[[hook]]` 上声明 `dispatch = "first_handled"`：按顺序调用，某个订阅者返回非零即短路；全部返回零时调用基线默认函数。
- 同一槽位不能混用 `all` 与 `first_handled`；`before/after` 钩子级排序暂未启用，当前请使用 `priority` 和模组依赖顺序。
- 多订阅表需要 `relink-site` ABI v2。旧基线（ABI v1）仍支持单订阅，但同一槽位出现多个订阅者时会要求重编基线。

限制：

- 独立补丁必须由带 link bundle 的新版 `relink-h build` 生成；旧版“只有最终机器码”的 `.hpatch` 不能安全移位合并，仍需构建期合成或重新构建。
- 目前没有运行时热插拔：增删补丁后启动器会重新合并并刷新缓存。

### 13.6 开箱即用运行时包与 GitHub Release

`scripts/pack-runtime.ps1` 会把以下内容整理成可直接压缩分发的目录：

- `horizon-baseline.exe` 与 `runtime.json`（含基线 SHA-256、大小、Horizon 版本和 commit）；
- `graft-launcher.exe` 与 `start-graft.cmd`；
- 一个组合补丁 `mods\bundle.hpatch`，或使用 `-AllowNoPatch` 生成不含模组的通用底座；
- Horizon `resources\` 和带 `horizon-mod.toml` 的模组资源目录；
- 自动生成 zip 与 `<zip>.sha256`。

在 Windows 打包机上，先确保启动器是最新代码；如果要发布多个模组，先把它们合成一个补丁：

```powershell
cd D:\relink-h-graft
$env:CARGO_HOME = "D:\rust\cargo"
$env:RUSTUP_HOME = "D:\rust\rustup"
$env:Path = "D:\rust\cargo\bin;$env:Path"

cargo build --release -p graft-launcher

$dist = "D:\relink-h-work\relink-dist"
.\target\release\relink-h.exe build `
  --baseline "$dist\horizon-baseline.exe" `
  --map "$dist\horizon-baseline.map" `
  --mod templates\graft-demo `
  --mod templates\mod-sounds `
  --api-lib-dir target\x86_64-pc-windows-msvc\release `
  --out "$dist\graft-bundle.hpatch" `
  --apply-out "$dist\horizon-moded.exe" `
  --verify
```

打包“固定模组组合”的玩家运行时：

```powershell
.\scripts\pack-runtime.ps1 `
  -Workspace D:\relink-h-work `
  -RuntimeId 26.3-r2 `
  -HorizonVersion 26.3 `
  -Patch D:\relink-h-work\relink-dist\graft-bundle.hpatch `
  -DevMods D:\relink-h-work\relink-dist\sounds-assets `
  -Commit <Horizon commit>
```

打包“不含具体模组”的通用底座（玩家之后把唯一一个组合 `.hpatch` 放进 `mods\`）：

```powershell
.\scripts\pack-runtime.ps1 `
  -Workspace D:\relink-h-work `
  -RuntimeId 26.3-base-r2 `
  -AllowNoPatch
```

产物默认在：

```text
D:\relink-h-work\dist\GraftRuntime-26.3-r2\
D:\relink-h-work\dist\GraftRuntime-26.3-r2.zip
D:\relink-h-work\dist\GraftRuntime-26.3-r2.zip.sha256
```

上传到 GitHub Release 时，建议使用独立的 runtime tag，避免和源码版本混淆：

```powershell
gh release create runtime-26.3-r2 `
  D:\relink-h-work\dist\GraftRuntime-26.3-r2.zip `
  D:\relink-h-work\dist\GraftRuntime-26.3-r2.zip.sha256 `
  --repo QiuJunawa/relink-h `
  --title "Graft Runtime 26.3-r2" `
  --generate-notes
```

启动器支持在 `mods\` 中放置多个由新版工具生成的 `.hpatch`，并在首次启动或补丁变化时自动重新链接合并；多个模组也可以按 `priority` 订阅同一个 ABI v2 槽位。如果补丁来自旧版工具、缺少 link bundle，或多订阅槽位仍使用 ABI v1 基线，启动器会给出明确错误。发布固定整合包时，仍推荐用多个 `--mod` 或 `relink-h merge` 预合成一个 bundle。资源包目录（含 `horizon-mod.toml`）可以和补丁并存。

> **合规边界：** Graft / Relink-H 自身代码采用与 Horizon 官方一致的 LGPL-3.0-or-later（见仓库 `LICENSE`）。完整运行时里包含的 Horizon 基线 exe 属于 Horizon 的 LGPL-3.0-or-later 作品，游戏资源属于 Mojang/Microsoft；分发时须随附许可证与对应源码（LGPL 要求允许接收者对库部分修改并重新链接），且不要分发不属于你的游戏资源。不确定时，Release 只上传 Graft 自身代码、`.hpatch`、SHA-256 和构建说明，让玩家使用自己的 Horizon 文件生成运行时。

### 13.7 合规、安全与常见坑

- **不要分发 Horizon 原版 exe 或 `horizon-moded.exe` 作为“模组”**。Horizon 产物受其许可约束；分发 moded exe 等于把游戏本体一起发了。只分发你自己的源码 / `.hpatch`，并让接收者自己准备基线。
- **`.hpatch` 目前没有数字签名**，内容是明文 JSON 内嵌机器码。只从可信来源拿补丁；不放心就先在你自己的机器上 `relink-h apply --verify` 检查。
- **`.hpatch` 不是跨基线通用的**。换了 Horizon commit、改了桥接/槽位、改了 profile 或 RUSTFLAGS，都要让接收者重新 build，或重新发对应的 `.hpatch`。
- **接收者不需要 Rust 工具链**（方式 A），但需要 `relink-h.exe`；如果对方没有 CLI，就发源码让对方按第 4 节生成。
- **不要把基线 SHA 写死成“最新版”**。每次发布前重新算一次 `Get-FileHash horizon-baseline.exe -Algorithm SHA256`，写进 README 和 `SHA256SUMS.txt`。
- **发布前先自测**：在一台干净目录里只放 `horizon-baseline.exe`、`relink-h.exe`、`.hpatch` 和运行资源，跑一遍 `apply --verify --launch`，确认离开你的开发目录也能启动。
- **运行时合并只支持 linkable `.hpatch`**：`graft-launcher` 会合并 `mods/` 中由新版工具生成的补丁并缓存 moded exe；旧版最终补丁、基线符号不一致或缺少对象/清单时不能安全合并，请在构建侧重新生成或合成 bundle。

---

## 附录：相关文件

- `README.md`：Relink-H 加载器、CLI、`.hpatch` 格式、槽位协议、自测说明
- `baseline/windows-build.md`：Windows 8 GB 机器构建基线完整指南
- `docs/graft-api-fabric-design.md`：Graft 接口层设计（Fabric 语义对齐）
- `docs/graft-host-bridge-guide.md`：ABI v2 宿主接入指南
- `docs/graft-fabric-api-map.yaml`：Fabric → Graft 机器可读映射表（120 条）
- `docs/fabric-api-inventory.yaml`：Fabric API 0.170.0 模块/类型清单
- `docs/graft-api-26.3-coverage.md`：49 个模块覆盖表
- `docs/graft-mixin-route-b-design.md`：路线 B 源码插桩设计
- `templates/graft-demo/`：可编译最小 Graft 模组
- `scripts/graft-selftest.sh`：Linux 合成基线端到端自测
