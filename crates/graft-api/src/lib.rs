//! Graft API (`graft`): Fabric-shaped, no_std mod facade over `graft-abi`.
//!
//! The crate deliberately mirrors Fabric's *concepts and naming* rather than Java's class
//! hierarchy. Every public wrapper is inline so a mod compiled with `rustc --emit=obj`
//! contains only calls to documented `graft_*` host symbols.
//!
//! ```ignore
//! use graft::{chat, debug, player, Ident};
//!
//! match player::current() {
//!     Ok(p) => match p.info() {
//!         Ok(info) => { /* inspect info.name, info.health, ... */ }
//!         Err(status) => { /* handle GraftStatus */ }
//!     },
//!     Err(_) => {}
//! }
//! let _ = chat::send(b"hello".as_slice(), chat::ChatChannel::Chat);
//! let _ = debug::overlay_line(b"Graft mod active");
//! ```
//!
//! Note: `&str` has no `as_slice()` in no_std; the real calls in docs/templates pass
//! `text.as_bytes()` through the wrappers (`chat::send_str` etc. are in this crate).

#![no_std]

#[cfg(test)]
extern crate std;

pub use graft_abi::{
    attachment_target, entity_query_filter, lookup_kind, tag_target, AdvancementAwardRequest,
    AttachmentBlobInfo, AttachmentBlobRequest, AttachmentRef, AttachmentSetRequest,
    AttachmentValue, BiomeDescriptor, BlockDescriptor, BlockFlags, BlockPosRequest,
    BlockProperties, BlockSetRequest, BlockStateFlags, BlockStateInfo, CommandDispatchRequest,
    DimensionDescriptor, EntityDamageRequest, EntityHandleRequest, EntityInfo, EntityMotionInfo,
    EntityQueryRequest, EntityQueryResult, EntityRef, EntityRotationRequest, EntitySpawnRequest,
    EntityStateFlags, EntityTagRequest, EntityTeleportRequest, EntityTypeDescriptor,
    EntityVelocityRequest, EventCallback, EventKind, EventPayload, GraftStatus,
    GuiScreenDescriptor, HostCall, HostOp, Ident, ItemDescriptor, KeyBindingDesc, KeyBindingId,
    LookupRequest, LookupResult, MenuOpenRequest, ModProtocolQueryRequest, NetworkSendRequest,
    ParticleSpawnRequest, PermissionCheckRequest, PlayerInfo, PlayerRef, RegistryEntry,
    RegistryKind, RegistryQueryRequest, RegistryQueryResult, ResourceReloadRequest,
    RuleGetRequest, RuleSetRequest, ScreenOpenRequest, ShaderDescriptor, SoundDescriptor,
    SubscriptionId, TagQueryRequest, ValueResult, VersionResult, VillagerProfessionDescriptor,
    WorldBorderInfo, WorldInfo, WorldQueryRequest, WorldRef, ATTACHMENT_BLOB_MAX,
    COMMAND_ARG_MAX, ENTRY_TEXT_MAX, ENTITY_QUERY_LIMIT, ENTITY_TAG_MAX, EVENT_TEXT_MAX,
    GRAFT_ABI_VERSION, IDENT_NAMESPACE_MAX, IDENT_PATH_MAX, NETWORK_PAYLOAD_MAX, SHORT_NAME_MAX,
};

#[allow(non_snake_case)]
#[path = "java_compat.rs"]
pub mod java;

mod fabric_core;
mod fabric_content;
mod fabric_client;
pub use fabric_client::*;
pub use fabric_content::*;
pub use fabric_core::*;

/// ABI version implemented by this crate.
pub const API_ABI_VERSION: u32 = GRAFT_ABI_VERSION;

#[inline]
pub(crate) const fn copy_str(dst: &mut [u8], src: &str) -> u32 {
    let bytes = src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && i < dst.len() {
        dst[i] = bytes[i];
        i += 1;
    }
    bytes.len() as u32
}

#[inline]
pub(crate) fn check_ident(id: &Ident) -> Result<(), GraftStatus> {
    id.validate()
}

/// Byte-oriented helpers that avoid `core::str::from_utf8` (which pulls extra core symbols
/// into single-object mod builds).
pub trait EventPayloadExt {
    fn text_bytes(&self) -> &[u8];
    fn is_cancelled(&self) -> bool;
}

impl EventPayloadExt for EventPayload {
    #[inline]
    fn text_bytes(&self) -> &[u8] {
        let n = core::cmp::min(self.text_len as usize, EVENT_TEXT_MAX);
        // Safety: n is clamped to the fixed array length; pointer is valid for the call.
        unsafe { core::slice::from_raw_parts(self.text.as_ptr(), n) }
    }

    #[inline]
    fn is_cancelled(&self) -> bool {
        (self.flags & 1) != 0
    }
}

// ---------------------------------------------------------------------------------------------
// player / entity / world
// ---------------------------------------------------------------------------------------------

pub mod player {
    use super::*;

    /// Fabric `GameMode` analogue (numeric values preserved for ABI).
    #[repr(u32)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum GameMode {
        Survival = 0,
        Creative = 1,
        Adventure = 2,
        Spectator = 3,
    }

    impl GameMode {
    #[inline]
        pub const fn code(self) -> u32 {
            self as u32
        }
    }

    /// Returns the local/current player handle, or `NotFound` if none is active.
    #[inline]
    pub fn current() -> Result<PlayerRef, GraftStatus> {
        let mut out = PlayerRef::empty();
        // Safety: `out` is a valid writable pointer for this call.
        let status = unsafe { graft_abi::graft_current_player(&mut out) };
        if status.is_ok() {
            Ok(out)
        } else {
            Err(status)
        }
    }

    /// Extension methods for the ABI `PlayerRef` handle.
    pub trait PlayerExt {
        fn info(self) -> Result<PlayerInfo, GraftStatus>;
        fn set_health(self, health: f32) -> Result<(), GraftStatus>;
        fn set_game_mode(self, mode: GameMode) -> Result<(), GraftStatus>;
    }

    impl PlayerExt for PlayerRef {
        #[inline]
        fn info(self) -> Result<PlayerInfo, GraftStatus> {
            let mut out = PlayerInfo {
                handle: PlayerRef::empty(),
                name: [0u8; SHORT_NAME_MAX],
                name_len: 0,
                game_mode: 0,
                health: 0.0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                flags: 0,
                reserved: 0,
            };
            // Safety: host validates the handle and writes only to `out`.
            let status = unsafe { graft_abi::graft_player_info(self, &mut out) };
            if status.is_ok() {
                Ok(out)
            } else {
                Err(status)
            }
        }

        #[inline]
        fn set_health(self, health: f32) -> Result<(), GraftStatus> {
            // Safety: numeric handle, host validates existence/generation.
            let status = unsafe { graft_abi::graft_player_set_health(self, health) };
            status_to_unit(status)
        }

        #[inline]
        fn set_game_mode(self, mode: GameMode) -> Result<(), GraftStatus> {
            // Safety: numeric handle, host validates existence/generation.
            let status = unsafe { graft_abi::graft_player_set_game_mode(self, mode.code()) };
            status_to_unit(status)
        }
    }
}

pub mod entity {
    #![allow(non_snake_case)]
    use super::*;
    use crate::world::WorldExt;

    /// Extension methods for the ABI `EntityRef` handle.
    ///
    /// Methods follow the public Graft class/camelCase convention. ABI symbol names remain
    /// snake_case and are internal.
    pub trait EntityExt {
        fn info(self) -> Result<EntityInfo, GraftStatus>;

        /// Full runtime snapshot: position, velocity, rotation, size, health, state flags.
        fn motion(self) -> Result<EntityMotionInfo, GraftStatus>;

        /// Fabric `Entity.getPos()` / `getX()/getY()/getZ()`.
        fn getPosition(self) -> Result<[f64; 3], GraftStatus>;

        /// Fabric `Entity.getVelocity()` / `getDeltaMovement()`.
        fn getDeltaMovement(self) -> Result<[f64; 3], GraftStatus>;

        /// Fabric `Entity.setVelocity(Vec3)` / `setDeltaMovement(Vec3)`.
        fn setDeltaMovement(self, velocity: [f64; 3]) -> Result<(), GraftStatus>;

        /// Adds a delta to the current velocity (useful for jumps/flops).
        fn addDeltaMovement(self, delta: [f64; 3]) -> Result<(), GraftStatus>;

        /// Fabric `Entity.getYaw()` / `getPitch()` as `[yaw, pitch]`.
        fn getRotation(self) -> Result<[f32; 2], GraftStatus>;

        /// Fabric `Entity.setRotation(yaw, pitch)` / `setYaw` / `setPitch`.
        fn setRotation(self, yaw: f32, pitch: f32) -> Result<(), GraftStatus>;

        /// Fabric `Entity.requestTeleport(x, y, z)` / `teleportTo`.
        fn teleportTo(self, position: [f64; 3]) -> Result<(), GraftStatus>;

        /// Alias of [`EntityExt::teleportTo`] matching Fabric navigation wording.
        fn moveTo(self, position: [f64; 3]) -> Result<(), GraftStatus>;

        /// Fabric `Entity.discard()` / `remove()`: removes the entity without drops.
        fn discard(self) -> Result<(), GraftStatus>;

        /// Fabric `Entity.isAlive()`.
        fn isAlive(self) -> bool;

        /// Fabric `Entity.isOnGround()`.
        fn isOnGround(self) -> bool;

        /// True when the host reports the entity's feet in water.
        fn isInWater(self) -> bool;

        /// Fabric `Entity.getType()` identifier, e.g. `minecraft:tropical_fish`.
        fn getType(self) -> Result<Ident, GraftStatus>;

