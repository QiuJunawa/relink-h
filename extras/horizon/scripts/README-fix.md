# Relink-H 修复包：Sounds 无声 / 翻译键不显示 + AppleSkin 独立设置页

## 根因（Sounds 无声 & 字幕不触发 & 原始 `sounds.setting.*` 键）

`relink-bridge` 编译进基线后是一个 **builtin（内嵌）mod**。Horizon 的 `BuiltinMod` 只注册代码与设置页，
没有磁盘上的内容目录，因此 `assets/sounds/…`（`sounds.json`、`.ogg`、`lang/zh_cn.json`）
从未进入资源根：

- `SoundRegistry::load` 找不到 `assets/sounds/sounds.json` → `sounds:block.*` 事件不可解析 →
  即使 `sound_type` 返回了事件，播放和声音字幕都拿不到事件；
- `Language::load` 找不到 `assets/sounds/lang/zh_cn.json` → 设置页只能显示原始翻译键。

## 本次改动

1. **新增独立内容 mod `sounds-assets/`**
   - `id = "sounds"`、`namespaces` 即自身 id，包含原版 Sounds 2.6.0 的 `assets/sounds/` 全部 476 个文件。
   - 纯内容 mod（无 native/wasm），通过启动参数 `--dev-mod <目录>` 加载，Horizon 会把它合并进资源根，
     `SoundRegistry` / `Language` 都能读到。
2. **重命名内嵌桥接 mod 的 id，避免和内容 mod 命名空间冲突**
   - `relink-bridge/horizon-mod.toml`：`id = "relink_sounds"`、`name = "Sounds"`。
   - `templates/mod-sounds/src/lib.rs`：`sounds_setting_changed` 改为匹配 `"relink_sounds"`。
   - 桥接里的 `SOUNDS_ID`/`MOD_ID` 同步改为 `"relink_sounds"`。
3. **AppleSkin 拆成独立 builtin mod**
   - 新增 `relink-bridge/src/appleskin_bridge.rs`，包含 `appleskin.register/setting_changed/item_tooltip/render_gui_post`
     四个槽位、`AppleSkinBridge` 的 `Hooks` 实现以及食物 tooltip/HUD 逻辑。
   - `RelinkBridge` 只保留 Sounds 的 15 个 hook 与 `BlockPart`；其 `register`/`setting_changed`
     不再调用 AppleSkin 槽位。
   - `apple-mod.toml` 保持 `id = "appleskin"`、`name = "AppleSkin"`，设置会显示在独立的 AppleSkin 页面。
4. **BlockPart 直接保存 block id**
   - `RelinkBlockPart` 新增 `block: String`，`relink_sounds_attach_block` 直接写入 block id，
     `sound_type`/`play_hit_sound` 不再靠 `SLOT_NAMES` 反查 `BlockKey` 槽位号；
     tag part 的 block id 为空，由 `tag` 匹配。
5. **调试日志**
   - `RelinkBlockPart::sound_type` 前 60 次成功覆盖会写入
     `D:\relink-h-work\relink-dist\bridge-debug.log`，记录 block/tag/cause/event/volume/pitch。
6. **启动脚本 `start-moded.bat`**
   - 启动时追加 `--dev-mod "%HERE%sounds-assets"`，并检查 `sounds-assets\horizon-mod.toml` 是否存在。

## 回到 Windows 后的应用步骤

1. 把本目录的 `relink-bridge\src\lib.rs`、`relink-bridge\src\appleskin_bridge.rs`、
   `relink-bridge\horizon-mod.toml`、`relink-bridge\apple-mod.toml` 复制覆盖到
   `D:\relink-h-work\hz-latest\extras\mods\relink-bridge\` 下对应位置。
2. 打开 `D:\relink-h-work\hz-latest\crates\horizon-official\src\lib.rs`，确认 `register()` 里同时注册两个
   builtin mod（原来只有一个 Sounds 注册块）：

```rust
horizon_game::register_builtin_mod(horizon_game::BuiltinMod {
    built: relink_bridge::BUILT,
    manifest_toml: relink_bridge::MANIFEST_TOML,
    entry: relink_bridge::entry,
    legacy_preferences: relink_bridge::legacy_preferences,
});
horizon_game::register_builtin_mod(horizon_game::BuiltinMod {
    built: relink_bridge::APPLESKIN_BUILT,
    manifest_toml: relink_bridge::APPLESKIN_MANIFEST_TOML,
    entry: relink_bridge::appleskin_entry,
    legacy_preferences: relink_bridge::appleskin_legacy_preferences,
});
```

3. 重新构建基线（会在 `D:\relink-h-work\relink-dist\` 生成新的 `horizon-baseline.exe`/`.map`）：

```powershell
powershell -ExecutionPolicy Bypass -File D:\relink-h-work\build_bridge_appleskin.ps1
```

4. 重新打补丁生成双模组 exe（路径按你原机 relink-h 位置）：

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

5. 把 `sounds-assets\` 整个目录和新的 `start-moded.bat` 放到 `horizon-moded.exe` 同目录
   （`D:\relink-h-work\relink-dist\`），通过 `start-moded.bat` 启动。
   不要直接双击 exe，否则缺少 `--dev-mod` 与 `--resources` 参数。

> 注：旧的 `%APPDATA%\horizon\...` 下 `relink_bridge` 设置不会迁移到新的 `relink_sounds` / `appleskin`，
> 首次启动使用默认值（全部开启、音量 1.0），可在 Mods 页重新调整。