# Graft ABI 宿主函数接入指南（Horizon bridge 侧）

> 状态：ABI v2 契约说明（Fabric API 0.170.0 / Minecraft 26.3）。当前仓库只有 `graft-mock-host` 的 no_std 参考实现；Horizon 侧实现需随 Windows 基线工程接入并验证。所有实现应直接使用 `graft_abi` 的 `#[repr(C)]` 类型，不要手写“看起来一样”的结构体。

## 1. 导出方式

在 `relink-bridge` 或新的基线内置模块中用 `#[unsafe(no_mangle)] pub extern "C" fn graft_*` 导出下表函数，并确保它们出现在链接器 `.map` 中，模组编译对象才能通过 `relink-h build --map` 解析这些符号。

- 运行环境：事件回调、查询、设置、聊天、调试行、热键与注册调用都必须在游戏主线程执行；不得跨 FFI 边界 unwind。
- 句柄：`PlayerRef`/`EntityRef` 带 `id + generation`；实体销毁或世界切换后旧句柄必须返回 `NotFound`，不能解引用悬空对象。
- 指针参数：C ABI 传入的字符串/描述符只在本次调用有效；宿主不得保存裸指针（事件订阅的 `user_data` 除外，回调时原样传回）。
- 注册阶段：`graft_register_*` 与 `graft_gui_register_screen` 只允许启动阶段成功；运行期调用返回 `NotAllowed`。

## 2. 符号清单（旧 25 个 + ABI v2 `graft_host_call`）

### 查询与玩家修改

| 符号 | 语义 | Phase A 状态 |
| --- | --- | --- |
| `graft_current_player(*mut PlayerRef) -> GraftStatus` | 当前本地/服务端玩家句柄；无玩家返回 `NotFound` | 可选，需真实玩家访问 |
| `graft_current_world(*mut WorldRef) -> GraftStatus` | 当前世界句柄 | 可选，需真实世界访问 |
| `graft_player_info(PlayerRef, *mut PlayerInfo) -> GraftStatus` | 玩家快照（名字、模式、生命、坐标） | 可选 |
| `graft_entity_info(EntityRef, *mut EntityInfo) -> GraftStatus` | 实体快照（类型、名字、生命、坐标） | 可选 |
| `graft_world_info(WorldRef, *mut WorldInfo) -> GraftStatus` | 世界快照（维度、时间） | 可选 |
| `graft_player_set_health(PlayerRef, f32) -> GraftStatus` | 白名单修改生命值 | 需评估副作用，谨慎开放 |
| `graft_player_set_game_mode(PlayerRef, u32) -> GraftStatus` | 修改游戏模式 | 需评估副作用，谨慎开放 |

### 聊天、调试、输入

| 符号 | 语义 | 备注 |
| --- | --- | --- |
| `graft_chat_send(*const u8, usize, u32) -> GraftStatus` | 发送聊天/动作栏/系统消息；通道 0/1/2 | 校验 UTF-8 与长度 |
| `graft_debug_overlay_line(*const u8, usize) -> GraftStatus` | 追加 F3 调试行 | 客户端；每帧/定期刷新由宿主决定 |
| `graft_key_register(*const KeyBindingDesc, *mut KeyBindingId) -> GraftStatus` | 注册 Fabric 风格键位 | 仅客户端初始化阶段 |
| `graft_key_is_pressed(KeyBindingId) -> u32` | 轮询键位状态（0/1） | 未知/过期句柄返回 0 |
| `graft_subscribe(EventKind, i32, EventCallback, *mut c_void, *mut SubscriptionId) -> GraftStatus` | 订阅生命周期/交互事件，低优先级先执行 | Phase A 需实现多订阅分发与取消 |
| `graft_unsubscribe(SubscriptionId) -> GraftStatus` | 取消订阅 | 重复取消返回 `NotFound` |

事件载荷 `EventPayload` 为固定布局；宿主触发时填写 `kind`、`flags`（bit0=cancelled）、`world`、`entity`、`key_binding`、`value`、`text/text_len`。不得在回调期间释放模组代码或修改其内存。

### 设置

| 符号 | 语义 | 备注 |
| --- | --- | --- |
| `graft_setting_set_bool(*const Ident, u32) -> GraftStatus` | 写布尔设置项 | 仅白名单字段；未知/禁止项返回 `NotAllowed` |
| `graft_setting_get_bool(*const Ident, *mut u32) -> GraftStatus` | 读布尔设置项 | 同上 |

### 注册（启动阶段）

| 符号 | 描述符 | 备注 |
| --- | --- | --- |
| `graft_register_block(*const BlockDescriptor)` | `Ident` + 属性 + 显示名 | 需 Horizon 方块注册表写入槽位 |
| `graft_register_item(*const ItemDescriptor)` | `Ident` + 堆叠上限 + 最多 4 个组件 Ident | 物品/组件注册槽位 |
| `graft_register_entity_type(*const EntityTypeDescriptor)` | `Ident` + 类别/生命/追踪范围 | 实体注册与工厂槽位 |
| `graft_register_biome(*const BiomeDescriptor)` | `Ident` + 温度/降水 | 与数据包/世界生成耦合，风险高 |
| `graft_register_dimension(*const DimensionDescriptor)` | `Ident` + 缩放/天空光 | 风险最高，映射表为 `manual` |
| `graft_register_villager_profession(*const VillagerProfessionDescriptor)` | `Ident` + 工作站 Ident（可空） | 村民/POI 初始化槽位 |
| `graft_register_sound(*const SoundDescriptor)` | `Ident` + 默认音高/音量 | 可复用 Sounds 移植验证过的路径 |
| `graft_gui_register_screen(*const GuiScreenDescriptor)` | `Ident` + 标题 + flags | Phase A 只冻结描述符；真实 Screen/Widget 渲染需客户端槽位 |
| `graft_shader_register(*const ShaderDescriptor)` | `Ident` + stage + 入口名 | 当前明确视为 `Unsupported`，只做资源替换方向 |

