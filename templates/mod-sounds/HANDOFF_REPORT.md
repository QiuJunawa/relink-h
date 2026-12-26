# Sounds 2.6.0 → Relink-H v0（Graft 0.2 ABI）转译报告

- 日期：2026-12-26（Asia/Shanghai）
- 官方基准：IMB11 **Sounds 2.6.0**，Fabric，Minecraft Java **26.3**（commit `d73735de…`，只读参照 `official-sounds-2.6.0/sounds/`）
- 修改目标：`D:\relink-h-wiki-push\templates\mod-sounds\`（交接包 `graft-reference/templates/mod-sounds/` 的同步副本也已更新）
- 运行基线：`D:\relink-h-work\relink-dist\horizon-baseline.exe`（SHA-256 `ab4d2c99…`，26.3 真实 Windows 基线）
- 结论：**在现有 17 槽位 / 15 主机函数范围内，把能够推导的官方行为全部落地；数据表与生成器补全；无法等价实现的能力逐项标为 `BLOCKED_NEEDS_HOST`。ABI 未变。**
- **未声称已完成真机音频验收**：没有在真实世界里逐项试听，也没有修复独立的资源包自动加载问题。验证范围见 §9。

---

## 0. 先读结论与对交接包的 7 处校正

1. **实际基线的内置 mod id 是 `"sounds"`，不是交接文档写的 `"relink_sounds"`。**
   - `horizon-baseline.exe` 内嵌 manifest 是 `id = "sounds"`；实际构建源 `D:\relink-h-work\hz-latest\extras\mods\relink-bridge\src\lib.rs:41,43` 定义 `MOD_ID = SOUNDS_ID = "sounds"`；运行时配置写在 `.horizon-mod-data\sounds\`。
   - 交接包 `graft-reference/bridge` 是未编进这个基线的 `relink_sounds` 变体；`docs/03` 里“`setting_changed` 实际值是 `relink_sounds`”的 bug 提醒对真实 exe 不成立。
   - **本实现：`sounds_setting_changed` 以 `"sounds"` 为准，同时兼容 `"relink_sounds"` 别名**；`relink_sounds_enabled()` 由真实桥实现为 `host.on("sounds")`，与代码一致。
2. **`client.register` 与 `block.sound_type` 没有 `HostGuard`。** 真实桥只在这两个槽位进入 `RegGuard` / 纯函数调用；在它们里面调用 `relink_sounds_setting_*`、`millis`、`enabled`、`play` 等会触发 `relink_sounds_* called outside a Relink host hook`。因此：
   - `config::register()` **只注册**设置，不读设置；
   - `blocks::soundType()` **只读原子缓存并写 `out`**，不调用任何主机函数；
   - 设置缓存在首次 `tick.post`（`!REFRESHED` 保证必刷）或 `setting_changed` 加载；在那之前 getter 返回官方默认值。
   - 原生测试用 mock 计数器断言 `register` 期间 `setting_reads == 0 && clock_reads == 0`。
3. **实际基线是 22 个槽位**：Sounds 使用的 17 个 hook 全在；另有 `client.tick.pre`（graft_demo 用）与 4 个 `appleskin.*`。`relink_sounds_*` 主机导出恰为 **15 个**，与交接 ABI 清单一致。`relink.mod.toml` 的 17 个 export/hook **未增未改**。
4. **数字键 / 滚轮与 `hotbarPick` 的归属纠正**：官方 `HotbarSoundEffects` 中 `setSelectedSlot`（滚轮、数字键、服务端同步）→ **`hotbarScroll`**；`pickSlot`（Pick Block）→ **`hotbarPick`**。交接文档把数字键归到 `hotbarPick` 是不准确的。本实现：`key.hotbar.1..9` 与 `mouse_scrolling` 走 `hotbarScroll`；`key.pickItem` 走 `hotbarPick`。
5. **`right_click_empty` 只在空手时触发**（持弓永远收不到），且 `attack_target` 是每个普通近战左键（含空气/方块、先于 swing）。本实现：
   - 拉弓开始改用 **`key.use` 按下**（`key_mapping_pre` 在无屏游玩时对鼠标右键也会触发），并用 press/release 去重，避免按住重复；`tick.post` 在开屏/暂停/换手时清理按住状态，避免 release 丢失导致之后永远不响；`right_click_empty` 分支保留给别的宿主变体。**停止、副手、右键方块语义仍为宿主持有限制**。
   - 剑用 `attack_target` + `left_click_empty` 两个槽位共同触发，由官方 250 ms 冷却压掉空气双击；实际覆盖主手普通左键的挥剑，比交接包“只认两个槽位”的估计更完整。
6. **书本界面不止 `book_view` / `book_edit`**：原版 `LecternScreen`、`BookSignScreen` 分别是 `BookViewScreen` / `BookEditScreen` 的子类，官方 `instanceof` 同样命中；Horizon 对应 id 为 `book_view`、`book_edit`、`book_sign`、`lectern`（4 个都播固定村民音）。`sign_editor` 不播。
7. **官方默认值与模板默认值有 4 处实质修正**：
   - `swordSwoosh`：`sounds:item.sword.swoosh` **1.3 / 0.3**（模板 1.0 / 1.0）。
   - `bowPull`：`minecraft:item.crossbow.loading_middle` **1.0 / 0.25**（模板 `sounds:item.bow` 1.0 / 1.0）。
   - `leadSnapping`：26.3 的 `SoundEvents.LEAD_BREAK` 是 **`minecraft:item.lead.break`**（旧名 `entity.leash_knot.break` 在 Horizon 26.3 注册表不存在）。
   - 挖掘 hit 声：取消原版后必须自己按 Horizon 公式播放 **`pitch = group.pitch * 0.5`、`volume = (group.volume + 1) / 8`，且不乘 `globalVolume`**；模板播的是原值乘自造类别音量。

此外两处上游特殊行为的取舍（均在本报告显式标注）：

- **tag 命中首播 bug**：官方 `ItemStackSoundContext` 的 tag 分支只套 pitch/volume 并写缓存，漏了把事件换成 `definition.soundEvent`，所以 tag-only 物品首次播 fallback、第二次才播动态事件。本移植按“意图正确”的语义实现：**首次即播定义事件**并套可选 pitch/volume。
- **`enableItemSoundCooldown` 是官方死设置**：2.6.0 全仓没有读取它，`itemSoundCooldown` 始终生效。本移植**按字段语义实现开关**（关闭后不做物品冷却），并在设置表标注。

---

## 1. 宿主契约（真实 exe 核对结果）

来源：`hz-latest/extras/mods/relink-bridge/src/lib.rs`、`horizon-baseline.exe` 内嵌 manifest、map、Horizon `crates/horizon-client` 事件实现；详细证据见 `notes/host-contract.md`（工作区草稿，不随包提交）。

| 事实 | 真实值 | 对实现的影响 |
|---|---|---|
| 内置 mod | `sounds`（`relink_sounds_*` 是 C 导出前缀，不是 mod id） | `setting_changed` 判 `"sounds"`；设置落在 `.horizon-mod-data/sounds/` |
| render 槽位 | 22（Sounds 17 + `client.tick.pre` + 4 AppleSkin） | Sounds 仍只声明 17 个 |
| 主机导出 | `relink_sounds_*` 15 个，全部与交接清单一致 | 没有发明任何新 FFI |
| `client.register` | 无 `HostGuard`，仅注册类函数可用 | 注册时不读设置/时钟 |
| `block.sound_type` | 无 `HostGuard`，可能在服务端/并行线程 | 纯函数：只读原子缓存、写 `out` |
| `block.play_hit_sound` | 有 `HostGuard`，返回非 0 取消原版 hit | 自己播缩放后的 hit 并返回取消 |
| `screen.opening` | 任何屏幕变化前触发，含 `new.id="playing"`（关屏回游玩） | 只在 `new.id=="playing"` 时记“随后 closing 是关到游戏” |
| `screen.closing` | 在 opening 后对旧屏触发；A→B 也触发 | 仅在 `CLOSING_TO_GAME`（紧邻 opening 的 new 为 `playing`）或“缓存仍是旧屏”的直接调用 fallback 时播关闭声；真实 A→B 不误播 |
| `screen.id/menu` | 容器 = `inventory` / `creative`；`menu` 仅服务端容器且带命名空间 | `has_menu` 只表示可查 screens 表，不等于“是容器”；`creative`/自带背包 `has_menu=0` |
| 书本 id | `book_view`、`book_edit`、`book_sign`、`lectern` | 4 个都走固定 `minecraft:entity.villager.work_librarian` |
| `key_mapping_pre` | 仅无屏游玩；`pressed=true` 含 repeat；数字键/丢弃/Q/使用/捡取都有 | 数字键、轮盘走 hotbarScroll；`key.pickItem` 走 hotbarPick；`key.use` 近似拉弓开始；`key.drop` 只覆盖主手 Q |
| `mouse_scrolling` | 选槽更新**之前**触发；仅无屏游玩；`scroll_y` 是缩放后的原始 y | `hand_item` 是旧槽；动态热条声无法准确解析，只播配置回退 |
| `attack_target` | 每个普通近战左键（含空气/方块/实体，先于 swing） | 与 `left_click_empty` 配合，250ms 冷却压掉双击 |
| `right_click_empty` | 仅空手时触发 | 持弓不触发；改用 `key.use` 近似开始 |
| `screen.mouse_scroll_pre` | 只有 `has_menu` + `scroll_y`，无 screen id / scrollOffs | 用 `screen.opening` 缓存当前 id 判定 creative；无位置变化判断 |
| `screen.mouse_drag_pre` | 只传 `has_menu`，任何屏拖动都会触发 | 用缓存限定 inventory/creative；无法拿 carried/quickCraft |
| `screen.mouse_btn_pre` | `has_menu, screen.id, button`（GLFW 0左/1右/2中），任何屏都触发 | 仅 inventory/creative 且 button 0..2；无 action/slot/carried |
| `chat_received` | `overlay` + 纯文本；`system`/`chat_type` 未转发；error 行不触发 | `overlay=1` 静默；system 过滤与自定义关键词阻塞；默认关键词 `@name` 可做 |
| `relink_sounds_play` | 仅 one-shot UI 音，无 subtitle、无循环/停止/返回句柄 | 动态回退/书/中继器等字幕无法控制；弓/循环无法停止 |
| `item tag` | 无主机查询 | 13 个官方 tag 用 Horizon 26.3 快照在**生成期展开**（见 §3） |
| 设置 | 只有 toggle + range | 104 个布尔/数值设置可配；事件下拉/列表/字符串不可配 |

---

## 2. 源码结构与命名

- 维持 `#![cfg_attr(not(test), no_std)]`；无 `std`/`alloc`/`Vec`/`String`/`format!`/外部 crate；单对象 `rustc --emit=obj` 构建。
- 内部 Rust 类型 `PascalCase`，函数/方法 `camelCase`（`#![allow(non_snake_case)]` 仅用于该约定）；C ABI 导出 `sounds_*` 与主机导入 `relink_sounds_*` 仍为 `snake_case`。
- 文件职责：

