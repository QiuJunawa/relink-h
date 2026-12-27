//! Fabric API 26.3 core/module facades: API base, lifecycle, events, networking, commands,
//! tags, game rules, permissions, attachments, protocols, resource loading and serialization.
//!
//! Every runtime operation goes through the single `graft_host_call` dispatcher (ABI v2);
//! registration-time descriptors use `HostOp::RegisterEntry`.

#![allow(clippy::too_many_arguments)]

/// Core `fabric-api-base` concepts.
pub mod api_base {
    use crate::*;

    /// Fabric API version this facade is aligned to (Minecraft 26.3 branch).
    pub const FABRIC_API_VERSION: &str = "0.170.0";

    /// All Fabric API modules present in 0.170.0 for Minecraft 26.3 (plus deprecated v0 alias).
    pub const FABRIC_MODULES: &[&str] = &[
        "fabric-advancement-api-v1",
        "fabric-api-base",
        "fabric-api-bom",
        "fabric-api-catalog",
        "fabric-api-lookup-api-v1",
        "fabric-biome-api-v1",
        "fabric-block-api-v1",
        "fabric-block-getter-api-v2",
        "fabric-client-gametest-api-v1",
        "fabric-command-api-v2",
        "fabric-content-registries-v0",
        "fabric-convention-tags-v2",
        "fabric-crash-report-info-v1",
        "fabric-creative-tab-api-v1",
        "fabric-data-attachment-api-v1",
        "fabric-data-generation-api-v1",
        "fabric-debug-api-v1",
        "fabric-dimensions-v1",
        "fabric-entity-events-v1",
        "fabric-events-interaction-v0",
        "fabric-game-rule-api-v1",
        "fabric-gametest-api-v1",
        "fabric-item-api-v1",
        "fabric-key-mapping-api-v1",
        "fabric-lifecycle-events-v1",
        "fabric-loot-api-v3",
        "fabric-menu-api-v1",
        "fabric-message-api-v1",
        "fabric-model-loading-api-v1",
        "fabric-mod-protocol-api-v1",
        "fabric-networking-api-v1",
        "fabric-object-builder-api-v1",
        "fabric-particles-v1",
        "fabric-permission-api-v1",
        "fabric-recipe-api-v1",
        "fabric-registry-sync-v0",
        "fabric-renderer-api-v1",
        "fabric-renderer-indigo",
        "fabric-rendering-fluids-v1",
        "fabric-rendering-v1",
        "fabric-resource-conditions-api-v1",
        "fabric-resource-loader-v1",
        "fabric-resource-loader-v0",
        "fabric-screen-api-v1",
        "fabric-serialization-api-v1",
        "fabric-sound-api-v1",
        "fabric-tag-api-v1",
        "fabric-transfer-api-v1",
        "fabric-transitive-access-wideners-v1",
    ];

