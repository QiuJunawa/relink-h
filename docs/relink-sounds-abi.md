# Relink-H Sounds ABI（`sounds` 模组 ↔ 基线桥）

适配的 Horizon 基线 commit：**`aa3b2806e9b0b857774d1360fae760c90649a315`**（2026-12-20 时的 `horizon-rust/horizon` main HEAD；原官方 native 版 Sounds 钉的是 `0a875da…`，本次按最新 main 重做）。
Relink 模组：`templates/mod-sounds`（id `sounds`，版本 `2.6.0`，`side = "client"`）。
桥接层：`baseline/relink-bridge`（Horizon 内置 mod，随 `horizon-official` 编进基线 exe）。

## 1. 字符串与返回值约定

- 所有字符串都是 `(ptr: *const u8, len: usize)` 的 UTF-8（ASCII 为主）；`Option<&str>` 用 `has_menu: u32`（0/1）或指针为 null + len 0 表示 `None`。
- 所有 `u32` 布尔：0 = false / Continue，非 0 = true / Cancel。
- 结构体 `#[repr(C)]`：

```c
struct SoundDefOut { const uint8_t *event; size_t event_len; float pitch; float volume; }; // 24 字节
```

- 声音的播放、设置读写全部由基线桥导出 `relink_sounds_*` 函数完成；mod 侧只做决策。

## 2. 槽位（`relink_site::define_site!`，site id ≤ 31 字节）

| site id | Relink 模组导出符号 | `extern "C"` 签名 | 对应官方 Hook |
|---|---|---|---|
| `client.register` | `sounds_register` | `fn()` | `Hooks::register` |
| `client.tick.post` | `sounds_tick_post` | `fn()` | `client_tick_post` |
| `client.setting_changed` | `sounds_setting_changed` | `fn(mod_id: *const u8, len: usize)` | `setting_changed` |
| `client.screen.opening` | `sounds_screen_opening` | `fn(id:*const u8, id_len:usize, menu:*const u8, menu_len:usize, has_menu:u32)` | `screen_opening`（桥固定返回 `None`） |
| `client.screen.closing` | `sounds_screen_closing` | 同上 | `screen_closing` |
| `client.screen.char_typed_pre` | `sounds_screen_char_typed_pre` | `fn()` | `screen_char_typed_pre` |
| `client.screen.mouse_scroll_pre` | `sounds_screen_mouse_scroll_pre` | `fn(has_menu:u32, scroll_y:f64)` | `screen_mouse_scrolled_pre` |
| `client.screen.mouse_btn_pre` | `sounds_screen_mouse_btn_pre` | `fn(has_menu:u32, id:*const u8, id_len:usize, button:i32)` | `screen_mouse_button_pressed_pre` |
| `client.screen.mouse_drag_pre` | `sounds_screen_mouse_drag_pre` | `fn(has_menu:u32)` | `screen_mouse_dragged_pre` |
| `client.mouse_scrolling` | `sounds_mouse_scrolling` | `fn(scroll_y:f64)` | `mouse_scrolling` |
| `client.key_mapping_pre` | `sounds_key_mapping_pre` | `fn(mapping:*const u8, len:usize, pressed:u32)` | `key_mapping_pre` |
| `client.left_click_empty` | `sounds_left_click_empty` | `fn()` | `left_click_empty` |
| `client.attack_target` | `sounds_attack_target` | `fn()` | `client_attack_target`（桥返回 Continue） |
| `client.right_click_empty` | `sounds_right_click_empty` | `fn()` | `right_click_empty` |
| `client.chat_received` | `sounds_chat_received` | `fn(overlay:u32, text:*const u8, text_len:usize)` | `client_chat_received`（桥把 `text_string(event.message)` 传入） |
| `block.sound_type` | `sounds_block_sound` | `fn(block:*const u8, block_len:usize, tag:*const u8, tag_len:usize, cause:u32, out:*mut SoundDefOut) -> u32` | `BlockPart::sound_type` |
| `block.play_hit_sound` | `sounds_play_hit_sound` | `fn(block:*const u8, block_len:usize, tag:*const u8, tag_len:usize) -> u32` | `BlockPart::play_hit_sound`（1 = 返回 `Flow::Cancel`） |

`cause` 码（与 Rust enum 布局无关）：1=Step，2=Fall，3=Place，4=Break（写入 `break_sound`），5=Dig（写入 `hit`），其它=不覆盖。

## 3. 桥导出的 `relink_sounds_*` 主机函数（基线符号表里的名字）

| 函数 | 语义 |
|---|---|
| `relink_sounds_play(event, len, pitch, volume)` | `SoundPlay::ui(event).with_volume(volume).with_pitch(pitch)` → `ClientHost::play_local_sound(&sound, 0)` |
| `relink_sounds_enabled() -> u32` | `ClientHost::on("sounds")` |
| `relink_sounds_millis() -> u64` | `ClientHost::millis()` |
| `relink_sounds_setting_bool(key, len, default) -> u32` | `setting_bool(key).unwrap_or(default != 0)` |
| `relink_sounds_setting_f64(key, len, default) -> f64` | `setting_f64(key).unwrap_or(default)` |
| `relink_sounds_playing() -> u32` | `ClientHost::playing()` |
| `relink_sounds_observed_screen_open() -> u32` | `ClientHost::observed_screen_id().is_some()` |
| `relink_sounds_player_name(buf, cap) -> i64` | 本地玩家名写入 `buf`，返回长度；无则 -1 |
| `relink_sounds_hovered_item(buf, cap) -> i64` | 光标下物品 id；无则 -1 |
| `relink_sounds_hand_item(buf, cap) -> i64` | 主手物品 id（`LivingRef::hand_item(..., Hand::Main)`）；无则 -1 |
| `relink_sounds_register_toggle(key, label, tooltip, default)` | `Registrar::register_setting(SettingSpec::toggle(..).tooltip(..))` |
| `relink_sounds_register_range(key, label, tooltip, default, min, max, step)` | `Registrar::register_setting(SettingSpec::range(..).tooltip(..))` |
| `relink_sounds_registry_has(name, len) -> u32` | 方块注册表是否含此 id；注册表为空/不可用返回 1（不跳过） |
| `relink_sounds_attach_block(name, len)` | `r.block_key(name)` → `r.block_part(key, RelinkBlockPart{block})` |
| `relink_sounds_attach_tag(name, len)` | `r.block_part_tag(name, RelinkBlockPart{tag})` |

## 4. 与原官方 native 版 Sounds 的已知差异

- **资源不随 Relink 模组走**：270 个 `.ogg` / lang 文件仍在 `sounds.hnmod` 的 `assets/sounds/` 里；Relink-H v0 不带资源打包，需把 `assets/sounds` 作为资源包/数据包安装（事件 id 一致）。
- **大小写折叠**：`@玩家名` 匹配改为 ASCII 大小写不敏感（官方用 Unicode `to_lowercase`；玩家名是 ASCII，实际无差别）。
- **单订阅限制**：Relink-H v0 一个 site 只能被一个模组订阅；`sounds` 当前独占上述 17 个 site。
- 模组不再有官方 `horizon-mod.toml` / SDK 依赖；它的“官方形态”由桥接层提供，逻辑与数据全部在 `templates/mod-sounds`（no_std，单 COFF，`relink-h build` 直接编成 `.relink` 机器码）。