| 文件 | 内容 |
|---|---|
| `src/config.rs` | 27 个官方 ConfiguredSound 默认表 `SOUND_SPECS`、官方 12 个标量/冷却设置、`SoundId`、原子缓存、注册/刷新/夹取 |
| `src/audio.rs` | `SoundDef`、`playRaw`/`play`/`playConfigured`、`ItemContext`、`resolveItem`（显式→tag→BlockItem 回退→base）、`resolveScreen` |
| `src/blocks.rs` | 方块组注册、`findGroup`（后写胜者、tag/cauldron 展开、液体排除）、`soundType`、`playHitSound`（Horizon 缩放）、BlockItem 回退 |
| `src/ui.rs` | 屏幕开/关（容器/书/A→B/关到游戏）、创造性滚动、打字、点击/拖拽、丢弃、热条/按键、剑、弓、物品冷却表 |
| `src/chat.rs` | 提及判定、mention 优先、冷却开关/重置顺序、overlay 忽略 |
| `src/data.rs` | `gen_data.py` 生成的 57/49/14/270 数据表（含 `Option` 与 `expanded_items`） |
| `src/ffi.rs`, `src/mock_host.rs` | 15 个主机导入与安全包装；原生测试 mock |
| `src/lib.rs` | 17 个未改签名的 `extern "C"` 槽位回调 |
| `gen_data.py` | 支持官方源码目录或 jar 的确定性生成器 + 校验 + tag 快照 |
| `src/tests.rs` | 39 个原生测试 |
| `relink.mod.toml` | **未改**（17 export / 17 hook；ABI 未变） |

---

## 3. 数据表变化

**已用 `gen_data.py` 重新生成 `src/data.rs`**；数量保持官方值：

| 表 | 数量 | 说明 |
|---|---:|---|
| `BLOCK_GROUPS` | 57 | `enabled` 全为 `true`；1 个 tag（`minecraft:cauldrons`，`sheet_metal`）；6 个重叠方块按生成顺序取最后命中（`frosted_ice→packed_ice`、`end_stone→prismarine`、`mossy_cobblestone*→mossy_cobblestone`） |
| `ITEM_SOUNDS` | 49 | 6 个定义用 tag（13 个 tag key），其余 43 个显式；30 个无可选字段、19 个 pitch+volume 均有 |
| `SCREEN_SOUNDS` | 14 | 每文件一行（不再扁平为 16 行）；`menus` 合计 16 个 menu key；无 tag、无可选覆盖 |
| `SOUND_EVENTS` | 270 | 全部 `sounds:` 事件；234 个数据引用全部通过校验 |

结构升级：

```rust
pub struct ItemSound {
    pub id: &'static str,
    pub items: &'static [&'static str],       // 显式 item id
    pub tags: &'static [&'static str],        // 原始 tag（去掉 #）
    pub expanded_items: &'static [&'static str], // Horizon 26.3 tag 快照展开后的显式 id
    pub event: &'static str,
    pub volume: Option<f32>,                  // None = 官方未给出 → 沿用触发项 base
    pub pitch: Option<f32>,
}
pub struct ScreenSound {
    pub id: &'static str,
    pub menus: &'static [&'static str],
    pub tags: &'static [&'static str],
    pub event: &'static str,
    pub volume: Option<f32>,
    pub pitch: Option<f32>,
}
```

- **修正的关键语义损失**：旧 `data.rs` 把 30 个未给 `pitch/volume` 的定义填成 `1.0`，无法与显式 `1.0` 区分；现在用 `Option` 保留存在位。`anvils` → `None/None`（沿用 base）；`trial_keys` → `Some(1.0)/Some(0.4)`；`bowl` → `Some(1.85)/Some(0.25)`。
- **item tag 展开**：生成器内嵌 Horizon 26.3 快照（29 个 tag：12 个 `c:` + `c:dyes/<16 color>` + `minecraft:decorated_pot_sherds`，来源 `horizon-core/src/convention_tags.rs` 与 `.local/.../tags/item/decorated_pot_sherds.json`），递归去重：
  - `bowl_food`：`c:foods/soup` → 4 项
  - `crop_food`：`c:foods/{berry,bread,fruit,vegetable}` → 9 项（去重 2）
  - `dyes`：`c:dyes` → 16 项
  - `filled_buckets`：`c:buckets/{entity_water,water}` → 7 项
  - `meat_and_fish`：`c:foods/{cooked_fish,cooked_meat,raw_fish,raw_meat}` → 16 项
  - `shards`：`minecraft:decorated_pot_sherds` → 23 项（其显式 `disc_fragment_5` 仍在 `items`）
  - 合计 6 个定义、75 个展开 id。未知 tag 留空并告警，不中断生成。