    /// True when the named Fabric module has a Graft facade.
    #[inline]
    pub fn module_present(name: &str) -> bool {
        let needle = name.as_bytes();
        let mut i = 0usize;
        while i < FABRIC_MODULES.len() {
            let candidate = FABRIC_MODULES[i].as_bytes();
            if candidate.len() == needle.len() {
                let mut j = 0usize;
                let mut same = true;
                while j < needle.len() {
                    if candidate[j] != needle[j] {
                        same = false;
                        break;
                    }
                    j += 1;
                }
                if same {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    /// Event handler result for cancellable events.
    #[repr(i32)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum EventResult {
        Pass = 0,
        Cancel = 1,
    }

    /// Registers arbitrary custom content metadata in the host registry cache.
    #[inline]
    pub fn register_custom_content(id: Ident, flags: u32) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        let mut entry = make_entry(RegistryKind::RegistryCustomContent, id, Ident::empty());
        entry.flags = flags;
        crate::register_entry(&entry)
    }

    /// Returns whether a custom content metadata id is present.
    #[inline]
    pub fn custom_content_present(id: Ident) -> Result<bool, GraftStatus> {
        query_registry(RegistryKind::RegistryCustomContent, id).map(|r| r.present != 0)
    }
}

/// `fabric-lifecycle-events-v1`: client/server/world/player lifecycle and tick events.
pub mod lifecycle {
    use crate::*;

    macro_rules! event_alias {
        ($name:ident, $kind:ident) => {
            #[inline]
            pub fn $name(
                priority: i32,
                callback: EventCallback,
                user_data: *mut core::ffi::c_void,
            ) -> Result<SubscriptionId, GraftStatus> {
                crate::event::subscribe(EventKind::$kind, priority, callback, user_data)
            }
        };
    }

    event_alias!(on_client_started, ClientStarted);
    event_alias!(on_client_stopping, ClientStopping);
    event_alias!(on_client_world_load, ClientWorldLoad);
    event_alias!(on_client_world_unload, ClientWorldUnload);
    event_alias!(on_client_tick_start, ClientTickStart);
    event_alias!(on_client_tick_end, ClientTickEnd);
    event_alias!(on_server_starting, ServerStarting);
    event_alias!(on_server_started, ServerStarted);
    event_alias!(on_server_stopping, ServerStopping);
    event_alias!(on_server_stopped, ServerStopped);
    event_alias!(on_server_world_load, ServerWorldLoad);
    event_alias!(on_server_world_unload, ServerWorldUnload);
    event_alias!(on_server_tick_start, ServerTickStart);
    event_alias!(on_server_tick_end, ServerTickEnd);
    event_alias!(on_server_level_tick_start, WorldTickStart);
    event_alias!(on_server_level_tick_end, WorldTick);
    event_alias!(on_player_join, PlayerJoin);
    event_alias!(on_player_leave, PlayerLeave);
    event_alias!(on_tags_loaded, TagsLoaded);
    event_alias!(on_data_reload, DataReload);
    event_alias!(on_resource_reload, ResourceReload);
}

/// `fabric-entity-events-v1`: player/entity lifecycle and mutation events.
pub mod entity_events {
    use crate::*;

    macro_rules! event_alias {
        ($name:ident, $kind:ident) => {
            #[inline]
            pub fn $name(
                priority: i32,
                callback: EventCallback,
                user_data: *mut core::ffi::c_void,
            ) -> Result<SubscriptionId, GraftStatus> {
                crate::event::subscribe(EventKind::$kind, priority, callback, user_data)
            }
        };
    }

    event_alias!(on_player_join, PlayerJoin);
    event_alias!(on_player_leave, PlayerLeave);
    event_alias!(on_player_respawn, PlayerRespawn);
    event_alias!(on_player_copy, PlayerCopy);
    event_alias!(on_player_death, PlayerDeath);
    event_alias!(on_entity_load, EntityLoad);
    event_alias!(on_entity_unload, EntityUnload);
    event_alias!(on_entity_damage, EntityDamage);
    event_alias!(on_entity_death, EntityDeath);
    event_alias!(on_entity_teleport, EntityTeleport);
    event_alias!(on_entity_use, EntityUse);

    /// Deals damage to an entity. `source` is a damage-type id such as `minecraft:generic`.
    #[inline]
    pub fn damage(entity: EntityRef, amount: f32, source: Ident) -> Result<(), GraftStatus> {
        check_ident(&source)?;
        let req = EntityDamageRequest {
            entity,
            amount,
            flags: 0,
            source,
        };
        host_call_void(HostOp::EntityDamage, &req)
    }

    /// Teleports an entity to absolute coordinates.
    #[inline]
    pub fn teleport(entity: EntityRef, x: f64, y: f64, z: f64) -> Result<(), GraftStatus> {
        let req = EntityTeleportRequest { entity, x, y, z };
        host_call_void(HostOp::EntityTeleport, &req)
    }
}

/// `fabric-events-interaction-v0`: block/item/entity interaction events and helpers.
pub mod interaction {
    use crate::*;

    macro_rules! event_alias {
        ($name:ident, $kind:ident) => {
            #[inline]
            pub fn $name(
                priority: i32,
                callback: EventCallback,
                user_data: *mut core::ffi::c_void,
            ) -> Result<SubscriptionId, GraftStatus> {
                crate::event::subscribe(EventKind::$kind, priority, callback, user_data)
            }
        };
    }

    event_alias!(on_use_block, UseBlock);
    event_alias!(on_use_item, UseItem);
    event_alias!(on_use_entity, UseEntity);
    event_alias!(on_attack_block, AttackBlock);
    event_alias!(on_attack_entity, AttackEntity);
    event_alias!(on_break_block, BreakBlock);
    event_alias!(on_entity_interact, EntityUse);

    /// Breaks/replaces a block in the current world (host validates permissions and position).
    #[inline]
    pub fn break_block(world: WorldRef, x: i32, y: i32, z: i32) -> Result<(), GraftStatus> {
        let req = BlockSetRequest {
            world,
            x,
            y,
            z,
            reserved: 0,
            block: Ident::new("minecraft", "air"),
        };
        host_call_void(HostOp::SetBlock, &req)
    }
}

/// `fabric-message-api-v1`: chat/action-bar/system messages and message events.
pub mod message {
    use crate::*;

    /// Sends a chat message to the local player's chat channel.
    #[inline]
    pub fn send(text: &str) -> Result<(), GraftStatus> {
        crate::chat::send(text, crate::chat::ChatChannel::Chat)
    }

    #[inline]
    pub fn send_action_bar(text: &str) -> Result<(), GraftStatus> {
        crate::chat::send(text, crate::chat::ChatChannel::ActionBar)
    }

    #[inline]
    pub fn send_system(text: &str) -> Result<(), GraftStatus> {
        crate::chat::send(text, crate::chat::ChatChannel::System)
    }

    #[inline]
    pub fn on_send(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::ChatSend, priority, callback, user_data)
    }

    #[inline]
    pub fn on_receive(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::ChatReceive, priority, callback, user_data)
    }

