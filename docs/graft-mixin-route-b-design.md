# Graft Mixin 路线 B 设计：构建期源码插桩

> 状态：设计决策记录（2026-12-25）
>
> 结论：Graft 的注入能力以 **路线 B：构建期源码插桩 + Relink-H 静态重编译/补丁** 为默认实现；Horizon 已有 Hook 只作为快速路径和已暴露扩展点的适配层，不再要求所有能力都必须由 Horizon 官方预先埋 Hook。

## 1. 为什么选路线 B

Hook 的局限是：它只能覆盖 Horizon 作者事先想到并暴露的扩展点。没有预留 Hook 的内部函数、调用点或字段，模组无法从外部介入。

路线 B 把“扩展点”从“预先埋好的 Hook API”变成“构建期在 Horizon 源码中定位并改写代码”：

- 不要求 Horizon 官方先加 Hook；
- 可以注入没有公开 API 的内部函数；
- 可以同时处理 `HEAD`、`TAIL`、返回值、参数、调用点和局部变量；
- 锚点由源码索引和选择器自动发现，不需要人工列举每个匹配点。

需要明确：路线 B 仍然需要“选择注入目标”，只是这个目标由模组声明，构建工具去源码里查找，不再依赖 Horizon 预先提供。

## 2. 对外 API 规范

对外只暴露类风格接口：

- 类型使用 PascalCase：`Entity`、`Mob`、`Level`、`WorldBorder`、`Navigation`、`Vec3`；
- 方法使用 camelCase：`getPosition`、`getDeltaMovement`、`setDeltaMovement`、`moveSelf`、`teleportTo`、`moveTo`；
- 通过 `struct` + `impl` 模拟类，通过 `trait` 模拟接口；不使用 Rust 继承；
- 对外 facade 模块统一 `#![allow(non_snake_case)]`。

示例：

```rust
pub struct Entity { /* opaque */ }

impl Entity {
    pub fn getPosition(&self) -> Option<Vec3>;
    pub fn getDeltaMovement(&self) -> Option<Vec3>;
    pub fn setDeltaMovement(&self, velocity: Vec3) -> bool;
    pub fn moveSelf(&self, delta: Vec3) -> bool;
    pub fn teleportTo(&self, pos: Vec3) -> bool;
}

pub struct Mob { /* opaque */ }

impl Mob {
    pub fn getNavigation(&self) -> Navigation;
    pub fn moveTo(&self, x: f64, y: f64, z: f64, speed: f64) -> bool;
}

pub struct WorldBorder;

impl WorldBorder {
    pub fn getBounds(&self, level: &Level) -> Option<BorderBounds>;
    pub fn clamp(&self, x: f64, z: f64, margin: f64) -> Option<[f64; 2]>;
}
```

内部实现不对外泄漏：

- `graft_abi::{HostCall, HostOp, GraftStatus, ...}` 不直接 re-export 到公开模块；
- `graft_*` C ABI 符号、`RelinkSlot`、生成的 `__graft_*` 符号、源码变换器内部 IR 全部保持私有；
- 内部实现可以继续使用 Rust 惯用的 `snake_case`，不影响外部阅读；
- 只有对外 facade、文档示例和 `translate_suggestions` 映射目标使用 camelCase。

## 3. 注入声明

模组用独立声明描述 Mixin，不把内部 ABI 暴露给模组作者：

```rust
#[graft::Mixin(
    target = "horizon_client::mobs::living::LivingEntity::move",
    at = "Head",
    cancellable = true
)]
fn onFishMove(ctx: &mut EntityMoveContext) -> Flow {
    // ctx.getEntity(), ctx.getDelta(), ctx.setDelta(), ctx.cancel()
    Flow::Continue
}
```

或在 `graft.mixin.yaml` 中声明：

```yaml
mixins:
  - id: mymod.fish.border
    target: "horizon_client::mobs::living::LivingEntity::move"
    at: "Head"
    kind: "Inject"
    cancellable: true
    handler: "mymod_hooks::onFishMove"
```

选择器支持：

- 精确路径：`crate::module::Type::method`；
- 通配：`horizon_client::mobs::**::aiStep`；
- 按调用点：`call = "Entity::setDeltaMovement"`；
- 按签名哈希过滤，避免同名重载误匹配。

## 4. 构建期流水线

```text
graft.mixin.yaml / #[graft::Mixin]
        │
        ▼
graft-inject scan
  - 解析 Horizon workspace 源码（syn）
  - 建立 item / method / call site / local 索引
  - 输出匹配报告、签名哈希、冲突列表
        │
        ▼
graft-inject apply
  - 复制并改写 Horizon 源码
  - 插入 Hook 调用、上下文结构和类型检查代码
  - 生成 graft_hooks_generated.rs
  - 生成每个注入点的 RelinkSlot 定义
        │
        ▼
cargo build（基线，Windows 8GB 机器）
        │
        ▼
horizon-baseline.exe + baseline.map + baseline.pdb
        │
        ▼
relink-h build --mod <mod>
  - 只编译模组对象
  - 将模组导出的 Hook handler RVA 写入对应 slot
  - 生成 .hpatch / horizon-moded.exe
```