- **生成器**：支持官方 `sounds` 源码根（及其父目录、`generated` 目录、jar）；递归读取；修复了原脚本把输出写到 `templates/src/data.rs` 的路径 bug；校验事件引用、正数、数量；失败不写文件；同输入两次 SHA-256 相同。
  - 命令：`python gen_data.py D:\relink-h-work\relink-dist\sounds-translation-handoff\official-sounds-2.6.0\sounds`
  - 结果：`57 block groups, 49 item sounds, 14 screen sounds, 270 events`；`src/data.rs` SHA-256 `05f3a563…`。
- **运行期匹配**：item 显式 id 后写覆盖且永远先于 tag；tag 用 `expanded_items`（offline 快照，运行中数据包重载新增 tag 成员不支持）。`screen` 按表顺序 first-match。BlockItem 回退只取组字段事件、保留触发项 pitch/volume；不在 `BLOCK_GROUPS` 内的方块物品无法拿原版 SoundType（见 §8）。

---

## 4. 官方配置逐项映射与状态

### 4.1 宿主设置命名规则

- 官方 27 个 `ConfiguredSound` / `DynamicConfiguredSound`（id 保留在 `official_id` 与资源包语言键中）使用前缀 `<group>.<camelId 的 snake_case>`：
  - `…enabled` → `shouldPlay`（默认全 `true`）
  - `…pitch` → pitch，range `0.0..=2.0`，step `0.1`
  - `…volume` → volume，range `0.0..=2.0`，step `0.1`
  - `…dynamic` → `enableDynamicSounds`（仅 11 个动态项）
- **标签/提示复用官方语言键**：`sounds.config.<officialId>.option` / `.option.description`；pitch/volume/dynamic 复用 `sounds.config.pitch.*` / `volume.*` / `dynamic.option*`；非音效项复用 `sounds.config.option.*` / `.description.*`。共 104 个设置 = **47 toggles + 57 ranges**（27 enabled + 11 dynamic + 9 flags；27 pitch + 27 volume + 3 ranges）。
- 事件 id 下拉、`mentionKeywords`、`ignoredItems`、`ignoredBlocks` 需要字符串/列表/下拉；当前宿主没有 → **不注册假控件**，使用官方编译期默认值，标 `BLOCKED_NEEDS_HOST`。
- 旧模板的 11 个自造键（`master`/`blocks`/`block_volume`/`ui`/`ui_volume`/`hotbar`/`items`/`chat`/`mention`/`chat_volume`/`swing`）被官方语义设置取代；`.horizon-mod-data/sounds/` 下旧键会留在磁盘但不再读取（无自动迁移；建议用户清掉旧值或重新调设置）。

### 4.2 27 个 ConfiguredSound 默认值与状态

`enabled` 默认全部 `true`；表中 `pitch / volume` 为官方默认；`D` 列为动态默认（— = ConfiguredSound，无 dynamic 设置）。状态按“当前真实 ABI 能达成多少官方行为”：

| 设置前缀 | 官方 id / 字段 | 默认事件 | pitch/vol | D | 当前状态与差异 |
|---|---|---|---:|---|---|
| `ui.hotbar_scroll` | `hotbarScroll` / `hotbarScrollSoundEffect` | `sounds:ui.inventory.scroll` | 1.8 / 0.2 | true | 部分：滚轮、`key.hotbar.1..9` 播配置回退；新槽物品动态、空槽、同槽去重、非整步/旁观者误触发无法判定 |
| `ui.hotbar_pick` | `hotbarPick` / `hotbarPickSoundEffect` | `sounds:ui.inventory.scroll` | 1.8 / 0.2 | true | 部分：`key.pickItem` 播配置回退；目标槽物品动态/空槽无法读；对空点 Pick Block 可能误播 |
| `ui.inventory_open` | `inventoryOpen` / `inventoryOpenSoundEffect` | `minecraft:ui.toast.in` | 2.0 / 0.5 | true | 已实现：容器/创造/服务端 menu 动态、A→B、书；字幕受宿主限制；无屏幕 tag（数据也无） |
| `ui.inventory_close` | `inventoryClose` / `inventoryCloseSoundEffect` | `minecraft:ui.toast.out` | 2.0 / 0.5 | **false** | 已实现：默认不查 screens；开启 dynamic 后按 menu 查；只关到游玩时播；书；字幕受限 |
| `ui.inventory_scroll` | `inventoryScroll` / `inventoryScrollSoundEffect` | `sounds:ui.inventory.scroll` | 1.8 / 0.2 | — | 部分：缓存屏幕 id，仅 creative + 非零 y + 50ms；无 scrollOffs 真变化、无拖动滚动条、端点误播 |
| `ui.typing` | `typing` / `typingSoundEffect` | `sounds:ui.inventory.scroll` | 1.6 / 0.4 | — | 部分：每个 `char_typed_pre` 播；无法比较前后值/退格/拒收/无输入框（仅在可打印字符触发，非控制键） |
| `ui.item_drop` | `itemDrop` / `itemDropSoundEffect` | `sounds:ui.inventory.drop` | 1.5 / 0.4 | true | 部分：无屏主手 Q 用 `key.drop` + `hand_item`，动态/冷却生效；背包内 Q、拖出、QUICK_MOVE 抑制、`previousAction` 不可达；见 §8 |
| `ui.item_copy` | `itemCopy` / `itemCopySoundEffect` | `sounds:ui.inventory.copy` | 2.0 / 0.2 | true | 部分：创造中键（CLONE）+hovered item 近似；无 action/carried/slot，不能区分所有 CLONE/选物品路径 |
| `ui.item_delete` | `itemDelete` / `itemDeleteSoundEffect` | `sounds:ui.inventory.delete` | 1.6 / 0.2 | true | **BLOCKED_NEEDS_HOST**：只在创造“销毁物品槽”/批量删除触发，需 slot/action/carried 上下文；设置已注册，当前不触发（刻意不让普通创造右键误播 delete） |
| `ui.item_drag` | `itemDrag` / `itemDragSoundEffect` | `sounds:ui.inventory.pick` | 1.6 / 0.4 | true | 部分：inventory/creative 内拖拽播配置回退 + 50ms 节流；无 carried/quickCraft/空栈，动态与精确首格语义缺失 |
| `ui.item_pick` | `itemPick` / `itemClickSoundEffect` | `sounds:ui.inventory.pick` | 2.0 / 0.4 | true | 部分：容器按钮 0..2 + hovered item 近似（创造普通右键=PICKUP→itemPick，不是 delete）；无 ContainerInput/槽位/carried/热键交换/quick move；点非槽区域/销毁槽可能误播 |
| `chat.message` | `message` / `messageSoundEffect` | `sounds:ui.inventory.scroll` | 2.0 / 0.8 | — | 部分：消息/禁用/音量/音高/冷却/重置顺序已做；`ignoreSystemChats` 与自定义关键词阻塞 |
| `chat.mention` | `mention` / `mentionSoundEffect` | `sounds:ui.chat.ping` | 1.8 / 0.9 | — | 部分：默认 `@<name>` 大小写不敏感、优先且不回落 message；自定义关键词列表阻塞 |
| `world.repeater_use` | `repeaterUse` / `repeaterUseSoundEffect` | `sounds:block.repeater.click_on` | 0.95 / 0.3 | true | **BLOCKED_NEEDS_HOST**：无方块使用/状态钩子 |
| `world.jukebox_use` | `jukeboxUse` / `jukeboxUseSoundEffect` | `minecraft:block.note_block.basedrum` | 0.8 / 0.75 | — | **BLOCKED_NEEDS_HOST**：无唱片机 setTheItem 钩子 |
| `world.daylight_detector_use` | `daylightDetectorUse` / `daylightDetectorUseSoundEffect` | `sounds:block.daylight_detector.use` | 0.8 / 0.45 | — | **BLOCKED_NEEDS_HOST**：无方块使用钩子 |
| `world.furnace_minecart_fuel` | `furnaceMinecartFuel` / `furnaceMinecartFuelSoundEffect` | `sounds:entity.furnace_minecart.use` | 1.9 / 0.2 | — | **BLOCKED_NEEDS_HOST**：无实体交互钩子 |
| `world.sword_swoosh` | `swordSwoosh` / `swordSwooshSoundEffect` | `sounds:item.sword.swoosh` | 1.3 / 0.3 | — | 部分：主手内置 `#minecraft:swords` 快照（含 `copper_sword`），`attack_target`+`left_click_empty` 共享 250ms 严格 `>` 冷却；无副手/模组新剑 tag；`attack_target` 对非真正 swing 的边界可能误播 |
| `world.frost_walker` | `frostWalker` / `frostWalkerSoundEffect` | `minecraft:block.powder_snow.fall` | 2.0 / 0.5 | — | **BLOCKED_NEEDS_HOST**：无方块放置钩子（官方 25% 概率） |
| `world.lead_snapping` | `leadSnapping` / `leadSnappingSoundEffect` | `minecraft:item.lead.break` | 1.0 / 0.5 | — | **BLOCKED_NEEDS_HOST**：无拴绳断开钩子 |
| `world.bow_pull` | `bowPull` / `bowPullSoundEffect` | `minecraft:item.crossbow.loading_middle` | 1.0 / 0.25 | — | 部分（近似）：`key.use` 主手弓开始 + press/release 去重；**停止/循环/右键方块/副手仍阻塞**；`right_click_empty` 在真实宿主永不可达 |
| `world.plant_pot_fill` | `plantPotFill` / `plantPotFillSoundEffect` | `minecraft:block.grass.place` | 1.1 / 0.4 | true | **BLOCKED_NEEDS_HOST**：无方块使用+物品栈钩子 |
| `world.cake_eat` | `cakeEat` / `cakeEatSoundEffect` | `minecraft:entity.generic.eat` | 1.2 / 0.7 | — | **BLOCKED_NEEDS_HOST**：无蛋糕进食钩子（官方 150ms 全局冷却） |
| `event.positive_status_effect_gain` | `positiveStatusEffectGain` / `positiveStatusEffectGainSoundEffect` | `sounds:event.status_effect.gain_positive` | 2.0 / 0.1 | — | **BLOCKED_NEEDS_HOST**：无效果列表查询/tick diff |
| `event.negative_status_effect_gain` | `negativeStatusEffectGain` / … | `sounds:event.status_effect.gain_negative` | 0.3 / 0.2 | — | **BLOCKED_NEEDS_HOST** |
| `event.positive_status_effect_lose` | `positiveStatusEffectLose` / … | `sounds:event.status_effect.lose` | 0.5 / 0.1 | — | **BLOCKED_NEEDS_HOST** |
| `event.negative_status_effect_lose` | `negativeStatusEffectLose` / … | `sounds:event.status_effect.lose` | 0.5 / 0.1 | — | **BLOCKED_NEEDS_HOST** |

