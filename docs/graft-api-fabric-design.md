# Graft 接口层设计：以 Fabric 为语义参照

> 状态：Phase A 骨架已落地（2026-12-22）；2026-12-24 已扩展到 ABI v2 + Fabric API 0.170.0 全 49 模块 facade（见 §9），真实 Horizon 宿主接入待 Windows 验证  
> 适用范围：Graft（暂用项目标识 `relink-h`）加载器接口层、`translate_suggestions` 转译建议器、JetBrains 插件工作流  
> 结论：**对齐 Fabric 的语义、命名和事件模型，而不是做 Java/Fabric 的二进制兼容层。**

## 1. 目标与边界

### 1.1 目标

1. Graft 模组编写者看到的接口，尽量保持 Fabric API 的心智模型：
   - 同样的注册概念：方块、物品、物品组件、实体类型、群系、维度、村民职业、音效等。
   - 同样的事件概念：玩家/实体事件、按键事件、聊天事件、世界与调试信息读取。
   - 同样的命名习惯：`namespace:path` 标识符、注册表项、事件回调、客户端/服务端区分。
2. 为 `translate_suggestions.exe` 提供**机器可读的 Fabric → Graft 接口映射表**，让 Java 模组转译 Rust 插件时能做确定性替换，而不是让模型猜接口。
3. 先固定一层薄的稳定 ABI，再把 Rust 侧易用封装与转译器生成层分开，避免接口随 Horizon 内部结构变化而反复破碎。

### 1.2 明确不追求

- 不直接运行 Java 字节码，不模仿 JVM 继承体系、反射和 Mixin。
- 不承诺 100% 覆盖 Fabric API；未映射的能力必须在映射表中显式标为 `partial`、`manual` 或 `unsupported`。
- 不把 Fabric 的类名原样照搬到 C ABI；Rust 侧使用 `snake_case` 和句柄类型，但语义、参数顺序与事件阶段尽量一一对应。
- 不因为接口层设计而改动现有 `.hpatch`、`.relink` 节格式；接口层建立在现有 `relink-site` 槽位机制之上。

## 2. 分层结构

```text
Java Fabric 模组（Yarn 映射）
        │
        │  translate_suggestions.exe
        │  读取 graft-fabric-api-map.yaml
        ▼
Graft 模组（Rust，no_std）
        │  graft-api：Fabric 形状的安全封装
        ▼
graft-abi：稳定 #[repr(C)] 句柄、函数表与错误码
        │  extern "C"，禁止跨边界 unwind
        ▼
relink-bridge / Horizon 基线槽位
        │
        ▼
Horizon 26.3 内部实现
```

建议新增两个 Rust crate：

| crate | 职责 | 约束 |
| --- | --- | --- |
| `graft-abi` | 稳定 ABI 类型：句柄、切片、结果码、函数表、事件描述符 | 只依赖 `core`，不改布局；所有字段有显式宽度与对齐 |
| `graft-api` | 面向模组开发者的 Fabric 形状 API：`registry::block`、`event::player`、`world`、`input` 等 | 只调用 `graft-abi`；默认 `no_std`；不暴露 Horizon 内部类型 |

> 下文和映射表统一用 `graft::...` 表示对外 API 路径；对应 Rust 包名为 `graft-api`，库名固定为 `graft`。

现有 `relink-site` 继续承担基线槽位/默认实现的最小职责，不把整套 Fabric 形状 API 塞进槽位定义中。

## 3. 与手写需求清单的对应关系

