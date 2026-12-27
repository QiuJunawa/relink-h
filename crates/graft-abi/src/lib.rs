//! Graft stable ABI (`graft-abi`).
//!
//! This crate is the wire boundary between a no_std Graft mod and the Horizon-side host
//! bridge. Every type crossing the boundary is `#[repr(C)]` and every function uses the C
//! ABI. The higher-level Fabric-shaped API lives in `graft-api` (library name `graft`).
//!
//! Design invariants:
//! - no allocation, no panic/unwind across FFI;
//! - identifiers are fixed-size `namespace:path` values (no Java `Identifier` object);
//! - game objects are host-owned, generation-checked handles, valid only for the current
//!   callback/lease;
//! - registration descriptors are declarative and only accepted during startup.

#![no_std]

use core::ffi::c_void;

mod call;
pub use call::*;

/// ABI layout version. Bump when any `#[repr(C)]` type or host function signature changes.
pub const GRAFT_ABI_VERSION: u32 = 2;
pub const IDENT_NAMESPACE_MAX: usize = 32;
pub const IDENT_PATH_MAX: usize = 96;
pub const SHORT_NAME_MAX: usize = 64;
pub const EVENT_TEXT_MAX: usize = 96;

/// Uniform status/error code returned by host functions.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraftStatus {
    Ok = 0,
    InvalidArgument = 1,
    NotFound = 2,
    NotAllowed = 3,
    Unsupported = 4,
    AlreadyExists = 5,
    BufferTooSmall = 6,
    InternalError = 7,
}

impl GraftStatus {
    /// True for `Ok`.
    #[inline]
    pub const fn is_ok(self) -> bool {
        matches!(self, GraftStatus::Ok)
    }

    /// Integer code for ABI/debugging.
    #[inline]
    pub const fn code(self) -> i32 {
        self as i32
    }
}

/// Copy `src` into `dst` (truncating on capacity) and return the original byte length.
    #[inline]
const fn copy_fixed(dst: &mut [u8], src: &str) -> u32 {
    let bytes = src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && i < dst.len() {
        dst[i] = bytes[i];
        i += 1;
    }
    bytes.len() as u32
}

/// Fabric `Identifier` analogue: `namespace:path`, stored inline for FFI.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Ident {
    pub namespace: [u8; IDENT_NAMESPACE_MAX],
    pub path: [u8; IDENT_PATH_MAX],
    /// Original byte length; may exceed the inline capacity (then `validate` fails).
    pub namespace_len: u32,
    pub path_len: u32,
}

impl Ident {
    /// Creates an identifier, copying bytes into inline storage. No allocation, no panic.
    /// Overlong or empty parts are reported by [`Ident::validate`].
    #[inline]
    pub const fn new(namespace: &str, path: &str) -> Self {
        let mut namespace_buf = [0u8; IDENT_NAMESPACE_MAX];
        let mut path_buf = [0u8; IDENT_PATH_MAX];
        let namespace_len = copy_fixed(&mut namespace_buf, namespace);
        let path_len = copy_fixed(&mut path_buf, path);
        Self {
            namespace: namespace_buf,
            path: path_buf,
            namespace_len,
            path_len,
        }
    }

    /// Empty identifier; invalid until replaced.
    #[inline]
    pub const fn empty() -> Self {
        Self {
            namespace: [0u8; IDENT_NAMESPACE_MAX],
            path: [0u8; IDENT_PATH_MAX],
            namespace_len: 0,
            path_len: 0,
        }
    }

    /// Checks lengths and basic namespace:path syntax. Returns `InvalidArgument` if invalid.
    #[inline]
    pub const fn validate(&self) -> Result<(), GraftStatus> {
        if self.namespace_len == 0
            || self.path_len == 0
            || self.namespace_len as usize > IDENT_NAMESPACE_MAX
            || self.path_len as usize > IDENT_PATH_MAX
        {
            return Err(GraftStatus::InvalidArgument);
        }
        let mut i = 0usize;
        while i < self.namespace_len as usize {
            let b = self.namespace[i];
            let ok = (b >= b'a' && b <= b'z')
                || (b >= b'0' && b <= b'9')
                || b == b'_'
                || b == b'-'
                || b == b'.';
            if !ok {
                return Err(GraftStatus::InvalidArgument);
            }
            i += 1;
        }
        // Path allows namespace-like characters plus `/` and `.` for nested registry paths.
        i = 0;
        while i < self.path_len as usize {
            let b = self.path[i];
            let ok = (b >= b'a' && b <= b'z')
                || (b >= b'A' && b <= b'Z')
                || (b >= b'0' && b <= b'9')
                || b == b'_'
                || b == b'-'
                || b == b'.'
                || b == b'/';
            if !ok {
                return Err(GraftStatus::InvalidArgument);
            }
            i += 1;
        }
        Ok(())
    }

