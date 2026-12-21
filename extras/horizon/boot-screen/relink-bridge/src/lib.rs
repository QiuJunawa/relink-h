//! Relink-H baseline bridge for the **Sounds** Relink mod (Horizon commit `aa3b280`).
//!
//! Horizon 26.3's mod API lets a native mod implement `Hooks` and `BlockPart`. This crate is a
//! *built-in* Horizon mod (registered like `horizon_inventory` in `horizon-official`) that keeps
//! those official hook signatures, and on every hook:
//!
//!   1. stores the current `&dyn ClientHost` / `&mut dyn Registrar` for the duration of the call,
//!   2. calls the matching Relink slot (`relink_site::define_site!`, 72-byte `RLHSLOT1` records
//!      that `relink-h apply` repoints to functions in the `.relink` section),
//!   3. exposes the `relink_sounds_*` host functions the `sounds` Relink mod imports.
//!
//! So the Sounds logic runs as machine code in `.relink` (compiled by `relink-h build` from
//! `templates/mod-sounds`), while this bridge only adapts Horizon's typed events to the plain C
//! ABI described in `docs/relink-sounds-abi.md`.
//!
//! Placement in Horizon: copy this folder to `extras/mods/relink-bridge`, add it to the root
//! `Cargo.toml` workspace members, add it to `crates/horizon-official/Cargo.toml`, and register
//! the built-in mod in `crates/horizon-official/src/lib.rs` (see `baseline/windows-build.md` §3).

#![allow(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]

use std::collections::HashSet;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use mod_api::{
    BlockPart, BlockSoundCause, ClientAttackTargetEvent, ClientChatReceivedEvent, ClientHost,
    ClientTickPostEvent, DrawContext, Flow, Hand, Hooks, ItemTooltipEvent, KeyMappingPreEvent,
    LeftClickEmptyEvent, LoopContext, MouseScrollingEvent, PlayHitSoundEvent, Registrar,
    RegistrationContext, RenderGuiPostEvent, RightClickEmptyEvent, ScreenCharTypedPreEvent,
    ScreenClosingEvent, ScreenMouseButtonPressedPreEvent, ScreenMouseDraggedPreEvent,
    ScreenMouseScrolledPreEvent, ScreenOpening, ScreenOpeningEvent, SettingChangedEvent,
    SoundPlay, SoundTypeEvent, Text,
};
use relink_site::{RelinkSlot, define_site};

pub const MOD_ID: &str = "relink_sounds";
/// Mod id the Relink mod was written for (`ClientHost::on("relink_sounds")` checks it).
/// The `sounds` id/namespace belongs to the content-only assets package loaded by `--dev-mod`.
pub const SOUNDS_ID: &str = "relink_sounds";

mod appleskin_bridge;
/// AppleSkin is a separate built-in mod so its settings get their own Options > Mods page and
/// its hooks see their own `host.setting_*` namespace.
pub const APPLESKIN_ID: &str = "appleskin";

/// Keeps the Sounds startup-progress bar open (75% while the loading screen
/// is up) until `client_setup`, so Horizon's boot screen has a current-mod bar.
static SOUNDS_PROGRESS: Mutex<Option<mod_api::StartupProgress>> = Mutex::new(None);
/// Same for the separate AppleSkin built-in mod.
static APPLESKIN_PROGRESS: Mutex<Option<mod_api::StartupProgress>> = Mutex::new(None);

pub const MANIFEST_TOML: &str = include_str!("../horizon-mod.toml");
pub const APPLESKIN_MANIFEST_TOML: &str = include_str!("../apple-mod.toml");
pub static BUILT: mod_api::__private::native::BuiltMod = mod_api::__private::native::BuiltMod {
    id: MOD_ID,
    version: "2.6.0",
    side: mod_api::Side::Client,
};
pub static APPLESKIN_BUILT: mod_api::__private::native::BuiltMod =
    mod_api::__private::native::BuiltMod {
        id: APPLESKIN_ID,
        version: "3.0.10",
        side: mod_api::Side::Client,
    };

