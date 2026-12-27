# Graft 同槽位多订阅分发设计

状态：云端 v0 已实现（2026-12-27），真实 Horizon 基线需在 Windows 侧同步 `relink-site` 与 `relink-bridge` 后重编。

## 1. 目标

多个独立模组或多个独立 `.hpatch` 合并后，可以订阅同一个 `relink-site` Hook/Slot，而不是在打包阶段报 “one subscriber per site”。

本方案只扩展现有快速路径，不替代路线 B（构建期源码插桩 + 静态重编译/基线补丁）。官方 Hook 仍是已有扩展点；当目标注入点没有现成 slot 时，仍走源码索引和路线 B。

## 2. 为什么不是简单拼接函数指针

旧槽位只有一个 `target`：

```text
slot + 48  target
slot + 56  default_target
slot + 64  flags（保留为 0）
```

多个已经定型的 PE 补丁也不能通过移动 `.relink` 节或顺序覆盖 `target` 形成调用链：

- ADDR32NB/REL32/DIR64 修复已经按旧布局消费；
- 每个补丁都假设新节从同一个首选 RVA 开始；
- 后一个补丁覆盖前一个 `target` 后，前一个模组不会被调用；
- 带参数槽位的签名随 site 变化，不能写死成 `fn() -> u32` 循环。

因此分发表必须在对象级重链接阶段生成，并由基线侧知道当前 site ABI 的调用方法转发参数。

## 3. ABI v2 数据结构

`RelinkSlot` 仍为 72 字节，不改变已有字段偏移；`abi_version` 升到 2，`flags` 在多订阅时存分发表的绝对 VA。

分发表放在新 `.relink` 节，全部使用 RVA，避免表内处理器指针需要大量重定位：

```text
offset  size  field
0       8     magic = b"GRAFTSUB"
8       4     version = 1
12      4     policy（1=all，2=first_handled）
16      4     arity（文档/诊断用）
20      4     subscriber_count
24      4     table_rva（用于从运行时 VA 反推镜像基址）
28      4     default_rva
32      ...   handler_rva[count]
```

`flags` 指向该表。因为 `flags` 位于基线已有 PE 页，打包器会把该字段作为 DIR64 重定位项合并进原 `.reloc` 页块；保留 ASLR 时加载器会修正表 VA。

单订阅不生成分发表，`flags=0`，仍走原来的直接 `target` 快速路径。

## 4. 分发语义

### 4.1 顺序

同一 site 的处理器按以下键稳定排序：

1. `[[hook]] priority`，小者先执行；
2. 模组依赖求解后的加载顺序；
3. 符号名。

`before/after` 钩子级字段已能被清单解析，但当前不参与同槽排序；多订阅时如果填写会明确报错，避免静默忽略。现阶段使用 `priority`、模组 `[[require]]` 和 `[order]`。

### 4.2 `all`

默认策略，适用于通知型事件：

```toml
[[hook]]
site = "client.tick.post"
symbol = "my_on_post"
priority = 0
# dispatch = "all" 可省略
```

运行时依次调用全部订阅者。对于 `()` 事件，返回值被忽略；对于有返回值的调用签名，最后一个处理器的返回值作为结果。

### 4.3 `first_handled`

适用于“返回非零表示已处理/取消原版行为”的覆盖型槽位：

```toml
[[hook]]
site = "block.play_hit_sound"
symbol = "sounds_play_hit_sound"
dispatch = "first_handled"
```

运行时按顺序调用：

1. 某个订阅者返回非零：立即短路并返回该值；
2. 所有订阅者均返回零：调用基线默认函数；
3. 单订阅时不强制要求表，直接调用当前 target；取消/覆盖语义由基线调用点和模组返回值约定决定。

同一 site 不能混合显式 `all` 与 `first_handled`。如果只有部分模组声明 `first_handled`，只要没有显式 `all`，该 site 使用 `first_handled`；未声明策略的模组按同一取消 ABI 参与。