    /// Namespace bytes actually stored (truncated to capacity).
    #[inline]
    pub fn namespace_bytes(&self) -> &[u8] {
        let n = core::cmp::min(self.namespace_len as usize, IDENT_NAMESPACE_MAX);
        // Safety: n is clamped to the fixed array length and the pointer is valid.
        unsafe { core::slice::from_raw_parts(self.namespace.as_ptr(), n) }
    }

    /// Path bytes actually stored (truncated to capacity).
    #[inline]
    pub fn path_bytes(&self) -> &[u8] {
        let n = core::cmp::min(self.path_len as usize, IDENT_PATH_MAX);
        // Safety: n is clamped to the fixed array length and the pointer is valid.
        unsafe { core::slice::from_raw_parts(self.path.as_ptr(), n) }
    }
}

impl PartialEq for Ident {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.namespace_len == other.namespace_len
            && self.path_len == other.path_len
            && self.namespace == other.namespace
            && self.path == other.path
    }
}

impl Eq for Ident {}

/// Host-owned entity handle with a generation counter.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityRef {
    pub id: u64,
    pub generation: u32,
    pub reserved: u32,
}

impl EntityRef {
    #[inline]
    pub const fn empty() -> Self {
        Self {
            id: 0,
            generation: 0,
            reserved: 0,
        }
    }
}

/// Player handle (entity handle alias with a distinct Rust type).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerRef {
    pub entity: EntityRef,
}

impl PlayerRef {
    #[inline]
    pub const fn from_entity(entity: EntityRef) -> Self {
        Self { entity }
    }
    #[inline]
    pub const fn empty() -> Self {
        Self {
            entity: EntityRef::empty(),
        }
    }
}

/// Host-owned world handle.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldRef {
    pub id: u64,
    pub generation: u32,
    pub reserved: u32,
}

impl WorldRef {
    #[inline]
    pub const fn empty() -> Self {
        Self {
            id: 0,
            generation: 0,
            reserved: 0,
        }
    }
}

/// Registered client key binding handle.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyBindingId {
    pub id: u32,
}

/// Event subscription handle.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubscriptionId {
    pub id: u32,
}

/// Event kinds. Keep numeric values stable (wire format).
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    ServerTickEnd = 1,
    ClientTickEnd = 2,
    PlayerJoin = 3,
    PlayerLeave = 4,
    UseBlock = 5,
    AttackEntity = 6,
    ChatMessage = 7,
    KeyAction = 8,
    WorldTick = 9,
    ClientStarted = 10,
    ClientStopping = 11,
    ClientWorldLoad = 12,
    ClientWorldUnload = 13,
    ServerStarted = 14,
    ServerStopping = 15,
    ServerWorldLoad = 16,
    ServerWorldUnload = 17,
    PlayerRespawn = 18,
    PlayerCopy = 19,
    PlayerDeath = 20,
    EntityLoad = 21,
    EntityUnload = 22,
    EntityDamage = 23,
    EntityDeath = 24,
    EntityTeleport = 25,
    EntityUse = 26,
    UseItem = 27,
    UseEntity = 28,
    AttackBlock = 29,
    BreakBlock = 30,
    ChatSend = 31,
    ChatReceive = 32,
    ChatCancel = 33,
    ScreenOpen = 34,
    ScreenClose = 35,
    ScreenRender = 36,
    ScreenKey = 37,
    ScreenMouse = 38,
    HudRender = 39,
    WorldRender = 40,
    ItemTooltip = 41,
    CreativeTab = 42,
    InventoryInteract = 43,
    PlayerPickItem = 44,
    ServerCommand = 45,
    PermissionCheck = 46,
    LootModify = 47,
    RecipeSync = 48,
    ResourceReload = 49,
    GameRuleUpdate = 50,
    DataReload = 51,
    ServerStarting = 52,
    ServerStopped = 53,
    ServerTickStart = 54,
    ClientTickStart = 55,
    TagsLoaded = 56,
    NetworkReceiveClient = 57,
    NetworkReceiveServer = 58,
    LookupResult = 59,
    WorldTickStart = 60,
}

