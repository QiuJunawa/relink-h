//! Generic ABI v2 host-call bridge and payload layouts.
//!
//! ABI v1 exposed 25 fixed `graft_*` symbols for the first API subset. ABI v2 keeps those
//! symbols for compatibility and adds one typed dispatcher, `graft_host_call`, so every
//! Fabric API module can be wired to Horizon without adding hundreds of exported symbols.
//! All structures are `#[repr(C)]` and fixed-size; no allocation or panics cross the boundary.

use crate::{EntityRef, Ident, PlayerRef, WorldRef};

pub const ENTRY_TEXT_MAX: usize = 64;
pub const NETWORK_PAYLOAD_MAX: usize = 256;
pub const COMMAND_ARG_MAX: usize = 4;
pub const ENTITY_TAG_MAX: usize = 64;
pub const ENTITY_QUERY_LIMIT: usize = 32;
pub const ATTACHMENT_BLOB_MAX: usize = 512;

/// Operation code dispatched through `graft_host_call`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostOp {
    // Runtime world/entity queries and mutations.
    GetBlock = 100,
    SetBlock = 101,
    EntityDamage = 102,
    EntityTeleport = 103,
    NetworkSendClient = 104,
    NetworkSendServer = 105,
    TagContains = 106,
    GameRuleGet = 107,
    GameRuleSet = 108,
    PermissionCheck = 109,
    AttachmentGet = 110,
    AttachmentSet = 111,
    ParticleSpawn = 112,
    ScreenOpen = 113,
    MenuOpen = 114,
    AdvancementAward = 115,
    ResourceReload = 116,
    ModProtocolQuery = 117,
    RegistryQuery = 118,
    LookupGet = 119,
    CommandDispatch = 120,
    // Runtime entity / world state used by simulation mods (AI fish, mobs, physics).
    EntitySpawn = 121,
    EntityMotionGet = 122,
    EntitySetVelocity = 123,
    EntityAddVelocity = 124,
    EntitySetRotation = 125,
    EntityRemove = 126,
    WorldBorderGet = 127,
    EntityTagAdd = 128,
    EntityTagRemove = 129,
    EntityTagContains = 130,
    EntityQuery = 131,
    AttachmentBlobGet = 132,
    AttachmentBlobSet = 133,
    // Unified declaration-time registration for all Fabric API modules.
    RegisterEntry = 200,
}

impl HostOp {
    #[inline]
    pub const fn code(self) -> u32 {
        self as u32
    }
}

/// Target registry for [`RegistryEntry`] registrations.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegistryKind {
    NetworkChannel = 1,
    Command = 2,
    Tag = 3,
    GameRuleBool = 4,
    GameRuleInt = 5,
    Attachment = 6,
    PermissionNode = 7,
    ParticleType = 8,
    CreativeTab = 9,
    CreativeTabItem = 10,
    Menu = 11,
    Advancement = 12,
    LootModifier = 13,
    Recipe = 14,
    ResourceCondition = 15,
    FluidRenderHandler = 16,
    BlockEntityRenderer = 17,
    EntityRenderer = 18,
    BlockColor = 19,
    HudElement = 20,
    ModelModifier = 21,
    ModProtocol = 22,
    BiomeModification = 23,
    FlammableBlock = 24,
    CompostableItem = 25,
    FuelItem = 26,
    VillagerInteraction = 27,
    OxidizableBlock = 28,
    ItemComponent = 29,
    ItemTooltipProvider = 30,
    BlockEntityType = 31,
    RegistrySyncEntry = 32,
    Screen = 33,
    Shader = 34,
    Attribute = 35,
    Structure = 36,
    DamageType = 37,
    Enchantment = 38,
    StatusEffect = 39,
    PaintingVariant = 40,
    CustomStat = 41,
    GameEvent = 42,
    ClientGametest = 43,
    Gametest = 44,
    DataGenerationProvider = 45,
    ResourcePack = 46,
    ResourceReloadListener = 47,
    BiomeSource = 48,
    DimensionEffect = 49,
    RegistryCustomContent = 50,
    CrashReportInfo = 51,
    DebugEntry = 52,
    BlockRenderer = 53,
    ItemRenderer = 54,
    ModelLayer = 55,
    RenderPipeline = 56,
    ColorResolver = 57,
    SpriteSource = 58,
    AtlasSource = 59,
    PolytoneCompat = 60,
}

impl RegistryKind {
    #[inline]
    pub const fn code(self) -> u32 {
        self as u32
    }
}

/// Tag target kinds used in [`TagQueryRequest`] and `RegistryKind::Tag`.
pub mod tag_target {
    pub const BLOCK: u32 = 1;
    pub const ITEM: u32 = 2;
    pub const ENTITY_TYPE: u32 = 3;
    pub const FLUID: u32 = 4;
    pub const BIOME: u32 = 5;
    pub const ENCHANTMENT: u32 = 6;
    pub const STATUS_EFFECT: u32 = 7;
    pub const DAMAGE_TYPE: u32 = 8;
    pub const STRUCTURE: u32 = 9;
    pub const POTION: u32 = 10;
}

