## Relink-H（暂定名）开发包 v0.1.2

> 名称说明：本加载器的正式名称尚未定稿，本版本及文档暂以项目代号 Relink-H 指代。

本版本在 v0.1.0 开发包的基础上加入 **java2rs（Java 21 → Graft `no_std` Rust 自动转译器）**，并同步 Graft API / 启动器 / 多补丁合并 / 纯运行时打包等更新。

### 新增与更新

- **java2rs 自动转译器**（`tools/java2rs/`，独立程序 `bin/java2rs.pyz`）：
  - 解析 Java 21 源码并生成可编译的 Graft `no_std` Rust 模组骨架（`JVal` 统一值模型、`graft_mod_init` / dispatch / entrypoints）。
  - 自动转译异常流（`try/catch/finally`、`throw`）、匿名内部类捕获、lambda、泛型/record/enum/switch 表达式，以及 Mixin 注解 → 结构化 `graft.mixin.yaml`。
  - 9 个模组压测（MiniHUD、Tweakeroo、Carpet、Baritone、JourneyMap、DynamicCrosshair、Jade、ViaFabricPlus、MCEF）：3,212 个 Java 文件全部解析，9/9 通过 `rustc --emit=metadata` 编译；MANUAL 人工项从 6,088 降到 346（-94.3%，仅剩 338 个 MCEF JNI native 与 8 个 `@Overwrite`）。
  - 单独提供 `java2rs-v0.1.2.zip`（内含 `java2rs.pyz`、Windows `.cmd` / POSIX 包装脚本、README 与许可证）。
- **Graft 接口层**：`graft-abi`（ABI v2 通用 `graft_host_call` 分发器）+ `graft-api`（Fabric 形状接口、异常槽 / `jThrow` / `jRawObj` / `jInit` 运行时支持）+ `graft-mock-host`；Fabric 49 模块映射表见 `docs/graft-fabric-api-map.yaml`。
- **Graft 启动器与多补丁**：`graft-launcher` 支持多 `.hpatch` 的 `link_bundle` 对象级重链接（`relink-h merge`），同一 slot 支持 ABI v2 分发表。
- **打包与构建**：`scripts/pack-runtime.ps1` 支持 `-NoPatch` / `-NoResources` / `-NoDevMods`（含零模组纯运行时打包入口）；Windows 构建脚本与 Mixin 路线 B 设计文档（`docs/graft-mixin-route-b-design.md`）。
- **许可证**：仓库切换为 LGPL-3.0-or-later，与 Horizon 官方保持一致。

### 资产内容

- `relink-h-devkit-v0.1.2.zip`：完整 DevKit（`crates/`、`tools/java2rs/`、`bin/java2rs.pyz`、`templates/`、`scripts/`、`baseline/`、`extras/`、`docs/`、README / DEVKIT / 许可证）。
- `java2rs-v0.1.2.zip`：java2rs 独立程序包（Python 3.9+，单文件 zipapp）。
- `SHA256SUMS.txt`：上述资产的 SHA-256 校验值。

### 说明

- 源码仓库：<https://github.com/QiuJunawa/relink-h>
- 本开发包不包含 Horizon 上游源码，也不包含 `sounds-assets` 资源目录；Horizon 源码与资源需按 `extras/horizon/boot-screen/README-boot-screen.md` 与 `baseline/windows-build.md` 的说明从对应来源准备。
- java2rs 的压测是“结构转译 + 可编译骨架”验证，真实运行仍需按 `report.md` 接入 Graft 宿主 bridge 并实现 Mixin 路线 B 槽位。