    #[inline]
    pub fn on_cancel(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::ChatCancel, priority, callback, user_data)
    }
}

/// `fabric-command-api-v2`: command registration and dispatch.
pub mod command {
    use crate::*;

    #[derive(Clone, Copy)]
    pub struct CommandBuilder {
        entry: RegistryEntry,
    }

    impl CommandBuilder {
        #[inline]
        pub fn new(namespace: &str, path: &str) -> Self {
            Self {
                entry: make_entry(
                    RegistryKind::Command,
                    Ident::new(namespace, path),
                    Ident::empty(),
                ),
            }
        }

        #[inline]
        pub fn permission_level(mut self, level: u32) -> Self {
            self.entry.value = level as i64;
            self
        }

        #[inline]
        pub fn arg_count(mut self, count: u32) -> Self {
            self.entry.value2 = count as i64;
            self
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.entry.id)?;
            if self.entry.value < 0 || self.entry.value2 < 0 || self.entry.value2 > 16 {
                return Err(GraftStatus::InvalidArgument);
            }
            register_entry(&self.entry)
        }
    }

    /// Registers a simple command node.
    #[inline]
    pub fn register(
        namespace: &str,
        path: &str,
        permission_level: u32,
        arg_count: u32,
    ) -> Result<(), GraftStatus> {
        CommandBuilder::new(namespace, path)
            .permission_level(permission_level)
            .arg_count(arg_count)
            .register()
    }

    /// Dispatches a command node as the given player; at most four integer arguments.
    #[inline]
    pub fn dispatch(player: PlayerRef, command: Ident, args: &[i64]) -> Result<(), GraftStatus> {
        check_ident(&command)?;
        if args.len() > COMMAND_ARG_MAX {
            return Err(GraftStatus::InvalidArgument);
        }
        let mut packed = [0i64; COMMAND_ARG_MAX];
        let mut i = 0usize;
        while i < args.len() {
            packed[i] = args[i];
            i += 1;
        }
        let req = CommandDispatchRequest {
            player,
            command,
            flags: 0,
            arg_count: args.len() as u32,
            args: packed,
        };
        host_call_void(HostOp::CommandDispatch, &req)
    }

    #[inline]
    pub fn on_command(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::ServerCommand, priority, callback, user_data)
    }
}

/// `fabric-networking-api-v1`: channel registration and client/server payload sending.
pub mod networking {
    use crate::*;

    pub const DIRECTION_CLIENT_TO_SERVER: u32 = 1 << 0;
    pub const DIRECTION_SERVER_TO_CLIENT: u32 = 1 << 1;
    pub const DIRECTION_BOTH: u32 = DIRECTION_CLIENT_TO_SERVER | DIRECTION_SERVER_TO_CLIENT;

    #[derive(Clone, Copy)]
    pub struct ChannelBuilder {
        entry: RegistryEntry,
    }

    impl ChannelBuilder {
        #[inline]
        pub fn new(namespace: &str, path: &str, direction: u32) -> Self {
            let mut entry = make_entry(
                RegistryKind::NetworkChannel,
                Ident::new(namespace, path),
                Ident::empty(),
            );
            entry.value2 = direction as i64;
            Self { entry }
        }

        #[inline]
        pub fn version(mut self, version: u32) -> Self {
            self.entry.value = version as i64;
            self
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.entry.id)?;
            if self.entry.value < 0 || (self.entry.value2 & !(DIRECTION_BOTH as i64)) != 0 {
                return Err(GraftStatus::InvalidArgument);
            }
            register_entry(&self.entry)
        }
    }

    #[inline]
    pub fn register_channel(
        namespace: &str,
        path: &str,
        direction: u32,
        version: u32,
    ) -> Result<(), GraftStatus> {
        ChannelBuilder::new(namespace, path, direction)
            .version(version)
            .register()
    }

    #[inline]
    pub fn channel_registered(channel: Ident) -> Result<bool, GraftStatus> {
        query_registry(RegistryKind::NetworkChannel, channel).map(|r| r.present != 0)
    }

    #[inline]
    pub fn send_to_client(
        player: PlayerRef,
        channel: Ident,
        payload: &[u8],
    ) -> Result<(), GraftStatus> {
        check_ident(&channel)?;
        if payload.len() > NETWORK_PAYLOAD_MAX {
            return Err(GraftStatus::BufferTooSmall);
        }
        let mut req = NetworkSendRequest {
            player,
            channel,
            len: payload.len() as u32,
            flags: 0,
            data: [0u8; NETWORK_PAYLOAD_MAX],
        };
        let mut i = 0usize;
        while i < payload.len() {
            req.data[i] = payload[i];
            i += 1;
        }
        host_call_void(HostOp::NetworkSendClient, &req)
    }

    #[inline]
    pub fn send_to_server(channel: Ident, payload: &[u8]) -> Result<(), GraftStatus> {
        check_ident(&channel)?;
        if payload.len() > NETWORK_PAYLOAD_MAX {
            return Err(GraftStatus::BufferTooSmall);
        }
        let mut req = NetworkSendRequest {
            player: PlayerRef::empty(),
            channel,
            len: payload.len() as u32,
            flags: 0,
            data: [0u8; NETWORK_PAYLOAD_MAX],
        };
        let mut i = 0usize;
        while i < payload.len() {
            req.data[i] = payload[i];
            i += 1;
        }
        host_call_void(HostOp::NetworkSendServer, &req)
    }

    #[inline]
    pub fn on_receive_client(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::NetworkReceiveClient, priority, callback, user_data)
    }

    #[inline]
    pub fn on_receive_server(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::NetworkReceiveServer, priority, callback, user_data)
    }

