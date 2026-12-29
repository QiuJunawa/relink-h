# Relink-H（暂定名）开发包 v0.1.2

> **名称说明**：本加载器的正式名称尚未定稿。本开发包及配套文档暂以项目代号 **Relink-H** 指代，最终名称以正式发布为准。

## 包内内容

| 路径 | 说明 |
|---|---|
| `crates/` | 加载器核心：`relink-h` 命令行工具、`relink-site` 基线侧槽位 SDK、`graft-launcher`、`graft-abi`、`graft-api`（库名 `graft`）与 `graft-mock-host` |
| `tools/java2rs/` | **Java 21 → Graft `no_std` Rust 自动转译器**源码、CLI（`main.py`）、压测驱动与完整文档 |
| `bin/java2rs.pyz` | java2rs 独立可执行程序（单文件 Python zipapp，需 Python 3.9+）；`bin/java2rs` / `bin/java2rs.cmd` 为等价包装脚本 |
| `templates/` | 模组模板：`mod-hello`、`mod-extra`、`mod-sounds`、`graft-demo`（Fabric 形状接口层）及合成基线 |
| `scripts/` | 端到端自测脚本、DevKit 打包脚本与独立 Python 校验器 |
| `baseline/` | Windows 下构建 Horizon 基线的说明与 PowerShell 脚本 |
| `extras/horizon/bridge/` | Horizon 内置桥接模组 `relink-bridge` / `relink-mouse-bridge` 等源码 |
| `extras/horizon/boot-screen/` | Relink 模组加载前置界面源码覆盖层、同步脚本与说明 |
| `extras/horizon/scripts/` | Windows 构建脚本（含 `pack-runtime.ps1` 纯运行时打包入口）、启动脚本与离线验证资料 |
| `docs/` | Graft 接口层、Fabric 映射表、launcher、java2rs 映射表、Mixin 路线 B 设计与各 ABI 说明 |

## java2rs 快速使用

```bash
# 方式一：直接运行 DevKit 内的单文件程序
python3 bin/java2rs.pyz <java-source-root> -o <out-dir>

# 方式二：从源码运行
python3 tools/java2rs/main.py <java-source-root> -o <out-dir>
```

输出 `src/lib.rs`、`src/classes/**.rs`、`graft.mixin.yaml`、`relink.mod.toml`、`report.json` / `report.md`；无法自动等价的内容会在生成 Rust 注释中标记 `// MANUAL[文件:行号]` 并在报告中汇总。详见 `tools/java2rs/README.md`。

## 快速校验

需要 Rust 工具链（已安装 `x86_64-pc-windows-msvc` 目标）、Python 3（可选）与 `objdump`（可选）：

```bash
cargo test
cargo build --release
./scripts/selftest.sh
```

## 相关链接

- 源码仓库：<https://github.com/QiuJunawa/relink-h>
- 开发包 Release：<https://github.com/QiuJunawa/relink-h/releases/tag/v0.1.2>
- 开发包不包含 Horizon 上游源码，也不包含 `sounds-assets` 资源目录；Horizon 源码与资源需按 `extras/horizon/boot-screen/README-boot-screen.md` 与 `baseline/windows-build.md` 的说明从对应来源准备。