/// Construct the `ModEntry` registered as a built-in mod.
pub fn entry() -> mod_api::ModEntry {
    mod_api::ModEntry::new(MOD_ID, Box::new(RelinkBridge::default()))
}

/// Construct the AppleSkin built-in mod entry.
pub fn appleskin_entry() -> mod_api::ModEntry {
    mod_api::ModEntry::new(
        APPLESKIN_ID,
        Box::new(appleskin_bridge::AppleSkinBridge::default()),
    )
}

/// No legacy preferences files (`horizon-extras.txt` etc.) are read for this mod.
pub fn legacy_preferences(
    _text: &str,
    _setting: &mut dyn FnMut(&str, bool),
    _binding: &mut dyn FnMut(&str, String),
) {
}

pub fn appleskin_legacy_preferences(
    _text: &str,
    _setting: &mut dyn FnMut(&str, bool),
    _binding: &mut dyn FnMut(&str, String),
) {
}

static DEBUG_BLOCKS: AtomicUsize = AtomicUsize::new(0);
static DEBUG_TAGS: AtomicUsize = AtomicUsize::new(0);
static DEBUG_SOUND_CALLS: AtomicUsize = AtomicUsize::new(0);

fn dbg_log(text: &str) {
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(r"D:\relink-h-work\relink-dist\bridge-debug.log")
    {
        let _ = writeln!(file, "{text}");
    }
}

// ---------------------------------------------------------------------------------------------
// Current-host / current-registrar storage (single-threaded client hooks, synchronous calls)
// ---------------------------------------------------------------------------------------------

static HOST_DATA: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());
static HOST_VTAB: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());
static REG_DATA: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());
static REG_VTAB: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

struct HostGuard;

impl HostGuard {
    fn enter(host: &dyn ClientHost) -> Self {
        let raw: *const dyn ClientHost = host;
        let (data, vtab) = unsafe { std::mem::transmute::<*const dyn ClientHost, (*mut (), *mut ())>(raw) };
        HOST_DATA.store(data, Ordering::Relaxed);
        HOST_VTAB.store(vtab, Ordering::Relaxed);
        HostGuard
    }
}

impl Drop for HostGuard {
    fn drop(&mut self) {
        HOST_DATA.store(std::ptr::null_mut(), Ordering::Relaxed);
        HOST_VTAB.store(std::ptr::null_mut(), Ordering::Relaxed);
    }
}

/// The host of the hook currently running. Only valid inside a hook that entered a `HostGuard`.
fn host() -> &'static dyn ClientHost {
    let data = HOST_DATA.load(Ordering::Relaxed);
    let vtab = HOST_VTAB.load(Ordering::Relaxed);
    assert!(!data.is_null(), "relink_sounds_* called outside a Relink host hook");
    unsafe { std::mem::transmute::<(*mut (), *mut ()), &'static dyn ClientHost>((data, vtab)) }
}

// ---------------------------------------------------------------------------------------------
// AppleSkin: DrawContext guard for the render_gui_post hook
// ---------------------------------------------------------------------------------------------

static DRAW_DATA: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());
static DRAW_VTAB: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

struct DrawGuard;

impl DrawGuard {
    fn enter(draw: &mut dyn DrawContext) -> Self {
        let raw: *mut dyn DrawContext = draw;
        let (data, vtab) =
            unsafe { std::mem::transmute::<*mut dyn DrawContext, (*mut (), *mut ())>(raw) };
        DRAW_DATA.store(data, Ordering::Relaxed);
        DRAW_VTAB.store(vtab, Ordering::Relaxed);
        DrawGuard
    }
}

impl Drop for DrawGuard {
    fn drop(&mut self) {
        DRAW_DATA.store(std::ptr::null_mut(), Ordering::Relaxed);
        DRAW_VTAB.store(std::ptr::null_mut(), Ordering::Relaxed);
    }
}