> 所有“已实现/部分”音效都读取各自的 `enabled`、`pitch`、`volume` 与 `globalVolume`；11 个动态项还读取 `.dynamic`。BLOCKED 项的配置仍注册且默认值正确，供宿主补齐槽位后直接生效（当前不产生任何声音）。

### 4.3 非音效官方字段（16 个）逐项状态

| 官方字段 / 组 | 宿主 key | 类型与默认 | 状态 |
|---|---|---|---|
| `ModConfig.globalVolume` | `global_volume` | range 0..1 step 0.1，默认 1.0（内部夹 0..2） | **已实现**：只乘 ConfiguredSound/Dynamic，不乘方块 SoundType/hit |
| `ModConfig.hideSoundsButtonInSoundMenu` | — | bool，默认 false | **不适用**：宿主没有原版声音选项页的 Sounds 按钮 |
| `World.disableBlocksEntirely` | `world.disable_blocks_entirely` | bool，默认 false | **已实现**：`sound_type` 与 hit 回退原版；注册仍挂载、按调用时判断 |
| `World.ignoredBlocks` | — | List，默认 `[]` | **BLOCKED_NEEDS_HOST**：无列表设置；当前等价空列表 |
| `World.enableEnderpearlVariety` | `world.enable_enderpearl_variety` | bool，默认 true | **BLOCKED_NEEDS_HOST**：设置已注册但无末影珍珠/位置音钩子，当前无效果 |
| `Chat.mentionKeywords` | — | List，默认 `["@<username>"]` | **部分**：默认 `@name` 可用；自定义关键词/正则列表需字符串列表设置 |
| `Chat.ignoreSystemChats` | `chat.ignore_system_chats` | bool，默认 false | **BLOCKED_NEEDS_HOST**：`system` 标志未由桥转发；设置当前无效果 |
| `Chat.enableChatSoundCooldown` | `chat.enable_chat_sound_cooldown` | bool，默认 false | **已实现**：默认关闭，开启后按 ms 节流 |
| `Chat.chatSoundCooldown` | `chat.chat_sound_cooldown` | range 0..60 step 0.05 s，默认 0.5（官方上限 Float.MAX，宿主 UI 收窄到 60） | **已实现**：秒→ms；每次消息都重置计时（即使关闭开关）；冷却对 mention 同样生效 |
| `Event.ignoreSilencedStatusEffects` | `event.ignore_silenced_status_effects` | bool，默认 true | **BLOCKED_NEEDS_HOST**：无效果列表/showIcon 信息；设置当前无效果 |
| `UI.ignoreEmptyInventorySlots` | `world.ignore_empty_inventory_slots` | bool，默认 false | **部分**：hovered=None 视为空栈并跳过，用于点击/创造；无法区分空槽与“不在槽”；拖拽/背包内丢弃拿不到栈 |
| `UI.ignoreEmptyHotbarSlots` | `world.ignore_empty_hotbar_slots` | bool，默认 false | **BLOCKED_NEEDS_HOST**：目标槽物品不可读；设置当前无效果 |
| `UI.itemSoundCooldown` | `world.item_sound_cooldown` | range 0..60 step 0.05 s，默认 0.05（官方上限 Float.MAX，UI 收窄） | **已实现**：共享 per-item 直接映射表（32 槽哈希，按注册 id）；空栈不记；仅 InventoryDynamic（click/drop/copy/delete）；拖拽用固定 50ms 节流属近似 |
| `UI.enableItemSoundCooldown` | `world.enable_item_sound_cooldown` | bool，默认 true | **已实现（有意修正）**：官方 2.6.0 从未读取它；本移植尊重开关；`cooldown=0` 等价关闭 |
| `UI.enableDynamicItemSounds` | `world.enable_dynamic_item_sounds` | bool，默认 true | **已实现**：关闭时动态物品声回退配置事件（不是静音）；不影响 screen 动态 |
| `UI.ignoredItems` | — | List，默认 `[]` | **BLOCKED_NEEDS_HOST**：无列表设置；当前等价空列表 |

补充说明：
- 官方 item 冷却键是 `getDescriptionId()`（如 `item.minecraft.diamond`），本移植按宿主给的注册 id 建键；两者对物品一一对应（模组物品仅命名形式不同），行为等价。
- 官方 `itemDrop` 还有独立的外层冷却 `(long)itemSoundCooldown` 漏乘 1000（默认 0.05→0 ms）以及 `previousAction==QUICK_MOVE` 抑制；本移植的 `itemDrop` 走共享 per-item 冷却，未复刻这个毫秒截断 bug。见 §8。
- `Config` 的 yacl 组可折叠/搜索、每项“事件下拉 + 预览按钮”；宿主只有扁平 toggle/range，**YACL 多级界面/预览按钮/ModMenu/冲突屏不适用**，未伪造。

---

## 5. 官方行为（Mixin / 入口）逐项状态

