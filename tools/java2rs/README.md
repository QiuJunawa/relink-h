# java2rs — Java 21 → Graft `no_std` Rust 自动转译器

`tools/java2rs` 把 Fabric 模组的 Java 源码自动解析并转译为可编译的 `no_std` Rust 模组骨架，所有 Java 值统一用 `graft::java::JVal` 表示，方法体保持 Java 控制流/表达式语义的结构化 Rust。

## 用法

```bash
# 在仓库根目录
python3 tools/java2rs/main.py <java-source-root> -o <out-dir>
# 仅解析不生成
python3 tools/java2rs/main.py <java-source-root> -o /tmp/out --parse-only
# 跑完整压测语料（9 个模组，转译 + rustc metadata 编译）
python3 tools/java2rs/stress_suite.py \
  --repo "$PWD" --src /path/to/stress-src --out /path/to/stress-out
```

编译生成 crate（Linux 主机自检）：

```bash
cargo build -p graft-api -p graft-abi --offline
rustc --edition 2024 --crate-type lib --emit=metadata \
  -A warnings /path/to/out/src/lib.rs \
  --extern graft=target/debug/libgraft.rlib \
  -L dependency=target/debug -L dependency=target/debug/deps \
  -o /path/to/out/mod.rmeta
```

## 输出

每个模组输出目录包含：

- `src/lib.rs`：`graft_mod_init` / `graft_mod_shutdown` 导出与 `__graft_dispatch` 动态分发器；初始化时注册 dispatch、执行所有 `__clinit__`、调用 `fabric.mod.json` 的 entrypoints（`main`/`client`/`server`）。
- `src/classes/<fqcn>.rs`：每个 Java 类/接口/枚举/匿名类一个模块，方法签名统一为
  `pub fn <method>(this: JVal, __jargs: &[JVal]) -> JVal`。
- `src/manual_stubs.rs`：解析失败 Java 文件的 MANUAL 注释桩。
- `graft.mixin.yaml`：结构化路线 B 注入清单；自动抽取 `@Mixin` 目标类与注入 `kind`/`at`/`method`/`descriptor`/`cancellable`/handler（`status: auto-extracted`），供后续 `graft-inject scan` 匹配。
- `relink.mod.toml`：从 `fabric.mod.json` 提取的模组元数据与 `[[export]]`。
- `report.json` / `report.md`：解析统计、转译统计、Fabric/Graft 自动映射次数、动态桥接符号 Top 列表、全部 `MANUAL` 明细（文件、行号、类型、原因、原 Java 行）。

## 自动转译范围

- Java 21 词法/语法：包、import、泛型、record、enum、内部类/匿名类、注解、lambda、方法引用、switch 表达式/模式、try-with-resources、text block。
- 控制流：`if/while/do/for/foreach/switch/labeled break/continue/return/throw`；switch fallthrough 用 `__matched` 标志模拟；switch 模式变量自动预声明并在匹配时绑定。
- 异常语法：`throw` / `try` / `catch`（含 multi-catch）/ `finally` / try-with-resources 自动降级到 `graft::java` 的 pending exception 槽（`jThrow`/`jExceptionPending`/`jTakeException`/`jExceptionMatches`），不再标 `MANUAL`；catch 支持项目内异常类与常见 JDK 异常（`getMessage`/`toString`）。
- 匿名内部类：自动分析并捕获外层 effectively-final 局部变量与外部 `this`（`__cap_*` 字段 + `jRawObj` → 装填捕获 → `jInit`），支持匿名类访问外层字段/方法以及 `Outer.this`。
- 表达式：全部运算符、复合赋值、`++/--`、三元、cast、`instanceof` 模式变量、数组创建/初始化、字符串拼接、对象/静态字段读写、构造器与重载分发（按参数个数）。
- Lambda：捕获 effectively-final 局部变量与 `this` 到 `__env` 对象字段；生成 `__lambda_N(__env, __args)` 并注册 dispatch。
- 常用 JDK：`String`/`StringBuilder`、`ArrayList`/`LinkedList`/`ArrayDeque`/`HashSet`、`HashMap`/`LinkedHashMap`/`TreeMap`、`Math`/`Integer`/`Long`/`Double`/`Float`/`Boolean`/`Objects`。
- Mixin 注解：`@Mixin`/`@Inject`/`@Redirect`/`@ModifyArg`/`@ModifyVariable`/`@WrapOperation`/`@Shadow`/`@Accessor`/`@Invoker`/`@Unique` 等自动解析注解参数并生成结构化 `graft.mixin.yaml` 条目，不再逐个标 `MANUAL`。
- Fabric→Graft 桥（见 `docs/graft-java2rs-map.yaml`）：Client/Server tick、KeyBinding 注册、玩家聊天/overlay、Text/Component 简化、Identifier、FabricLoader 查询（桩）、HudElementRegistry（桩）。