fn draw_ctx() -> &'static mut dyn DrawContext {
    let data = DRAW_DATA.load(Ordering::Relaxed);
    let vtab = DRAW_VTAB.load(Ordering::Relaxed);
    assert!(!data.is_null(), "relink_apple_* draw called outside render_gui_post");
    unsafe { std::mem::transmute::<(*mut (), *mut ()), &'static mut dyn DrawContext>((data, vtab)) }
}

struct RegGuard;

impl RegGuard {
    fn enter(reg: &mut dyn Registrar) -> Self {
        let raw: *mut dyn Registrar = reg;
        let (data, vtab) = unsafe { std::mem::transmute::<*mut dyn Registrar, (*mut (), *mut ())>(raw) };
        REG_DATA.store(data, Ordering::Relaxed);
        REG_VTAB.store(vtab, Ordering::Relaxed);
        RegGuard
    }
}

impl Drop for RegGuard {
    fn drop(&mut self) {
        REG_DATA.store(std::ptr::null_mut(), Ordering::Relaxed);
        REG_VTAB.store(std::ptr::null_mut(), Ordering::Relaxed);
    }
}

fn registrar() -> &'static mut dyn Registrar {
    let data = REG_DATA.load(Ordering::Relaxed);
    let vtab = REG_VTAB.load(Ordering::Relaxed);
    assert!(!data.is_null(), "relink_sounds_register_* called outside register");
    unsafe { std::mem::transmute::<(*mut (), *mut ()), &'static mut dyn Registrar>((data, vtab)) }
}

static KNOWN_BLOCKS: Mutex<Option<HashSet<String>>> = Mutex::new(None);
/// Horizon refuses two parts of the same type on one block/tag. The Sounds groups can name the
/// same block (or tag) in more than one group, so dedupe while registration is in flight.
static ATTACHED_BLOCKS: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static ATTACHED_TAGS: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn first_attach(table: &Mutex<Option<HashSet<String>>>, name: &str) -> bool {
    let mut guard = table.lock().unwrap_or_else(|e| e.into_inner());
    match guard.as_mut() {
        Some(seen) => seen.insert(name.to_owned()),
        None => true,
    }
}

// ---------------------------------------------------------------------------------------------
// Relink slots: same site ids and C signatures as templates/synthetic-sounds-baseline
// ---------------------------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SoundDefOutC {
    pub event: *const u8,
    pub event_len: usize,
    pub pitch: f32,
    pub volume: f32,
}

/// Frame handed to the AppleSkin Relink mod's `appleskin.item_tooltip` slot.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AppleTooltipFrame {
    pub nutrition: i32,
    pub saturation: f32,
    pub can_always: u32,
    pub food_level: i32,
    pub player_saturation: f32,
    pub exhaustion: f32,
    pub health: f32,
    pub max_health: f32,
    pub sneaking: u32,
}

/// Frame handed to the AppleSkin Relink mod's `appleskin.render_gui_post` slot.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AppleHudFrame {
    pub width: f32,
    pub height: f32,
    pub food_level: i32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub health: f32,
    pub max_health: f32,
    pub held_nutrition: i32,
    pub held_saturation: f32,
    pub held_can_always: u32,
    pub has_held: u32,
    pub off_nutrition: i32,
    pub off_saturation: f32,
    pub off_can_always: u32,
    pub has_off: u32,
}