/// Query filter bits for [`EntityQueryRequest`].
pub mod entity_query_filter {
    pub const ENTITY_TYPE: u32 = 1;
    pub const BOUNDS: u32 = 2;
    pub const COMMAND_TAG: u32 = 4;
}

/// Attachment target kinds.
pub mod attachment_target {
    pub const WORLD: u32 = 1;
    pub const ENTITY: u32 = 2;
    pub const BLOCK_ENTITY: u32 = 3;
    pub const CHUNK: u32 = 4;
    pub const LEVEL_CHUNK: u32 = 5;
    pub const GLOBAL: u32 = 6;
}

/// Lookup kinds used by the ApiLookup facade.
pub mod lookup_kind {
    pub const BLOCK: u32 = 1;
    pub const ENTITY: u32 = 2;
    pub const ITEM: u32 = 3;
    pub const FLUID: u32 = 4;
    pub const ENERGY: u32 = 5;
}

/// Generic call envelope. `request`/`response` point to op-specific `#[repr(C)]` structs.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostCall {
    pub op: u32,
    pub request_len: u32,
    pub response_len: u32,
    pub flags: u32,
    pub request: *const u8,
    pub response: *mut u8,
}

impl HostCall {
    #[inline]
    pub const fn new(
        op: HostOp,
        request: *const u8,
        request_len: u32,
        response: *mut u8,
        response_len: u32,
    ) -> Self {
        Self {
            op: op as u32,
            request_len,
            response_len,
            flags: 0,
            request,
            response,
        }
    }
}

/// Unified registration record. Meaning of `key`/`value`/`value2`/`text` depends on `kind`
/// and is documented in `docs/graft-host-bridge-guide.md`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RegistryEntry {
    pub kind: u32,
    pub flags: u32,
    pub id: Ident,
    pub key: Ident,
    pub value: i64,
    pub value2: i64,
    pub priority: i32,
    pub text: [u8; ENTRY_TEXT_MAX],
    pub text_len: u32,
    pub reserved: u32,
}

impl RegistryEntry {
    #[inline]
    pub const fn new(kind: RegistryKind, id: Ident, key: Ident) -> Self {
        Self {
            kind: kind as u32,
            flags: 0,
            id,
            key,
            value: 0,
            value2: 0,
            priority: 0,
            text: [0u8; ENTRY_TEXT_MAX],
            text_len: 0,
            reserved: 0,
        }
    }
}

/// `HostOp::GetBlock` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BlockPosRequest {
    pub world: WorldRef,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub reserved: u32,
}

/// `HostOp::GetBlock` response.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BlockStateInfo {
    pub block: Ident,
    pub flags: u32,
    pub reserved: u32,
}

/// `HostOp::SetBlock` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BlockSetRequest {
    pub world: WorldRef,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub reserved: u32,
    pub block: Ident,
}

/// `HostOp::EntityDamage` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EntityDamageRequest {
    pub entity: EntityRef,
    pub amount: f32,
    pub flags: u32,
    pub source: Ident,
}

/// `HostOp::EntityTeleport` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EntityTeleportRequest {
    pub entity: EntityRef,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// `HostOp::EntitySpawn` request. Response is an `EntityRef`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EntitySpawnRequest {
    pub world: WorldRef,
    pub entity_type: Ident,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// `HostOp::EntityMotionGet` / `EntityRemove` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EntityHandleRequest {
    pub entity: EntityRef,
}

/// `HostOp::EntitySetVelocity` / `EntityAddVelocity` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EntityVelocityRequest {
    pub entity: EntityRef,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
}

/// `HostOp::EntitySetRotation` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EntityRotationRequest {
    pub entity: EntityRef,
    pub yaw: f32,
    pub pitch: f32,
}

/// `HostOp::EntityMotionGet` response.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EntityMotionInfo {
    pub handle: EntityRef,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub half_width: f32,
    pub health: f32,
    pub flags: u32,
    pub reserved: u32,
}

/// `HostOp::WorldBorderGet` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct WorldQueryRequest {
    pub world: WorldRef,
}

/// `HostOp::WorldBorderGet` response. Bounds follow Horizon's
/// `level_world_border`: `[min_x, min_z, max_x, max_z]`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct WorldBorderInfo {
    pub center_x: f64,
    pub center_z: f64,
    pub size: f64,
    pub min_x: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_z: f64,
    pub damage_per_block: f64,
    pub safe_zone: f64,
    pub warning_blocks: u32,
    pub warning_time: u32,
    pub reserved: u32,
}

/// `HostOp::EntityTagAdd` / `EntityTagRemove` / `EntityTagContains` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EntityTagRequest {
    pub entity: EntityRef,
    pub len: u32,
    pub reserved: u32,
    pub tag: [u8; ENTITY_TAG_MAX],
}

/// `HostOp::EntityQuery` request. Filters are selected with `entity_query_filter`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EntityQueryRequest {
    pub world: WorldRef,
    pub entity_type: Ident,
    pub min_x: f64,
    pub min_y: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub max_z: f64,
    pub flags: u32,
    pub tag_len: u32,
    pub tag: [u8; ENTITY_TAG_MAX],
}