/// Fabric's `PayloadTypeRegistry` analogue. Each method registers a play/common channel.
#[derive(Clone, Copy)]
pub struct PayloadTypeRegistry;

impl PayloadTypeRegistry {
    #[inline]
    pub fn clientbound_play(self) -> Self {
        Self
    }
    #[inline]
    pub fn serverbound_play(self) -> Self {
        Self
    }
    #[inline]
    pub fn clientbound_common(self) -> Self {
        Self
    }
    #[inline]
    pub fn serverbound_common(self) -> Self {
        Self
    }
    #[inline]
    pub fn clientbound_configuration(self) -> Self {
        Self
    }
    #[inline]
    pub fn serverbound_configuration(self) -> Self {
        Self
    }
    #[inline]
    pub fn register(self, namespace: &str, path: &str, version: u32) -> Result<(), GraftStatus> {
        register_channel(namespace, path, DIRECTION_BOTH, version)
    }
    #[inline]
    pub fn register_clientbound(self, namespace: &str, path: &str, version: u32) -> Result<(), GraftStatus> {
        register_channel(namespace, path, DIRECTION_SERVER_TO_CLIENT, version)
    }
    #[inline]
    pub fn register_serverbound(self, namespace: &str, path: &str, version: u32) -> Result<(), GraftStatus> {
        register_channel(namespace, path, DIRECTION_CLIENT_TO_SERVER, version)
    }
}

#[inline]
pub fn clientbound_play() -> PayloadTypeRegistry {
    PayloadTypeRegistry
}
#[inline]
pub fn serverbound_play() -> PayloadTypeRegistry {
    PayloadTypeRegistry
}
#[inline]
pub fn clientbound_common() -> PayloadTypeRegistry {
    PayloadTypeRegistry
}
#[inline]
pub fn serverbound_common() -> PayloadTypeRegistry {
    PayloadTypeRegistry
}

/// Registers a global client receiver for a channel. The callback is invoked for
/// `EventKind::NetworkReceiveClient`; channel filtering is done by the host when dispatching.
#[inline]
pub fn register_global_receiver_client(
    channel: Ident,
    callback: EventCallback,
    user_data: *mut core::ffi::c_void,
) -> Result<SubscriptionId, GraftStatus> {
    check_ident(&channel)?;
    if !channel_registered(channel)? {
        return Err(GraftStatus::NotFound);
    }
    on_receive_client(0, callback, user_data)
}

#[inline]
pub fn register_global_receiver_server(
    channel: Ident,
    callback: EventCallback,
    user_data: *mut core::ffi::c_void,
) -> Result<SubscriptionId, GraftStatus> {
    check_ident(&channel)?;
    if !channel_registered(channel)? {
        return Err(GraftStatus::NotFound);
    }
    on_receive_server(0, callback, user_data)
}

}

/// `fabric-game-rule-api-v1`: typed game rule registration and read/write.
pub mod game_rule {
    use crate::*;

    #[inline]
    pub fn register_bool(id: Ident, default: bool) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        let mut entry = make_entry(RegistryKind::GameRuleBool, id, Ident::empty());
        entry.value = default as i64;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn register_int(id: Ident, default: i64) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        let mut entry = make_entry(RegistryKind::GameRuleInt, id, Ident::empty());
        entry.value = default;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn get(id: Ident) -> Result<i64, GraftStatus> {
        check_ident(&id)?;
        let req = RuleGetRequest { id, reserved: 0 };
        let mut out = ValueResult {
            present: 0,
            reserved: 0,
            value: 0,
        };
        host_call(HostOp::GameRuleGet, &req, &mut out)?;
        if out.present == 0 {
            Err(GraftStatus::NotFound)
        } else {
            Ok(out.value)
        }
    }