        /// Collision half-width used for border margins.
        fn getHalfWidth(self) -> Result<f32, GraftStatus>;

        /// Current health value.
        fn getHealth(self) -> Result<f32, GraftStatus>;

        /// Deals damage through the standard damage pipeline.
        fn damage(self, amount: f32, source: Ident) -> Result<(), GraftStatus>;

        /// Adds a vanilla command tag such as `graft:fish:42`.
        fn addTag(self, tag: &str) -> Result<(), GraftStatus>;

        /// Removes a command tag. Missing tags are treated as success.
        fn removeTag(self, tag: &str) -> Result<(), GraftStatus>;

        /// Returns whether the entity has the exact command tag.
        fn hasTag(self, tag: &str) -> Result<bool, GraftStatus>;
    }

    impl EntityExt for EntityRef {
        #[inline]
        fn info(self) -> Result<EntityInfo, GraftStatus> {
            let mut out = EntityInfo {
                handle: EntityRef::empty(),
                entity_type: Ident::empty(),
                name: [0u8; SHORT_NAME_MAX],
                name_len: 0,
                health: 0.0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                flags: 0,
                reserved: 0,
            };
            // Safety: host validates the handle and writes only to `out`.
            let status = unsafe { graft_abi::graft_entity_info(self, &mut out) };
            if status.is_ok() {
                Ok(out)
            } else {
                Err(status)
            }
        }

        #[inline]
        fn motion(self) -> Result<EntityMotionInfo, GraftStatus> {
            let req = EntityHandleRequest { entity: self };
            let mut out = EntityMotionInfo {
                handle: EntityRef::empty(),
                x: 0.0,
                y: 0.0,
                z: 0.0,
                vx: 0.0,
                vy: 0.0,
                vz: 0.0,
                yaw: 0.0,
                pitch: 0.0,
                half_width: 0.0,
                health: 0.0,
                flags: 0,
                reserved: 0,
            };
            host_call(HostOp::EntityMotionGet, &req, &mut out)?;
            Ok(out)
        }

        #[inline]
        fn getPosition(self) -> Result<[f64; 3], GraftStatus> {
            let m = self.motion()?;
            Ok([m.x, m.y, m.z])
        }

        #[inline]
        fn getDeltaMovement(self) -> Result<[f64; 3], GraftStatus> {
            let m = self.motion()?;
            Ok([m.vx, m.vy, m.vz])
        }

        #[inline]
        fn setDeltaMovement(self, velocity: [f64; 3]) -> Result<(), GraftStatus> {
            if !velocity[0].is_finite() || !velocity[1].is_finite() || !velocity[2].is_finite() {
                return Err(GraftStatus::InvalidArgument);
            }
            let req = EntityVelocityRequest {
                entity: self,
                vx: velocity[0],
                vy: velocity[1],
                vz: velocity[2],
            };
            host_call_void(HostOp::EntitySetVelocity, &req)
        }

        #[inline]
        fn addDeltaMovement(self, delta: [f64; 3]) -> Result<(), GraftStatus> {
            if !delta[0].is_finite() || !delta[1].is_finite() || !delta[2].is_finite() {
                return Err(GraftStatus::InvalidArgument);
            }
            let req = EntityVelocityRequest {
                entity: self,
                vx: delta[0],
                vy: delta[1],
                vz: delta[2],
            };
            host_call_void(HostOp::EntityAddVelocity, &req)
        }

        #[inline]
        fn getRotation(self) -> Result<[f32; 2], GraftStatus> {
            let m = self.motion()?;
            Ok([m.yaw, m.pitch])
        }

        #[inline]
        fn setRotation(self, yaw: f32, pitch: f32) -> Result<(), GraftStatus> {
            if !yaw.is_finite() || !pitch.is_finite() {
                return Err(GraftStatus::InvalidArgument);
            }
            let req = EntityRotationRequest {
                entity: self,
                yaw,
                pitch,
            };
            host_call_void(HostOp::EntitySetRotation, &req)
        }

        #[inline]
        fn teleportTo(self, position: [f64; 3]) -> Result<(), GraftStatus> {
            if !position[0].is_finite() || !position[1].is_finite() || !position[2].is_finite() {
                return Err(GraftStatus::InvalidArgument);
            }
            let req = EntityTeleportRequest {
                entity: self,
                x: position[0],
                y: position[1],
                z: position[2],
            };
            host_call_void(HostOp::EntityTeleport, &req)
        }

        #[inline]
        fn moveTo(self, position: [f64; 3]) -> Result<(), GraftStatus> {
            self.teleportTo(position)
        }

        #[inline]
        fn discard(self) -> Result<(), GraftStatus> {
            let req = EntityHandleRequest { entity: self };
            host_call_void(HostOp::EntityRemove, &req)
        }

        #[inline]
        fn isAlive(self) -> bool {
            match self.motion() {
                Ok(m) => (m.flags & EntityStateFlags::ALIVE) != 0,
                Err(_) => false,
            }
        }

        #[inline]
        fn isOnGround(self) -> bool {
            match self.motion() {
                Ok(m) => (m.flags & EntityStateFlags::ON_GROUND) != 0,
                Err(_) => false,
            }
        }

        #[inline]
        fn isInWater(self) -> bool {
            match self.motion() {
                Ok(m) => (m.flags & EntityStateFlags::IN_WATER) != 0,
                Err(_) => false,
            }
        }

        #[inline]
        fn getType(self) -> Result<Ident, GraftStatus> {
            Ok(self.info()?.entity_type)
        }

        #[inline]
        fn getHalfWidth(self) -> Result<f32, GraftStatus> {
            Ok(self.motion()?.half_width)
        }

        #[inline]
        fn getHealth(self) -> Result<f32, GraftStatus> {
            Ok(self.motion()?.health)
        }

        #[inline]
        fn damage(self, amount: f32, source: Ident) -> Result<(), GraftStatus> {
            crate::entity_events::damage(self, amount, source)
        }

        #[inline]
        fn addTag(self, tag: &str) -> Result<(), GraftStatus> {
            tag_call(HostOp::EntityTagAdd, self, tag)
        }

        #[inline]
        fn removeTag(self, tag: &str) -> Result<(), GraftStatus> {
            tag_call(HostOp::EntityTagRemove, self, tag)
        }

        #[inline]
        fn hasTag(self, tag: &str) -> Result<bool, GraftStatus> {
            let req = tag_request(self, tag)?;
            let mut out = ValueResult {
                present: 0,
                reserved: 0,
                value: 0,
            };
            host_call(HostOp::EntityTagContains, &req, &mut out)?;
            Ok(out.value != 0)
        }
    }

    #[inline]
    fn tag_request(entity: EntityRef, tag: &str) -> Result<EntityTagRequest, GraftStatus> {
        let bytes = tag.as_bytes();
        if bytes.is_empty() || bytes.len() > ENTITY_TAG_MAX {
            return Err(GraftStatus::InvalidArgument);
        }
        let mut req = EntityTagRequest {
            entity,
            len: bytes.len() as u32,
            reserved: 0,
            tag: [0u8; ENTITY_TAG_MAX],
        };
        crate::copy_str(&mut req.tag, tag);
        Ok(req)
    }

    #[inline]
    fn tag_call(op: HostOp, entity: EntityRef, tag: &str) -> Result<(), GraftStatus> {
        let req = tag_request(entity, tag)?;
        host_call_void(op, &req)
    }

    /// Spawns a vanilla or registered entity type at a position.
    #[inline]
    pub fn spawn(
        world: WorldRef,
        entityType: Ident,
        position: [f64; 3],
    ) -> Result<EntityRef, GraftStatus> {
        world.spawnEntity(entityType, position[0], position[1], position[2])
    }
}

pub mod world {
    #![allow(non_snake_case)]
    use super::*;

    /// Returns the current world handle.
    #[inline]
    pub fn current() -> Result<WorldRef, GraftStatus> {
        let mut out = WorldRef::empty();
        // Safety: `out` is a valid writable pointer for this call.
        let status = unsafe { graft_abi::graft_current_world(&mut out) };
        if status.is_ok() {
            Ok(out)
        } else {
            Err(status)
        }
    }

    /// Fabric `WorldBorder` snapshot. Bounds follow Horizon `level_world_border`
    /// (`[minX, minZ, maxX, maxZ]`).
    #[derive(Clone, Copy, Debug, PartialEq)]
    #[allow(non_snake_case)]
    pub struct WorldBorder {
        pub centerX: f64,
        pub centerZ: f64,
        pub size: f64,
        pub minX: f64,
        pub minZ: f64,
        pub maxX: f64,
        pub maxZ: f64,
        pub damagePerBlock: f64,
        pub safeZone: f64,
        pub warningBlocks: u32,
        pub warningTime: u32,
    }

    impl WorldBorder {
        /// Horizon-style bounds array `[minX, minZ, maxX, maxZ]`.
        #[inline]
        pub fn getBounds(&self) -> [f64; 4] {
            [self.minX, self.minZ, self.maxX, self.maxZ]
        }

        /// True when `(x, z)` is inside the border.
        #[inline]
        pub fn contains(&self, x: f64, z: f64) -> bool {
            x >= self.minX && x <= self.maxX && z >= self.minZ && z <= self.maxZ
        }

        /// Signed horizontal distance to the nearest border side (positive inside,
        /// negative outside). Use this to rank fish by closeness to the boundary.
        #[inline]
        pub fn distanceTo(&self, x: f64, z: f64) -> f64 {
            let dx_min = x - self.minX;
            let dx_max = self.maxX - x;
            let dz_min = z - self.minZ;
            let dz_max = self.maxZ - z;
            let mut m = dx_min;
            if dx_max < m { m = dx_max; }
            if dz_min < m { m = dz_min; }
            if dz_max < m { m = dz_max; }
            m
        }

