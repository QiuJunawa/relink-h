# Relink 模组加载前置界面（仅在重新织入模组后首次启动展示）

按手绘草图实现：纯黑背景，居中 `HORIZON` + `with RELINK.`，下方两条进度条
（整体进度 / 当前模组进度），窗口标题在这一次启动里显示 `Horizon*`。

![layout preview](relink-boot-preview.png)

> 预览图是按代码里同一套布局参数渲染的示意图；游戏里使用 Horizon 自带的 Geist SemiBold / Geist Mono 字体。

## 行为

- **仅重新织入后首次启动**：`relink-h apply` 和 `relink-h build --apply-out` 成功写入
  `horizon-moded.exe`（且校验通过）后，在 exe 旁边写入一次性标记
  `horizon-moded.exe.relink-fresh`。
- 下一次启动 `horizon-moded.exe` 时，Horizon 读取并**删除**该标记，显示 Relink 前置界面，
  窗口标题为 `Horizon*`。再下一次普通启动没有标记，恢复 Horizon 原版启动画面和 `Horizon` 标题。
- `relink-h apply --launch` 仍然可用：先写标记再启动子进程，子进程消费它。
- **双端绘制一致**：wgpu 第一帧之前由 `horizon-threads::boot_paint` 用 GDI 绘制同一套布局，
  第一帧之后由 `ui_theme::draw_relink_boot` 绘制；此界面不显示左下角控制台日志。
- **两条进度条数据来源**：
  - 整体进度：`Progress::fraction()`（Horizon 资源加载进度）。
  - 当前模组进度：Horizon 的 `startup_progress::shown()` 最新一条；`relink-bridge` 在
    `register` 时为 `Sounds` 打开了一条 4 步进度条（保持 3/4 直到 `client_setup` 关闭），
    `appleskin_bridge` 为 `AppleSkin` 打开了一条 3 步进度条（保持 2/3）。没有模组进度条时
    显示 `Current mod` / `0%`。

## 改动文件

| 文件 | 改动 |
|---|---|
| `horizon-overlay/crates/horizon-client/src/relink_boot.rs` | 新增：一次性标记路径与消费逻辑（含独立单测） |
| `horizon-overlay/crates/horizon-client/src/client_lib.rs` | 注册 `pub mod relink_boot;` |
| `horizon-overlay/crates/horizon-client/src/ui_theme.rs` | 新增 `draw_relink_boot`（wgpu 绘制） |
| `horizon-overlay/crates/horizon-client/src/game/runtime/loading_screen.rs` | `Loading::relink_boot` 字段；窗口标题 `Horizon*`；GDI 重绘线程传入 `RelinkBoot` 数据 |
| `horizon-overlay/crates/horizon-client/src/game/runtime/resource_loader.rs` | 启动时 `take_fresh_marker()` 并写入 `Loading` |
| `horizon-overlay/crates/horizon-client/src/game/interface/startup_menu.rs` | `self.gui` 为 None 的 boot 阶段按标记选择 `draw_relink_boot` |
| `horizon-overlay/crates/horizon-threads/src/boot_paint.rs` | `paint(..., relink: Option<RelinkBoot>)`：GDI 绘制 `HORIZON / with RELINK.` + 双进度条 |
| `relink-bridge/src/lib.rs`、`appleskin_bridge.rs` | 两个 builtin mod 在 `register` 打开 `StartupProgress` 进度条，`client_setup` 关闭 |
| `relink-h/main.rs` | `apply` / `build --apply-out` 成功后写 `<exe>.relink-fresh` |

## Windows 应用步骤

1. 在解压出的 `relink-boot-screen` 目录运行同步脚本（默认路径如下，可用参数覆盖）：

```powershell
powershell -ExecutionPolicy Bypass -File .\apply-boot-screen.ps1
```

它会：
- 把 `horizon-overlay\crates\...` 覆盖到 `D:\relink-h-work\hz-latest\`；
- 把 `relink-bridge\src\lib.rs`、`appleskin_bridge.rs` 覆盖到
  `D:\relink-h-work\hz-latest\extras\mods\relink-bridge\src\`；
- 备份并把 `relink-h\main.rs` 覆盖到 `D:\relink-h-new\relink-h\crates\relink-h\src\main.rs`。

2. 重新编译 `relink-h`（必须先编，后面才会写 marker）：

```powershell
cd D:\relink-h-new\relink-h
cargo build --release
```

3. 重新构建 Horizon 基线（Horizon 源码已改，必须重编；沿用你已有的脚本即可）：

```powershell
powershell -ExecutionPolicy Bypass -File D:\relink-h-work\build_bridge_appleskin.ps1
```

确认 `D:\relink-h-work\relink-dist\horizon-baseline.exe` 时间已更新；若要新的 `.map`，
用 `build_horizon.ps1` 也可以。

4. 重新生成补丁与 moded exe（`--apply-out` 会自动写 `horizon-moded.exe.relink-fresh`）：

```powershell
cd D:\relink-h-new\relink-h
cargo run --release -- build `
  --baseline D:\relink-h-work\relink-dist\horizon-baseline.exe `
  --map D:\relink-h-work\relink-dist\horizon-baseline.map `
  --mod templates\mod-sounds `
  --mod templates\mod-appleskin `
  --out D:\relink-h-work\relink-dist\sounds-appleskin.hpatch `
  --apply-out D:\relink-h-work\relink-dist\horizon-moded.exe `
  --verify
```

5. 通过 `start-moded.bat` 启动 **一次**：应看到黑底 `HORIZON / with RELINK.`、两条进度条，
   窗口标题 `Horizon*`。关闭后再普通启动一次：应回到 Horizon 原启动画面、标题 `Horizon`，
   且 `horizon-moded.exe.relink-fresh` 已被自动删除。

> 如果启动后仍看到原版画面：先检查 `D:\relink-h-work\relink-dist\horizon-moded.exe.relink-fresh`
> 是否存在，以及 `horizon-official.exe` 是否确实是用新版源码重编的。若想在下次启动前取消，
> 删除该 `.relink-fresh` 文件即可。

## 本次云主机自测

- `relink_boot.rs` 独立单测（`rustc --test`）：标记只消费一次并删除，`1 passed`。
- `relink-h` 单元测试：`cargo test` 25/25 通过；`scripts/selftest.sh` 全部 PASS，
  生成的 `baseline-*.exe` 旁边均出现 `.relink-fresh`。
- 云主机是 Linux 且没有 Windows 目标 / 完整 Horizon 构建产物，**无法在这里编译或实机运行
  Horizon**；`ui_theme` / `boot_paint` / `loading_screen` / `startup_menu` / bridge 的最终
  Windows 编译与实机画面需要按上面步骤在你的 Windows 机器验证。