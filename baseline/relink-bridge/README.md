# relink-bridge — Horizon 基线的 Sounds 桥接内置模组

适配 commit：`aa3b2806e9b0b857774d1360fae760c90649a315`（Horizon main，2026-12-19）。

这个 crate 是一个 **Horizon 内置 mod**（和 `extras/mods/inventory` 同一机制，见
`horizon-official/src/lib.rs` 的 `register_builtin_mod`）：

- 用最新的 `horizon-mod-api` 实现官方 `Hooks`（Sounds 用到的 15 个）+ `BlockPart`
  （`sound_type` / `play_hit_sound`），签名与原官方 native 版 Sounds 一致；
- 每个 Hook 里把当前 `ClientHost` / `Registrar` 存进静态，再调用 `relink_site::define_site!`
  声明的 17 个槽位（`RLHSLOT1` 记录，`relink-h apply` 只改 `target` 指针）；
- 导出 15 个 `relink_sounds_*` 主机函数给 `templates/mod-sounds` 调用（符号经基线 map 解析）。

## 接入 Horizon 源码（4 处小改动）

1. 把本目录复制到 Horizon 仓库的 `extras/mods/relink-bridge`；
2. 把 `relink-h/crates/relink-site` 复制到 `extras/mods/relink-bridge/relink-site`（或把
   `Cargo.toml` 里 `relink-site` 的 path 改成你机器上的绝对/相对路径）；
3. 根 `Cargo.toml` 的 `[workspace] members` 加一行 `"extras/mods/relink-bridge",`；
4. `crates/horizon-official/Cargo.toml` 的 `[dependencies]` 加
   `relink-bridge = { path = "../../extras/mods/relink-bridge" }`；
   `crates/horizon-official/src/lib.rs` 的 `register()` 里、现有
   `horizon_game::register_builtin_mod(BuiltinMod { .. horizon_inventory .. })` 之后再加一段：

```rust
horizon_game::register_builtin_mod(horizon_game::BuiltinMod {
    built: relink_bridge::BUILT,
    manifest_toml: relink_bridge::MANIFEST_TOML,
    entry: relink_bridge::entry,
    legacy_preferences: relink_bridge::legacy_preferences,
});
```

之后按 `baseline/windows-build.md` 重新构建基线：`relink-h sites horizon-baseline.exe` 应扫到
17 个槽位（`client.register` … `block.play_hit_sound`），map 里应有 `relink_sounds_*` 符号，
然后 `relink-h build --mod templates/mod-sounds ...` 即可生成 `sounds.hpatch` / `horizon-moded.exe`。

> 注意：`relink-bridge` 的源码在云主机（3 GB、无完整 Horizon workspace）上**无法编译验证**；
> 它按最新 `horizon-mod-api` / `horizon-mod-vocab` 源码逐项核对过（`Hooks`、`BlockPart`、
> `Registrar::{register_setting, block_key, block_part, block_part_tag}`、`ClientHost::{on,
> millis, setting_bool, setting_f64, playing, observed_screen_id, local_player, text_string,
> screen_hovered_item, play_local_sound}`、`LivingRef::hand_item`、`SettingSpec` 均存在且签名一致；
> `sound_type_v2` 是新增的 v2 回调，旧的 `sound_type` 仍在）。首次在 Windows 上编译若有小改动，
> 只会在本 crate 内，不影响 `templates/mod-sounds` 与 `.hpatch` 流程。