| 官方文件 / 行为 | 状态 | 说明 |
|---|---|---|
| `mixin/BlockSoundMixin` + `accessors/BlockAccessor` | 已实现（主体） | block/tag → 组、5 cause、TagPair 后写胜者；`enabled` 全 true；液体按 id 排除；`ignoredBlocks` 阻塞；`SoundDefinitionReplacementEvent` 无对应 API → 不适用 |
| `block.play_hit_sound`（Horizon 替代 hit 路径） | 已实现 | 按 `pitch*0.5`、`(volume+1)/8`，不乘 globalVolume；返回取消；不误伤其他 cause |
| `mixin/world/actions/CakeEatSoundMixin` | BLOCKED_NEEDS_HOST | 需 CakeBlock.eat 注入；官方 150ms（`>`）全局冷却 |
| `mixin/world/actions/EnderpearlVarietyMixin` | BLOCKED_NEEDS_HOST | 需 ThrownEnderpearl.playSound HEAD 拦截/位置音；官方 `item.chorus_fruit.teleport` 0.8/1.0，不走 globalVolume |
| `mixin/world/actions/FrostWalkerSoundsMixin` | BLOCKED_NEEDS_HOST | 需 FrostedIceBlock.onPlace TAIL；25% 概率 |
| `mixin/world/actions/LeadSnappingSoundMixin` | BLOCKED_NEEDS_HOST | 需 dropLeash TAIL |
| `mixin/world/actions/PlantPotFillSoundMixin` | BLOCKED_NEEDS_HOST | 两种路径：空手取花（potted 方块 ItemStack）/放花（手中 stack）；FALL 上下文；需方块使用+物品栈 |
| `mixin/world/mechanics/RepeaterBlockMixin` + `RepeaterSoundContext` | BLOCKED_NEEDS_HOST | 需方块使用 + 方块状态 `DELAY`（1..4）；pitch=`0.2+(delay-1)*0.4`；字幕 true |
| `mixin/world/mechanics/JukeboxBlockEntityMixin` | BLOCKED_NEEDS_HOST | 需 setTheItem HEAD |
| `mixin/world/mechanics/DaylightDetectorBlockMixin` | BLOCKED_NEEDS_HOST | 需 useWithoutItem HEAD + LocalPlayer+mayBuild |
| `mixin/world/mechanics/FurnaceMinecartEntityMixin` | BLOCKED_NEEDS_HOST | 需 interact TAIL |
| `mixin/world/mechanics/SwordSwingSoundEffect` | 部分实现 | 主手、内置 sword tag 快照、`attack_target`+`left_click_empty`；250ms 严格 `>`；无副手/运行时 tag 新成员；`attack_target` 边界近似 |
| `mixin/world/mechanics/BowPullSoundEffect` | 部分实现（近似） | `key.use` 主手弓开始 + 去重；无停止、无循环、右键方块/副手语义；`right_click_empty` 对真实宿主不可达 |
| `sound/events/PotionEventHelper` + `SoundsFabric` tick | BLOCKED_NEEDS_HOST | 需 tick 时读本地玩家效果集合；首次建基线、removed 先 added；`isBeneficial`/`showIcon`；当前 `tick.post` 只刷设置 |
| `mixin/ui/ScreenSoundEffect` | 已实现（字幕受限） | 容器=`inventory`/`creative`；menu 动态；open 默认开/close 默认关；A→B 不误播；4 种书界面固定村民音；字幕无法抑制/显示 |
| `mixin/ui/MentionSoundEffect` | 部分实现 | 默认关键词/冷却/重置顺序/mention 优先/overlay 忽略；自定义关键词、system/error 过滤阻塞 |
| `mixin/ui/HotbarSoundEffects` | 部分实现 | 数字键/滚轮 → hotbarScroll 配置回退；`key.pickItem` → hotbarPick 配置回退；动态目标物品/空槽/同槽去重/Pick Block 边界阻塞/近似 |
| `mixin/ui/BundleMouseActionsMixin` | BLOCKED_NEEDS_HOST | 无 bundle 滚动事件/物品栈 |
| `mixin/ui/CreativeInventoryScrollSoundMixin` | 部分实现 | 缓存 creative 后按非零 y + 50ms；无 scrollOffs 真变化；拖动滚动条未实现 |
| `mixin/ui/ItemTransferSoundEffects` | 部分实现 | 容器点击按 hovered item 解析动态；无 ContainerInput/slot/carried/空槽/热键交换；空栈用 None |
| `mixin/ui/CreativeInventorySoundEffects` | 部分实现 | 创造中键→copy、左键/右键→pick（普通右键是 PICKUP）；销毁槽/批量删除/选物品/精确动作类型不可判定；itemDelete 留空 |
| `mixin/ui/CreativeScreenHandlerMixin` | BLOCKED_NEEDS_HOST | 销毁槽 setCarried→itemDelete(HIT) 需要 CURRENT_SLOT==DELETE_ITEM_SLOT 与 carried 栈；当前无法判定，未用右键误代 |
| `mixin/ui/ItemDragSoundEffect` | 部分实现 | 配置回退 + 缓存容器 + 50ms 节流；无 carried/quickCraft/动态/精确新格判断 |
| `mixin/ui/ItemDropSoundEffect` | 部分实现 | 无屏主手 Q 动态 drop（`key.drop` + `hand_item`）；背包内 Q/拖出/QUICK_MOVE 抑制/`previousAction` 阻塞；代码保留 hovered 分支，但真实 key gate 下不可达 |
| `mixin/ui/EditBoxSoundEffects` | 部分实现 | 每个 `char_typed_pre` 播；无前后值/退格/拒收/无输入框信息 |
| `mixin/ui/SubtitleOverlayMixin` | **BLOCKED_NEEDS_HOST** | `relink_sounds_play` 无 subtitle 参数；所有“应显示/应抑制字幕”的差异无法实现 |
| `mixin/SoundsOptionsScreenMixin`、`TitleScreenWidget`、`ActionControllerElementMixin`、`gui/*`、`ModMenuCompat` | 不适用 | YACL GUI/预览按钮/ModMenu/冲突屏/按钮交互；宿主无对应，不伪造 |
| `mixin/SoundManagerMixin` | BLOCKED_NEEDS_HOST / 不适用 | 事件下拉需要运行时 sounds.json 枚举与字符串设置；无 resource reload API |
| `mixin/UserMixin` | 已实现（默认关键词） | 通过 `relink_sounds_player_name` 取当前名字；自定义关键词列表阻塞 |
| `mixin/compat/*`（Inventive/Inventorio/TrashSlot/Amendments） | 不适用 | 无第三方模组及其 Mixin 目标 |
| `mixin/ClientPlayNetworkHandlerMixin`、`LivingEntityMixin` | 不适用 | 上游源码整体注释的历史残留 |
| `loaders/fabric/datagen/*`、`api/datagen`、codec/adapters | 已转成编译期数据 | 由 `gen_data.py` 生成 `data.rs`；运行时无 JSON/资源重载（官方 reload listener 也无对应槽位） |
| `SoundDefinitionReplacementEvent`（API） | 不适用 | 第三方扩展事件 API；无对应宿主事件 |

---

## 6. ABI 变化

**ABI 未变。**

- `sounds_*` 导出：仍为原 17 个，名称/签名/`[[hook]]` site 全部未改（`client.register`、`client.tick.post`、`client.setting_changed`、`client.screen.opening/closing`、`client.screen.char_typed_pre`、`client.screen.mouse_scroll_pre`、`client.screen.mouse_btn_pre`、`client.screen.mouse_drag_pre`、`client.mouse_scrolling`、`client.key_mapping_pre`、`client.left_click_empty`、`client.attack_target`、`client.right_click_empty`、`client.chat_received`、`block.sound_type`、`block.play_hit_sound`）。
- `relink_sounds_*` 主机函数：仍只使用真实基线导出的 15 个：`play`、`enabled`、`millis`、`setting_bool`、`setting_f64`、`playing`、`observed_screen_open`、`player_name`、`hovered_item`、`hand_item`、`register_toggle`、`register_range`、`registry_has`、`attach_block`、`attach_tag`。没有声明/调用任何不存在的函数，没有修改既有签名。
- `relink.mod.toml` **未修改**；没有新增 site。`sounds_setting_changed` 的 `"sounds"`/`"relink_sounds"` 只是模组侧字符串匹配，不改 ABI。
- 未修改基线与 `relink-bridge`；没有重编 Horizon。