| 手写清单 | Fabric 语义参照 | Graft API 草案 | 首期可行性 |
| --- | --- | --- | --- |
| 新增方块、方块属性 | Block / Block.Settings、注册表 | `graft::registry::block::{BlockBuilder, BlockSettings}` | 需要 Horizon 启动期注册表写入槽位；属第二阶段 |
| 新增物品、物品组件 | Item、ItemStack、DataComponentType | `graft::registry::item`、`graft::item::component` | 需要组件注册与物品构造槽位；属第二阶段 |
| 新增实体类型 | EntityType、EntityType.Builder | `graft::registry::entity_type` | 依赖实体注册与工厂槽位；属第二阶段 |
| 新增群系、维度 | Biome、DimensionType 与世界生成注册 | `graft::registry::biome`、`graft::registry::dimension` | 高风险，世界生成与数据包/资源管线耦合 |
| 新增村民职业 | VillagerProfession、交易表 | `graft::registry::villager_profession` | 依赖村民与 POI 初始化槽位；属第二阶段 |
| 新增 GUI | Screen / Widget / ScreenEvents | `graft::gui::{Screen, Widget, Event}` | 需要 Horizon 客户端渲染与输入槽位；高风险、可做最小子集 |
| 热键 | KeyBindingHelper / KeyBinding | `graft::input::{KeyBinding, register}`、按键事件 | 首期可做，客户端槽位依赖较低 |
| 着色器 | Fabric Rendering / 资源重载 | `graft::render::shader` | 高风险；先做资源装载/替换，运行时管线后置 |
| 音效 | SoundEvent、注册音效、播放 | `graft::registry::sound`、`graft::audio::play` | 已有 Sounds 移植基础；先做声明与播放，再开放注册 |
| 修改以上内容 | Registry replace / mixin 等 | `graft::registry::*::modify`（受限） | 默认不开放任意覆写；仅提供明确槽位 |
| 获取玩家/实体信息 | PlayerEntity / Entity getter | `graft::player::PlayerRef`、`graft::entity::EntityRef` | 首期可做，句柄只读 |
| 监测热键 | ClientTickEvents + KeyBinding | `graft::input::on_key` | 首期可做 |
| 聊天 | Client/Server MessageEvents、发送消息 | `graft::chat::{send, on_message}` | 首期可做，注意客户端/服务端分流 |
| 世界信息 | World / ClientWorld getter | `graft::world::WorldRef` | 首期可做只读查询 |
| 调试信息（F3） | DebugHud / debug strings | `graft::debug::overlay` | 首期可做文本叠加，格式对齐 Fabric 调试行 |
| 更改设置项、玩家 | ClientOptions / PlayerEntity 修改 | `graft::settings`、`graft::player::PlayerMut` | 首期先限制在明确白名单字段，避免任意写内部状态 |
| Mods 页 | Mod Menu 类展示页 | 后续 GUI/管理页独立设计 | 本轮只记录 UI 原型，不混入 API 层 |

## 4. 接口对齐规则

### 4.1 命名与标识

- 标识符统一为 `namespace:path` 字符串，Rust 侧封装为 `graft::Ident`；保留 Fabric 的 `Identifier` 构造与拼接语义。
- 模块名使用 Fabric 的概念词，不强行照抄 Java 包路径：
  - `graft::registry::block`
  - `graft::registry::item`
  - `graft::registry::entity_type`
  - `graft::registry::biome`
  - `graft::registry::dimension`
  - `graft::registry::villager_profession`
  - `graft::registry::sound`
  - `graft::event`
  - `graft::world`
  - `graft::player`
  - `graft::entity`
  - `graft::input`
  - `graft::gui`
  - `graft::debug`
  - `graft::settings`
- 事件按 Fabric 的生命周期和交互阶段命名，并显式区分 `client` / `server`：
  - `event::server_tick_end`
  - `event::client_tick_end`
  - `event::player_join`
  - `event::player_leave`
  - `event::use_block`
  - `event::attack_entity`
  - `event::chat_message`
  - `event::key_action`
  - `event::world_tick`

### 4.2 句柄与所有权

- Java 对象不能直接暴露为 Rust 引用。统一使用带类型标记的句柄：

```rust
#[repr(C)]
pub struct EntityRef { pub id: u64, pub generation: u32, _pad: u32 }

#[repr(C)]
pub struct PlayerRef { pub handle: EntityRef }
```

- 句柄是**宿主拥有**的轻量引用，只在当前回调或明确租约内有效；跨回调保存前必须复制为owned值或重新解析。
- 每个句柄带 `generation`，防止实体销毁后旧句柄被误用。
- 返回字符串/切片时使用“宿主缓冲区 + 长度”或回调写入器，避免跨 DLL 分配/释放。
- 所有写操作通过显式的 `PlayerMut`、`WorldMut` 或 builder 执行，只读查询默认不可变。