/// `HostOp::EntityQuery` response.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EntityQueryResult {
    pub count: u32,
    pub truncated: u32,
    pub entities: [EntityRef; ENTITY_QUERY_LIMIT],
}

/// `HostOp::AttachmentBlobSet` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AttachmentBlobRequest {
    pub target: AttachmentRef,
    pub len: u32,
    pub flags: u32,
    pub data: [u8; ATTACHMENT_BLOB_MAX],
}

/// `HostOp::AttachmentBlobGet` response.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AttachmentBlobInfo {
    pub found: u32,
    pub len: u32,
    pub flags: u32,
    pub data: [u8; ATTACHMENT_BLOB_MAX],
}

/// `HostOp::NetworkSendClient` / `NetworkSendServer` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NetworkSendRequest {
    pub player: PlayerRef,
    pub channel: Ident,
    pub len: u32,
    pub flags: u32,
    pub data: [u8; NETWORK_PAYLOAD_MAX],
}

/// `HostOp::TagContains` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct TagQueryRequest {
    pub tag: Ident,
    pub key: Ident,
    pub target: u32,
    pub flags: u32,
}

/// `HostOp::GameRuleGet` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RuleGetRequest {
    pub id: Ident,
    pub reserved: u32,
}

/// `HostOp::GameRuleSet` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RuleSetRequest {
    pub id: Ident,
    pub value: i64,
    pub reserved: u32,
}

/// `HostOp::PermissionCheck` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PermissionCheckRequest {
    pub player: PlayerRef,
    pub node: Ident,
}

/// `HostOp::AttachmentGet` / `AttachmentSet` target descriptor.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AttachmentRef {
    pub target_kind: u32,
    pub reserved: u32,
    pub target_id: u64,
    pub generation: u32,
    pub reserved2: u32,
    pub attachment: Ident,
}

/// `HostOp::AttachmentGet` response / `AttachmentSet` value payload.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AttachmentValue {
    pub found: u32,
    pub reserved: u32,
    pub value: i64,
}

/// `HostOp::AttachmentSet` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AttachmentSetRequest {
    pub target: AttachmentRef,
    pub value: i64,
}

/// `HostOp::ParticleSpawn` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ParticleSpawnRequest {
    pub particle: Ident,
    pub count: u32,
    pub flags: u32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub dx: f32,
    pub dy: f32,
    pub dz: f32,
    pub speed: f32,
}

/// `HostOp::ScreenOpen` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ScreenOpenRequest {
    pub screen: Ident,
    pub flags: u32,
    pub reserved: u32,
    pub data: i64,
}

/// `HostOp::MenuOpen` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MenuOpenRequest {
    pub player: PlayerRef,
    pub menu: Ident,
    pub flags: u32,
    pub reserved: u32,
    pub data: i64,
}

/// `HostOp::AdvancementAward` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AdvancementAwardRequest {
    pub player: PlayerRef,
    pub advancement: Ident,
}

/// `HostOp::ResourceReload` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ResourceReloadRequest {
    pub id: Ident,
    pub flags: u32,
    pub reserved: u32,
}

/// `HostOp::ModProtocolQuery` request / response.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ModProtocolQueryRequest {
    pub id: Ident,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VersionResult {
    pub version: u32,
    pub present: u32,
}

/// `HostOp::RegistryQuery` request / response.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RegistryQueryRequest {
    pub kind: u32,
    pub flags: u32,
    pub id: Ident,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RegistryQueryResult {
    pub present: u32,
    pub count: u32,
    pub value: i64,
}

/// `HostOp::LookupGet` request / response.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct LookupRequest {
    pub kind: u32,
    pub side: i32,
    pub flags: u32,
    pub reserved: u32,
    pub context_id: u64,
    pub generation: u32,
    pub reserved2: u32,
    pub key: Ident,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct LookupResult {
    pub found: u32,
    pub reserved: u32,
    pub value: i64,
}

/// `HostOp::CommandDispatch` request.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CommandDispatchRequest {
    pub player: PlayerRef,
    pub command: Ident,
    pub flags: u32,
    pub arg_count: u32,
    pub args: [i64; COMMAND_ARG_MAX],
}

/// Generic integer/bool result returned by several host calls.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ValueResult {
    pub present: u32,
    pub reserved: u32,
    pub value: i64,
}

unsafe extern "C" {
    /// ABI v2 single dispatcher. `call.request` / `call.response` must be null or point to
    /// readable/writable buffers of at least `request_len` / `response_len` bytes.
    pub fn graft_host_call(call: *const HostCall) -> crate::GraftStatus;
}

const _: () = assert!(core::mem::size_of::<HostCall>() == 32);
const _: () = assert!(core::mem::offset_of!(HostCall, op) == 0);
const _: () = assert!(core::mem::offset_of!(HostCall, request) == 16);
const _: () = assert!(core::mem::offset_of!(RegistryEntry, id) == 8);
const _: () = assert!(core::mem::size_of::<NetworkSendRequest>() == 16 + 136 + 8 + NETWORK_PAYLOAD_MAX);