---

## 7. 关键实现细节（便于复核）

1. **设置缓存**：`SOUND_STATES: [SoundState; 27]` 原子数组，`SoundId` 判别值即索引（测试断言逐项对齐）；`REFRESHED=false` 时 getter 返回官方默认；`refresh()` 读取全部 104 个 key 并夹取；`refreshIfStale()` 首次必刷、之后 500ms；`setting_changed` 立即刷。
2. **播放**：`playConfigured/playCandidate` 检查单项 `enabled`；`play()` 把所有配置/动态音乘 `globalVolume`；`playRaw()` 不乘，用于方块组 hit；`ffi::enabled()` 在每次 `playRaw` 检查；音量/音高 0..2，NaN→0；volume≤0 不发送。
3. **方块**：`findGroup` 最后命中；`blockTagMatches` 用 cauldron 快照；`soundType` 不读 host；`playHitSound` 播 `group.hit` @ `pitch*0.5` / `(volume+1)/8`。`disableBlocksEntirely` 即时生效且不阻止注册。
4. **item 动态**：`resolveItem` gate 顺序 = 单项 dynamic → 全局 enableDynamicItemSounds → 空/空串 → 显式（最后）→ tag 展开（最后）→ BlockItem 组回退（event only）→ base；`Option` 覆盖保留 base。
5. **屏幕状态缓存**：`SCREEN_ID` 32 字节原子缓存；`screen.opening` 写入、`screen.closing` 按匹配清理；`CLOSING_TO_GAME` 仅由紧邻 opening 的 `new.id=="playing"` 置位；打开 `playing` 不播音；真实 A→B 只播打开。`closed` 另留一个兼容 fallback：若没有前置 opening 且缓存仍是旧屏（原生直接调用/只发 closing 的宿主变体）也允许关闭声；Horizon 的 inventory 内部换 menu 不发事件，A→B 缓存已是新屏，不受影响。
6. **聊天**：`LAST_MESSAGE_MS` 哨兵 `u64::MAX`；`cooldownEnabled && now-last<cooldown` 直接 return；否则无条件 `last=now`；mention 判定后 mention 禁用 → 静默（不回落 message）。
7. **物品冷却**：32 槽直接映射 `FNV-1a(registry id)`；`enableItemSoundCooldown=false` 或 ms=0 跳过；空栈不记；`ignoreEmptyInventorySlots` 在查冷却前判断；**先查/写共享冷却再判 `soundEnabled`**（与官方顺序一致：禁用的 item 声仍占用同物品冷却，会影响随后 drop/copy/click）；click/drop 共用。
8. **剑/弓/热条/按键**：
   - 剑：`SWORDS` 7 项 Horizon 26.3 快照；`now <= last+250` 阻止；首事件允许。
   - 弓：`bowDrawn()` 检查 enabled+主手 bow，返回是否播；`key.use` 按下且未 held 时调用并置 held；release 清 held；`tick.post` 在非 playing、有屏、或主手非弓时清 held（防开背包/暂停丢 release 后卡死）；`right_click_empty` 也调用。
   - 热条：`key.hotbar.1..9` + `mouse_scrolling` 非零非 NaN + playing → hotbarScroll；`key.pickItem` → hotbarPick。忽略 `ignoreEmpty*`/动态（阻塞）。
   - 丢弃：`key.drop` 且 enabled：若 `observed_screen_open` 用 hovered（真实宿主不可达）；否则且 playing 用 hand item；None 不播。

---

## 8. `BLOCKED_NEEDS_HOST` 清单与建议扩展

> 以下不改现有 17 个签名；新增都需改 `relink-bridge` 并重编基线。Horizon 线索已按 `hz-latest` 核对。此节同时覆盖“部分实现”的根因。

### 8.1 声音层能力（影响面最大）

| 缺失能力 | 影响的官方行为 | 建议新增 host / site | Horizon 注入点/API 线索 |
|---|---|---|---|
| 字幕控制（showSubtitle 抑制/显示） | `SubtitleOverlayMixin`；动态回退 `playSound(true)`、中继器/蛋糕/状态等带字幕；动态命中/普通配置不带字幕 | `relink_sounds_play_ex(event,len,pitch,volume,subtitle)` 或给 `SoundPlay` 加 subtitle | `client/sound_effects.rs:77-108` `SoundPlay` 当前无 subtitle；官方 `ConfiguredSimpleSoundInstance` |
| 循环/停止/句柄 | `BowPull` 松开停止；任何持续音 | `relink_sounds_play_handle(...) -> u64` / `relink_sounds_stop(handle)` | `Hooks::living_entity_use_item_start/finish`（`mod_api_generated.rs:14126-14148`）、`ClientHost::play_local_sound -> Option<SoundRef>`（`host/effects.rs:66`）、`SoundRef::stop`、`SoundPlay::looping` |
| 运行时 item tag 查询 | 自定义 `#swords`、动态 tag 重载后成员变化 | `relink_sounds_item_has_tag(item,item_len,tag,tag_len) -> u32` | `native_tag_items()`（`native_block_sounds.rs:103`）/`data/minecraft/tags/item`；当前用生成期快照，无法反映数据包重载 |
| 原版 BlockItem SoundType 查询 | 不在 `BLOCK_GROUPS` 的方块物品回退事件 | `relink_sounds_block_sound_event(block, block_len, cause, out...) -> u32` 或 `relink_sounds_item_fallback(item, context, out)` | `native_block_sounds.rs`、`block_sounds.rs`、`world/types.rs:1501-1519` |

### 8.2 精确 UI / 输入事件

| 缺失能力 | 受影响 | 建议 site / host | Horizon 线索 |
|---|---|---|---|
| 屏幕滚动后状态 | creative scroll 真变化/拖动滚动条 | `client.screen.scroll_post(id,menu,has_menu,scroll_y,moved)` 或 host `screen_id`+`scroll_moved` | `game.rs:10645-10647` creative wheel；`shared.rs:136-141`、`1417-1461` |
| 热条选中变化 / 目标槽物品 | hotbarScroll/Pick 动态与空槽、同槽去重 | `client.hotbar.selected(old,new,item)` 或 `relink_sounds_selected_slot` + `relink_sounds_hotbar_item(slot)` | `play_input.rs:484-509` selected 更新 RETURN；`native_living_refs.rs:761-812`；对应官方 `setSelectedSlot`/`pickSlot` |
| 完整 ContainerInput / slot / carried | itemPick、Copy、Delete（销毁槽/批量删除）、Drag、Drop 精确分支 | `client.inventory.click(screen,menu,button,slot,action,hovered,carried)` 或拆 host `hovered_slot`/`carried_item`/`last_click_action`；`client.screen.drag_post` | 官方 `AbstractContainerMenu.doClick`/`slotClicked`；`interface/menu_clicks.rs`；`ClientHost::screen_hovered_stack()`、`local_held_stack(Hand)`（`client_view.rs:183`） |
| 真正的 drop 事件 | 背包内 Q、拖出、QUICK_MOVE、previousAction、外层冷却 | `client.item_drop(slot,item,...)` 或 `relink_sounds_carried_item`+`last_click_action`+drop 钩子 | 官方 `LivingEntity.drop`/`LocalPlayer` 注入；Horizon 物品丢弃路径 |
| EditBox 值变化 | typing 仅值变化/退格/粘贴 | `client.screen.text_edited(screen_id, value)` 或 `text_edit_changed()` | `ScreenCharTypedPreEvent { field: Option<TextEdit>, ... }`（`mod_api_generated.rs:14197-14206`）；`widgets_text_edit.rs` |
| chat `system` / `chat_type` | `ignoreSystemChats` | `client.chat.received.v2(overlay,system,chat_type,text)` 或 host `chat_system`/`chat_type` | `ClientChatReceivedEvent { system, overlay, sender, chat_type, ... }`（`mod_api_generated.rs:18150-18161`）；现有桥 `lib.rs:882-892` 已拿到整个 event，只是没转发 |
| 字符串/列表/下拉设置 | `mentionKeywords`、`ignoredItems`、`ignoredBlocks`、事件 id 选择 | `register_choice` 可先做枚举；string/list 需 Horizon 设置模型扩展或自定义配置文件读写 | `SettingKind` 当前只有 toggle/choice/range/color（`content/mod_settings.rs:11-46`）；`SettingSpec::choice`；`ClientHost::config_files`（`config.rs:61-78`） |