    #[inline]
    pub fn get_bool(id: Ident) -> Result<bool, GraftStatus> {
        get(id).map(|v| v != 0)
    }

    #[inline]
    pub fn set(id: Ident, value: i64) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        let req = RuleSetRequest {
            id,
            value,
            reserved: 0,
        };
        host_call_void(HostOp::GameRuleSet, &req)
    }

    #[inline]
    pub fn set_bool(id: Ident, value: bool) -> Result<(), GraftStatus> {
        set(id, value as i64)
    }

    #[inline]
    pub fn on_update(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::GameRuleUpdate, priority, callback, user_data)
    }
}

/// `fabric-permission-api-v1`: permission nodes and checks.
pub mod permission {
    use crate::*;

    /// Registers a permission node with a default allow/deny value.
    #[inline]
    pub fn register_node(node: Ident, default_allow: bool) -> Result<(), GraftStatus> {
        check_ident(&node)?;
        let mut entry = make_entry(RegistryKind::PermissionNode, node, Ident::empty());
        entry.value = default_allow as i64;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn check(player: PlayerRef, node: Ident) -> Result<bool, GraftStatus> {
        check_ident(&node)?;
        let req = PermissionCheckRequest { player, node };
        let mut out = ValueResult {
            present: 0,
            reserved: 0,
            value: 0,
        };
        host_call(HostOp::PermissionCheck, &req, &mut out)?;
        Ok(out.present != 0 && out.value != 0)
    }

    #[inline]
    pub fn on_check(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::PermissionCheck, priority, callback, user_data)
    }
}

/// `fabric-data-attachment-api-v1`: persistent/synced data attachments.
pub mod data_attachment {
    #![allow(non_snake_case)]
    use crate::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum AttachmentTarget {
        World,
        Entity,
        BlockEntity,
        Chunk,
        LevelChunk,
        Global,
    }

    impl AttachmentTarget {
        #[inline]
        pub const fn code(self) -> u32 {
            match self {
                AttachmentTarget::World => attachment_target::WORLD,
                AttachmentTarget::Entity => attachment_target::ENTITY,
                AttachmentTarget::BlockEntity => attachment_target::BLOCK_ENTITY,
                AttachmentTarget::Chunk => attachment_target::CHUNK,
                AttachmentTarget::LevelChunk => attachment_target::LEVEL_CHUNK,
                AttachmentTarget::Global => attachment_target::GLOBAL,
            }
        }
    }

    #[derive(Clone, Copy)]
    pub struct AttachmentBuilder {
        entry: RegistryEntry,
        target: u32,
    }

    impl AttachmentBuilder {
        #[inline]
        pub fn new(namespace: &str, path: &str) -> Self {
            Self {
                entry: make_entry(
                    RegistryKind::Attachment,
                    Ident::new(namespace, path),
                    Ident::empty(),
                ),
                target: AttachmentTarget::World.code(),
            }
        }

        #[inline]
        pub fn target(mut self, target: AttachmentTarget) -> Self {
            self.target = target.code();
            self
        }

        #[inline]
        pub fn default_value(mut self, value: i64) -> Self {
            self.entry.value = value;
            self
        }

