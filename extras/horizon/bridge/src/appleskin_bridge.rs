//! AppleSkin's own built-in Horizon mod.
//!
//! Kept apart from the Sounds bridge so Options > Mods shows an **AppleSkin** page with its
//! settings, and `host.setting_*` inside these hooks reads AppleSkin's own setting namespace.
//! The Relink `appleskin` mod still talks to the same C ABI (`appleskin.*` slots and
//! `relink_apple_fill` / `relink_apple_text` host exports).

use mod_api::{
    ClientHost, DrawContext, Hand, Hooks, ItemTooltipEvent, Registrar, RegistrationContext,
    RenderGuiPostEvent, SettingChangedEvent, Text,
};
use relink_site::{RelinkSlot, define_site};

use crate::{
    AppleHudFrame, AppleTooltipFrame, DrawGuard, HostGuard, RegGuard, d_apple_hud,
    d_apple_tooltip, d_noop, d_str, slot_call0, slot_call_str,
};

define_site! {
    pub static APPLESKIN_REGISTER = "appleskin.register", d_noop;
    pub static APPLESKIN_SETTING_CHANGED = "appleskin.setting_changed", d_str;
    pub static APPLESKIN_ITEM_TOOLTIP = "appleskin.item_tooltip", d_apple_tooltip;
    pub static APPLESKIN_RENDER_GUI_POST = "appleskin.render_gui_post", d_apple_hud;
}

fn tag_i32(value: Option<&mod_api::Tag>) -> Option<i32> {
    match value? {
        mod_api::Tag::Int(v) => Some(*v),
        mod_api::Tag::Short(v) => Some(i32::from(*v)),
        mod_api::Tag::Byte(v) => Some(i32::from(*v)),
        mod_api::Tag::Long(v) => Some(*v as i32),
        mod_api::Tag::Float(bits) => Some(f32::from_bits(*bits) as i32),
        mod_api::Tag::Double(bits) => Some(f64::from_bits(*bits) as i32),
        _ => None,
    }
}

fn tag_f32(value: Option<&mod_api::Tag>) -> Option<f32> {
    match value? {
        mod_api::Tag::Float(bits) => Some(f32::from_bits(*bits)),
        mod_api::Tag::Double(bits) => Some(f64::from_bits(*bits) as f32),
        mod_api::Tag::Int(v) => Some(*v as f32),
        mod_api::Tag::Short(v) => Some(*v as f32),
        mod_api::Tag::Byte(v) => Some(*v as f32),
        mod_api::Tag::Long(v) => Some(*v as f32),
        _ => None,
    }
}

fn tag_bool(value: Option<&mod_api::Tag>) -> bool {
    match value {
        Some(mod_api::Tag::Byte(v)) => *v != 0,
        Some(mod_api::Tag::Short(v)) => *v != 0,
        Some(mod_api::Tag::Int(v)) => *v != 0,
        Some(mod_api::Tag::Long(v)) => *v != 0,
        Some(mod_api::Tag::Float(bits)) => *bits != 0,
        Some(mod_api::Tag::Double(bits)) => *bits != 0,
        _ => false,
    }
}

/// Effective `minecraft:food` component of a stack: `(nutrition, saturation, can_always_eat)`.
fn food_values(host: &dyn ClientHost, stack: &mod_api::ItemStack) -> Option<(i32, f32, bool)> {
    let mut value: Option<mod_api::Tag> = None;
    let mut removed = false;
    if let Some(components) = stack.components() {
        for (key, tag) in components.as_nbt().iter() {
            let key = key.to_string_lossy();
            if key == "minecraft:food" {
                value = Some(tag.clone());
            } else if key == "!minecraft:food" {
                removed = true;
            }
        }
    }
    if value.is_none() && !removed {
        value = host.item_default_component(stack.item(), "minecraft:food");
    }
    let tag = value?;
    let nutrition = tag_i32(tag.get("nutrition"))?;
    let saturation = tag_f32(tag.get("saturation")).unwrap_or(0.0);
    let can_always_eat = tag_bool(tag.get("can_always_eat"));
    Some((nutrition, saturation, can_always_eat))
}

#[derive(Default)]
pub struct AppleSkinBridge;