### 8.3 缺失的世界/实体钩子（全部官方 mixin 对应）

| 官方行为 | 官方注入点 | 建议新 site（≤31 字节） | Horizon 线索 |
|---|---|---|---|
| 中继器 delay 音（pitch 0.2/0.6/1.0/1.4） | `RepeaterBlock.useWithoutItem` 后 | `client.block.use`（带 block id + state delay / `BlockState` 查询） | `block_use_without_item` 类事件/方块使用路径；`RepeaterBlock.DELAY`（1..4；用点击前 state） |
| 花盆填/取 | `FlowerPotBlock.useWithoutItem` / `useItemOn` | 同上，带 hand ItemStack / potted block | 方块使用+槽位/物品栈查询 |
| 阳光探测器 | `DaylightDetectorBlock.useWithoutItem` HEAD | `client.block.use` 或专门 site | LocalPlayer + mayBuild 条件 |
| 蛋糕进食（150ms） | `CakeBlock.eat` | `client.block.cake_eat` 或通用 block use | `CakeBlock.eat` 注入点 |
| 唱片机 | `JukeboxBlockEntity.setTheItem` HEAD | `client.block_entity.jukebox` | block entity set item 逻辑 |
| 熔炉矿车燃料 | `MinecartFurnace.interact` TAIL | `client.entity.interact`（含实体类型/手） | Horizon 实体交互事件 |
| 末影珍珠 chorus 替换 | `ThrownEnderpearl.playSound` HEAD | `client.projectile.sound` 可取消 + `play_at(pos)` | 投掷物 playSound + 位置音；不走 globalVolume |
| 冰霜行者（25%） | `FrostedIceBlock.onPlace` TAIL | `client.block.placed`（或 frosted ice 专用） | `on_block_placed_by` 类事件 |
| 拴绳断开 | `Leashable.dropLeash` TAIL | `client.entity.unleash` | dropLeash/dropItem 布尔 |
| 药水效果变化 | `START_LEVEL_TICK` 对比效果集合 | `client.tick.post` 已有，但需 host `effects` 查询；或 `client.effect.changed` | 读 `local_player.getActiveEffects` 的 id/beneficial/showIcon；首次只建基线，removed 先 added |
| 物品使用开始/结束 | `BowItem.use` / `releaseUsing` | `client.item_use.start/stop`（item,hand）或 key.use 已有近似 | `Hooks::living_entity_use_item_start/finish`、`right_click_item`；`local_held_stack(Hand)` |
| 书/菜单 tags | `TagList.isValid` 支持 menu tag | 若以后数据含 menu tag，需 host `menu_has_tag` | 当前官方 screens 无 tag，不阻塞现有数据 |

### 8.4 其他已知近似 / 不可消除差异

- **`TagPair.enabled`**：官方 2.6.0 解码但从不读取；本移植仍按其过滤（当前 57/57 全 true，运行无差异）。若未来出现 `false` 组，行为会比官方更严格。
- **BlockItem 液体/模组液体**：`sound_type` 只能按 id 排除 `minecraft:water`/`minecraft:lava`；modded liquid 无法识别（官方 `instanceof LiquidBlock`）。
- **Block 重叠胜者**：官方是 HashMap 迭代顺序；本表按生成顺序后写胜者，当前 6 个重叠块实际结果一致；未来数据变化未必。
- **`itemSoundCooldown` 上限**：宿主 UI range 收窄到 0..60 秒（官方 `0..Float.MAX_VALUE`）；读取缓存仍夹到 60。
- **`chatSoundCooldown` 上限**：同上 60 秒；计时用整数 ms，官方用 partialTick 递减的浮点秒。
- **资源包自动加载**：仍是独立未解问题（见交接 `docs/02` §3）；本转译没有改 resourcepack/launcher，也没有伪造 `horizon-mod.toml`。即使代码正确，资源包不加载时仍听不到声音。
- **旧设置迁移**：无。

---

## 9. 测试、构建与验证

### 9.1 原生测试（Linux/Windows 均可）

```powershell
$env:RUSTUP_HOME='D:\rust\rustup'
$env:CARGO_HOME='D:\rust\cargo'
$env:Path="D:\rust\cargo\bin;$env:Path"
rustc --edition 2024 --test D:\relink-h-wiki-push\templates\mod-sounds\src\lib.rs -o $env:TEMP\sounds-tests.exe
& $env:TEMP\sounds-tests.exe
```

结果：**39 passed; 0 failed**（compile 无 warning；`-A warnings` 与常规均干净）。覆盖：

- 数据：57/49/14/270、所有引用事件、可选字段存在位、tag 快照与展开数、重叠胜者、cauldron 回退；
- 设置：47 toggles + 57 ranges、键合法性/长度/字符、标签与默认值、register 不读设置/时钟、500ms 刷新、全部夹取/NaN、`sounds` 与 `relink_sounds` 立即刷新；
- 播放：globalVolume 只作用配置/动态、最终 2.0 上限、禁播条件、单项 enabled/pitch/volume；
- 屏幕：容器/创造/menu 动态、A→B 不误播、close 默认非动态、关闭动态、4 种书、非容器静默、creative scroll 50ms；
- UI：itemClick 显式/base/BlockItem/全局禁用/单项禁用、tag 展开（apple/dye/water_bucket/soup/sherd）、空栈与冷却开关/数值、共享 per-item 冷却、**禁用 item 声仍占用冷却**、创造 copy/pick（右键不再误播 delete）、非法按钮/屏、drag 节流、drop 主手与动态/回退、热条数字键/滚轮、`key.pickItem`、`key.use` 去重、**开屏/暂停后 tick 清理弓按住状态**、剑 tag/铜剑/250ms 严格边界、弓；
- 聊天：mention 大小写/子串、mention 优先且禁用不回落、message 禁用、默认无冷却、开启冷却/时长、关闭时仍重置计时、0/NaN、overlay；
- 方块：5 cause、未知/非法、tag/液体、hit 缩放、globalVolume 不影响、禁用/禁播、注册仍挂载；
- 辅助：`resolveItem` 扩展与 base、`resolveScreen` first-match。

### 9.2 生成器验证

```powershell
cd D:\relink-h-wiki-push\templates\mod-sounds
python gen_data.py D:\relink-h-work\relink-dist\sounds-translation-handoff\official-sounds-2.6.0\sounds
```

结果：57 / 49 / 14 / 270；`tag snapshot: 29 embedded tags; 13 referenced item tags; 0 unknown`；`total: 6 item sound definitions, 75 expanded item ids`；两次运行 `data.rs` SHA-256 相同 `05f3a563…`。

### 9.3 Windows 构建（已实际执行并通过）

工具：`D:\relink-h-wiki-push\target\release\relink-h.exe`（1,381,888 B，SHA-256 `b21775c2…`；由 `cargo build --release -p relink-h --locked` 重编，up-to-date 1.39s）。
基线：`horizon-baseline.exe` 212,031,488 B，SHA-256 `ab4d2c99…`，image base `0x140000000`；`relink-h sites` 22 槽、`relink-h doctor` exit 0。

