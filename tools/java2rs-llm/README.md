# java2rs-llm — 带 LLM 辅助转译的 java2rs 副本

这是 `tools/java2rs` 的独立副本：**离线确定性转译流程与原版完全一致**，额外增加可选的 **LLM 辅助转译**。LLM 是后处理步骤，不会改变原有解析/转译结果；未配置 URL 时不会联网。

## 快速用法

```bash
# 1) 离线模式：支持 Java 源码目录 / 单个 .jar / 含多个 .jar 的目录
python3 tools/java2rs-llm/main.py <java-source-root | mod.jar | jar-dir> -o <out-dir>

# 2) LLM 辅助模式：必须提供你自己的 AI 接口 URL
python3 tools/java2rs-llm/main.py <java-source-root | mod.jar | jar-dir> -o <out-dir> \
  --llm-url https://api.example.com/v1/chat/completions \
  --llm-key "$MY_AI_KEY" \
  --llm-model your-model-name

# 3) 转译完成后自动打包 .hpatch（调用 relink-h build；额外参数见下表）
python3 tools/java2rs-llm/main.py D:\relink-h-work\jar\mod.jar -o D:\relink-h-work\ReTransOut \
  --hpatch \
  --hpatch-baseline D:\relink-h-work\baseline\horizon.exe \
  --hpatch-map D:\relink-h-work\baseline\horizon.map \
  --hpatch-api-lib-dir D:\relink-h-work\graft\target\x86_64-pc-windows-msvc\release \
  --hpatch-verify
```

> 输入是 `.jar` 或 jar 目录时，会先用 CFR 自动反编译为 `_sources/` 下的 Java，再按 jar 逐个转译（多 jar 时输出到 `<out>/<jar名>/`，并生成 `jar-batch-summary.json` 和顶层 `report.md`）；首次需要联网下载一次 `cfr-0.152.jar` 到用户缓存，也可用 `--jar-cfr` 指定本地 CFR。

`--llm-url` 支持两种写法：

- 完整 OpenAI 兼容地址：`https://host/v1/chat/completions`（或带查询参数的 Azure 地址）
- Base URL：`https://host/v1`、`https://host`、`http://localhost:11434`，会自动补 `/chat/completions` 或 `/v1/chat/completions`

只要传了 `--llm-url` 就会开启 LLM 后处理；也可以只传 `--llm` 并通过环境变量提供 URL。接口按通用 **OpenAI Chat Completions** 协议调用（`POST`，`messages` + `model`），可接 OpenAI、DeepSeek、Ollama、vLLM、LM Studio、OneAPI 等兼容服务。

## 配置项