## 仍然保留的人工项

程序不会崩溃或静默丢弃，无法自动等价的部分仍会在生成的 Rust 注释中写：

```rust
// MANUAL[相对路径.java:行号] 原因说明
//   JAVA: <该行原始 Java 源码>
```

同时在 `report.json` / `report.md` 汇总（当前压测仅剩两类）：

1. `native` 方法（当前 338 项，全部来自 MCEF 的 JNI 桥）：生成返回 `jNull()` 的 stub，需要宿主实现。
2. `@Overwrite`（当前 8 项，Baritone 1 + ViaFabricPlus 7）：路线 B 默认拒绝整函数替换，需在 `graft.mixin.yaml` 中显式确认。
3. 解析失败文件 / 极少数未识别语法节点：仍按 `MANUAL` 输出并生成 `manual_stubs.rs`（本轮 9 个模组为 0）。
4. 未解析的外部 Minecraft/Fabric 符号：不中断编译，以 `jCall`/`jStaticCall` 动态调用并计入 `bridge_dynamic_symbols`，由报告给出 Top 列表供补 bridge。

注意：Mixin 条目已自动抽取为结构化 YAML（3,421 条），但 Graft 路线 B 注入器（`graft-inject scan/apply`）尚未落地，真实注入仍需按 YAML 中 `target/at/kind/handler` 接入基线插桩。

## 当前压测结论（2026-12-29）

9 个模组 3,212 个 Java 文件全部解析通过，生成 4,152 个类型、20,847 个方法、615,613 行 Rust，9/9 通过 `rustc --edition 2024 --crate-type lib --emit=metadata`。

相较上一版（6,088 项 MANUAL），本轮自动转译了 1,768 个 `try/catch/finally`、1,212 个 `throw`、210 个匿名类捕获，并把 Mixin 人工项自动展开为 3,421 条结构化 YAML 条目；**MANUAL 总数从 6,088 降到 346（-94.3%）**，仅剩 MCEF native 338 + Overwrite 8。

| 模组 | 组别 | Java 文件 | 类型 | MANUAL 项 | 自动映射调用 | 生成 Rust 行 | 编译 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | --- |
| DynamicCrosshair | 简单 | 150 | 156 | 0 | 40 | 13,759 | ✅ |
| MiniHUD | 简单 | 234 | 288 | 0 | 186 | 59,884 | ✅ |
| Tweakeroo | 简单 | 157 | 192 | 0 | 141 | 31,555 | ✅ |
| Carpet | 简单 | 426 | 705 | 0 | 333 | 103,444 | ✅ |
| Baritone | 简单 | 403 | 501 | 1 | 269 | 72,509 | ✅ |
| JourneyMap（CFR 反编译） | 简单 | 665 | 945 | 0 | 1,496 | 191,934 | ✅ |
| Jade | 简单 | 368 | 469 | 0 | 331 | 61,402 | ✅ |
| ViaFabricPlus | 困难 | 629 | 655 | 7 | 242 | 44,215 | ✅ |
| MCEF | 困难 | 180 | 241 | 338 | 29 | 36,911 | ✅ |

`cargo test -p graft-api --offline`：21 项通过（新增异常槽/`jRawObj`+`jInit` 2 项）。

注意：这是“结构转译 + 可编译骨架”压测，真实运行仍需按 `report.md` 接 Graft 宿主 bridge、实现 Mixin 路线 B 槽位，并逐项替换动态调用桩。