        #[inline]
        pub fn sync_flags(mut self, flags: u32) -> Self {
            self.entry.flags = flags;
            self
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.entry.id)?;
            let mut entry = self.entry;
            entry.value2 = self.target as i64;
            crate::register_entry(&entry)
        }
    }

    #[inline]
    fn attachment_ref(target_kind: u32, id: u64, generation: u32, attachment: Ident) -> AttachmentRef {
        AttachmentRef {
            target_kind,
            reserved: 0,
            target_id: id,
            generation,
            reserved2: 0,
            attachment,
        }
    }

    #[inline]
    pub fn get(target: AttachmentRef) -> Result<Option<i64>, GraftStatus> {
        check_ident(&target.attachment)?;
        let mut out = AttachmentValue {
            found: 0,
            reserved: 0,
            value: 0,
        };
        host_call(HostOp::AttachmentGet, &target, &mut out)?;
        if out.found != 0 {
            Ok(Some(out.value))
        } else {
            Ok(None)
        }
    }

    #[inline]
    pub fn set(target: AttachmentRef, value: i64) -> Result<(), GraftStatus> {
        check_ident(&target.attachment)?;
        let req = AttachmentSetRequest { target, value };
        host_call_void(HostOp::AttachmentSet, &req)
    }

    /// Reads a small binary attachment into `out`. Returns the number of bytes written.
    ///
    /// This is the v0 persistence path for packed genes, bitmaps and compact records.
    /// It is not yet a full Fabric Codec/NBT attachment implementation.
    #[inline]
    pub fn getBlob(target: AttachmentRef, out: &mut [u8]) -> Result<Option<usize>, GraftStatus> {
        check_ident(&target.attachment)?;
        let mut info = AttachmentBlobInfo {
            found: 0,
            len: 0,
            flags: 0,
            data: [0u8; ATTACHMENT_BLOB_MAX],
        };
        host_call(HostOp::AttachmentBlobGet, &target, &mut info)?;
        if info.found == 0 {
            return Ok(None);
        }
        let len = info.len as usize;
        if len > ATTACHMENT_BLOB_MAX || len > out.len() {
            return Err(GraftStatus::BufferTooSmall);
        }
        // Safety: len is bounded by both the host ABI array and caller buffer.
        unsafe {
            core::ptr::copy_nonoverlapping(info.data.as_ptr(), out.as_mut_ptr(), len);
        }
        Ok(Some(len))
    }

    /// Writes a binary attachment. Maximum payload is `ATTACHMENT_BLOB_MAX` bytes.
    #[inline]
    pub fn setBlob(target: AttachmentRef, data: &[u8]) -> Result<(), GraftStatus> {
        check_ident(&target.attachment)?;
        if data.len() > ATTACHMENT_BLOB_MAX {
            return Err(GraftStatus::BufferTooSmall);
        }
        let mut req = AttachmentBlobRequest {
            target,
            len: data.len() as u32,
            flags: 0,
            data: [0u8; ATTACHMENT_BLOB_MAX],
        };
        // Safety: data.len() was checked against ATTACHMENT_BLOB_MAX.
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), req.data.as_mut_ptr(), data.len());
        }
        host_call_void(HostOp::AttachmentBlobSet, &req)
    }

    #[inline]
    pub fn get_world(world: WorldRef, attachment: Ident) -> Result<Option<i64>, GraftStatus> {
        get(attachment_ref(
            attachment_target::WORLD,
            world.id,
            world.generation,
            attachment,
        ))
    }

    #[inline]
    pub fn set_world(world: WorldRef, attachment: Ident, value: i64) -> Result<(), GraftStatus> {
        set(
            attachment_ref(attachment_target::WORLD, world.id, world.generation, attachment),
            value,
        )
    }

    #[inline]
    pub fn get_entity(entity: EntityRef, attachment: Ident) -> Result<Option<i64>, GraftStatus> {
        get(attachment_ref(
            attachment_target::ENTITY,
            entity.id,
            entity.generation,
            attachment,
        ))
    }

    #[inline]
    pub fn set_entity(entity: EntityRef, attachment: Ident, value: i64) -> Result<(), GraftStatus> {
        set(
            attachment_ref(
                attachment_target::ENTITY,
                entity.id,
                entity.generation,
                attachment,
            ),
            value,
        )
    }

    #[inline]
    pub fn get_global(attachment: Ident) -> Result<Option<i64>, GraftStatus> {
        get(attachment_ref(attachment_target::GLOBAL, 0, 0, attachment))
    }

    #[inline]
    pub fn set_global(attachment: Ident, value: i64) -> Result<(), GraftStatus> {
        set(
            attachment_ref(attachment_target::GLOBAL, 0, 0, attachment),
            value,
        )
    }

    #[inline]
    pub fn getEntityBlob(
        entity: EntityRef,
        attachment: Ident,
        out: &mut [u8],
    ) -> Result<Option<usize>, GraftStatus> {
        getBlob(
            attachment_ref(
                attachment_target::ENTITY,
                entity.id,
                entity.generation,
                attachment,
            ),
            out,
        )
    }

    #[inline]
    pub fn setEntityBlob(
        entity: EntityRef,
        attachment: Ident,
        data: &[u8],
    ) -> Result<(), GraftStatus> {
        setBlob(
            attachment_ref(
                attachment_target::ENTITY,
                entity.id,
                entity.generation,
                attachment,
            ),
            data,
        )
    }

    #[inline]
    pub fn getWorldBlob(
        world: WorldRef,
        attachment: Ident,
        out: &mut [u8],
    ) -> Result<Option<usize>, GraftStatus> {
        getBlob(
            attachment_ref(
                attachment_target::WORLD,
                world.id,
                world.generation,
                attachment,
            ),
            out,
        )
    }

    #[inline]
    pub fn setWorldBlob(
        world: WorldRef,
        attachment: Ident,
        data: &[u8],
    ) -> Result<(), GraftStatus> {
        setBlob(
            attachment_ref(
                attachment_target::WORLD,
                world.id,
                world.generation,
                attachment,
            ),
            data,
        )
    }
}

/// `fabric-mod-protocol-api-v1`: optional/required mod protocol negotiation metadata.
pub mod mod_protocol {
    use crate::*;

    #[derive(Clone, Copy)]
    pub struct ProtocolBuilder {
        entry: RegistryEntry,
    }