### 音效

| 符号 | 语义 | 备注 |
| --- | --- | --- |
| `graft_audio_play(*const Ident, f32, f32) -> GraftStatus` | 播放已注册音效（音量、音高） | 复用现有音频宿主路径 |

### ABI v2 单分发器

| 符号 | 语义 | 备注 |
| --- | --- | --- |
| `graft_host_call(*const HostCall) -> GraftStatus` | ABI v2 所有新增能力的唯一入口 | `HostCall { op, request_len, response_len, flags, request, response }`；`request/response` 为 `graft_abi` 中的 `#[repr(C)]` 请求/响应结构 |

按 `HostCall.op`（`HostOp`）分发：

| 分组 | op | 请求 → 响应 |
| --- | --- | --- |
| 方块 | `GetBlock`(100) / `SetBlock`(101) | `BlockPosRequest` → `BlockStateInfo`；`BlockSetRequest` → 无 |
| 实体 | `EntityDamage`(102) / `EntityTeleport`(103) | `EntityDamageRequest` / `EntityTeleportRequest` → 无 |
| 网络 | `NetworkSendClient`(104) / `NetworkSendServer`(105) | `NetworkSendRequest`（`data[256]`，`len<=256`）→ 无；通道须先注册 |
| 标签/规则 | `TagContains`(106)、`GameRuleGet`(107)、`GameRuleSet`(108) | `TagQueryRequest` → `ValueResult`；`RuleGetRequest` → `ValueResult`；`RuleSetRequest` → 无 |
| 权限/附件 | `PermissionCheck`(109)、`AttachmentGet`(110)、`AttachmentSet`(111) | `PermissionCheckRequest` / `AttachmentRef` → `ValueResult` / `AttachmentValue`；`AttachmentSetRequest` → 无 |
| 世界/UI | `ParticleSpawn`(112)、`ScreenOpen`(113)、`MenuOpen`(114)、`AdvancementAward`(115) | 对应 Request 结构 → 无；目标须已注册 |
| 资源/协议 | `ResourceReload`(116)、`ModProtocolQuery`(117)、`RegistryQuery`(118)、`LookupGet`(119)、`CommandDispatch`(120) | 对应 Request → `VersionResult`/`RegistryQueryResult`/`LookupResult` 或无 |
| 模拟实体 | `EntitySpawn`(121)、`EntityMotionGet`(122)、`EntitySetVelocity`(123)、`EntityAddVelocity`(124)、`EntitySetRotation`(125)、`EntityRemove`(126) | `EntitySpawnRequest` → `EntityRef`；`EntityHandleRequest` → `EntityMotionInfo`；速度/旋转请求 → 无 |
| 世界边界 | `WorldBorderGet`(127) | `WorldQueryRequest` → `WorldBorderInfo`；Horizon 边界数组为 `[minX,minZ,maxX,maxZ]` |
| 实体标签/查询 | `EntityTagAdd`(128)、`EntityTagRemove`(129)、`EntityTagContains`(130)、`EntityQuery`(131) | `EntityTagRequest` → 无或 `ValueResult`；`EntityQueryRequest` → `EntityQueryResult`（最多 32 个句柄，`truncated` 表示截断） |
| 二进制附件 | `AttachmentBlobGet`(132)、`AttachmentBlobSet`(133) | `AttachmentRef` → `AttachmentBlobInfo`；`AttachmentBlobRequest`（最多 512 字节）→ 无；附件 id 必须先通过 `RegisterEntry(Attachment)` 注册 |
| 注册 | `RegisterEntry`(200) | `RegistryEntry` → 无；重复返回 `AlreadyExists`，容量耗尽返回 `InternalError` |

`RegistryEntry` 约定：

| 字段 | 含义 |
| --- | --- |
| `kind` | `RegistryKind`（1..60）：通道、命令、标签、规则、附件、权限、粒子、创造标签、菜单、进度、战利品、配方、资源条件、渲染器、HUD、模型、协议、群系修改、内容注册、GameTest、DataGen 等 |
| `id` / `key` | 主 id 与次要 id（目标/子项/维度/方块等，可为空 `Ident`） |
| `value` / `value2` | 数值字段（版本、默认值、数量、权限等级、tint、priority 等） |
| `priority` | 排序/插入位置（创造标签、HUD、渲染器、模型等） |
| `flags` / `text` | 标志位与最多 64 字节的文本（标题、类别、崩溃报告、调试标签等） |

注册表键去重规则：`Tag` 与 `CreativeTabItem` 用 `(kind, id, key)`，其余用 `(kind, id)`。所有 `graft_*` 调用仍必须在游戏主线程执行；注册类 op 只允许启动阶段。

## 3. 验证要求

1. 在 Windows 基线 `.map` 中确认 26 个 `graft_*` 符号（旧 25 个 + `graft_host_call`）可见；模组 `.obj` 不残留未解析符号。
2. 先接入只读查询 + 热键 + 聊天 + F3 调试线 + 事件订阅，再逐步开放注册表与 GUI。
3. `scripts/graft-selftest.sh` 在 Linux 上验证 ABI/对象打包；真实游戏行为必须在 Windows 实机重复验证。
4. 修改任一 `#[repr(C)]` 结构或函数签名时，必须同时提升 `GRAFT_ABI_VERSION` 并同步更新 `docs/graft-fabric-api-map.yaml`、`docs/fabric-api-inventory.yaml` 与 mock host。当前 `GRAFT_ABI_VERSION = 2`。