impl EventKind {
    #[inline]
    pub const fn code(self) -> u32 {
        self as u32
    }
}

/// Payload passed to an event callback. Fixed-size, host-owned; valid during the callback.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EventPayload {
    pub kind: EventKind,
    pub flags: u32,
    pub world: WorldRef,
    pub entity: EntityRef,
    pub key_binding: KeyBindingId,
    pub reserved_u32: u32,
    pub value: i64,
    pub text: [u8; EVENT_TEXT_MAX],
    pub text_len: u32,
    pub reserved_u32_tail: u32,
}

/// Event callback type. Runs on the game thread; must not unwind.
pub type EventCallback =
    unsafe extern "C" fn(payload: *const EventPayload, user_data: *mut c_void);

/// Read-only player snapshot returned by `graft_player_info`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PlayerInfo {
    pub handle: PlayerRef,
    pub name: [u8; SHORT_NAME_MAX],
    pub name_len: u32,
    pub game_mode: u32,
    pub health: f32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub flags: u32,
    pub reserved: u32,
}

/// Read-only entity snapshot returned by `graft_entity_info`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EntityInfo {
    pub handle: EntityRef,
    pub entity_type: Ident,
    pub name: [u8; SHORT_NAME_MAX],
    pub name_len: u32,
    pub health: f32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub flags: u32,
    pub reserved: u32,
}

/// Read-only world snapshot returned by `graft_world_info`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct WorldInfo {
    pub handle: WorldRef,
    pub dimension: Ident,
    pub day_time: i64,
    pub flags: u32,
    pub reserved: u32,
}

/// Key binding descriptor passed to `graft_key_register`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct KeyBindingDesc {
    pub id: Ident,
    pub translation_key: [u8; SHORT_NAME_MAX],
    pub translation_len: u32,
    pub category: [u8; 32],
    pub category_len: u32,
    pub default_key: u32,
    pub flags: u32,
}

/// Block-state query flags returned in [`BlockStateInfo::flags`].
/// These describe the *current state* at a position, not the registered block properties.
pub struct BlockStateFlags;
impl BlockStateFlags {
    pub const SOLID: u32 = 1 << 0;
    pub const LIQUID: u32 = 1 << 1;
    pub const WATER: u32 = 1 << 2;
    pub const AIR: u32 = 1 << 3;
    pub const WATERLOGGED: u32 = 1 << 4;
    pub const LAVA: u32 = 1 << 5;
}

/// Entity runtime-state flags returned in [`EntityMotionInfo::flags`].
pub struct EntityStateFlags;
impl EntityStateFlags {
    pub const ALIVE: u32 = 1 << 0;
    pub const ON_GROUND: u32 = 1 << 1;
    pub const IN_WATER: u32 = 1 << 2;
    pub const REMOVED: u32 = 1 << 3;
}