### 4.3 ABI 与错误处理

- 跨模组与宿主边界只使用 `extern "C"` 和 `#[repr(C)]` 类型；Rust 内部可以用泛型、trait 和零成本封装。
- 模组编译为 `no_std`；禁止 Rust panic 跨 FFI 边界。每个导出函数在边界捕获/转换为错误码，或约定 `panic = "abort"` 并在文档中说明。
- 统一错误枚举：

```rust
#[repr(C)]
pub enum GraftStatus {
    Ok = 0,
    InvalidArgument = 1,
    NotFound = 2,
    NotAllowed = 3,
    Unsupported = 4,
    InternalError = 5,
}
```

- 所有事件回调在游戏主线程执行；文档中标注客户端/服务端线程约束，不承诺线程安全队列。

### 4.4 注册方式：声明式优先

Fabric 常用 `Registry.register(...)` 或 builder 在初始化阶段注册对象。Graft 建议：

1. 模组在 `relink.mod.toml` 声明静态注册项；
2. 运行时由生成的 `register()` 入口调用 `graft::registry::*` builder；
3. builder 只允许在启动阶段调用，返回稳定句柄；游戏开始后写注册表一律返回 `NotAllowed`；
4. 需要修改既有注册项时，不提供任意写入，而是预先在 Horizon 基线留出明确槽位；映射表标注 `partial` 或 `manual`。

这样转译器可以把常见的 Fabric 注册代码块映射为 Graft 的声明式注册，而不用模拟 Fabric 的动态注册表语义。

## 5. 转译建议器与接口映射表

### 5.1 单一事实来源

`graft-fabric-api-map.yaml` 是接口映射的唯一事实来源：

- Rust 侧可用于生成或校验 `graft-api` 的接口清单；
- `translate_suggestions.exe` 读取它生成替换建议；
- JetBrains 插件读取同一份表做补全、跳转和“此 Fabric API 暂无对应”的提示。

建议字段：

```yaml
schema_version: 1
target:
  loader: graft
  minecraft: "26.3"
  fabric_api: "0.170.0"
  mappings: yarn
entries:
  - id: core.identifier
    category: core
    fabric_symbols:
      - net.minecraft.util.Identifier
    graft_api: graft::Ident
    kind: type
    support: direct
    notes: "语义一致；构造与拼接由 graft::Ident 封装"
  - id: key_binding.register
    category: input
    fabric_symbols:
      - net.fabricmc.fabric.api.client.keybinding.v1.KeyBindingHelper
    graft_api: graft::input::register
    kind: function
    support: adapted
    notes: "需客户端初始化阶段调用"
```

### 5.2 支持等级

| 等级 | 含义 | 转译器行为 |
| --- | --- | --- |
| `direct` | 语义和调用方式基本一致 | 自动替换并生成建议 |
| `adapted` | 语义对应，但参数/句柄需包装 | 生成适配代码和注释 |
| `partial` | 仅部分能力可用 | 生成可用子集，并标记缺口 |
| `manual` | 需人工选择槽位或重写逻辑 | 只给迁移指引，不自动改 |
| `unsupported` | 当前无法表达（如 Mixin、反射） | 明确报错并保留 TODO |

### 5.3 版本策略

- 映射表锁定 Minecraft `26.3` 与 Fabric API `0.170.0`（26.3 分支 commit `d70742fc2078992e3848a3a4263267896c09a4a0`，2026-12-18）；版本已写入 `target.fabric_api` 与 `docs/fabric-api-inventory.yaml`。
- 每次升级 Fabric 参照版本，先更新映射表并跑接口兼容测试，再更新转译器规则。
- 转译器输出必须带来源信息：匹配到的映射项、支持等级、未解决符号列表。

## 6. 建议的落地顺序

### 阶段 A：冻结接口规范与 ABI（不改 Horizon 行为）

