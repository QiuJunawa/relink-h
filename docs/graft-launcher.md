# Graft 命令行启动器（`graft-launcher`）

`graft-launcher` 是给玩家用的开箱即用入口：**不需要 Rust 工具链，不需要 Horizon 源码，也不重建基线**。
它读取一个预构建运行时（基线 exe + `runtime.json`），把 `mods/*.hpatch` 合并进缓存的 moded exe，
自动挂载模组资源包，然后启动 Horizon。

## 玩家目录结构

把发布包解压成这样就开箱即用：

```text
GraftRuntime-26.3-r1/
├─ graft-launcher.exe        # 启动器（或 graft-launcher）
├─ runtime.json              # 运行时清单：基线文件、SHA-256、资源路径
├─ horizon-baseline.exe      # 官方预构建 Graft/Horizon 基线（用户不重建）
├─ sounds-assets/            # 可选：模组资源包（horizon-mod.toml + assets/）
│  ├─ horizon-mod.toml
│  └─ assets/
├─ mods/
│  ├─ combined.hpatch        # 一个组合补丁（多模组用 relink-h build --mod A --mod B 生成）
│  └─ README.txt
└─ cache/                    # 启动器自动生成：缓存 moded exe 与 .relink-fresh 标记
```

`mods/` 规则：

- `mods/*.hpatch`：合并进缓存 moded exe；当前一次只接受**一个** `.hpatch`，多模组请先合并成一个组合补丁。
- `mods/<目录>/horizon-mod.toml`：自动作为 `--dev-mod <目录>` 挂载（用于音效、翻译、贴图等资源）。
- `mods/<目录>/relink.mod.toml`：源码模组目录，玩家侧不编译，启动器会报错并提示先 `relink-h build`。

## `runtime.json`

```json
{
  "format": 1,
  "id": "26.3-r1",
  "horizon": "26.3",
  "commit": "aa3b2806e9b0b857774d1360fae760c90649a315",
  "baseline_file": "horizon-baseline.exe",
  "baseline_sha256": "ab4d2c99ab9078086abec9111633bab4cdf11573255a47144b8760a9857cf74c",
  "baseline_size": 212031488,
  "resources": "D:\\relink-h-work\\hz-latest\\.local\\horizon-client\\26.3",
  "dev_mods": ["sounds-assets"]
}
```

- `baseline_file`：相对 `runtime.json` 所在目录，或绝对路径。
- `baseline_sha256` / `baseline_size`：可选但强烈建议写；启动器会校验，不匹配直接报错。
- `resources`：传给 Horizon 的 `--resources`；可被 `--resources` 覆盖。
- `dev_mods`：相对运行目录的资源包，自动追加 `--dev-mod`。

示例见 `docs/runtime.example.json`。

## 命令

```text
graft-launcher                      # 默认执行 run
graft-launcher run [OPTIONS] [-- <game args>...]
graft-launcher status [OPTIONS]
graft-launcher init [--dir <dir>]
graft-launcher --help
```

常用选项：

| 选项 | 说明 |
|---|---|
| `--runtime <dir>` | 含 `runtime.json` 的目录；默认当前目录或启动器所在目录 |
| `--mods <dir>` | 模组目录；默认 `<runtime>/mods` |
| `--resources <dir>` | 覆盖 `runtime.json` 里的资源路径 |
| `--dev-mod <dir>` | 额外挂载一个资源包（可重复） |
| `--force` | 忽略缓存重新合并（会重新显示一次合并加载界面） |
| `--no-launch` | 只准备缓存 exe，不启动游戏 |
| `--dry-run` | 只打印计划和缓存命中情况，不写文件、不启动 |
| `--keep-aslr` | apply 时保留 ASLR（改变缓存键） |
| `--verbose` | 打印缓存键等详情 |

`--` 后的参数原样转发给 Horizon。

## 缓存与一次性合并加载界面

- 合并结果缓存在 `<runtime>/cache/horizon-moded-<fingerprint>.exe`。
- 缓存键 = 基线 SHA-256 + 排序后的 `.hpatch` 文件名与 SHA-256 + `keep_aslr`。
- 首次运行、添加/删除/替换 `.hpatch`、基线变化或 `--force` 时才会重新 apply。
- 每次真正重新 apply 后，启动器写 `<cached exe>.relink-fresh`；下一次启动时 Horizon 读取并删除它，
  显示一次“正在合并模组”的加载进度界面。普通启动（缓存命中）不会写该标记，也就不会再显示合并界面。
- 缓存命中时启动器只做校验与启动，不会重写 marker。

## 示例

```powershell
# 查看运行时、补丁、缓存状态
.\graft-launcher.exe status

# 准备缓存但不启动
.\graft-launcher.exe run --no-launch

# 启动（缓存命中时秒开）
.\graft-launcher.exe run

# 强制重新合并
.\graft-launcher.exe run --force

# 把额外参数传给游戏
.\graft-launcher.exe run -- --username Steve
```

## 打包发布

发布方构建一次：

```powershell
cargo build --release -p graft-launcher
```

把 `graft-launcher.exe`、`runtime.json`、`horizon-baseline.exe`、`mods/combined.hpatch`、
资源包目录打成一个 zip，用户解压后运行即可；不需要 `horizon-baseline.map`、`relink-h.exe`、
`rustc`、Horizon 源码或页面文件。

如果 Horizon 许可证不允许再分发完整基线 exe，可把 `runtime.json` 的
`baseline_file` 指向用户本地已有的同版本文件，或后续改用二进制 delta 在本地几秒内还原基线。