#[mod_api::horizon_mod]
impl Hooks for AppleSkinBridge {
    fn register(&self, r: &mut dyn Registrar, cx: &RegistrationContext) {
        let bar = cx.progress("AppleSkin", 3).ok();
        if let Some(b) = &bar {
            b.step();
        }
        let _guard = RegGuard::enter(r);
        slot_call0(&APPLESKIN_REGISTER);
        if let Some(b) = &bar {
            b.step(); // 2/3: the last step completes at client_setup
        }
        *super::APPLESKIN_PROGRESS
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = bar;
    }

    fn client_setup(&self, _host: &mut dyn ClientHost, _event: &mut mod_api::ClientSetupEvent) {
        if let Some(bar) = super::APPLESKIN_PROGRESS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            bar.step();
        }
    }

    fn setting_changed(&self, host: &mut dyn ClientHost, event: &mut SettingChangedEvent<'_>) {
        let _guard = HostGuard::enter(host);
        slot_call_str(&APPLESKIN_SETTING_CHANGED, event.mod_id);
    }

    fn item_tooltip(&self, host: &dyn ClientHost, event: &mut ItemTooltipEvent<'_>) {
        let Some((nutrition, saturation, can_always)) = food_values(host, event.stack) else {
            return;
        };
        let _guard = HostGuard::enter(host);
        let player = host.local_player();
        let player_food = player.and_then(|p| p.food(host));
        let entity = player.map(mod_api::EntityRef::from);
        let living = entity.map(mod_api::LivingRef::new);
        let health = living.and_then(|l| l.health(host)).unwrap_or(20.0);
        let max_health = living.and_then(|l| l.max_health(host)).unwrap_or(20.0);
        let sneaking = entity
            .and_then(|e| e.is_shift_key_down(host))
            .unwrap_or(false);
        let frame = AppleTooltipFrame {
            nutrition,
            saturation,
            can_always: can_always as u32,
            food_level: player_food.map(|f| f.level).unwrap_or(0),
            player_saturation: player_food.map(|f| f.saturation).unwrap_or(0.0),
            exhaustion: player_food.map(|f| f.exhaustion).unwrap_or(0.0),
            health,
            max_health,
            sneaking: sneaking as u32,
        };
        let f: extern "C" fn(*const AppleTooltipFrame, *mut u8, usize) -> i32 =
            unsafe { APPLESKIN_ITEM_TOOLTIP.get() };
        let mut buf = [0u8; 512];
        let n = f(&frame, buf.as_mut_ptr(), buf.len());
        if n <= 0 || n as usize > buf.len() {
            return;
        }
        let Ok(text) = std::str::from_utf8(&buf[..n as usize]) else {
            return;
        };
        for line in text.lines() {
            if !line.is_empty() {
                event.lines.push((Text::literal(line), u32::MAX));
            }
        }
    }

    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        let player = host.local_player();
        let food = player.and_then(|p| p.food(host));
        let held = host
            .local_held_stack(Hand::Main)
            .and_then(|stack| food_values(host, &stack));
        let off = host
            .local_held_stack(Hand::Off)
            .and_then(|stack| food_values(host, &stack));
        let entity = player.map(mod_api::EntityRef::from);
        let living = entity.map(mod_api::LivingRef::new);
        let health = living.and_then(|l| l.health(host)).unwrap_or(20.0);
        let max_health = living.and_then(|l| l.max_health(host)).unwrap_or(20.0);
        let size = event.draw.size();
        let frame = AppleHudFrame {
            width: size[0],
            height: size[1],
            food_level: food.map(|f| f.level).unwrap_or(0),
            saturation: food.map(|f| f.saturation).unwrap_or(0.0),
            exhaustion: food.map(|f| f.exhaustion).unwrap_or(0.0),
            health,
            max_health,
            held_nutrition: held.map(|f| f.0).unwrap_or(0),
            held_saturation: held.map(|f| f.1).unwrap_or(0.0),
            held_can_always: held.map(|f| f.2 as u32).unwrap_or(0),
            has_held: held.is_some() as u32,
            off_nutrition: off.map(|f| f.0).unwrap_or(0),
            off_saturation: off.map(|f| f.1).unwrap_or(0.0),
            off_can_always: off.map(|f| f.2 as u32).unwrap_or(0),
            has_off: off.is_some() as u32,
        };
        let _host_guard = HostGuard::enter(host);
        let _draw_guard = DrawGuard::enter(event.draw);
        let f: extern "C" fn(*const AppleHudFrame) = unsafe { APPLESKIN_RENDER_GUI_POST.get() };
        f(&frame);
    }
}