    impl ProtocolBuilder {
        #[inline]
        pub fn new(namespace: &str, path: &str, version: u32) -> Self {
            let mut entry = make_entry(
                RegistryKind::ModProtocol,
                Ident::new(namespace, path),
                Ident::empty(),
            );
            entry.value = version as i64;
            Self { entry }
        }

        #[inline]
        pub fn required(mut self, required: bool) -> Self {
            self.entry.flags = required as u32;
            self
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.entry.id)?;
            register_entry(&self.entry)
        }
    }

    #[inline]
    pub fn register(
        namespace: &str,
        path: &str,
        version: u32,
        required: bool,
    ) -> Result<(), GraftStatus> {
        ProtocolBuilder::new(namespace, path, version)
            .required(required)
            .register()
    }

    #[inline]
    pub fn query(id: Ident) -> Result<Option<u32>, GraftStatus> {
        check_ident(&id)?;
        let req = ModProtocolQueryRequest { id };
        let mut out = VersionResult {
            version: 0,
            present: 0,
        };
        host_call(HostOp::ModProtocolQuery, &req, &mut out)?;
        if out.present != 0 {
            Ok(Some(out.version))
        } else {
            Ok(None)
        }
    }
}

/// `fabric-registry-sync-v0`: dynamic registry entry metadata and sync events.
pub mod registry_sync {
    use crate::*;

    #[inline]
    pub fn register_entry(registry: Ident, entry_id: Ident, flags: u32) -> Result<(), GraftStatus> {
        check_ident(&registry)?;
        check_ident(&entry_id)?;
        let mut entry = make_entry(RegistryKind::RegistrySyncEntry, entry_id, registry);
        entry.flags = flags;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn entry_present(entry_id: Ident) -> Result<bool, GraftStatus> {
        query_registry(RegistryKind::RegistrySyncEntry, entry_id).map(|r| r.present != 0)
    }

    #[inline]
    pub fn on_entry_added(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::DataReload, priority, callback, user_data)
    }
}

/// `fabric-resource-loader-v1` (and deprecated v0): resource reload listeners.
pub mod resource_loader {
    use crate::*;

    #[inline]
    pub fn register_listener(id: Ident, flags: u32) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        let mut entry = make_entry(RegistryKind::ResourceReloadListener, id, Ident::empty());
        entry.flags = flags;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn reload(id: Ident) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        let req = ResourceReloadRequest {
            id,
            flags: 0,
            reserved: 0,
        };
        host_call_void(HostOp::ResourceReload, &req)
    }

    #[inline]
    pub fn on_reload(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::ResourceReload, priority, callback, user_data)
    }
}

/// `fabric-resource-conditions-api-v1`: named resource conditions for data-driven content.
pub mod resource_condition {
    use crate::*;

    #[derive(Clone, Copy)]
    pub struct ConditionBuilder {
        entry: RegistryEntry,
    }

    impl ConditionBuilder {
        #[inline]
        pub fn new(namespace: &str, path: &str, kind: u32) -> Self {
            let mut entry = make_entry(
                RegistryKind::ResourceCondition,
                Ident::new(namespace, path),
                Ident::empty(),
            );
            entry.value = kind as i64;
            Self { entry }
        }

        #[inline]
        pub fn owner(mut self, mod_id: Ident) -> Self {
            self.entry.key = mod_id;
            self
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.entry.id)?;
            if self.entry.key.namespace_len != 0 {
                check_ident(&self.entry.key)?;
            }
            register_entry(&self.entry)
        }
    }

    #[inline]
    pub fn register(namespace: &str, path: &str, kind: u32) -> Result<(), GraftStatus> {
        ConditionBuilder::new(namespace, path, kind).register()
    }
}

/// `fabric-crash-report-info-v1`: additional crash report sections.
pub mod crash_report {
    use crate::*;

    #[inline]
    pub fn add_info(id: Ident, text: &str) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        let mut entry = make_entry(RegistryKind::CrashReportInfo, id, Ident::empty());
        entry.text_len = fill_entry_text(&mut entry.text, text);
        if entry.text_len as usize > ENTRY_TEXT_MAX {
            return Err(GraftStatus::InvalidArgument);
        }
        crate::register_entry(&entry)
    }
}

/// `fabric-debug-api-v1`: debug entries and F3 overlay lines.
pub mod debug_api {
    use crate::*;

    #[inline]
    pub fn register_entry(id: Ident, label: &str) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        let mut entry = make_entry(RegistryKind::DebugEntry, id, Ident::empty());
        entry.text_len = fill_entry_text(&mut entry.text, label);
        if entry.text_len as usize > ENTRY_TEXT_MAX {
            return Err(GraftStatus::InvalidArgument);
        }
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn overlay_line(text: &str) -> Result<(), GraftStatus> {
        crate::debug::overlay_line(text)
    }
}

/// `fabric-serialization-api-v1`: allocation-free value types and little-endian helpers.
pub mod serialization {
    pub const STRING_INLINE_MAX: usize = 64;