/// Block property flags (stable bit values).
pub struct BlockFlags;
impl BlockFlags {
    pub const SOLID: u64 = 1 << 0;
    pub const TRANSPARENT: u64 = 1 << 1;
    pub const CUTOUT: u64 = 1 << 2;
    pub const NO_COLLISION: u64 = 1 << 3;
    pub const HAS_ITEM: u64 = 1 << 4;
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BlockProperties {
    pub flags: u64,
    pub hardness: f32,
    pub resistance: f32,
    pub luminance: u8,
    pub reserved: [u8; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BlockDescriptor {
    pub id: Ident,
    pub properties: BlockProperties,
    pub display_name: [u8; SHORT_NAME_MAX],
    pub display_name_len: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ItemDescriptor {
    pub id: Ident,
    pub max_stack: u32,
    pub flags: u32,
    pub component_count: u32,
    pub components: [Ident; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct EntityTypeDescriptor {
    pub id: Ident,
    pub category: u32,
    pub flags: u32,
    pub max_health: f32,
    pub tracking_range: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BiomeDescriptor {
    pub id: Ident,
    pub temperature: f32,
    pub downfall: f32,
    pub flags: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DimensionDescriptor {
    pub id: Ident,
    pub coordinate_scale: f32,
    pub has_skylight: u32,
    pub flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VillagerProfessionDescriptor {
    pub id: Ident,
    pub workstation: Ident,
    pub flags: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SoundDescriptor {
    pub id: Ident,
    pub default_pitch: f32,
    pub default_volume: f32,
    pub flags: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GuiScreenDescriptor {
    pub id: Ident,
    pub title: [u8; SHORT_NAME_MAX],
    pub title_len: u32,
    pub flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShaderDescriptor {
    pub id: Ident,
    pub stage: u32,
    pub flags: u32,
    pub entry_point: [u8; SHORT_NAME_MAX],
    pub entry_point_len: u32,
}

// Host functions imported by mod code and re-exported by `graft-api`.
//
// Symbols are resolved by `relink-h build` from the baseline `.map`, the same mechanism used
// for `relink_site_log` and the `relink_sounds_*` host functions.
unsafe extern "C" {
    pub fn graft_current_player(out: *mut PlayerRef) -> GraftStatus;
    pub fn graft_current_world(out: *mut WorldRef) -> GraftStatus;
    pub fn graft_player_info(player: PlayerRef, out: *mut PlayerInfo) -> GraftStatus;
    pub fn graft_entity_info(entity: EntityRef, out: *mut EntityInfo) -> GraftStatus;
    pub fn graft_world_info(world: WorldRef, out: *mut WorldInfo) -> GraftStatus;
    pub fn graft_player_set_health(player: PlayerRef, health: f32) -> GraftStatus;
    pub fn graft_player_set_game_mode(player: PlayerRef, mode: u32) -> GraftStatus;

    pub fn graft_chat_send(ptr: *const u8, len: usize, channel: u32) -> GraftStatus;
    pub fn graft_debug_overlay_line(ptr: *const u8, len: usize) -> GraftStatus;

    pub fn graft_key_register(
        desc: *const KeyBindingDesc,
        out: *mut KeyBindingId,
    ) -> GraftStatus;
    pub fn graft_key_is_pressed(key: KeyBindingId) -> u32;

    pub fn graft_subscribe(
        kind: EventKind,
        priority: i32,
        callback: EventCallback,
        user_data: *mut c_void,
        out: *mut SubscriptionId,
    ) -> GraftStatus;
    pub fn graft_unsubscribe(sub: SubscriptionId) -> GraftStatus;

    pub fn graft_setting_set_bool(id: *const Ident, value: u32) -> GraftStatus;
    pub fn graft_setting_get_bool(id: *const Ident, out: *mut u32) -> GraftStatus;

    pub fn graft_register_block(desc: *const BlockDescriptor) -> GraftStatus;
    pub fn graft_register_item(desc: *const ItemDescriptor) -> GraftStatus;
    pub fn graft_register_entity_type(desc: *const EntityTypeDescriptor) -> GraftStatus;
    pub fn graft_register_biome(desc: *const BiomeDescriptor) -> GraftStatus;
    pub fn graft_register_dimension(desc: *const DimensionDescriptor) -> GraftStatus;
    pub fn graft_register_villager_profession(
        desc: *const VillagerProfessionDescriptor,
    ) -> GraftStatus;
    pub fn graft_register_sound(desc: *const SoundDescriptor) -> GraftStatus;
    pub fn graft_gui_register_screen(desc: *const GuiScreenDescriptor) -> GraftStatus;
    pub fn graft_shader_register(desc: *const ShaderDescriptor) -> GraftStatus;

    pub fn graft_audio_play(id: *const Ident, volume: f32, pitch: f32) -> GraftStatus;
}

// Layout invariants that must stay true across the C ABI boundary.
const _: () = assert!(core::mem::size_of::<EntityRef>() == 16);
const _: () = assert!(core::mem::size_of::<WorldRef>() == 16);
const _: () = assert!(core::mem::size_of::<PlayerRef>() == 16);
const _: () = assert!(core::mem::size_of::<Ident>() == 136);
const _: () = assert!(core::mem::align_of::<Ident>() == 4);
const _: () = assert!(core::mem::offset_of!(PlayerInfo, handle) == 0);
const _: () = assert!(core::mem::offset_of!(WorldInfo, handle) == 0);
const _: () = assert!(core::mem::offset_of!(EventPayload, kind) == 0);