1. 确定参照的 Fabric API 版本与 Yarn 映射版本。
2. 写定 `graft-abi` 的句柄、状态码、事件描述符布局。
3. 落地首批只读/客户端能力：`Ident`、`PlayerRef`、`EntityRef`、`WorldRef`、聊天、F3 调试文本、热键注册与按键事件。
4. 完成 `graft-fabric-api-map.yaml` 的首批条目，并以最小样例验证 `translate_suggestions` 能读取并输出建议。

### 阶段 B：注册表与数据结构

按风险从低到高接入：

1. 方块属性、物品与物品组件；
2. 实体类型、村民职业；
3. 群系、维度、世界生成；
4. 音效注册与播放（复用 Sounds 移植验证过的宿主路径）。

### 阶段 C：GUI、着色器与工具链

1. `graft::gui` 最小 Screen/Widget/事件模型；
2. 着色器先走资源替换，不做任意渲染管线注入；
3. `translate_suggestions.exe` 与 JetBrains 插件工作流（参照 Gradle/Fabric 的构建—运行闭环）。

每一阶段都必须以 Windows 实机基线与合成模组验收，不在 Linux 云主机上把“能编译”当成“能在 Horizon 运行”。

## 7. 可行性判断与风险

| 风险 | 说明 | 对策 |
| --- | --- | --- |
| Fabric → Rust 语义差异 | Java 继承、泛型、回调接口无法逐字映射 | 只对齐能力和事件阶段；映射表标注 `adapted/partial/manual` |
| Horizon 无符号表 | 每个接口都需要基线槽位或可验证调用点 | 接口清单与槽位清单一起评审；没有槽位的能力不承诺 |
| 动态注册 | Horizon 内部注册表可能不是运行时可变结构 | 声明式注册 + 启动期写入；修改已有项只开放明确槽位 |
| ABI 稳定性 | 句柄布局、回调签名变化会导致所有模组重编译 | 固定 `#[repr(C)]`，版本化 ABI，句柄带 generation |
| 生命周期/线程 | Java 对象可直接持有，Rust 句柄可能悬空 | 租约 + generation + 游戏主线程约束 |
| 范围膨胀 | 方块、群系、维度、GUI、着色器同时做会失控 | 按阶段落地；Phase A 先做读取、事件、热键、聊天、调试 |
| 转译器误替换 | 同名 API 语义不完全一致 | 支持等级驱动；`partial/manual/unsupported` 不自动改写 |

**结论**：把 Graft 接口设计成 Fabric 形状的 Rust facade 是可行且值得的；核心难点不在 Rust 语法，而在 Horizon 是否提供对应槽位，以及 ABI 句柄/生命周期约束。先用映射表把“哪些对齐、哪些只是适配、哪些暂不支持”写清楚，后续转译建议器和 JetBrains 插件才不会建立在猜测上。
## 8. Phase A 实施状态（2026-12-22）

**已落地**

- `crates/graft-abi`：`GraftStatus`、`Ident`、`PlayerRef`/`EntityRef`/`WorldRef`、事件回调与事件载荷、全部注册/GUI/着色器/音效描述符，以及 25 个 `graft_*` 主机函数声明。关键布局带编译期断言（`Ident` 136 字节、句柄 16 字节等）。
- `crates/graft-api`（库名 `graft`）：Fabric 形状的安全封装，模块包括 `player`、`entity`、`world`、`event`、`input`、`chat`、`debug`、`settings`、`registry::{block,item,entity_type,biome,dimension,villager_profession,sound}`、`gui`、`render`、`audio`。所有包装函数内联，单对象模组构建不引入额外 graft 符号。
- `crates/graft-mock-host`：no_std 的 25 个 `graft_*` mock 宿主，含调用计数、键位状态、单一事件订阅者和白名单设置，用于单测与合成基线；同时可作为 Horizon bridge 的适配参考。
- `templates/graft-demo`：使用 `graft::player::PlayerExt`、`debug::overlay_bytes`、`chat::send_str`、`input::KeyBinding` 的真实 no_std 模板模组。
- `relink-h build --api-lib-dir <dir>`：为模组编译传入 `--extern graft` / `--extern graft_abi` 与依赖搜索路径，把 API 调用解析到基线 `.map` 中的 `graft_*` 主机符号。
- `docs/graft-fabric-api-map.yaml`：28 条 Fabric → Graft 映射草案；`scripts/check_graft_map.py` 校验结构、支持等级与手写清单覆盖。
- `scripts/graft-selftest.sh`：在云主机完成单测 → Windows no_std rlib 编译 → 合成基线（mock host 符号）→ `graft-demo` 编译打包应用校验 → objdump 目标符号调用核对。

