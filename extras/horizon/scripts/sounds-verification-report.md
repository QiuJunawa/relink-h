# Sounds 离线发声/字幕验证报告

**总体结果：✅ 通过**

> 无 sound card/Windows exe 也能验证：编译真实 `mod-sounds`（Linux mock host）→ 仿真 Horizon `SoundRegistry` 解析 → 仿真 `resolve`/`notify` 字幕通知。

## 汇总

- 真实模组 `sound_type` 应答：285/285（57 组 × step/fall/place/break/dig）
- 游戏可解析并尝试播放（会写入音频通道/`heard` 计数）：285/285
  - `sounds:` 自有 `.ogg` 文件：210
  - `minecraft:` 原版事件/资源引用：vanilla_event=75 + vanilla_ref=0（依赖 prepared 26.3 原版资源，VM 未带）
- 会触发字幕 overlay 通知（含原版事件按原版字幕预计）：283/285；自有事件 sounds.json 本身无 subtitle：2；翻译缺失：0
- 最终音量/音高异常：0；静音/未解析：0
- 独立事件数：220，可播放 220
- 设置项翻译：11/11（zh_cn + en_us 的 label/tooltip）
- 开关回归：关闭 blocks → override=0（应为 0），恢复 → override=1（应为 1）

## 示例事件（真实模组输出）

| 方块 | 原因 | 模组输出事件 | 解析来源 | 游戏最终 vol/pitch | 字幕键 | 中文字幕 |
|---|---|---|---|---|---|---|
| minecraft:acacia_log | step | `sounds:block.acacia_log.step` | sounds_ogg | 0.15 / 1.0 | subtitles.block.generic.footsteps | （原版字幕键，由原版 zh_cn 翻译） |
| minecraft:acacia_log | fall | `sounds:block.acacia_log.fall` | sounds_ogg | 0.5 / 0.75 | subtitles.block.generic.fall | （原版字幕键，由原版 zh_cn 翻译） |
| minecraft:acacia_log | place | `sounds:block.acacia_log.place` | sounds_ogg | 1.0 / 0.8 | subtitles.block.generic.place | （原版字幕键，由原版 zh_cn 翻译） |
| minecraft:acacia_log | break | `sounds:block.acacia_log.break` | sounds_ogg | 1.0 / 0.8 | subtitles.block.generic.break | （原版字幕键，由原版 zh_cn 翻译） |
| minecraft:acacia_log | dig | `sounds:block.acacia_log.hit` | sounds_ogg | 0.5 / 0.5 | subtitles.block.generic.hit | （原版字幕键，由原版 zh_cn 翻译） |
| minecraft:blue_ice | step | `sounds:block.packed_ice.step` | sounds_ogg | 0.15 / 1.0 | subtitles.block.generic.footsteps | （原版字幕键，由原版 zh_cn 翻译） |
| minecraft:blue_ice | fall | `sounds:block.packed_ice.fall` | sounds_ogg | 0.5 / 0.75 | （无） | （无） |
| minecraft:blue_ice | place | `sounds:block.packed_ice.place` | sounds_ogg | 1.0 / 0.8 | subtitles.block.generic.place | （原版字幕键，由原版 zh_cn 翻译） |
| minecraft:blue_ice | break | `sounds:block.packed_ice.break` | sounds_ogg | 1.0 / 0.8 | subtitles.block.generic.break | （原版字幕键，由原版 zh_cn 翻译） |
| minecraft:blue_ice | dig | `sounds:block.packed_ice.hit` | sounds_ogg | 0.5 / 0.5 | subtitles.block.generic.hit | （原版字幕键，由原版 zh_cn 翻译） |
| minecraft:glass | step | `sounds:block.glass.step` | sounds_ogg | 0.15 / 1.0 | subtitles.block.generic.footsteps | （原版字幕键，由原版 zh_cn 翻译） |
| minecraft:glass | fall | `minecraft:block.glass.fall` | vanilla_event | 0.5 / 0.75 | （无） | （原版事件，由原版 sounds.json 提供字幕） |
| minecraft:glass | place | `sounds:block.glass.place` | sounds_ogg | 1.0 / 0.8 | subtitles.block.generic.place | （原版字幕键，由原版 zh_cn 翻译） |
| minecraft:glass | break | `sounds:block.glass.break` | sounds_ogg | 1.0 / 0.8 | subtitles.block.generic.break | （原版字幕键，由原版 zh_cn 翻译） |
| minecraft:glass | dig | `minecraft:block.glass.hit` | vanilla_event | 0.5 / 0.5 | （无） | （原版事件，由原版 sounds.json 提供字幕） |
| tag:minecraft:cauldrons | step | `sounds:block.sheet_metal.step` | sounds_ogg | 0.15 / 1.2 | subtitles.block.generic.footsteps | （原版字幕键，由原版 zh_cn 翻译） |
| tag:minecraft:cauldrons | fall | `minecraft:block.netherite_block.fall` | vanilla_event | 0.5 / 0.9 | （无） | （原版事件，由原版 sounds.json 提供字幕） |
| tag:minecraft:cauldrons | place | `minecraft:block.netherite_block.place` | vanilla_event | 1.0 / 0.96 | （无） | （原版事件，由原版 sounds.json 提供字幕） |
| tag:minecraft:cauldrons | break | `sounds:block.sheet_metal.break` | sounds_ogg | 1.0 / 0.96 | subtitles.block.generic.break | （原版字幕键，由原版 zh_cn 翻译） |
| tag:minecraft:cauldrons | dig | `minecraft:block.netherite_block.hit` | vanilla_event | 0.5 / 0.5 | （无） | （原版事件，由原版 sounds.json 提供字幕） |

未覆盖示例：`minecraft:stone` —— 模组 `sound_type` 返回 0，Horizon 保留原版声音类型，由原版声音接管（不是静音）。

## 限制

- No Horizon executable runs on this VM; this verifies what the game would resolve and notify, not mixer PCM.
- minecraft: events and minecraft: file references depend on the prepared 26.3 vanilla resources (not on this VM; assumed present).
- 18 block events carry no subtitle field in the upstream sounds.json; they still play but cannot appear in the subtitle overlay.
