# Relink-H（暂定名）开发包 v0.1.0

> **名称说明**：本加载器的正式名称尚未定稿。本开发包及配套文档暂以项目代号 **Relink-H** 指代，最终名称以正式发布为准。

## 包内内容

| 路径 | 说明 |
|---|---|
| `crates/` | 加载器核心：`relink-h` 命令行工具与 `relink-site` 基线侧槽位 SDK |
| `templates/` | 模组模板：`mod-hello`、`mod-extra`、`mod-sounds` 及合成基线 |
| `scripts/` | 端到端自测脚本与独立 Python 校验器 |
| `baseline/` | Windows 下构建 Horizon 基线的说明与 PowerShell 脚本 |
| `extras/horizon/bridge/` | Horizon 内置桥接模组 `relink-bridge` 源码（Sounds / AppleSkin 槽位） |
| `extras/horizon/boot-screen/` | Relink 模组加载前置界面源码覆盖层、同步脚本与说明 |
| `extras/horizon/scripts/` | Windows 构建脚本、启动脚本与离线验证资料 |
| `docs/relink-sounds-abi.md` | Sounds 移植使用的 ABI 说明 |

## 快速校验

需要 Rust 工具链（已安装 `x86_64-pc-windows-msvc` 目标）、Python 3（可选）与 `objdump`（可选）：

```bash
cargo test
cargo build --release
./scripts/selftest.sh
```

## 相关链接

- 源码仓库：<https://github.com/QiuJunawa/relink-h>
- 开发包 Release：<https://github.com/QiuJunawa/relink-h/releases/tag/v0.1.0>
- 开发包不包含 Horizon 上游源码，也不包含 `sounds-assets` 资源目录；Horizon 源码与资源需按 `extras/horizon/boot-screen/README-boot-screen.md` 与 `baseline/windows-build.md` 的说明从对应来源准备。