    /// Fixed-capacity serialized value used by Graft's no_std facade.
    #[derive(Clone, Copy)]
    pub struct Value {
        pub kind: u8,
        pub bool_value: bool,
        pub int_value: i64,
        pub float_value: f32,
        pub bytes: [u8; STRING_INLINE_MAX],
        pub len: u32,
    }

    impl Value {
        pub const NULL: u8 = 0;
        pub const BOOL: u8 = 1;
        pub const INT: u8 = 2;
        pub const FLOAT: u8 = 3;
        pub const STRING: u8 = 4;

        #[inline]
        pub const fn null() -> Self {
            Self {
                kind: Self::NULL,
                bool_value: false,
                int_value: 0,
                float_value: 0.0,
                bytes: [0u8; STRING_INLINE_MAX],
                len: 0,
            }
        }

        #[inline]
        pub const fn bool(value: bool) -> Self {
            let mut v = Self::null();
            v.kind = Self::BOOL;
            v.bool_value = value;
            v
        }

        #[inline]
        pub const fn int(value: i64) -> Self {
            let mut v = Self::null();
            v.kind = Self::INT;
            v.int_value = value;
            v
        }

        #[inline]
        pub const fn float(value: f32) -> Self {
            let mut v = Self::null();
            v.kind = Self::FLOAT;
            v.float_value = value;
            v
        }

        #[inline]
        pub fn string(value: &str) -> Option<Self> {
            let bytes = value.as_bytes();
            if bytes.len() > STRING_INLINE_MAX {
                return None;
            }
            let mut v = Self::null();
            v.kind = Self::STRING;
            let mut i = 0usize;
            while i < bytes.len() {
                v.bytes[i] = bytes[i];
                i += 1;
            }
            v.len = bytes.len() as u32;
            Some(v)
        }

        #[inline]
        pub fn string_bytes(&self) -> &[u8] {
            let n = core::cmp::min(self.len as usize, STRING_INLINE_MAX);
            // Safety: n is clamped to the inline array.
            unsafe { core::slice::from_raw_parts(self.bytes.as_ptr(), n) }
        }
    }

    #[inline]
    pub fn write_i64_le(out: &mut [u8], value: i64) -> Result<usize, ()> {
        if out.len() < 8 {
            return Err(());
        }
        let bytes = value.to_le_bytes();
        let mut i = 0usize;
        while i < 8 {
            out[i] = bytes[i];
            i += 1;
        }
        Ok(8)
    }

    #[inline]
    pub fn read_i64_le(input: &[u8]) -> Result<i64, ()> {
        if input.len() < 8 {
            return Err(());
        }
        Ok(i64::from_le_bytes([
            input[0], input[1], input[2], input[3], input[4], input[5], input[6], input[7],
        ]))
    }

    #[inline]
    pub fn write_f32_le(out: &mut [u8], value: f32) -> Result<usize, ()> {
        if out.len() < 4 {
            return Err(());
        }
        let bytes = value.to_le_bytes();
        let mut i = 0usize;
        while i < 4 {
            out[i] = bytes[i];
            i += 1;
        }
        Ok(4)
    }

    #[inline]
    pub fn read_f32_le(input: &[u8]) -> Result<f32, ()> {
        if input.len() < 4 {
            return Err(());
        }
        Ok(f32::from_le_bytes([
            input[0], input[1], input[2], input[3],
        ]))
    }
}


/// `fabric-menu-api-v1`: menu/screen-handler registration, opening and slot metadata.
pub mod menu {
    use crate::*;

    #[derive(Clone, Copy)]
    pub struct MenuBuilder {
        entry: RegistryEntry,
    }

    impl MenuBuilder {
        #[inline]
        pub fn new(namespace: &str, path: &str) -> Self {
            Self {
                entry: make_entry(
                    RegistryKind::Menu,
                    Ident::new(namespace, path),
                    Ident::empty(),
                ),
            }
        }

        #[inline]
        pub fn title(mut self, title: &str) -> Self {
            self.entry.text_len = fill_entry_text(&mut self.entry.text, title);
            self
        }

        #[inline]
        pub fn slots(mut self, slot_count: u32) -> Self {
            self.entry.value = slot_count as i64;
            self
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.entry.id)?;
            if self.entry.text_len as usize > ENTRY_TEXT_MAX || self.entry.value < 0 || self.entry.value > 256 {
                return Err(GraftStatus::InvalidArgument);
            }
            crate::register_entry(&self.entry)
        }
    }

    #[inline]
    pub fn open(player: PlayerRef, menu: Ident, data: i64) -> Result<(), GraftStatus> {
        check_ident(&menu)?;
        let req = MenuOpenRequest {
            player,
            menu,
            flags: 0,
            reserved: 0,
            data,
        };
        host_call_void(HostOp::MenuOpen, &req)
    }
}