| 参数 | 环境变量 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `--llm` | — | 关 | 开启 LLM 后处理（有 `--llm-url` 时自动开启） |
| `--llm-url URL` | `J2R_LLM_URL` | 无（必填） | 自己的 AI 接口 URL |
| `--llm-key KEY` | `J2R_LLM_KEY` / `J2R_LLM_API_KEY` / `LLM_API_KEY` / `OPENAI_API_KEY` | 空 | API Key；本地免鉴权服务可留空 |
| `--llm-model MODEL` | `J2R_LLM_MODEL` | `gpt-4o-mini` | 模型名称 |
| `--llm-auth-header` | `J2R_LLM_AUTH_HEADER` | `Authorization` | 鉴权头名称 |
| `--llm-auth-prefix` | `J2R_LLM_AUTH_PREFIX` | `Bearer ` | 鉴权值前缀 |
| `--llm-timeout` | `J2R_LLM_TIMEOUT` | `60` 秒 | 单次请求超时 |
| `--llm-temperature` | — | `0.1` | 采样温度 |
| `--llm-max-tokens` | — | `1024` | 传给模型的 `max_tokens`，`<=0` 时不传 |
| `--llm-max-items` | — | `200` | 每次最多处理多少条 MANUAL，`0` 表示不限 |
| `--llm-retries` | — | `1` | 408/429/5xx/网络错误重试次数 |
| `--llm-no-cache` | — | 关 | 禁用 `.java2rs-llm-cache.json` 缓存 |
| `--jar-cfr PATH` | `J2R_CFR_JAR` | 自动下载/缓存 | 指定 `cfr-0.152.jar` |
| `--jar-java PATH` | `J2R_JAVA` / `JAVA_HOME` | 自动探测 | 反编译使用的 `java` 可执行文件 |
| `--jar-timeout SEC` | — | `300` | 单个 jar 的 CFR 反编译超时 |
| `--merge-jars` | — | 关 | 把一个目录里的多个 jar（含依赖模组，例如 litematica + malilib）合并成一个机器码模组转译 |
| `--hpatch` | — | 关 | 转译后自动调用 `relink-h build` 打包 `.hpatch`（任意 `--hpatch-*` 参数也会隐式开启） |
| `--hpatch-baseline EXE` | `J2R_HPATCH_BASELINE` | 无（开启时必填） | 传给 `relink-h build --baseline` 的基线 exe |
| `--hpatch-out PATH` | `J2R_HPATCH_OUT` | `<out>/<mod_id>.hpatch` | 单个模组可为文件路径；批量 jar 必须为目录（输出 `<dir>/<mod_id>.hpatch`） |
| `--hpatch-map FILE` | `J2R_HPATCH_MAP` | 无 | 可选，传给 `relink-h build --map` 的基线符号表 |
| `--hpatch-relink-h EXE` | `J2R_RELINK_H` | 自动查找 `PATH` / 当前目录及上级的 `relink-h.exe`、`target/release`、`relink-dist` | `relink-h` 可执行文件 |
| `--hpatch-api-lib-dir DIR` | `J2R_GRAFT_API_LIB_DIR` | 自动查找 `target/<triple>/release` 等 | 含 `libgraft.rlib` 与 `libgraft_abi.rlib` 的目录（传给 `--api-lib-dir`） |
| `--hpatch-rustc EXE` | `J2R_RUSTC` | `PATH` 中的 `rustc`，再找 `~/.cargo/bin/rustc.exe` | 传给 `relink-h build --rustc` |
| `--hpatch-target TRIPLE` | `J2R_HPATCH_TARGET` | `x86_64-pc-windows-msvc` | 传给 `relink-h build --target` |
| `--hpatch-edition EDITION` | `J2R_HPATCH_EDITION` | `2024` | 传给 `relink-h build --edition` |
| `--hpatch-obj-dir DIR` | `J2R_HPATCH_OBJ_DIR` | `<mod>/.relink/obj` | 编译中间 `.obj` 目录；批量时为 `<DIR>/<mod_id>` |
| `--hpatch-apply-out PATH` | `J2R_HPATCH_APPLY_OUT` | 无 | 传给 `relink-h build --apply-out`；单个为 exe 路径或目录，批量必须为目录 |
| `--hpatch-verify` | — | 关 | 传给 `--verify`；未给 `--hpatch-apply-out` 时自动生成同目录 `<补丁名>-moded.exe` 并校验 |
| `--hpatch-keep-aslr` | — | 关 | 传给 `relink-h build --keep-aslr` |
| `--hpatch-timeout SEC` | `J2R_HPATCH_TIMEOUT` | `600` | 单次 `relink-h build` 超时时间 |

环境变量示例：

```bash
export J2R_LLM_URL="http://127.0.0.1:11434/v1/chat/completions"
export J2R_LLM_MODEL="qwen2.5-coder:14b"
# 本地 Ollama 可不需要 J2R_LLM_KEY
python3 tools/java2rs-llm/main.py path/to/java -o /tmp/out --llm
```

## LLM 会做什么

1. 先完整执行原版确定性转译并生成 `report.json` / `report.md`。
2. 收集剩余 `MANUAL` 项（`native-method`、`local-type`、`mixin-Overwrite`、解析失败等），为每项准备：
   - 该 Java 文件目标行上下文的源码（带行号）；
   - 当前生成 Rust 文件中的标记块与上下文；
   - Graft `JVal` 运行时约定（`#![no_std]`、`jNull()`/`jCall()`/`jStaticCall()` 等）的系统提示。
3. 请求你的模型返回严格 JSON：`{"rust": "...", "explanation": "...", "confidence": 0.9}`。
4. 安全合并：
   - **函数体内部的 MANUAL**（如 native 方法、未支持语句）：把 `// MANUAL[...]` + `// JAVA:` 注释块替换为 `// LLM-ASSISTED[...]` + 模型返回的 Rust 语句；修改前备份到 `.llm-backup/`。
   - **文件级/顶层 MANUAL**（如 parse-error、`@Overwrite`）：不直接改动生成代码，写到 `llm_suggestions/<file>__<line>__<kind>.rs` 供人工采用，避免破坏编译。
   - 请求失败、返回空内容或异常时保留原 MANUAL 输出，不影响离线结果。
5. 输出附加文件：
   - `llm-report.json`：每条请求的模型、状态（`applied` / `suggested` / `skipped` / `failed`）、解释、置信度、产物路径；
   - `report.json` 新增 `llm` 段及 `translation.llm_assisted_issues` / `llm_applied_issues` / `llm_suggested_issues` / `remaining_manual_issues`；
   - `report.md` 追加 `## LLM 辅助转译` 汇总；
   - `.java2rs-llm-cache.json`：按接口+模型+提示内容缓存回答，重跑相同输入不重复计费（`--llm-no-cache` 可关闭）。

## 自动打包 `.hpatch`

`--hpatch` 在转译（以及可选 LLM 后处理）完成后自动执行：

