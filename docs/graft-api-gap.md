# Graft API 缺口与完成层级

更新时间：2026-12-27  
对应版本：Minecraft/Horizon 26.3、Fabric API `0.170.0`、Graft ABI v2、当前主线提交 `421ee84` 之后的工作区。

> 本文档区分“写了映射”“有 Rust 封装”“mock 可测”“真实 Horizon bridge 可用”“方法级覆盖”五件事。映射表里出现某个 Fabric 模块，不等于玩家安装 Graft 后该模块已经在真实游戏中生效。

## 1. 五个完成层级

| 层级 | 含义 | 能证明什么 | 不能证明什么 |
|---|---|---|---|
| `documented` | 映射表或 Wiki 中记录了概念对应关系 | 知道迁移方向 | 不能编译、不能运行 |
| `facade` | `graft-api` 中有类型、函数或注册构造器 | 模组源码可以按 Graft 风格编写一部分 | 不代表 Horizon 已实现，也不代表参数完整 |
| `mock` | `graft-mock-host` 实现了固定容量模拟状态，主机单测通过 | API 编组、句柄、错误码和基本状态转换可回归 | 不代表真实游戏语义、性能、线程模型和持久化正确 |
| `bridged` | Windows Horizon `relink-bridge` 已把操作接到真实 Horizon API，并完成基线/组合补丁验证 | 实机可调用 | 不代表所有重载、事件取消和边界情况已覆盖 |
| `method_level` | 已细化到具体方法签名、参数、返回值、事件载荷和版本差异 | 可用于自动转译建议器和 IDE 提示 | 仍需 bridge 与实机测试 |

当前没有任何 API 可以仅凭云端 mock 测试标记为 `bridged`。`HostOp` 编号稳定后，还必须在 Windows 真实 bridge 中实现对应分支并重建/链接基线。

## 2. AI 鱼 P0 能力进度

| 能力 | 公开 API | ABI | 云端 mock | 真实 bridge | 备注 |
|---|---|---|---|---|---|
| 生成实体 | `WorldExt::spawnEntity` | `EntitySpawn=121` | 已完成 | 未接入 | 暂不支持 NBT、花纹、生成原因和鱼群数据 |
| 位置/速度/朝向/生命快照 | `EntityExt::motion` 等 | `EntityMotionGet=122` | 已完成 | 未接入 | 水中状态目前由脚下方块推导 |
| 设置/累加速度 | `setDeltaMovement` / `addDeltaMovement` | `123/124` | 已完成 | 未接入 | 不包含碰撞、阻力和流体物理 |
| 旋转 | `setRotation` / `getRotation` | `125` | 已完成 | 未接入 |  |
| 传送/移动兜底 | `teleportTo` / `moveTo` | `EntityTeleport=103` | 已完成 | 未接入 |  |
| 移除 | `discard` | `EntityRemove=126` | 已完成 | 未接入 | 无掉落 |
| 世界边界 | `WorldExt::getWorldBorder`、`WorldBorder` | `WorldBorderGet=127` | 已完成 | 未接入 | Horizon 原生返回 `[minX,minZ,maxX,maxZ]` |
| 方块流体/固体状态 | `getBlockState`、`BlockStateExt` | `GetBlock=100` | 已完成 | 未接入 | 仍是粗粒度 flags，不是完整 `FluidState` |
| 实体命令标签 | `addTag` / `removeTag` / `hasTag` | `128/129/130` | 已完成 | 未接入 | 用于跨 tick 给鱼分配 `graft:fish:<id>` 等稳定标签 |
| 实体查询 | `world::queryEntities()` builder | `EntityQuery=131` | 已完成 | 未接入 | 支持类型、AABB、标签过滤；单次最多返回 32 个句柄 |
| 二进制附件 | `data_attachment::getBlob/setBlob` | `132/133` | 已完成 | 未接入 | 单值最多 512 字节；不是完整 Codec/NBT/SavedData |
| 伤害与死亡状态 | `damage`、`getHealth`、`isAlive` | `EntityDamage=102` | 已完成 | 未接入 | 死亡事件主动分发仍需 bridge/事件槽支持 |

### 2.1 鱼类缺氧/脱水的边界

缺氧、脱水伤害和死亡继续交给 Horizon/原版水生机制结算。Graft 不维护第二套氧气计数器，不主动无限供氧，也不拦截原版脱水伤害；模组只读取生命/存活状态或监听后续接通的死亡事件，再执行记忆继承、淘汰和重生逻辑。

## 3. AI 鱼下一优先级

### P0 剩余

1. Windows `relink-bridge` 接通 `HostOp 100–133` 中实际需要的分支。
2. 接通服务端 tick、实体受伤、死亡、加载、卸载事件，并明确事件取消语义。
3. 生成参数：热带鱼花纹/颜色、生成原因、初始标签、初始速度和自定义 NBT/组件。
4. 更精确的流体、碰撞箱、射线检测、高度图和区块加载状态。
5. 基因数组与探索地图的持久化方案：
   - 少量数据可使用多个 blob key；
   - 固定 10×10 区域可压缩为位图；
   - 长期方案应是世界 SavedData 或支持分块的附件存储，而不是无限扩大单个固定 ABI 结构。

### P1

- `GoalSelector`、导航、寻路、移动/视角控制；简单开阔水域可先使用速度控制。
- 实体属性、装备、状态效果、掉落物和经验。
- 物品栈、背包、容器和 Transfer API。
- 网络 payload、命令参数、资源/数据包自动挂载。
- 实体 UUID 查询、玩家查询和区块实体查询。

### P2

- 自定义渲染、模型、Screen 控件和 HUD。
- 世界生成、维度、生物群系修改。
- DataGen、GameTest、ClientGameTest。
- 路线 B 的构建期源码索引、自动注入点发现、静态插桩和基线增量重编。

## 4. Fabric 模块覆盖的正确读法

`docs/graft-fabric-api-map.yaml` 中 49 个 Fabric 模块均有概念映射，但支持度主要是：

- `direct`：命名或参数基本可直接对应；
- `adapted`：需要句柄、固定缓冲区或生命周期包装；
- `partial`：只覆盖少量入口；
- `manual`：依赖基线槽位、资源、注册表或人工移植；
- `unsupported`：当前 ABI/路线不适合直接承诺。

这些 `support` 值描述迁移方式，不等同于真实 bridge 完成度。机器可读的运行时层级放在映射文件的 `runtime_overrides` 中；未列出的条目不默认视为 `bridged`，只视为映射/设计覆盖。