**当前边界（尚未声称完成）**

- Horizon 真实 bridge 尚未实现 `graft_*` 宿主函数；需要在 Windows 基线工程里把 `relink-bridge` 的 Horizon API 接到这些符号（或由新 bridge 模块导出）。当前 mock host 只验证 ABI、构建链路与接口形态，不代表游戏内能力已经存在。
- 方块/物品/实体类型/群系/维度/村民职业/GUI/着色器的注册目前是 API 形状 + ABI 描述符 + mock 接受；真实 Horizon 槽位、注册表写入与资源管线仍需逐项验证。`graft_shader_register` 在 mock 中明确返回 `Unsupported`，映射表对应条目保持 `manual`。
- Fabric API 具体版本仍为 `PIN_AT_BASELINE`，Windows 基线锁定后需补全映射表中的空 `fabric_symbols` 并人工复核。
- `translate_suggestions.exe` 交互式 CLI、JetBrains 插件与 Gradle 式工作流尚未实现；批处理自动转译器 `tools/java2rs` 与 `graft::java` 运行时已落地（详见 `docs/graft-java2rs-map.yaml` 与 `tools/java2rs/README.md`），映射表与校验脚本可直接作为其输入。

**可复现命令**

```bash
cd relink-h
export PATH="$HOME/.cargo/bin:$PATH"
cargo test --workspace
python3 scripts/check_graft_map.py docs/graft-fabric-api-map.yaml
./scripts/graft-selftest.sh
./scripts/selftest.sh   # 既有加载器回归，仍应全过
```


---

## 9. 全量 Fabric API 26.3 对齐（ABI v2，2026-12-24）

> 目标修正：上一轮 Phase A 只覆盖了 28 条核心能力；本轮按“Fabric 有的 API 都要有”把基线扩展到 **Fabric API 26.3 全部 49 个模块（含 deprecated `fabric-resource-loader-v0`）**。这里的“有”是指每个模块都有可编译的 Graft Rust facade 与映射项，并尽可能走通 ABI v2 与 mock host；不是声称每个 Java 方法/内部类都 1:1 翻译完成。

### 9.1 版本基线

- Fabric API：`0.170.0`（`gradle.properties`），Minecraft `26.3`。
- 源码 commit：`d70742fc2078992e3848a3a4263267896c09a4a0`（2026-12-18）。
- 机器清单：`docs/fabric-api-inventory.yaml`（`scripts/fabric_inventory.py` 生成），共 **49 个模块、431 个 API Java 文件、620 个公开 API 类型**。
- 映射表：`docs/graft-fabric-api-map.yaml`，共 **120 条**（模块级 49 条 + 能力级条目），校验器强制所有 49 个模块都有映射。

### 9.2 ABI v2：单分发器 + 统一注册描述

ABI v1 的 25 个固定 `graft_*` 符号全部保留；新增：

- `graft_host_call(*const HostCall) -> GraftStatus`：所有新能力的唯一 FFI 入口，模组对象只需要解析这一个新增宿主符号。
- `HostOp`：运行时操作码（`GetBlock`/`SetBlock`、`EntityDamage`/`EntityTeleport`、`NetworkSendClient`/`Server`、`TagContains`、`GameRuleGet`/`Set`、`PermissionCheck`、`AttachmentGet`/`Set`、`ParticleSpawn`、`ScreenOpen`、`MenuOpen`、`AdvancementAward`、`ResourceReload`、`ModProtocolQuery`、`RegistryQuery`、`LookupGet`、`CommandDispatch`、`RegisterEntry`）。
- `RegistryEntry` + `RegistryKind`（60 种）：用统一 `(id, key, value, value2, priority, flags, text)` 记录声明式注册，覆盖网络通道、命令、标签、游戏规则、数据附件、权限、粒子、创造标签、菜单、进度、战利品、配方、资源条件、流体/实体/方块渲染器、HUD、模型修改、协议、群系修改、可燃/堆肥/燃料、方块实体、属性、同步注册表、Screen、Shader、GameTest、DataGen 等。
- 事件枚举从 9 种扩展到 60 种（生命周期、tick、实体事件、交互、消息、Screen、HUD/World 渲染、Tooltip、创造标签、命令、权限、战利品、配方同步、资源重载、网络接收等）。

