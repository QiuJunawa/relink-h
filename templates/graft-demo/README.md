# Graft 模板模组（`templates/graft-demo`）

使用 `graft-api`（库名 `graft`）的最小 no_std 模组，演示 Fabric 形状接口的基本用法：

- `player::current()` + `PlayerExt::info()`：读取当前玩家快照；
- `debug::overlay_bytes(...)`：写入 F3 调试叠加行；
- `chat::send_str(...)`：发送聊天消息；
- `input::KeyBinding::new(...).register()` 与 `input::is_pressed(...)`：注册并轮询热键；
- 挂接 `client.tick.pre` 槽位并导出 `graft_demo_on_tick`。

生成新项目：

```bash
relink-h new-mod mymod --template templates/graft-demo
```

构建需要先为 Windows 目标构建 API：

```bash
cargo build --release -p graft-abi -p graft-api --target x86_64-pc-windows-msvc
relink-h build --baseline <baseline.exe> --map <baseline.map> \
  --mod <mod-dir> --api-lib-dir target/x86_64-pc-windows-msvc/release \
  --out <mod.hpatch> --apply-out <moded.exe> --verify
```

宿主函数符号（`graft_current_player`、`graft_player_info`、`graft_chat_send`、
`graft_debug_overlay_line`、`graft_key_register`、`graft_key_is_pressed`）必须存在于
基线的 `.map` 中。`scripts/graft-selftest.sh` 使用
`templates/synthetic-graft-baseline` + `graft-mock-host` 在 Linux 上验证完整打包链路。