        /// Clamp a target position into the border with an optional margin.
        #[inline]
        pub fn clamp(&self, x: f64, z: f64, margin: f64) -> [f64; 2] {
            let x0 = self.minX + margin;
            let x1 = self.maxX - margin;
            let z0 = self.minZ + margin;
            let z1 = self.maxZ - margin;
            let cx = if x < x0 { x0 } else if x > x1 { x1 } else { x };
            let cz = if z < z0 { z0 } else if z > z1 { z1 } else { z };
            [cx, cz]
        }
    }

    /// Block-state query result helpers.
    pub trait BlockStateExt {
        fn isWater(&self) -> bool;
        fn isLiquid(&self) -> bool;
        fn isAir(&self) -> bool;
        fn isSolid(&self) -> bool;
    }

    impl BlockStateExt for BlockStateInfo {
        #[inline]
        fn isWater(&self) -> bool {
            (self.flags & BlockStateFlags::WATER) != 0
        }
        #[inline]
        fn isLiquid(&self) -> bool {
            (self.flags & BlockStateFlags::LIQUID) != 0
        }
        #[inline]
        fn isAir(&self) -> bool {
            (self.flags & BlockStateFlags::AIR) != 0
        }
        #[inline]
        fn isSolid(&self) -> bool {
            (self.flags & BlockStateFlags::SOLID) != 0
        }
    }

    /// Entity query filter builder. Collect results into a caller-owned slice; no allocation.
    #[derive(Clone, Copy)]
    #[allow(non_snake_case)]
    pub struct EntityQuery<'a> {
        world: WorldRef,
        entityType: Option<Ident>,
        min: [f64; 3],
        max: [f64; 3],
        flags: u32,
        tag: Option<&'a str>,
    }

    /// Number of handles copied and whether the host result was truncated.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct EntityQueryPage {
        pub count: usize,
        pub truncated: bool,
    }

    impl<'a> EntityQuery<'a> {
        #[inline]
        pub fn ofType(mut self, entityType: Ident) -> Self {
            self.entityType = Some(entityType);
            self.flags |= entity_query_filter::ENTITY_TYPE;
            self
        }

        /// Axis-aligned bounding box in world coordinates.
        #[inline]
        pub fn within(mut self, min: [f64; 3], max: [f64; 3]) -> Self {
            self.min = min;
            self.max = max;
            self.flags |= entity_query_filter::BOUNDS;
            self
        }

        /// Exact vanilla command-tag filter.
        #[inline]
        pub fn withTag(mut self, tag: &'a str) -> Self {
            self.tag = Some(tag);
            self.flags |= entity_query_filter::COMMAND_TAG;
            self
        }

        /// Executes the query and copies handles into `out`.
        #[inline]
        pub fn collect(self, out: &mut [EntityRef]) -> Result<EntityQueryPage, GraftStatus> {
            if let Some(id) = self.entityType {
                check_ident(&id)?;
            }
            if (self.flags & entity_query_filter::BOUNDS) != 0 {
                for i in 0..3 {
                    if !self.min[i].is_finite()
                        || !self.max[i].is_finite()
                        || self.min[i] > self.max[i]
                    {
                        return Err(GraftStatus::InvalidArgument);
                    }
                }
            }
            let mut req = EntityQueryRequest {
                world: self.world,
                entity_type: self.entityType.unwrap_or_else(Ident::empty),
                min_x: self.min[0],
                min_y: self.min[1],
                min_z: self.min[2],
                max_x: self.max[0],
                max_y: self.max[1],
                max_z: self.max[2],
                flags: self.flags,
                tag_len: 0,
                tag: [0u8; ENTITY_TAG_MAX],
            };
            if let Some(tag) = self.tag {
                let bytes = tag.as_bytes();
                if bytes.is_empty() || bytes.len() > ENTITY_TAG_MAX {
                    return Err(GraftStatus::InvalidArgument);
                }
                req.tag_len = bytes.len() as u32;
                crate::copy_str(&mut req.tag, tag);
            }
            let mut result = EntityQueryResult {
                count: 0,
                truncated: 0,
                entities: [EntityRef::empty(); ENTITY_QUERY_LIMIT],
            };
            host_call(HostOp::EntityQuery, &req, &mut result)?;
            let count = core::cmp::min(result.count as usize, ENTITY_QUERY_LIMIT);
            if count > out.len() {
                return Err(GraftStatus::BufferTooSmall);
            }
            // Safety: count <= ENTITY_QUERY_LIMIT and is checked against out.len().
            unsafe {
                core::ptr::copy_nonoverlapping(
                    result.entities.as_ptr(),
                    out.as_mut_ptr(),
                    count,
                );
            }
            Ok(EntityQueryPage {
                count,
                truncated: result.truncated != 0,
            })
        }
    }

    /// Extension methods for the ABI `WorldRef` handle.
    pub trait WorldExt {
        fn info(self) -> Result<WorldInfo, GraftStatus>;

        /// Fabric `World.getWorldBorder()`.
        fn getWorldBorder(self) -> Result<WorldBorder, GraftStatus>;

        /// Spawns an entity, e.g. `Ident::new("minecraft", "tropical_fish")`.
        fn spawnEntity(
            self,
            entityType: Ident,
            x: f64,
            y: f64,
            z: f64,
        ) -> Result<EntityRef, GraftStatus>;

        /// Reads block id plus state flags (water/lava/air/solid/waterlogged).
        fn getBlockState(self, x: i32, y: i32, z: i32) -> Result<BlockStateInfo, GraftStatus>;

        /// Starts an entity query for this world.
        fn queryEntities(self) -> EntityQuery<'static>;
    }

    impl WorldExt for WorldRef {
        #[inline]
        fn info(self) -> Result<WorldInfo, GraftStatus> {
            let mut out = WorldInfo {
                handle: WorldRef::empty(),
                dimension: Ident::empty(),
                day_time: 0,
                flags: 0,
                reserved: 0,
            };
            // Safety: host validates the handle and writes only to `out`.
            let status = unsafe { graft_abi::graft_world_info(self, &mut out) };
            if status.is_ok() {
                Ok(out)
            } else {
                Err(status)
            }
        }

        #[inline]
        fn getWorldBorder(self) -> Result<WorldBorder, GraftStatus> {
            let req = WorldQueryRequest { world: self };
            let mut out = WorldBorderInfo {
                center_x: 0.0,
                center_z: 0.0,
                size: 0.0,
                min_x: 0.0,
                min_z: 0.0,
                max_x: 0.0,
                max_z: 0.0,
                damage_per_block: 0.0,
                safe_zone: 0.0,
                warning_blocks: 0,
                warning_time: 0,
                reserved: 0,
            };
            host_call(HostOp::WorldBorderGet, &req, &mut out)?;
            Ok(WorldBorder {
                centerX: out.center_x,
                centerZ: out.center_z,
                size: out.size,
                minX: out.min_x,
                minZ: out.min_z,
                maxX: out.max_x,
                maxZ: out.max_z,
                damagePerBlock: out.damage_per_block,
                safeZone: out.safe_zone,
                warningBlocks: out.warning_blocks,
                warningTime: out.warning_time,
            })
        }

        #[inline]
        fn spawnEntity(
            self,
            entityType: Ident,
            x: f64,
            y: f64,
            z: f64,
        ) -> Result<EntityRef, GraftStatus> {
            check_ident(&entityType)?;
            if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                return Err(GraftStatus::InvalidArgument);
            }
            let req = EntitySpawnRequest {
                world: self,
                entity_type: entityType,
                x,
                y,
                z,
            };
            let mut out = EntityRef::empty();
            host_call(HostOp::EntitySpawn, &req, &mut out)?;
            Ok(out)
        }

        #[inline]
        fn getBlockState(self, x: i32, y: i32, z: i32) -> Result<BlockStateInfo, GraftStatus> {
            let req = BlockPosRequest {
                world: self,
                x,
                y,
                z,
                reserved: 0,
            };
            let mut out = BlockStateInfo {
                block: Ident::empty(),
                flags: 0,
                reserved: 0,
            };
            host_call(HostOp::GetBlock, &req, &mut out)?;
            Ok(out)
        }

        #[inline]
        fn queryEntities(self) -> EntityQuery<'static> {
            EntityQuery {
                world: self,
                entityType: None,
                min: [0.0; 3],
                max: [0.0; 3],
                flags: 0,
                tag: None,
            }
        }
    }

    /// Free-function forms (camelCase public API).
    #[inline]
    pub fn getWorldBorder(world: WorldRef) -> Result<WorldBorder, GraftStatus> {
        world.getWorldBorder()
    }

    #[inline]
    pub fn spawnEntity(
        world: WorldRef,
        entityType: Ident,
        x: f64,
        y: f64,
        z: f64,
    ) -> Result<EntityRef, GraftStatus> {
        world.spawnEntity(entityType, x, y, z)
    }

    /// Starts an entity query. Call `.ofType()/.within()/.withTag()` then `.collect(buf)`.
    #[inline]
    pub fn queryEntities(world: WorldRef) -> EntityQuery<'static> {
        world.queryEntities()
    }
}

// ---------------------------------------------------------------------------------------------
// events
// ---------------------------------------------------------------------------------------------

pub mod event {
    use super::*;
    use core::ffi::c_void;

    /// Subscribes a callback to an event kind. Priority: lower runs first.
    #[inline]
    pub fn subscribe(
        kind: EventKind,
        priority: i32,
        callback: EventCallback,
        user_data: *mut c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        let mut out = SubscriptionId { id: 0 };
        // Safety: callback must follow the `EventCallback` ABI and never unwind.
        let status = unsafe {
            graft_abi::graft_subscribe(kind, priority, callback, user_data, &mut out)
        };
        if status.is_ok() {
            Ok(out)
        } else {
            Err(status)
        }
    }