### 9.3 `graft-api` 模块覆盖

| 分类 | Graft 模块 |
| --- | --- |
| 核心/事件 | `api_base`、`lifecycle`、`entity_events`、`interaction`、`message`、`command`、`networking`、`event`、`player`、`entity`、`world`、`settings` |
| 数据/安全 | `game_rule`、`permission`、`data_attachment`、`registry_sync`、`mod_protocol`、`serialization`、`resource_loader`、`resource_condition`、`crash_report`、`debug_api` |
| 内容/注册 | `registry::{block,item,entity_type,biome,dimension,villager_profession,sound}`、`block`、`block_getter`、`item`、`biome`、`dimensions`、`object_builder`、`tag`、`convention_tags`、`content_registries`、`creative_tab`、`menu`、`advancement`、`loot`、`recipe`、`particles`、`lookup`、`transfer`、`data_generation`、`gametest`、`client_gametest` |
| 客户端 | `key_mapping`、`screen`、`rendering`（HUD/实体/方块实体/颜色/世界/精灵）、`renderer`、`rendering_fluids`、`model_loading`、`sound`、`shader`、`gui`、`render`、`input`、`chat`、`audio` |

Fabric 中偏 Mixin/内部实现的模块（`fabric-renderer-indigo`、`fabric-transitive-access-wideners-v1`）保持 `manual` 映射：Graft 不提供任意内部字段覆写，转译器只输出迁移建议。数据生成/GameTest 目前提供注册元数据（`partial`），需要后续实现工具链与测试运行器。

### 9.4 当前验证

- `cargo test --workspace`：原有 25 项 + `graft-api` 13 项（覆盖 49 模块存在性、网络、命令、标签、游戏规则、权限、附件、菜单、进度、配方、粒子、渲染/模型注册、Transfer、序列化等）全部通过。
- `scripts/check_graft_map.py`：120 条映射通过；49 个模块全部有映射；`fabric_api=0.170.0`，`abi=2`。
- `scripts/graft-selftest.sh`：Windows no_std rlib 编译、合成基线（`graft_host_call` 等 26 个符号）、`graft-demo`（同时调用旧符号与 `graft_host_call`）打包/应用/校验全部 PASS。
- 既有 `scripts/selftest.sh` 回归仍保持通过。

### 9.5 必须如实保留的边界

- 真实 Horizon bridge 仍只存在 mock 实现；`graft_host_call` 的 22 个 op 与 60 种注册项需要按 `docs/graft-host-bridge-guide.md` 在 Windows 基线工程逐项接入并实机验证。
- “49 个模块都有 facade”不等于“Fabric 的每个 Java 重载/内部字段都支持”：复杂渲染管线、Mixin、Access Widener、数据生成执行器、客户端 GameTest 运行器仍是 `partial`/`manual`，需要后续迭代。
- `translate_suggestions.exe` 与 JetBrains 插件仍未实现，但 `docs/fabric-api-inventory.yaml` + 120 条映射 + `docs/graft-java2rs-map.yaml` 已提供机器可读输入；`tools/java2rs` 已用 3,212 个 Java 文件 / 9 个模组完成自动转译与 `rustc` 编译压测（9/9 编译通过；异常流与匿名类捕获已自动转译，Mixin 注解自动抽取为结构化 `graft.mixin.yaml`，仅剩 native 338 + Overwrite 8 项 `MANUAL`）。
