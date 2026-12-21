## Relink-H（暂定名）开发包 v0.1.0

> 名称说明：本加载器的正式名称尚未定稿，本版本及文档暂以项目代号 Relink-H 指代。

本开发包提供面向 Horizon（Minecraft Java 26.3 Rust 重写版）的深层模组加载器源码、模组模板、Horizon 桥接模组、模组加载前置界面覆盖层与 Windows 构建脚本。

### 包内内容

- `crates/`：`relink-h` 命令行工具与 `relink-site` 基线侧槽位 SDK。
- `templates/`：`mod-hello`、`mod-extra`、`mod-sounds` 模板及合成基线。
- `scripts/`：端到端自测脚本与独立 Python 校验器。
- `baseline/`：Windows 构建 Horizon 基线说明与脚本。
- `extras/horizon/bridge/`：Horizon 内置桥接模组 `relink-bridge` 源码。
- `extras/horizon/boot-screen/`：Relink 模组加载前置界面的源码覆盖层、同步脚本与说明。
- `extras/horizon/scripts/`：Windows 构建、启动脚本与离线验证资料。

### 说明

- 源码仓库：<https://github.com/QiuJunawa/relink-h>
- 本开发包不包含 Horizon 上游源码，也不包含 `sounds-assets` 资源目录。
- 当前版本在 Linux 云主机完成工具链自测；真实 Horizon 基线的 Windows 构建与实机运行仍需按文档在本地完成。