    #[inline]
    pub fn unsubscribe(sub: SubscriptionId) -> Result<(), GraftStatus> {
        // Safety: numeric subscription handle validated by the host.
        let status = unsafe { graft_abi::graft_unsubscribe(sub) };
        status_to_unit(status)
    }

    /// Convenience aliases mirroring Fabric lifecycle/interaction event names.
    #[inline]
    pub fn on_client_tick_end(
        priority: i32,
        callback: EventCallback,
        user_data: *mut c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        subscribe(EventKind::ClientTickEnd, priority, callback, user_data)
    }

    #[inline]
    pub fn on_server_tick_end(
        priority: i32,
        callback: EventCallback,
        user_data: *mut c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        subscribe(EventKind::ServerTickEnd, priority, callback, user_data)
    }

    #[inline]
    pub fn on_chat_message(
        priority: i32,
        callback: EventCallback,
        user_data: *mut c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        subscribe(EventKind::ChatMessage, priority, callback, user_data)
    }

    #[inline]
    pub fn on_key_action(
        priority: i32,
        callback: EventCallback,
        user_data: *mut c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        subscribe(EventKind::KeyAction, priority, callback, user_data)
    }
}

// ---------------------------------------------------------------------------------------------
// input / chat / debug / settings
// ---------------------------------------------------------------------------------------------

pub mod input {
    use super::*;

    /// Fabric `KeyBinding` analogue: construct, then call [`KeyBinding::register`].
    #[derive(Clone, Copy)]
    pub struct KeyBinding {
        desc: KeyBindingDesc,
    }

    impl KeyBinding {
    #[inline]
        pub fn new(
            namespace: &str,
            path: &str,
            translation_key: &str,
            category: &str,
            default_key: u32,
        ) -> Self {
            let mut translation = [0u8; SHORT_NAME_MAX];
            let translation_len = copy_str(&mut translation, translation_key);
            let mut category_buf = [0u8; 32];
            let category_len = copy_str(&mut category_buf, category);
            Self {
                desc: KeyBindingDesc {
                    id: Ident::new(namespace, path),
                    translation_key: translation,
                    translation_len,
                    category: category_buf,
                    category_len,
                    default_key,
                    flags: 0,
                },
            }
        }

        #[inline]
        pub fn register(self) -> Result<KeyBindingId, GraftStatus> {
            check_ident(&self.desc.id)?;
            if self.desc.translation_len as usize > SHORT_NAME_MAX
                || self.desc.category_len as usize > 32
            {
                return Err(GraftStatus::InvalidArgument);
            }
            let mut out = KeyBindingId { id: 0 };
            // Safety: descriptor is a valid fixed ABI value for this call.
            let status = unsafe { graft_abi::graft_key_register(&self.desc, &mut out) };
            if status.is_ok() {
                Ok(out)
            } else {
                Err(status)
            }
        }
    }

    /// Polls a registered key binding state (client only).
    #[inline]
    pub fn is_pressed(key: KeyBindingId) -> bool {
        // Safety: numeric handle; host returns 0 for unknown/expired ids.
        unsafe { graft_abi::graft_key_is_pressed(key) != 0 }
    }
}

pub mod chat {
    use super::*;

    #[repr(u32)]
    #[derive(Clone, Copy)]
    pub enum ChatChannel {
        Chat = 0,
        ActionBar = 1,
        System = 2,
    }

    /// Sends a message through the Fabric-like message channel.
    #[inline]
    pub fn send(text: &str, channel: ChatChannel) -> Result<(), GraftStatus> {
        let bytes = text.as_bytes();
        // Safety: `bytes` is a valid readable slice for the duration of the call.
        let status = unsafe {
            graft_abi::graft_chat_send(bytes.as_ptr(), bytes.len(), channel as u32)
        };
        status_to_unit(status)
    }

    #[inline]
    pub fn send_str(text: &str) -> Result<(), GraftStatus> {
        send(text, ChatChannel::Chat)
    }

    #[inline]
    pub fn send_bytes(bytes: &[u8], channel: ChatChannel) -> Result<(), GraftStatus> {
        // Safety: valid readable slice for the duration of the call.
        let status = unsafe { graft_abi::graft_chat_send(bytes.as_ptr(), bytes.len(), channel as u32) };
        status_to_unit(status)
    }
}

pub mod debug {
    use super::*;

    /// Adds one line to the F3/debug overlay (client only).
    #[inline]
    pub fn overlay_line(text: &str) -> Result<(), GraftStatus> {
        let bytes = text.as_bytes();
        // Safety: valid readable slice for the duration of the call.
        let status = unsafe { graft_abi::graft_debug_overlay_line(bytes.as_ptr(), bytes.len()) };
        status_to_unit(status)
    }

    #[inline]
    pub fn overlay_bytes(bytes: &[u8]) -> Result<(), GraftStatus> {
        // Safety: valid readable slice for the duration of the call.
        let status = unsafe { graft_abi::graft_debug_overlay_line(bytes.as_ptr(), bytes.len()) };
        status_to_unit(status)
    }
}

pub mod settings {
    use super::*;