## 5. 参数转发

`relink-site` 提供 `call0` 到 `call8`，以及对应的 `call_first_u32_0` 到 `call_first_u32_8`。泛型参数按 Windows x64 ABI 分类：

- 整数、指针、`usize`、`u32`、`i32` 等使用整数寄存器；
- `f32/f64` 使用 XMM 寄存器；
- 更大的结构继续按 site 契约通过 `#[repr(C)]` 指针传递。

基线桥接不能再把槽位简单 `transmute` 成固定函数后只调用一次；需要改用对应元数的方法。例如：

```rust
CLIENT_SCREEN_MOUSE_SCROLL_PRE.call2::<u32, f64, ()>(has_menu, scroll_y);
BLOCK_PLAY_HIT_SOUND.call_first_u32_4(block_ptr, block_len, tag_ptr, tag_len);
```

云端已更新：

- `extras/horizon/bridge/src/lib.rs`
- `baseline/relink-bridge/src/lib.rs`

真实 Windows 工程以 `D:\relink-h-work\hz-latest\extras\mods\relink-bridge` 当前源码为准，同步时需要重新应用这些调用点修改。

## 6. 与多 `.hpatch` 合并的关系

`relink-h merge` 从每个 link bundle 重建原始 COFF、完整清单和基线符号引用，然后调用同一个 `build_patch`。因此：

- 构建期多个 `--mod`；
- 启动器扫描多个 linkable `.hpatch` 后的对象级合并；
- CLI `relink-h merge`；

三条路径共用同一份排序、分发表、重定位和校验逻辑。

旧版没有 `link_bundle` 的最终补丁仍不能安全对象级合并，也不能在玩家侧追加同槽分发表；需要用新版工具重新构建。

## 7. 兼容性

- 槽位记录大小和字段偏移不变，仍是 72 字节。
- ABI v1 基线可继续处理单订阅；扫描器接受 ABI 1/2。
- 多订阅要求槽位 ABI v2，否则打包报错并要求重编基线。
- 新增 `SlotPatch.expected_flags_hex/new_flags_value` 均为可选字段；旧补丁 JSON 可反序列化。
- `HPATCH_FORMAT` 暂不递增，因为新增字段可选且旧启动器会忽略 `flags`；但旧启动器不能正确执行多订阅，因此发布多订阅组合时应同时更新启动器。

## 8. 已验证范围

云端 Linux 合成 PE 自测：

- `scripts/selftest.sh`：两个独立模组订阅 `client.tick.pre`，生成 `GRAFTSUB`、写入 `flags`、合并同页 `.reloc`，apply/verify 与独立 Python 校验通过。
- `scripts/graft-selftest.sh`：三个独立 `.hpatch` 经 `relink-h merge` 合并，其中 `graft-demo` 与 `pre_second_test` 同订阅 `client.tick.pre`，验证两个 site 均通过。
- `cargo test --workspace` 通过。

尚未验证：

- Windows 真实 Horizon 基线重编；
- 真实带参槽位的运行时寄存器/栈行为；
- 多个模组在游戏内的优先级、取消短路、声音/输入/GUI 实际效果；
- 钩子级 `before/after` 拓扑排序和多订阅 trampoline 的更复杂事件阶段（before/cancel/after）。

## 9. 后续

1. Windows 同步 `relink-site`、`relink-h`、`graft-launcher` 和 bridge 调用点，重编真实基线。
2. 为 Sounds 的 `block.sound_type`、`block.play_hit_sound` 标记 `dispatch = "first_handled"`；其他通知槽保持默认 `all`。
3. 若需要 `before/after`，在同 site 订阅图上做拓扑排序，并补齐循环/缺失模组错误。
4. 若未来需要事件阶段（可取消前通知、取消后通知、修改返回值），再把表策略从 `all/first_handled` 扩展为显式 phase/result combiner；不要把所有槽位都假设成“非零即取消”。