fn d_noop() {}
fn d_str(_a: *const u8, _b: usize) {}
fn d_apple_tooltip(_frame: *const AppleTooltipFrame, _out: *mut u8, _cap: usize) -> i32 {
    -1
}
fn d_apple_hud(_frame: *const AppleHudFrame) {}
fn d_screen(_a: *const u8, _b: usize, _c: *const u8, _d: usize, _e: u32) {}
fn d_scroll(_has: u32, _y: f64) {}
fn d_btn(_has: u32, _a: *const u8, _b: usize, _btn: i32) {}
fn d_has(_has: u32) {}
fn d_f64(_y: f64) {}
fn d_key(_a: *const u8, _b: usize, _pressed: u32) {}
fn d_chat(_overlay: u32, _a: *const u8, _b: usize) {}
fn d_block_sound(_a: *const u8, _b: usize, _c: *const u8, _d: usize, _cause: u32, _out: *mut SoundDefOutC) -> u32 {
    0
}
fn d_hit(_a: *const u8, _b: usize, _c: *const u8, _d: usize) -> u32 {
    0
}

define_site! {
    pub static CLIENT_REGISTER = "client.register", d_noop;
    pub static CLIENT_TICK_POST = "client.tick.post", d_noop;
    pub static CLIENT_SETTING_CHANGED = "client.setting_changed", d_str;
    pub static CLIENT_SCREEN_OPENING = "client.screen.opening", d_screen;
    pub static CLIENT_SCREEN_CLOSING = "client.screen.closing", d_screen;
    pub static CLIENT_SCREEN_CHAR_TYPED_PRE = "client.screen.char_typed_pre", d_noop;
    pub static CLIENT_SCREEN_MOUSE_SCROLL_PRE = "client.screen.mouse_scroll_pre", d_scroll;
    pub static CLIENT_SCREEN_MOUSE_BTN_PRE = "client.screen.mouse_btn_pre", d_btn;
    pub static CLIENT_SCREEN_MOUSE_DRAG_PRE = "client.screen.mouse_drag_pre", d_has;
    pub static CLIENT_MOUSE_SCROLLING = "client.mouse_scrolling", d_f64;
    pub static CLIENT_KEY_MAPPING_PRE = "client.key_mapping_pre", d_key;
    pub static CLIENT_LEFT_CLICK_EMPTY = "client.left_click_empty", d_noop;
    pub static CLIENT_ATTACK_TARGET = "client.attack_target", d_noop;
    pub static CLIENT_RIGHT_CLICK_EMPTY = "client.right_click_empty", d_noop;
    pub static CLIENT_CHAT_RECEIVED = "client.chat_received", d_chat;
    pub static BLOCK_SOUND_TYPE = "block.sound_type", d_block_sound;
    pub static BLOCK_PLAY_HIT_SOUND = "block.play_hit_sound", d_hit;
}

#[inline]
fn slot_call0(slot: &RelinkSlot) {
    let f: extern "C" fn() = unsafe { slot.get() };
    f();
}

#[inline]
fn slot_call_str(slot: &RelinkSlot, s: &str) {
    let f: extern "C" fn(*const u8, usize) = unsafe { slot.get() };
    f(s.as_ptr(), s.len());
}

#[inline]
fn slot_call_screen(slot: &RelinkSlot, id: &str, menu: Option<&str>) {
    let f: extern "C" fn(*const u8, usize, *const u8, usize, u32) = unsafe { slot.get() };
    match menu {
        Some(m) => f(id.as_ptr(), id.len(), m.as_ptr(), m.len(), 1),
        None => f(id.as_ptr(), id.len(), std::ptr::null(), 0, 0),
    }
}

// ---------------------------------------------------------------------------------------------
// Host functions imported by the Relink `sounds` mod (relink_sounds_*)
// ---------------------------------------------------------------------------------------------

/// # Safety
/// `event` must be null or point to `len` readable bytes.
#[inline]
unsafe fn raw_str<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        return "";
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).unwrap_or("")
}