    /// Writes a whitelisted boolean setting; unknown/forbidden keys return `NotAllowed`.
    #[inline]
    pub fn set_bool(id: Ident, value: bool) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        // Safety: id pointer is valid for the call; host validates key whitelist.
        let status = unsafe { graft_abi::graft_setting_set_bool(&id, value as u32) };
        status_to_unit(status)
    }

    #[inline]
    pub fn get_bool(id: Ident) -> Result<bool, GraftStatus> {
        check_ident(&id)?;
        let mut value: u32 = 0;
        // Safety: id and out are valid for the call.
        let status = unsafe { graft_abi::graft_setting_get_bool(&id, &mut value) };
        if status.is_ok() {
            Ok(value != 0)
        } else {
            Err(status)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// registry builders
// ---------------------------------------------------------------------------------------------

pub mod registry {
    use super::*;

    pub mod block {
        use super::*;

        #[derive(Clone, Copy)]
        pub struct BlockBuilder {
            desc: BlockDescriptor,
        }

        impl BlockBuilder {
    #[inline]
            pub fn new(namespace: &str, path: &str) -> Self {
                Self {
                    desc: BlockDescriptor {
                        id: Ident::new(namespace, path),
                        properties: BlockProperties {
                            flags: BlockFlags::SOLID | BlockFlags::HAS_ITEM,
                            hardness: 1.0,
                            resistance: 1.0,
                            luminance: 0,
                            reserved: [0; 3],
                        },
                        display_name: [0u8; SHORT_NAME_MAX],
                        display_name_len: 0,
                    },
                }
            }

    #[inline]
            pub fn hardness(mut self, value: f32) -> Self {
                self.desc.properties.hardness = value;
                self
            }

    #[inline]
            pub fn resistance(mut self, value: f32) -> Self {
                self.desc.properties.resistance = value;
                self
            }

    #[inline]
            pub fn luminance(mut self, value: u8) -> Self {
                self.desc.properties.luminance = value;
                self
            }

    #[inline]
            pub fn transparent(mut self) -> Self {
                self.desc.properties.flags |= BlockFlags::TRANSPARENT;
                self
            }

    #[inline]
            pub fn cutout(mut self) -> Self {
                self.desc.properties.flags |= BlockFlags::CUTOUT;
                self
            }

    #[inline]
            pub fn no_collision(mut self) -> Self {
                self.desc.properties.flags |= BlockFlags::NO_COLLISION;
                self
            }

    #[inline]
            pub fn display_name(mut self, name: &str) -> Self {
                let mut buf = [0u8; SHORT_NAME_MAX];
                let len = copy_str(&mut buf, name);
                self.desc.display_name = buf;
                self.desc.display_name_len = len;
                self
            }

            #[inline]
            pub fn register(self) -> Result<(), GraftStatus> {
                check_ident(&self.desc.id)?;
                if self.desc.display_name_len as usize > SHORT_NAME_MAX {
                    return Err(GraftStatus::InvalidArgument);
                }
                // Safety: descriptor is a valid fixed ABI value for the call.
                let status = unsafe { graft_abi::graft_register_block(&self.desc) };
                status_to_unit(status)
            }
        }
    }

    pub mod item {
        use super::*;

        #[derive(Clone, Copy)]
        pub struct ItemBuilder {
            desc: ItemDescriptor,
        }

        impl ItemBuilder {
    #[inline]
            pub fn new(namespace: &str, path: &str) -> Self {
                Self {
                    desc: ItemDescriptor {
                        id: Ident::new(namespace, path),
                        max_stack: 64,
                        flags: 0,
                        component_count: 0,
                        components: [Ident::empty(); 4],
                    },
                }
            }

    #[inline]
            pub fn max_stack(mut self, value: u32) -> Self {
                self.desc.max_stack = value;
                self
            }

    #[inline]
            pub fn component(mut self, component: Ident) -> Self {
                let idx = self.desc.component_count as usize;
                if let Some(slot) = self.desc.components.get_mut(idx) {
                    *slot = component;
                    self.desc.component_count += 1;
                } else {
                    self.desc.flags |= 1; // overflow marker, rejected by register
                }
                self
            }

            #[inline]
            pub fn register(self) -> Result<(), GraftStatus> {
                check_ident(&self.desc.id)?;
                if self.desc.component_count as usize > 4 || (self.desc.flags & 1) != 0 {
                    return Err(GraftStatus::InvalidArgument);
                }
                // Safety: descriptor is a valid fixed ABI value for the call.
                let status = unsafe { graft_abi::graft_register_item(&self.desc) };
                status_to_unit(status)
            }
        }
    }

    pub mod entity_type {
        use super::*;

        #[derive(Clone, Copy)]
        pub struct EntityTypeBuilder {
            desc: EntityTypeDescriptor,
        }

        impl EntityTypeBuilder {
    #[inline]
            pub fn new(namespace: &str, path: &str) -> Self {
                Self {
                    desc: EntityTypeDescriptor {
                        id: Ident::new(namespace, path),
                        category: 0,
                        flags: 0,
                        max_health: 20.0,
                        tracking_range: 64.0,
                    },
                }
            }

    #[inline]
            pub fn category(mut self, value: u32) -> Self {
                self.desc.category = value;
                self
            }

    #[inline]
            pub fn max_health(mut self, value: f32) -> Self {
                self.desc.max_health = value;
                self
            }

    #[inline]
            pub fn tracking_range(mut self, value: f32) -> Self {
                self.desc.tracking_range = value;
                self
            }

            #[inline]
            pub fn register(self) -> Result<(), GraftStatus> {
                check_ident(&self.desc.id)?;
                // Safety: descriptor is a valid fixed ABI value for the call.
                let status = unsafe { graft_abi::graft_register_entity_type(&self.desc) };
                status_to_unit(status)
            }
        }
    }

    pub mod biome {
        use super::*;

        #[derive(Clone, Copy)]
        pub struct BiomeBuilder {
            desc: BiomeDescriptor,
        }

        impl BiomeBuilder {
    #[inline]
            pub fn new(namespace: &str, path: &str) -> Self {
                Self {
                    desc: BiomeDescriptor {
                        id: Ident::new(namespace, path),
                        temperature: 0.5,
                        downfall: 0.5,
                        flags: 0,
                        reserved: 0,
                    },
                }
            }

    #[inline]
            pub fn temperature(mut self, value: f32) -> Self {
                self.desc.temperature = value;
                self
            }

    #[inline]
            pub fn downfall(mut self, value: f32) -> Self {
                self.desc.downfall = value;
                self
            }

            #[inline]
            pub fn register(self) -> Result<(), GraftStatus> {
                check_ident(&self.desc.id)?;
                // Safety: descriptor is a valid fixed ABI value for the call.
                let status = unsafe { graft_abi::graft_register_biome(&self.desc) };
                status_to_unit(status)
            }
        }
    }

    pub mod dimension {
        use super::*;

        #[derive(Clone, Copy)]
        pub struct DimensionBuilder {
            desc: DimensionDescriptor,
        }

        impl DimensionBuilder {
    #[inline]
            pub fn new(namespace: &str, path: &str) -> Self {
                Self {
                    desc: DimensionDescriptor {
                        id: Ident::new(namespace, path),
                        coordinate_scale: 1.0,
                        has_skylight: 1,
                        flags: 0,
                    },
                }
            }

    #[inline]
            pub fn coordinate_scale(mut self, value: f32) -> Self {
                self.desc.coordinate_scale = value;
                self
            }

    #[inline]
            pub fn skylight(mut self, value: bool) -> Self {
                self.desc.has_skylight = value as u32;
                self
            }

            #[inline]
            pub fn register(self) -> Result<(), GraftStatus> {
                check_ident(&self.desc.id)?;
                // Safety: descriptor is a valid fixed ABI value for the call.
                let status = unsafe { graft_abi::graft_register_dimension(&self.desc) };
                status_to_unit(status)
            }
        }
    }

    pub mod villager_profession {
        use super::*;

        #[derive(Clone, Copy)]
        pub struct VillagerProfessionBuilder {
            desc: VillagerProfessionDescriptor,
        }

        impl VillagerProfessionBuilder {
    #[inline]
            pub fn new(namespace: &str, path: &str) -> Self {
                Self {
                    desc: VillagerProfessionDescriptor {
                        id: Ident::new(namespace, path),
                        workstation: Ident::empty(),
                        flags: 0,
                        reserved: 0,
                    },
                }
            }

    #[inline]
            pub fn workstation(mut self, workstation: Ident) -> Self {
                self.desc.workstation = workstation;
                self
            }

            #[inline]
            pub fn register(self) -> Result<(), GraftStatus> {
                check_ident(&self.desc.id)?;
                if self.desc.workstation.namespace_len != 0 {
                    check_ident(&self.desc.workstation)?;
                }
                // Safety: descriptor is a valid fixed ABI value for the call.
                let status = unsafe { graft_abi::graft_register_villager_profession(&self.desc) };
                status_to_unit(status)
            }
        }
    }

    pub mod sound {
        use super::*;

        #[derive(Clone, Copy)]
        pub struct SoundBuilder {
            desc: SoundDescriptor,
        }

        impl SoundBuilder {
    #[inline]
            pub fn new(namespace: &str, path: &str) -> Self {
                Self {
                    desc: SoundDescriptor {
                        id: Ident::new(namespace, path),
                        default_pitch: 1.0,
                        default_volume: 1.0,
                        flags: 0,
                        reserved: 0,
                    },
                }
            }

    #[inline]
            pub fn pitch(mut self, value: f32) -> Self {
                self.desc.default_pitch = value;
                self
            }

    #[inline]
            pub fn volume(mut self, value: f32) -> Self {
                self.desc.default_volume = value;
                self
            }

            #[inline]
            pub fn register(self) -> Result<(), GraftStatus> {
                check_ident(&self.desc.id)?;
                // Safety: descriptor is a valid fixed ABI value for the call.
                let status = unsafe { graft_abi::graft_register_sound(&self.desc) };
                status_to_unit(status)
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// GUI / render / audio
// ---------------------------------------------------------------------------------------------

pub mod gui {
    use super::*;

    #[derive(Clone, Copy)]
    pub struct ScreenBuilder {
        desc: GuiScreenDescriptor,
    }

    impl ScreenBuilder {
    #[inline]
        pub fn new(namespace: &str, path: &str) -> Self {
            Self {
                desc: GuiScreenDescriptor {
                    id: Ident::new(namespace, path),
                    title: [0u8; SHORT_NAME_MAX],
                    title_len: 0,
                    flags: 0,
                },
            }
        }

    #[inline]
        pub fn title(mut self, title: &str) -> Self {
            let mut buf = [0u8; SHORT_NAME_MAX];
            let len = copy_str(&mut buf, title);
            self.desc.title = buf;
            self.desc.title_len = len;
            self
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.desc.id)?;
            if self.desc.title_len as usize > SHORT_NAME_MAX {
                return Err(GraftStatus::InvalidArgument);
            }
            // Safety: descriptor is a valid fixed ABI value for the call.
            let status = unsafe { graft_abi::graft_gui_register_screen(&self.desc) };
            status_to_unit(status)
        }
    }
}

pub mod render {
    use super::*;

    #[derive(Clone, Copy)]
    pub struct ShaderBuilder {
        desc: ShaderDescriptor,
    }

    impl ShaderBuilder {
    #[inline]
        pub fn new(namespace: &str, path: &str) -> Self {
            Self {
                desc: ShaderDescriptor {
                    id: Ident::new(namespace, path),
                    stage: 0,
                    flags: 0,
                    entry_point: [0u8; SHORT_NAME_MAX],
                    entry_point_len: 0,
                },
            }
        }

    #[inline]
        pub fn stage(mut self, stage: u32) -> Self {
            self.desc.stage = stage;
            self
        }

    #[inline]
        pub fn entry_point(mut self, name: &str) -> Self {
            let mut buf = [0u8; SHORT_NAME_MAX];
            let len = copy_str(&mut buf, name);
            self.desc.entry_point = buf;
            self.desc.entry_point_len = len;
            self
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.desc.id)?;
            // Safety: descriptor is a valid fixed ABI value for the call.
            let status = unsafe { graft_abi::graft_shader_register(&self.desc) };
            status_to_unit(status)
        }
    }
}

pub mod audio {
    use super::*;

    #[inline]
    pub fn play(id: Ident, volume: f32, pitch: f32) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        // Safety: id is valid for the call; host validates sound handle.
        let status = unsafe { graft_abi::graft_audio_play(&id, volume, pitch) };
        status_to_unit(status)
    }
}

// ---------------------------------------------------------------------------------------------
// internal helpers
// ---------------------------------------------------------------------------------------------

#[inline]
pub(crate) fn status_to_unit(status: GraftStatus) -> Result<(), GraftStatus> {
    if status.is_ok() {
        Ok(())
    } else {
        Err(status)
    }
}

/// Calls the ABI v2 dispatcher with a typed request and typed response.
#[inline]
pub(crate) fn host_call<T, R>(op: HostOp, request: &T, response: &mut R) -> Result<(), GraftStatus> {
    let call = HostCall::new(
        op,
        request as *const T as *const u8,
        core::mem::size_of::<T>() as u32,
        response as *mut R as *mut u8,
        core::mem::size_of::<R>() as u32,
    );
    // Safety: pointers reference live stack values for the duration of the host call.
    let status = unsafe { graft_abi::graft_host_call(&call) };
    status_to_unit(status)
}

/// Calls the ABI v2 dispatcher with a typed request and no response buffer.
#[inline]
pub(crate) fn host_call_void<T>(op: HostOp, request: &T) -> Result<(), GraftStatus> {
    let call = HostCall::new(
        op,
        request as *const T as *const u8,
        core::mem::size_of::<T>() as u32,
        core::ptr::null_mut(),
        0,
    );
    // Safety: request references a live stack value; response is null/zero-length.
    let status = unsafe { graft_abi::graft_host_call(&call) };
    status_to_unit(status)
}

/// Copies UTF-8 text into a fixed `RegistryEntry` text field.
#[inline]
pub(crate) fn fill_entry_text(dst: &mut [u8; ENTRY_TEXT_MAX], text: &str) -> u32 {
    copy_str(dst, text)
}

#[inline]
pub(crate) fn make_entry(kind: RegistryKind, id: Ident, key: Ident) -> RegistryEntry {
    RegistryEntry::new(kind, id, key)
}

#[inline]
pub(crate) fn register_entry(entry: &RegistryEntry) -> Result<(), GraftStatus> {
    host_call_void(HostOp::RegisterEntry, entry)
}

#[inline]
pub(crate) fn query_registry(
    kind: RegistryKind,
    id: Ident,
) -> Result<RegistryQueryResult, GraftStatus> {
    let req = RegistryQueryRequest {
        kind: kind.code(),
        flags: 0,
        id,
    };
    let mut out = RegistryQueryResult {
        present: 0,
        count: 0,
        value: 0,
    };
    host_call(HostOp::RegistryQuery, &req, &mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::EntityExt;
    use crate::player::PlayerExt;
    use crate::world::{BlockStateExt, WorldExt};
    use core::ffi::c_void;
    use core::sync::atomic::{AtomicU32, Ordering};

    static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[inline]
    fn init_host() -> std::sync::MutexGuard<'static, ()> {
        let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        graft_mock_host::reset();
        graft_mock_host::install();
        guard
    }

    #[test]
    #[inline]
    fn abi_and_ident_validation() {
        assert_eq!(API_ABI_VERSION, 2);
        let ok = Ident::new("demo", "ruby/block");
        assert_eq!(ok.validate(), Ok(()));
        assert_eq!(ok.namespace_bytes(), b"demo");
        assert_eq!(ok.path_bytes(), b"ruby/block");
        let bad_ns = Ident::new("Demo!", "block");
        assert_eq!(bad_ns.validate(), Err(GraftStatus::InvalidArgument));
        let mut long_path = Ident::new("demo", "a");
        long_path.path_len = (IDENT_PATH_MAX + 1) as u32;
        assert_eq!(long_path.validate(), Err(GraftStatus::InvalidArgument));
    }

    #[test]
    #[inline]
    fn player_entity_world_queries_and_mutations() {
        let _guard = init_host();
        let player = player::current().expect("current player");
        let info = player.info().expect("player info");
        assert_eq!(info.handle, player);
        assert_eq!(&info.name[..info.name_len as usize], b"Steve");
        assert_eq!(info.health, 20.0);
        assert_eq!(info.game_mode, 1);

        player.set_health(18.5).expect("set health");
        player
            .set_game_mode(player::GameMode::Adventure)
            .expect("set mode");
        let entity = EntityRef {
            id: 7,
            generation: 1,
            reserved: 0,
        };
        let ei = entity.info().expect("entity info");
        assert_eq!(ei.handle, entity);
        assert_eq!(ei.entity_type, Ident::new("minecraft", "zombie"));

        let world = world::current().expect("current world");
        let wi = world.info().expect("world info");
        assert_eq!(wi.handle, world);
        assert_eq!(wi.dimension, Ident::new("minecraft", "overworld"));
        assert_eq!(wi.day_time, 1000);
    }

    #[test]
    #[inline]
    fn fish_simulation_entity_and_border_api() {
        let _guard = init_host();
        let world = world::current().expect("current world");
        graft_mock_host::set_world_border(0.0, 0.0, 100.0);
        let water = Ident::new("minecraft", "water");
        block_getter::set_block(world, 5, 64, 5, water).expect("place water");
        let state = world.getBlockState(5, 64, 5).expect("block state");
        assert!(state.isWater());
        assert!(state.isLiquid());
        assert!(!state.isSolid());
        // Default mock terrain is solid stone.
        assert!(world.getBlockState(0, 64, 0).expect("stone").isSolid());

        let fish = world
            .spawnEntity(Ident::new("minecraft", "tropical_fish"), 5.5, 64.0, 5.5)
            .expect("spawn tropical fish");
        assert_eq!(
            fish.getType().expect("fish type"),
            Ident::new("minecraft", "tropical_fish")
        );
        assert!(fish.isAlive());
        assert!(fish.isInWater());
        assert!(!fish.isOnGround());
        assert_eq!(fish.getPosition().expect("position"), [5.5, 64.0, 5.5]);

        fish.setDeltaMovement([0.2, 0.0, -0.1]).expect("set velocity");
        assert_eq!(
            fish.getDeltaMovement().expect("velocity"),
            [0.2, 0.0, -0.1]
        );
        fish.addDeltaMovement([0.0, 0.4, 0.1]).expect("flop jump");
        assert_eq!(
            fish.getDeltaMovement().expect("velocity"),
            [0.2, 0.4, 0.0]
        );
        fish.setRotation(90.0, -15.0).expect("turn");
        assert_eq!(fish.getRotation().expect("rotation"), [90.0, -15.0]);
        fish.moveTo([49.5, 64.0, 0.0]).expect("move");
        assert_eq!(fish.getPosition().expect("position"), [49.5, 64.0, 0.0]);

        let border = world.getWorldBorder().expect("world border");
        assert_eq!(border.getBounds(), [-50.0, -50.0, 50.0, 50.0]);
        assert_eq!(border.size, 100.0);
        assert!(border.contains(0.0, 0.0));
        assert!(!border.contains(50.5, 0.0));
        assert_eq!(border.distanceTo(0.0, 0.0), 50.0);
        assert_eq!(border.distanceTo(49.5, 0.0), 0.5);
        assert_eq!(border.clamp(100.0, -100.0, 1.0), [49.0, -49.0]);

        assert_eq!(fish.getHalfWidth().expect("half width"), 0.25);
        assert_eq!(fish.getHealth().expect("health"), 20.0);
        fish.damage(5.0, Ident::new("minecraft", "generic"))
            .expect("damage");
        assert_eq!(fish.getHealth().expect("health"), 15.0);
        fish.damage(100.0, Ident::new("minecraft", "generic"))
            .expect("kill");
        assert!(!fish.isAlive());
        assert_eq!(fish.getHealth().expect("health"), 0.0);

        let second = world
            .spawnEntity(Ident::new("minecraft", "tropical_fish"), 0.0, 64.0, 0.0)
            .expect("spawn second fish");
        assert!(second.isAlive());
        second.discard().expect("discard");
        assert!(!second.isAlive());
        assert_eq!(second.motion().err(), Some(GraftStatus::NotFound));
    }

    #[test]
    #[inline]
    fn fish_tags_queries_and_blob_memory() {
        let _guard = init_host();
        let world = world::current().expect("current world");
        let fish_type = Ident::new("minecraft", "tropical_fish");
        let fish = world
            .spawnEntity(fish_type, 5.0, 64.0, 5.0)
            .expect("spawn fish");
        let far_fish = world
            .spawnEntity(fish_type, 80.0, 64.0, 80.0)
            .expect("spawn far fish");

        fish.addTag("graft:gen:7").expect("add generation tag");
        fish.addTag("graft:gen:7").expect("tags are idempotent");
        assert!(fish.hasTag("graft:gen:7").expect("has tag"));
        assert!(!fish.hasTag("graft:gen:8").expect("missing tag"));

        let mut found = [EntityRef::empty(); 8];
        let page = world
            .queryEntities()
            .ofType(fish_type)
            .withTag("graft:gen:7")
            .within([0.0, 0.0, 0.0], [16.0, 80.0, 16.0])
            .collect(&mut found)
            .expect("query");
        assert_eq!(page.count, 1);
        assert!(!page.truncated);
        assert_eq!(found[0], fish);

        let all = world
            .queryEntities()
            .ofType(fish_type)
            .collect(&mut found)
            .expect("all fish");
        assert_eq!(all.count, 2);

        let empty: &mut [EntityRef] = &mut [];
        assert_eq!(
            world
                .queryEntities()
                .withTag("graft:gen:7")
                .collect(empty)
                .err(),
            Some(GraftStatus::BufferTooSmall)
        );

        fish.removeTag("graft:gen:7").expect("remove tag");
        assert!(!fish.hasTag("graft:gen:7").expect("removed"));
        far_fish.discard().expect("discard far fish");

        let memory = Ident::new("graft", "fish_memory");
        data_attachment::AttachmentBuilder::new("graft", "fish_memory")
            .target(data_attachment::AttachmentTarget::Entity)
            .register()
            .expect("register blob attachment");
        let genes = [7u8, 3, 9, 1, 4];
        data_attachment::setEntityBlob(fish, memory, &genes).expect("save genes");
        let mut decoded = [0u8; 16];
        let len = data_attachment::getEntityBlob(fish, memory, &mut decoded)
            .expect("load genes")
            .expect("blob present");
        assert_eq!(len, genes.len());
        assert_eq!(&decoded[..len], &genes);

        let packed_map = [0b1010_0101u8, 0b1100_0011];
        data_attachment::setWorldBlob(world, memory, &packed_map).expect("save map");
        let mut map_buf = [0u8; 16];
        let map_len = data_attachment::getWorldBlob(world, memory, &mut map_buf)
            .expect("load map")
            .expect("map present");
        assert_eq!(map_len, packed_map.len());
        assert_eq!(&map_buf[..map_len], &packed_map);
    }

    static EVENT_CALLS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn on_chat(payload: *const EventPayload, _user_data: *mut c_void) {
        if payload.is_null() {
            return;
        }
        let p = unsafe { &*payload };
        if p.kind == EventKind::ChatMessage && !p.text_bytes().is_empty() {
            EVENT_CALLS.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    #[inline]
    fn events_subscribe_fire_and_unsubscribe() {
        let _guard = init_host();
        EVENT_CALLS.store(0, Ordering::Relaxed);
        let sub = event::on_chat_message(0, on_chat, core::ptr::null_mut()).expect("subscribe");
        assert_eq!(graft_mock_host::subscriber_count(), 1);
        assert!(graft_mock_host::fire_chat(b"<Steve> hi"));
        assert_eq!(EVENT_CALLS.load(Ordering::Relaxed), 1);
        event::unsubscribe(sub).expect("unsubscribe");
        assert_eq!(graft_mock_host::subscriber_count(), 0);
        assert!(!graft_mock_host::fire_chat(b"<Steve> ignored"));
        assert_eq!(EVENT_CALLS.load(Ordering::Relaxed), 1);
    }

    #[test]
    #[inline]
    fn input_chat_debug_settings() {
        let _guard = init_host();
        let key = input::KeyBinding::new("demo", "open_panel", "key.demo.open", "category.demo", 75)
            .register()
            .expect("register key");
        assert!(!input::is_pressed(key));
        graft_mock_host::set_key_pressed(true);
        assert!(input::is_pressed(key));

        chat::send("hello", chat::ChatChannel::Chat).expect("chat send");
        assert_eq!(graft_mock_host::last_chat_len(), 5);
        chat::send_str("hi").expect("chat str");
        debug::overlay_line("[demo] F3 line").expect("debug line");
        assert_eq!(graft_mock_host::last_debug_len(), 14);

        let key_id = Ident::new("options", "renderDistance");
        assert_eq!(settings::get_bool(key_id), Ok(false));
        settings::set_bool(key_id, true).expect("set setting");
        assert_eq!(settings::get_bool(key_id), Ok(true));
        assert_eq!(
            settings::set_bool(Ident::new("options", "not_whitelisted"), true),
            Err(GraftStatus::NotAllowed)
        );
    }

    #[test]
    #[inline]
    fn registry_builders_validate_and_register() {
        let _guard = init_host();
        let before = graft_mock_host::registration_count();
        registry::block::BlockBuilder::new("demo", "ruby_block")
            .hardness(3.0)
            .resistance(6.0)
            .luminance(12)
            .display_name("Ruby Block")
            .register()
            .expect("block register");
        registry::item::ItemBuilder::new("demo", "ruby_item")
            .max_stack(16)
            .component(Ident::new("demo", "shine"))
            .register()
            .expect("item register");
        registry::entity_type::EntityTypeBuilder::new("demo", "ruby_golem")
            .max_health(40.0)
            .tracking_range(96.0)
            .register()
            .expect("entity register");
        registry::biome::BiomeBuilder::new("demo", "ruby_biome")
            .temperature(0.2)
            .downfall(0.1)
            .register()
            .expect("biome register");
        registry::dimension::DimensionBuilder::new("demo", "ruby_dim")
            .coordinate_scale(2.0)
            .skylight(true)
            .register()
            .expect("dimension register");
        registry::villager_profession::VillagerProfessionBuilder::new("demo", "jeweler")
            .workstation(Ident::new("demo", "ruby_block"))
            .register()
            .expect("profession register");
        registry::sound::SoundBuilder::new("demo", "ruby_chime")
            .pitch(1.2)
            .volume(0.8)
            .register()
            .expect("sound register");
        assert_eq!(graft_mock_host::registration_count(), before + 7);

        // Overlong / malformed identifiers are rejected before reaching the host.
        assert_eq!(
            registry::block::BlockBuilder::new("Bad!", "block")
                .register(),
            Err(GraftStatus::InvalidArgument)
        );
        let mut slow = registry::item::ItemBuilder::new("demo", "too_many_components");
        for i in 0..5u8 {
            slow = slow.component(Ident::new("demo", match i {
                0 => "a",
                1 => "b",
                2 => "c",
                3 => "d",
                _ => "e",
            }));
        }
        assert_eq!(slow.register(), Err(GraftStatus::InvalidArgument));
    }

    #[test]
    #[inline]
    fn gui_shader_audio_surface() {
        let _guard = init_host();
        gui::ScreenBuilder::new("demo", "config_screen")
            .title("Graft Settings")
            .register()
            .expect("gui register");
        let shader =
            render::ShaderBuilder::new("demo", "tint_shader").entry_point("main");
        assert_eq!(shader.register(), Err(GraftStatus::Unsupported));
        audio::play(Ident::new("minecraft", "block.note_block.pling"), 1.0, 1.0)
            .expect("audio play");
        assert_eq!(audio::play(Ident::new("Bad!", "x"), 1.0, 1.0), Err(GraftStatus::InvalidArgument));
    }
    unsafe extern "C" fn noop_callback(_payload: *const EventPayload, _user_data: *mut c_void) {}

    #[test]
    #[inline]
    fn fabric_26_3_module_coverage_and_api_base() {
        let _guard = init_host();
        assert_eq!(api_base::FABRIC_API_VERSION, "0.170.0");
        assert!(api_base::FABRIC_MODULES.len() >= 48);
        for m in [
            "fabric-api-base",
            "fabric-networking-api-v1",
            "fabric-rendering-v1",
            "fabric-transfer-api-v1",
            "fabric-data-attachment-api-v1",
            "fabric-resource-conditions-api-v1",
            "fabric-api-lookup-api-v1",
        ] {
            assert!(api_base::module_present(m), "missing module {m}");
        }
        assert!(!api_base::module_present("fabric-does-not-exist"));

        let id = Ident::new("demo", "custom_content");
        api_base::register_custom_content(id, 3).expect("custom content");
        assert_eq!(api_base::custom_content_present(id), Ok(true));
        assert_eq!(api_base::register_custom_content(id, 3), Err(GraftStatus::AlreadyExists));
    }

    #[test]
    #[inline]
    fn networking_payload_registry_send_and_receivers() {
        let _guard = init_host();
        let player = player::current().expect("player");
        let channel = Ident::new("demo", "hud_sync");
        networking::register_channel("demo", "hud_sync", networking::DIRECTION_BOTH, 1)
            .expect("channel register");
        assert_eq!(networking::channel_registered(channel), Ok(true));
        assert_eq!(
            networking::channel_registered(Ident::new("demo", "absent")),
            Ok(false)
        );
        networking::send_to_client(player, channel, b"sync").expect("send client");
        networking::send_to_server(channel, &[1, 2, 3]).expect("send server");
        assert_eq!(
            networking::send_to_client(player, channel, &[0u8; NETWORK_PAYLOAD_MAX + 1]),
            Err(GraftStatus::BufferTooSmall)
        );
        assert_eq!(
            networking::send_to_client(player, Ident::new("demo", "absent"), b"x"),
            Err(GraftStatus::NotFound)
        );
        networking::register_channel(
            "demo",
            "play_channel",
            networking::DIRECTION_CLIENT_TO_SERVER,
            2,
        )
        .expect("play channel");
        let play = networking::serverbound_play();
        play.register_serverbound("demo", "payload_two", 2)
            .expect("payload registry");
        networking::register_global_receiver_server(
            Ident::new("demo", "play_channel"),
            noop_callback,
            core::ptr::null_mut(),
        )
        .expect("global receiver");
        assert_eq!(graft_mock_host::subscriber_count(), 1);
    }

    #[test]
    #[inline]
    fn commands_tags_rules_permissions_and_menus() {
        let _guard = init_host();
        let player = player::current().expect("player");
        command::CommandBuilder::new("demo", "heal")
            .permission_level(2)
            .arg_count(2)
            .register()
            .expect("command register");
        command::dispatch(player, Ident::new("demo", "heal"), &[1, 2]).expect("dispatch");
        assert_eq!(
            command::dispatch(player, Ident::new("demo", "heal"), &[1, 2, 3, 4, 5]),
            Err(GraftStatus::InvalidArgument)
        );
        assert_eq!(
            command::dispatch(player, Ident::new("demo", "unknown"), &[]),
            Err(GraftStatus::NotFound)
        );

        let gems = tag::item("demo", "gems");
        let ruby = Ident::new("demo", "ruby");
        gems.register_entry(ruby).expect("tag register");
        assert_eq!(gems.contains(ruby), Ok(true));
        assert_eq!(gems.contains(Ident::new("demo", "dirt")), Ok(false));
        assert_eq!(gems.register_entry(ruby), Err(GraftStatus::AlreadyExists));

        game_rule::register_bool(Ident::new("demo", "do_ruby_rain"), false).expect("bool rule");
        game_rule::register_int(Ident::new("demo", "ruby_cap"), 64).expect("int rule");
        assert_eq!(game_rule::get_bool(Ident::new("demo", "do_ruby_rain")), Ok(false));
        game_rule::set_bool(Ident::new("demo", "do_ruby_rain"), true).expect("set bool");
        assert_eq!(game_rule::get_bool(Ident::new("demo", "do_ruby_rain")), Ok(true));
        game_rule::set(Ident::new("demo", "ruby_cap"), 128).expect("set int");
        assert_eq!(game_rule::get(Ident::new("demo", "ruby_cap")), Ok(128));

        let node = Ident::new("demo", "command.heal");
        permission::register_node(node, true).expect("permission node");
        assert_eq!(permission::check(player, node), Ok(true));
        assert_eq!(
            permission::check(player, Ident::new("demo", "not_registered")),
            Ok(false)
        );

        menu::MenuBuilder::new("demo", "ruby_chest")
            .title("Ruby Chest")
            .slots(27)
            .register()
            .expect("menu register");
        menu::open(player, Ident::new("demo", "ruby_chest"), 0).expect("menu open");
        screen::register("demo", "ruby_screen", "Ruby Screen").expect("screen register");
        screen::open(Ident::new("demo", "ruby_screen"), 0).expect("screen open");
        assert_eq!(
            screen::open(Ident::new("demo", "absent_screen"), 0),
            Err(GraftStatus::NotFound)
        );
    }

    #[test]
    #[inline]
    fn attachments_protocols_advancements_recipes_and_particles() {
        let _guard = init_host();
        let player = player::current().expect("player");
        let world = world::current().expect("world");
        data_attachment::AttachmentBuilder::new("demo", "ruby_charge")
            .target(data_attachment::AttachmentTarget::Global)
            .default_value(7)
            .sync_flags(1)
            .register()
            .expect("attachment register");
        let charge = Ident::new("demo", "ruby_charge");
        assert_eq!(data_attachment::get_global(charge), Ok(None));
        data_attachment::set_global(charge, 42).expect("set global");
        assert_eq!(data_attachment::get_global(charge), Ok(Some(42)));
        data_attachment::set_world(world, charge, 9).expect("set world");
        assert_eq!(data_attachment::get_world(world, charge), Ok(Some(9)));
        assert_eq!(
            data_attachment::set_global(Ident::new("demo", "missing"), 1),
            Err(GraftStatus::NotFound)
        );

        mod_protocol::ProtocolBuilder::new("demo", "ruby_wire", 3)
            .required(true)
            .register()
            .expect("protocol register");
        assert_eq!(
            mod_protocol::query(Ident::new("demo", "ruby_wire")),
            Ok(Some(3))
        );
        registry_sync::register_entry(
            Ident::new("demo", "ruby_registry"),
            Ident::new("demo", "ruby_entry"),
            1,
        )
        .expect("registry sync");
        assert_eq!(
            registry_sync::entry_present(Ident::new("demo", "ruby_entry")),
            Ok(true)
        );

        advancement::AdvancementBuilder::new("demo", "ruby_root")
            .title("Ruby Root")
            .frame(0)
            .register()
            .expect("advancement register");
        advancement::award(player, Ident::new("demo", "ruby_root")).expect("award");
        assert_eq!(
            advancement::award(player, Ident::new("demo", "missing_adv")),
            Err(GraftStatus::NotFound)
        );

        loot::LootTableModifier::new("demo", "extra_ruby", Ident::new("minecraft", "chests/simple_dungeon"))
            .priority(10)
            .register()
            .expect("loot modifier");
        recipe::RecipeBuilder::new("demo", "ruby_sword")
            .category("equipment")
            .output(Ident::new("demo", "ruby"), 1)
            .input_count(2)
            .register()
            .expect("recipe register");
        particles::register(Ident::new("demo", "ruby_sparkle"), 0).expect("particle register");
        particles::spawn(
            Ident::new("demo", "ruby_sparkle"),
            1.0,
            64.0,
            1.0,
            8,
            0.1,
            0.2,
            0.1,
            0.05,
        )
        .expect("particle spawn");
        creative_tab::CreativeTabBuilder::new("demo", "ruby_tab")
            .title("Ruby Tab")
            .icon(Ident::new("demo", "ruby"))
            .register()
            .expect("creative tab");
        creative_tab::add_item(
            Ident::new("demo", "ruby_tab"),
            Ident::new("demo", "ruby"),
            0,
        )
        .expect("creative tab item");
        item::register_component("demo", "shine", 1, true).expect("component register");
        item::register_tooltip_provider(Ident::new("demo", "ruby"), 5, 0)
            .expect("tooltip provider");
    }

    #[test]
    #[inline]
    fn block_getter_entity_ops_and_lookup() {
        let _guard = init_host();
        let world = world::current().expect("world");
        assert_eq!(
            block_getter::get_block(world, 0, 64, 0),
            Ok(Ident::new("minecraft", "stone"))
        );
        block_getter::set_block(world, 0, 64, 0, Ident::new("demo", "ruby_block"))
            .expect("set block");
        let entity = EntityRef {
            id: 7,
            generation: 1,
            reserved: 0,
        };
        entity_events::damage(entity, 2.5, Ident::new("minecraft", "generic")).expect("damage");
        assert_eq!(
            entity_events::damage(entity, -1.0, Ident::new("minecraft", "generic")),
            Err(GraftStatus::InvalidArgument)
        );
        entity_events::teleport(entity, 10.0, 70.0, 5.0).expect("teleport");
        let lookup = lookup::block_lookup(Ident::new("demo", "ruby_handler"));
        assert_eq!(
            lookup.get(1, 1, 0, Ident::new("demo", "ruby_handler")),
            Ok(None)
        );
    }

    #[test]
    #[inline]
    fn remaining_module_surfaces_register_through_host_call() {
        let _guard = init_host();
        crash_report::add_info(Ident::new("demo", "ruby_report"), "Ruby mod state").expect("crash info");
        debug_api::register_entry(Ident::new("demo", "ruby_debug"), "Ruby debug").expect("debug entry");
        resource_loader::register_listener(Ident::new("demo", "ruby_reload"), 0).expect("reload listener");
        resource_loader::reload(Ident::new("demo", "ruby_reload")).expect("reload");
        resource_condition::ConditionBuilder::new("demo", "ruby_loaded", 1)
            .owner(Ident::new("demo", "self"))
            .register()
            .expect("resource condition");
        biome::BiomeModificationBuilder::new("demo", "ruby_biome_mod", 0)
            .select_biome(Ident::new("minecraft", "plains"))
            .operation(1, 0)
            .register()
            .expect("biome modification");
        dimensions::register_effect(
            "demo",
            "ruby_effect",
            Ident::new("minecraft", "overworld"),
            0,
        )
        .expect("dimension effect");
        object_builder::BlockEntityBuilder::new("demo", "ruby_entity")
            .for_block(Ident::new("demo", "ruby_block"))
            .register()
            .expect("block entity");
        object_builder::AttributeBuilder::new("demo", "ruby_power", 1.0)
            .register()
            .expect("attribute");
        content_registries::register_flammable(Ident::new("demo", "ruby_block"), 5, 10)
            .expect("flammable");
        content_registries::register_compostable(Ident::new("demo", "ruby"), 50)
            .expect("compostable");
        content_registries::register_fuel(Ident::new("demo", "ruby"), 1600).expect("fuel");
        content_registries::register_villager_interaction(
            Ident::new("demo", "ruby_trade"),
            Ident::new("demo", "ruby"),
            1,
        )
        .expect("villager interaction");
        content_registries::register_oxidizable(
            Ident::new("demo", "ruby_block"),
            Ident::new("demo", "ruby_oxidized"),
            1,
        )
        .expect("oxidizable");
        rendering::hud::HudElementBuilder::new("demo", "ruby_hud")
            .order(10)
            .anchor(1)
            .register()
            .expect("hud element");
        rendering::entity::register_renderer(Ident::new("demo", "ruby_golem"), 0)
            .expect("entity renderer");
        rendering::block_entity::register_renderer(Ident::new("demo", "ruby_entity"), 0)
            .expect("block entity renderer");
        rendering::color::register_block_color(Ident::new("demo", "ruby_block"), 0xFFFF0000)
            .expect("block color");
        rendering::sprite::register_source(Ident::new("demo", "ruby_sprite"), 0).expect("sprite");
        renderer::register_block_renderer(Ident::new("demo", "ruby_block"), 0).expect("renderer");
        renderer::register_item_renderer(Ident::new("demo", "ruby"), 0).expect("item renderer");
        rendering_fluids::register_handler(Ident::new("demo", "ruby_fluid"), 0xFFAA0000, 0)
            .expect("fluid handler");
        model_loading::register_modifier(Ident::new("demo", "ruby_model"), 10, 0)
            .expect("model modifier");
        model_loading::register_layer(Ident::new("demo", "ruby_layer"), 0).expect("model layer");
        sound::register("demo", "ruby_chime", 1.0, 1.0).expect("sound register");
        sound::play(Ident::new("demo", "ruby_chime"), 1.0, 1.0).expect("sound play");
        shader::register("demo", "ruby_shader", 1, "main").expect("shader register");
        data_generation::register_provider("demo", "ruby_datagen", 1, 0).expect("datagen");
        gametest::register(Ident::new("demo", "ruby_test"), 0).expect("gametest");
        client_gametest::register(Ident::new("demo", "ruby_client_test"), 0).expect("client gametest");
        let _ = tag::block("demo", "ruby_tag");
        let _ = convention_tags::ores();
        assert!(graft_mock_host::registry_count() >= 25);
    }

    #[test]
    #[inline]
    fn transfer_and_serialization_are_local_no_std_surfaces() {
        use crate::serialization::Value;
        use crate::transfer::{FluidVariant, ItemVariant, SingleFluidStorage, SingleItemStorage, Storage};
        let item = Ident::new("demo", "ruby");
        let mut storage = SingleItemStorage::empty();
        assert_eq!(storage.amount(), 0);
        let moved = storage.insert(10, ItemVariant::new(item, 16));
        assert_eq!(moved, 10);
        assert_eq!(storage.get(), Some(ItemVariant::new(item, 10)));
        let (variant, taken) = storage.extract(4);
        assert_eq!(variant.count, 10);
        assert_eq!(taken, 4);
        assert_eq!(storage.amount(), 6);

        let fluid = Ident::new("demo", "ruby_liquid");
        let mut tank = SingleFluidStorage::empty();
        assert_eq!(tank.insert(500, FluidVariant::new(fluid, 1000)), 500);
        assert_eq!(tank.amount(), 500);
        let (_, out) = tank.extract(200);
        assert_eq!(out, 200);

        let v = Value::string("ruby").expect("value");
        assert_eq!(v.string_bytes(), b"ruby");
        assert_eq!(Value::int(-7).int_value, -7);
        let mut buf = [0u8; 8];
        assert_eq!(serialization::write_i64_le(&mut buf, 0x0102_0304_0506_0708), Ok(8));
        assert_eq!(serialization::read_i64_le(&buf), Ok(0x0102_0304_0506_0708));
        let mut fbuf = [0u8; 4];
        assert_eq!(serialization::write_f32_le(&mut fbuf, 1.5), Ok(4));
        assert_eq!(serialization::read_f32_le(&fbuf), Ok(1.5));
    }

}