```text
relink-h build --baseline <基线 exe> --mod <输出目录> --out <补丁.hpatch> \
  [--map <map>] [--api-lib-dir <libgraft.rlib 所在目录>] \
  [--rustc <rustc>] [--target x86_64-pc-windows-msvc] [--edition 2024] \
  [--obj-dir <目录>] [--apply-out <moded.exe>] [--verify] [--keep-aslr]
```

行为细节：

- **直接嵌入运行（无额外桥接模组）**：转译器会从 jar 中保留 `fabric.mod.json`、Mixin 配置和 access widener，自动在 `relink.mod.toml` 生成 `client.register -> graft_mod_register` hook，调用 `onInitialize/onInitializeClient` 入口点；同时把 `@Inject(Minecraft.<init>, RETURN)` 和 `@Inject(Minecraft.tick, RETURN)` 生命周期 Mixin 自动接到基线的 `client.register` / `client.tick.post` 槽位。不需要另做官方 Mod 桥接包；机器码直接嵌入 `.relink` 节。
- **依赖 jar 合并**：`--merge-jars` 会把目录内多个 jar 的反编译源码合并到同一个转译单元（入口点与依赖元数据合并），用于 litematica 这类依赖 malilib 的模组。
- **自带 `graft::java` 运行时**：生成模组会把 `java_compat.rs` 作为本地模块写进 `src/java_compat.rs`（`lib.rs` 使用 `mod java_compat; use crate::java_compat::*;`），不再依赖基线导出 Java 运行时符号；对象中也不再有 core panic / `memcpy` 等未解析符号。`src/lib.rs` 仍会调用 `graft_*` 宿主符号，由 `--api-lib-dir` 中的 `libgraft.rlib` /`libgraft_abi.rlib` 与基线符号表解析。
- **输出命名**：
  - 单个 Java 源码目录 / 单个 jar：默认 `<out>/<mod_id>.hpatch`；`--hpatch-out foo.hpatch` 用指定文件；`--hpatch-out 某目录` 输出 `<目录>/<mod_id>.hpatch`。
  - 多 jar 批处理：每个 jar 输出到 `<jar输出目录>/<mod_id>.hpatch`；`--hpatch-out`、`--hpatch-apply-out` 必须是目录（不能以 `.hpatch`/`.exe` 结尾）；顶层 `jar-batch-summary.json`/`report.md` 记录 `hpatch_ok`、`hpatch_patch`、`hpatch_error` 与成功/失败统计。
- **verify**：`--hpatch-verify` 未配合 `--hpatch-apply-out` 时，自动在补丁同目录生成并校验 `<补丁名>-moded.exe`；显式给 `--hpatch-apply-out` 时同时开启校验。
- **报告**：单模组 `report.json` 增加 `hpatch` 字段（`ok`、`patch`、`apply_out`、`command`、`returncode`、`elapsed_sec`、`log_tail`、`error` 等）。
- **退出码**：转译或打包失败返回非 0（解析失败/打包失败为 1，参数或环境预检失败为 2）；打包失败时不会留下伪完成的补丁，但转译输出和 `report.json` 会保留以便排查。
- **依赖提示**：在 Windows 上打包前需确保 Graft 仓库已为 Windows target 构建 API 库：
  `cargo build --release -p graft-abi -p graft-api --target x86_64-pc-windows-msvc`，并把 `--hpatch-api-lib-dir` 指向 `target\x86_64-pc-windows-msvc\release`；`relink-h build` 还需要 `rustc` 与 `x86_64-pc-windows-msvc` target（可用 `--hpatch-rustc` 指定）。

## 安全与注意

- LLM 只在显式提供 `--llm-url` / `--llm` 时联网；源码上下文会发送到该 URL，请自行确认数据合规。
- 返回的 Rust 片段按“可编译”目标提示，但不保证一次通过；建议对合并后的 `src/lib.rs` 跑 `rustc --edition 2024 --crate-type lib --emit=metadata`，失败时从 `.llm-backup/` 恢复或去掉对应 `// LLM-ASSISTED` 块重试。
- `native-method` 涉及 JNI/宿主能力，模型只能给出安全占位或假设性桥接代码，仍需人工核对宿主 ABI。
- 原有完整压缩/压测说明仍见 `tools/java2rs/README.md`；本副本的 `stress_suite.py` 仍可离线使用。

## 自检（不联网的本地 mock 示例）

```bash
# 本地起一个 OpenAI 兼容 mock 服务，验证请求头、模型、合并与缓存
python3 tools/java2rs-llm/llm_selftest.py

# 用假 relink-h 验证 --hpatch 参数传递、输出命名、批处理命名与失败处理（无需 Rust/Windows）
python3 tools/java2rs-llm/hpatch_selftest.py
```