/// # Safety
/// `buf` must be null or point to `cap` writable bytes.
unsafe fn write_out(buf: *mut u8, cap: usize, value: Option<&str>) -> i64 {
    let Some(v) = value else { return -1 };
    if v.is_empty() || buf.is_null() || cap == 0 {
        return -1;
    }
    let bytes = v.as_bytes();
    let n = bytes.len().min(cap);
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, n) };
    n as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_play(event: *const u8, len: usize, pitch: f32, volume: f32) {
    let event = unsafe { raw_str(event, len) };
    if event.is_empty() {
        return;
    }
    let sound = SoundPlay::ui(event).with_volume(volume).with_pitch(pitch);
    let _ = host().play_local_sound(&sound, 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_enabled() -> u32 {
    host().on(SOUNDS_ID) as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_millis() -> u64 {
    host().millis()
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_setting_bool(key: *const u8, key_len: usize, default: u32) -> u32 {
    let key = unsafe { raw_str(key, key_len) };
    host().setting_bool(key).unwrap_or(default != 0) as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_setting_f64(key: *const u8, key_len: usize, default: f64) -> f64 {
    let key = unsafe { raw_str(key, key_len) };
    host().setting_f64(key).unwrap_or(default)
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_playing() -> u32 {
    host().playing() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_observed_screen_open() -> u32 {
    host().observed_screen_id().is_some() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_player_name(buf: *mut u8, cap: usize) -> i64 {
    let h = host();
    let name = h
        .local_player()
        .and_then(|player| {
            let base: &dyn mod_api::Host = h;
            player.name(base)
        });
    unsafe { write_out(buf, cap, name.as_deref()) }
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_hovered_item(buf: *mut u8, cap: usize) -> i64 {
    let h = host();
    let id = h.screen_hovered_item().map(|key| key.id(h));
    unsafe { write_out(buf, cap, id.as_deref()) }
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_hand_item(buf: *mut u8, cap: usize) -> i64 {
    let h = host();
    let item = (|| {
        let base: &dyn mod_api::Host = h;
        let entity = mod_api::EntityRef::from(h.local_player()?);
        let stack = mod_api::LivingRef::new(entity).hand_item(base, mod_api::Hand::Main)?;
        Some(stack.item().id(base))
    })();
    unsafe { write_out(buf, cap, item.as_deref()) }
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_register_toggle(
    key: *const u8,
    key_len: usize,
    label: *const u8,
    label_len: usize,
    tooltip: *const u8,
    tooltip_len: usize,
    default: u32,
) {
    let (key, label, tip) = unsafe {
        (
            raw_str(key, key_len),
            raw_str(label, label_len),
            raw_str(tooltip, tooltip_len),
        )
    };
    let spec = mod_api::SettingSpec::toggle(key, label, default != 0).tooltip(tip);
    let _ = registrar().register_setting(spec);
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_register_range(
    key: *const u8,
    key_len: usize,
    label: *const u8,
    label_len: usize,
    tooltip: *const u8,
    tooltip_len: usize,
    default: f64,
    min: f64,
    max: f64,
    step: f64,
) {
    let (key, label, tip) = unsafe {
        (
            raw_str(key, key_len),
            raw_str(label, label_len),
            raw_str(tooltip, tooltip_len),
        )
    };
    let spec = mod_api::SettingSpec::range(key, label, min, max, step, default).tooltip(tip);
    let _ = registrar().register_setting(spec);
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_registry_has(name: *const u8, len: usize) -> u32 {
    let name = unsafe { raw_str(name, len) };
    let guard = KNOWN_BLOCKS.lock().unwrap_or_else(|e| e.into_inner());
    match guard.as_ref() {
        Some(known) if !known.is_empty() => known.contains(name) as u32,
        // Registry unavailable or empty: behave like the native port (do not skip anything).
        _ => 1,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_attach_block(name: *const u8, len: usize) {
    let name = unsafe { raw_str(name, len) };
    if name.is_empty() || !first_attach(&ATTACHED_BLOCKS, name) {
        return;
    }
    let r = registrar();
    let key = r.block_key(name);
    r.block_part(
        key,
        RelinkBlockPart {
            block: name.to_owned(),
            tag: String::new(),
        },
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_sounds_attach_tag(name: *const u8, len: usize) {
    let name = unsafe { raw_str(name, len) };
    if name.is_empty() || !first_attach(&ATTACHED_TAGS, name) {
        return;
    }
    registrar().block_part_tag(
        name,
        RelinkBlockPart {
            block: String::new(),
            tag: name.to_owned(),
        },
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_apple_fill(x: f32, y: f32, w: f32, h: f32, argb: u32) {
    draw_ctx().fill([x, y, w, h], argb);
}

#[unsafe(no_mangle)]
pub extern "C" fn relink_apple_text(
    text: *const u8,
    len: usize,
    x: f32,
    y: f32,
    argb: u32,
    shadow: u32,
) {
    let text = unsafe { raw_str(text, len) };
    if !text.is_empty() {
        draw_ctx().text(text, [x, y], argb, shadow != 0);
    }
}

// Keep every host export in the object and the linked image (`/opt:ref` drops unreferenced code).
#[repr(transparent)]
struct SyncPtr(*const u8);
// SAFETY: the table is only referenced to pin addresses; it is never read.
unsafe impl Sync for SyncPtr {}

#[used]
static KEEP_HOST_EXPORTS: [SyncPtr; 17] = [
    SyncPtr(relink_sounds_play as *const u8),
    SyncPtr(relink_sounds_enabled as *const u8),
    SyncPtr(relink_sounds_millis as *const u8),
    SyncPtr(relink_sounds_setting_bool as *const u8),
    SyncPtr(relink_sounds_setting_f64 as *const u8),
    SyncPtr(relink_sounds_playing as *const u8),
    SyncPtr(relink_sounds_observed_screen_open as *const u8),
    SyncPtr(relink_sounds_player_name as *const u8),
    SyncPtr(relink_sounds_hovered_item as *const u8),
    SyncPtr(relink_sounds_hand_item as *const u8),
    SyncPtr(relink_sounds_register_toggle as *const u8),
    SyncPtr(relink_sounds_register_range as *const u8),
    SyncPtr(relink_sounds_registry_has as *const u8),
    SyncPtr(relink_sounds_attach_block as *const u8),
    SyncPtr(relink_sounds_attach_tag as *const u8),
    SyncPtr(relink_apple_fill as *const u8),
    SyncPtr(relink_apple_text as *const u8),
];

// ---------------------------------------------------------------------------------------------
// Block part: forwards `sound_type` / `play_hit_sound` to the Relink mod
// ---------------------------------------------------------------------------------------------

struct RelinkBlockPart {
    /// Block id when attached with `block_part`; empty for a tag part.
    block: String,
    /// Block tag when attached with `block_part_tag`; empty for a block part.
    tag: String,
}

fn cause_code(cause: BlockSoundCause) -> u32 {
    match cause {
        BlockSoundCause::Step => 1,
        BlockSoundCause::Fall => 2,
        BlockSoundCause::Place => 3,
        BlockSoundCause::Break => 4,
        BlockSoundCause::Dig => 5,
        _ => 0,
    }
}

#[mod_api::horizon_part]
impl BlockPart for RelinkBlockPart {
    fn sound_type(&self, _context: &dyn LoopContext, event: &mut SoundTypeEvent<'_>) {
        let cause = cause_code(event.cause);
        if cause == 0 {
            return;
        }
        let block_id: &str = if self.block.is_empty() { "" } else { self.block.as_str() };
        let mut out = SoundDefOutC {
            event: std::ptr::null(),
            event_len: 0,
            pitch: 0.0,
            volume: 0.0,
        };
        let f: extern "C" fn(*const u8, usize, *const u8, usize, u32, *mut SoundDefOutC) -> u32 =
            unsafe { BLOCK_SOUND_TYPE.get() };
        let overridden = f(
            block_id.as_ptr(),
            block_id.len(),
            self.tag.as_ptr(),
            self.tag.len(),
            cause,
            &mut out,
        );
        if overridden == 0 || out.event.is_null() || out.event_len == 0 {
            return;
        }
        let bytes = unsafe { std::slice::from_raw_parts(out.event, out.event_len) };
        let Ok(id) = std::str::from_utf8(bytes) else {
            return;
        };
        let logged = DEBUG_SOUND_CALLS.fetch_add(1, Ordering::Relaxed);
        if logged < 60 {
            dbg_log(&format!(
                "sound_type block={block_id:?} tag={:?} cause={cause} -> {id} v={} p={}",
                self.tag, out.volume, out.pitch
            ));
        }
        let sound = Arc::from(id);
        match event.cause {
            BlockSoundCause::Step => event.sound.step = sound,
            BlockSoundCause::Fall => event.sound.fall = sound,
            BlockSoundCause::Place => event.sound.place = sound,
            BlockSoundCause::Break => event.sound.break_sound = sound,
            BlockSoundCause::Dig => event.sound.hit = sound,
            _ => return,
        }
        event.sound.volume = out.volume;
        event.sound.pitch = out.pitch;
        let _ = KEEP_HOST_EXPORTS.len();
    }

    fn play_hit_sound(&self, host: &mut dyn ClientHost, event: &mut PlayHitSoundEvent) -> Flow {
        let _guard = HostGuard::enter(host);
        let block_id: &str = if self.block.is_empty() { "" } else { self.block.as_str() };
        let f: extern "C" fn(*const u8, usize, *const u8, usize) -> u32 =
            unsafe { BLOCK_PLAY_HIT_SOUND.get() };
        let played = f(
            block_id.as_ptr(),
            block_id.len(),
            self.tag.as_ptr(),
            self.tag.len(),
        );
        if played != 0 {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Hooks: same signatures as the official Sounds native mod
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
pub struct RelinkBridge;

#[mod_api::horizon_mod]
impl Hooks for RelinkBridge {
    fn register(&self, r: &mut dyn Registrar, cx: &RegistrationContext) {
        let bar = cx.progress("Sounds", 4).ok();
        if let Some(b) = &bar {
            b.step();
        }
        {
            let known: HashSet<String> = cx
                .registry("minecraft:block")
                .map(|ids| ids.iter().cloned().collect())
                .unwrap_or_default();
            *KNOWN_BLOCKS.lock().unwrap_or_else(|e| e.into_inner()) = Some(known);
        }
        {
            *ATTACHED_BLOCKS.lock().unwrap_or_else(|e| e.into_inner()) = Some(HashSet::new());
            *ATTACHED_TAGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(HashSet::new());
            let _guard = RegGuard::enter(r);
            slot_call0(&CLIENT_REGISTER);
        }
        if let Some(b) = &bar {
            b.step();
        }
        *ATTACHED_BLOCKS.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *ATTACHED_TAGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *KNOWN_BLOCKS.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(b) = &bar {
            b.step(); // 3/4: the last step completes at client_setup
        }
        *SOUNDS_PROGRESS.lock().unwrap_or_else(|e| e.into_inner()) = bar;
    }

    fn client_setup(&self, _host: &mut dyn ClientHost, _event: &mut mod_api::ClientSetupEvent) {
        if let Some(bar) = SOUNDS_PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).take() {
            bar.step();
        }
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let _guard = HostGuard::enter(host);
        slot_call0(&CLIENT_TICK_POST);
    }

    fn setting_changed(&self, host: &mut dyn ClientHost, event: &mut SettingChangedEvent<'_>) {
        let _guard = HostGuard::enter(host);
        slot_call_str(&CLIENT_SETTING_CHANGED, event.mod_id);
    }

    fn screen_opening(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenOpeningEvent<'_>,
    ) -> Option<ScreenOpening> {
        let _guard = HostGuard::enter(host);
        slot_call_screen(&CLIENT_SCREEN_OPENING, event.new.id, event.new.menu);
        None
    }

    fn screen_closing(&self, host: &dyn ClientHost, event: &mut ScreenClosingEvent<'_>) {
        let _guard = HostGuard::enter(host);
        slot_call_screen(&CLIENT_SCREEN_CLOSING, event.screen.id, event.screen.menu);
    }

    fn screen_char_typed_pre(
        &self,
        host: &dyn ClientHost,
        _event: &mut ScreenCharTypedPreEvent<'_>,
    ) -> Flow {
        let _guard = HostGuard::enter(host);
        slot_call0(&CLIENT_SCREEN_CHAR_TYPED_PRE);
        Flow::Continue
    }

    fn screen_mouse_scrolled_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseScrolledPreEvent<'_>,
    ) -> Flow {
        let _guard = HostGuard::enter(host);
        let f: extern "C" fn(u32, f64) = unsafe { CLIENT_SCREEN_MOUSE_SCROLL_PRE.get() };
        f(event.screen.menu.is_some() as u32, event.scroll[1]);
        Flow::Continue
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        let _guard = HostGuard::enter(host);
        let f: extern "C" fn(u32, *const u8, usize, i32) =
            unsafe { CLIENT_SCREEN_MOUSE_BTN_PRE.get() };
        f(
            event.screen.menu.is_some() as u32,
            event.screen.id.as_ptr(),
            event.screen.id.len(),
            event.button as i32,
        );
        Flow::Continue
    }

    fn screen_mouse_dragged_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseDraggedPreEvent<'_>,
    ) -> Flow {
        let _guard = HostGuard::enter(host);
        let f: extern "C" fn(u32) = unsafe { CLIENT_SCREEN_MOUSE_DRAG_PRE.get() };
        f(event.screen.menu.is_some() as u32);
        Flow::Continue
    }

    fn mouse_scrolling(&self, host: &mut dyn ClientHost, event: &mut MouseScrollingEvent) -> Flow {
        let _guard = HostGuard::enter(host);
        let f: extern "C" fn(f64) = unsafe { CLIENT_MOUSE_SCROLLING.get() };
        f(event.scroll[1]);
        Flow::Continue
    }

    fn key_mapping_pre(&self, host: &mut dyn ClientHost, event: &mut KeyMappingPreEvent<'_>) -> Flow {
        let _guard = HostGuard::enter(host);
        let f: extern "C" fn(*const u8, usize, u32) = unsafe { CLIENT_KEY_MAPPING_PRE.get() };
        f(event.mapping.as_ptr(), event.mapping.len(), event.pressed as u32);
        Flow::Continue
    }

    fn left_click_empty(&self, host: &mut dyn ClientHost, _: &mut LeftClickEmptyEvent) {
        let _guard = HostGuard::enter(host);
        slot_call0(&CLIENT_LEFT_CLICK_EMPTY);
    }

    fn client_attack_target(
        &self,
        host: &mut dyn ClientHost,
        _: &mut ClientAttackTargetEvent<'_>,
    ) -> Flow {
        let _guard = HostGuard::enter(host);
        slot_call0(&CLIENT_ATTACK_TARGET);
        Flow::Continue
    }

    fn right_click_empty(&self, host: &mut dyn ClientHost, _: &mut RightClickEmptyEvent) {
        let _guard = HostGuard::enter(host);
        slot_call0(&CLIENT_RIGHT_CLICK_EMPTY);
    }

    fn client_chat_received(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ClientChatReceivedEvent<'_>,
    ) -> Flow {
        let _guard = HostGuard::enter(host);
        let text = host.text_string(event.message).unwrap_or_default();
        let f: extern "C" fn(u32, *const u8, usize) = unsafe { CLIENT_CHAT_RECEIVED.get() };
        f(event.overlay as u32, text.as_ptr(), text.len());
        Flow::Continue
    }

}