**独立 Sounds**（已替换旧的 12-20 过期产物）：

```powershell
& $relink build --baseline D:\relink-h-work\relink-dist\horizon-baseline.exe `
  --map D:\relink-h-work\relink-dist\horizon-baseline.map `
  --mod D:\relink-h-wiki-push\templates\mod-sounds `
  --out D:\relink-h-work\relink-dist\sounds.hpatch `
  --apply-out D:\relink-h-work\relink-dist\horizon-moded-sounds.exe --verify
```

- `.relink` 段 RVA `0xca43000`，6,330,064 B；**17/17 slot**；`verify ...: OK`；sounds obj sha256 `4c350e97f45e…`；最终 patch/exe 哈希见下。
- 构建日志：`relink-dist\sounds-build.log`。

**组合 `graft_demo + sounds`**（`start-graft-demo.bat` 实际启动的 exe；使用支持 `--api-lib-dir` 的 `D:\relink-h-graft\target\release\relink-h.exe`，因为 wiki-push 的 relink-h 尚未合入该选项）：

```powershell
& D:\relink-h-graft\target\release\relink-h.exe build `
  --baseline D:\relink-h-work\relink-dist\horizon-baseline.exe `
  --map D:\relink-h-work\relink-dist\horizon-baseline.map `
  --mod D:\relink-h-graft\templates\graft-demo `
  --mod D:\relink-h-wiki-push\templates\mod-sounds `
  --api-lib-dir D:\relink-h-graft\target\x86_64-pc-windows-msvc\release `
  --out D:\relink-h-work\relink-dist\graft-demo-sounds.hpatch `
  --apply-out D:\relink-h-work\relink-dist\horizon-moded-graft-demo-sounds.exe --verify
```

- 18/18 slot（graft_demo 的 `client.tick.pre` + Sounds 17）；`.relink` 6,334,976 B；`verify OK`；graft_demo obj sha256 `3c667d306b01…`、sounds obj sha256 `4c350e97f45e…`；构建日志 `graft-demo-sounds-build.log`。

最终产物（`relink-dist`）：

| 文件 | 大小 | SHA-256 |
|---|---:|---|
| `sounds.hpatch` | 12,669,659 | `4d7785ce…` |
| `horizon-moded-sounds.exe` | 218,361,856 | `e7316952…` |
| `graft-demo-sounds.hpatch` | 12,680,177 | `c6569522…` |
| `horizon-moded-graft-demo-sounds.exe` | 218,366,464 | `1eb867c6…` |

（完整 SHA-256：`4d7785cec015a82ca1bf596d5caec55eea29d0f8d5ff0c9b293fffdce5863b35`、`e73169520bcba43062f81f6e257a5a3815bbc98216c58f9dd4ca4a83530b50b9`、`c6569522cd05f8678f65f4ba9bd0bd6f59f2af899f17c55c777858163c07cbbf`、`1eb867c68a66651653f8770939be4a28ac2a6e29e88a5b1cc5f0bbdcfb677eab`。）

### 9.4 运行冒烟与未验证范围

- 用 19:46 的首轮组合 exe 启动一次（`start-graft-demo.bat` 的等价参数）：`Start-Process` 的引导进程返回后，实际游戏子进程继续运行并进入/写入了 `saves\新的世界`（存档、玩家、区域文件更新时间在启动后）；窗口标题 `Horizon`、`Responding=True`、无崩溃。最终手动结束该进程；它运行的是最终 `tick.post`/右键修正之前的构建，且没有交互、听音或核对设置页。**因此这只说明该构建能启动并进入世界，不证明最终构建或任何声音在真机通过。**
- 最终构建的验证是 §9.1–9.3（原生测试 + 生成器 + 两次 Windows COFF/apply/verify）；没有再次启动最终 exe 做游戏内验收。
- **没有做**：真机逐项听音、资源包自动加载修复、真实输入槽位在游戏内的行为验证、重新加载资源包、多世界/多人、性能测量。
- 结论以 §9.1–9.3 的测试/生成/编译/补丁校验为准；真机声音验收仍需先解决资源包加载并在游戏内手工试听。

---

## 10. 剩余缺口优先级

**P0（影响能否听到/正确配置）**
1. 资源包 `assets/sounds` 的 Horizon 自动加载（独立问题；不在本模组代码内）。
2. `relink_sounds_play` 增加 `subtitle` 参数：解决字幕抑制/显示、中继器/状态/回退音的官方差异。

**P1（当前主要近似，收益最大）**
3. `client.inventory.click` / 完整 ContainerInput + slot/carried：一次性解决 itemClick/Copy/Delete/Drop 的精确分支与空槽判断。
4. `client.hotbar.selected`（或 selected-slot/hotbar-item 查询）：热条滚轮/数字键/pickItem 动态与空槽。
5. `client.screen.scroll_post`（moved/scrollOffs）：creative 滚轮/拖动滚动条；替代缓存近似。
6. chat `system`/`chat_type`：`ignoreSystemChats` 生效；`register_choice`/字符串列表：事件选择、关键词、忽略列表。
7. `client.item_use.start/stop` + SoundRef：拉弓/使用物品完整起停；同时可移除 `key.use` 近似。
8. `relink_sounds_item_has_tag`：运行时 tag 与模组剑；替代/补充离线快照。

**P2（世界动作与事件，需新 site）**
9. 方块使用/状态组（中继器、花盆、阳光探测器、蛋糕）。
10. 实体/投掷物/方块实体事件（唱片机、熔炉矿车、末影珍珠、冰霜行者、拴绳）。
11. 本地玩家效果查询/tick diff（4 个药水效果音）。
12. 输入框编辑事件（typing 精确）；`client.screen.text_edited`。

**不适用/不做**：YACL 多级界面与预览、ModMenu、冲突屏、第三方兼容 Mixin、上游注释掉的 Mixin、`SoundDefinitionReplacementEvent` 扩展 API、`SoundManager` 事件下拉。

---

## 11. 改动文件清单

修改（`D:\relink-h-wiki-push\templates\mod-sounds\`）：

- `src/config.rs`（重写：104 设置、27 音效规格、原子缓存、官方默认与夹取）
- `src/audio.rs`（重写：配置播放、globalVolume、item/screen 动态解析、Option 覆盖）
- `src/blocks.rs`（重写：后写胜者、tag/liquid、hit 缩放、无 HostGuard 纯函数）
- `src/ui.rs`（重写：screen/A→B/书、scroll、click/drag/drop、hotbar/pick、sword/bow、物品冷却）
- `src/chat.rs`（重写：冷却语义、mention 优先/不回落）
- `src/ffi.rs`（内部包装 camelCase、ABI 不变）
- `src/lib.rs`（导出保持 17 个；setting_changed 实际 id `"sounds"` + 兼容别名；注释记录宿主约束）
- `src/util.rs`（camelCase 辅助；移除未用）
- `src/mock_host.rs`（camelCase mock、寄存器/时钟计数、记录）
- `src/tests.rs`（重写：39 项）
- `src/data.rs`（重新生成：Option 字段、screen 每文件一行、expanded_items）
- `gen_data.py`（重写：目录/jar 输入、校验、tag 快照展开、幂等）
- `HANDOFF_REPORT.md`（本文件）

构建产物（`D:\relink-h-work\relink-dist\`）：`sounds.hpatch`、`horizon-moded-sounds.exe`、`graft-demo-sounds.hpatch`、`horizon-moded-graft-demo-sounds.exe`、`sounds-build.log`、`graft-demo-sounds-build.log`。

未改：`official-sounds-2.6.0/`、`relink.mod.toml`、基线 exe/map、bridge 源码、`start-graft-demo.bat`、`options.txt`（仅游戏冒烟自身写回）、`horizon-baseline.exe`。
