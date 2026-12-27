//! Graft template mod: uses the Fabric-shaped `graft-api` facade.
//!
//! Build with `relink-h build --api-lib-dir <dir containing libgraft.rlib and
//! libgraft_abi.rlib> ...`. Host symbols (`graft_current_player`, `graft_key_register`, ...)
//! are resolved from the baseline `.map`, exactly like `relink_site_log`.

#![no_std]

use core::sync::atomic::{AtomicU32, Ordering};
use graft::player::PlayerExt;
use graft::{
    chat, data_attachment, debug, game_rule, input, networking, player, tag, Ident,
};

static TICKS: AtomicU32 = AtomicU32::new(0);
static KEY_ID: AtomicU32 = AtomicU32::new(0);
const BOOT_LINE: &[u8] = b"[graft-demo] graft-api active\n";
const PING_LINE: &[u8] = b"[graft-demo] key binding registered\n";

/// Hook implementation for site `client.tick.pre`.
#[unsafe(no_mangle)]
pub extern "C" fn graft_demo_on_tick() -> u32 {
    let n = TICKS.fetch_add(1, Ordering::Relaxed);
    if n == 0 {
        let _ = debug::overlay_bytes(BOOT_LINE);
        let _ = chat::send_str("Graft API demo loaded");
        let binding = input::KeyBinding::new(
            "graft_demo",
            "ping",
            "key.graft_demo.ping",
            "category.graft_demo",
            75, // K
        );
        match binding.register() {
            Ok(id) => {
                KEY_ID.store(id.id, Ordering::Relaxed);
                let _ = debug::overlay_bytes(PING_LINE);
            }
            Err(_) => {}
        }
        if let Ok(p) = player::current() {
            match p.info() {
                Ok(info) => {
                    if info.health > 0.0 {
                        let _ = debug::overlay_bytes(b"[graft-demo] player online\n");
                    }
                }
                Err(_) => {}
            }
        }
        // Exercise the ABI v2 generic dispatcher (registration + runtime calls).
        let channel = Ident::new("graft_demo", "sync");
        let _ = networking::register_channel(
            "graft_demo",
            "sync",
            networking::DIRECTION_BOTH,
            1,
        );
        let _ = networking::send_to_server(channel, b"online");
        let enabled = Ident::new("graft_demo", "enabled");
        let _ = game_rule::register_bool(enabled, true);
        let _ = game_rule::set_bool(enabled, true);
        let _ = game_rule::get_bool(enabled);
        let charge = Ident::new("graft_demo", "charge");
        let _ = data_attachment::AttachmentBuilder::new("graft_demo", "charge")
            .target(data_attachment::AttachmentTarget::Global)
            .default_value(0)
            .register();
        let _ = data_attachment::set_global(charge, 5);
        let _ = tag::item("graft_demo", "gems").register_entry(Ident::new("graft_demo", "ruby"));
    }
    if n % 100 == 0 {
        let id = KEY_ID.load(Ordering::Relaxed);
        if id != 0 {
            let _ = input::is_pressed(graft::KeyBindingId { id });
        }
        // Keep polling the key binding, but do not write a periodic heartbeat
        // into the debug overlay: it leaks into the HUD/action bar every 5 s.
    }
    42
}