### 基线重建规则

- **改模组逻辑**：不重编 Horizon 基线，只重编模组并重新应用补丁；
- **新增/修改/删除注入点或选择器**：必须重编基线；
- **升级 Horizon commit**：重新 scan，签名哈希变化时构建失败并报告锚点漂移。

## 5. 支持的注入语义

第一阶段优先实现：

| Kind | 语义 | 实现方式 |
|---|---|---|
| `Inject` | 函数 `Head` / `Tail` / `Return` 回调，可取消 | 在目标位置插入上下文构造和 handler 调用 |
| `ModifyArg` | 修改某次调用的实参 | 调用表达式前插入可变临时变量和写回 |
| `ModifyLocal` | 修改函数内局部变量 | 声明后插入可变包装和写回 |
| `Accessor` | 读取目标私有字段 | 在目标模块/impl 内生成受控访问函数 |
| `Invoker` | 调用目标私有方法 | 生成同模块受控转发函数 |
| `WrapCall` | 包住一次调用，可选择执行原调用 | 生成闭包/函数指针包装，第二阶段实现 |
| `Overwrite` | 替换整个函数体 | 只允许显式声明，默认拒绝，避免冲突 |

## 6. 运行时 ABI 与多模组

- 每个注入点生成一个 `RelinkSlot`（或同等价的 `GraftHookSlot`），默认目标为直通 no-op；
- 注入代码把 Rust 值转换成 `#[repr(C)]` 的 `HookContext`，handler 使用 `extern "C"` 导出；
- 第一阶段允许一个注入点绑定一个 handler；同一模组内的多个注入点使用不同 site id；
- 第二阶段需要支持同一注入点多模组优先级链：
  - 方案 A：基线内 `graft_hook_dispatch(site_id, &mut ctx)`，启动时由模组注册回调；
  - 方案 B：`relink-h` 在 `.relink` 中生成/合并优先级链跳板；
  - 需要同时处理低优先级先执行、取消短路、冲突报告和卸载清理。

## 7. 可行性与限制

路线 B 可行，因为 Relink-H 本来就要求 Horizon 源码基线和基线可重编译。主要限制：

1. **必须有 Horizon 源码基线**；只有 exe 时只能走二进制 hook 路线。
2. **宏展开**：`syn` 只能看到宏调用，看不到宏展开后的代码；第一阶段限定非宏生成代码，第二阶段使用 `cargo expand` / rustc 展开结果或对生成模块插桩。
3. **借用检查**：在借用密集的函数中插入 `&mut` 上下文可能触发 borrow conflict；生成器必须在改写后编译并明确失败，而不是静默跳过。
4. **泛型单态化**：泛型函数/方法注入会为每个单态化实例生成调用，可能增大代码体积；第一阶段建议限制为具体类型方法。
5. **trait 默认方法 / trait impl**：需要区分默认实现与具体实现，选择器需包含 trait 路径。
6. **私有字段**：Rust 没有稳定反射，不能像 JVM Mixin 那样直接改任意字段；用 `Accessor` 生成同模块访问器，或通过官方宿主 API。
7. **内联与优化**：源码插桩发生在编译前，内联不会让注入失效；这是相对二进制 hook 的优势。
8. **运行时开销**：每个注入点都会增加一次上下文构造和分发调用，热路径需要提供“无 handler 时快速跳过”的 slot 判断。

## 8. 实施阶段

### Phase 1：扫描与报告

- 新建 `graft-inject` 工具（可先作为独立 crate）；
- 支持 `scan`：解析 Rust 工作区、按选择器匹配函数/方法/调用点、打印签名和匹配位置；
- 不修改源码，只生成 `mixin-report.json`。

### Phase 2：Head/Tail/ModifyArg 插桩

- `apply` 改写源码并生成 `graft_hooks_generated.rs`；
- 用一个小型合成 Rust 基线验证：源码插桩 → 编译 → 独立模组对象 → slot 补丁 → 运行结果；
- 定义 `EntityMoveContext`、`Flow`、`HookContext` 等内部 C ABI 类型。

### Phase 3：Horizon 真实基线

- 在 Windows 8GB 机器上对 Horizon 源码运行 `scan/apply`；
- 先选 `LivingEntity` 移动或 `Entity` 移动相关函数做非泛型的 `Inject`；
- 验证签名哈希、MSVC 构建、map/PDB 符号和 `relink-h build` 补丁。

### Phase 4：多模组与高级语义

- 同 site 多 handler 优先级链；
- `WrapCall`、`Accessor`、`Invoker`；
- 与 `translate_suggestions` 的 Fabric Mixin 注解映射表对接。