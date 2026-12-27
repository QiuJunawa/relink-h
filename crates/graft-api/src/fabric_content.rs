//! Fabric API 26.3 content facades: blocks, items, biomes, tags, registries, loot, recipes,
//! particles, advancements, data generation and local transfer storage abstractions.

/// `fabric-block-api-v1`: block builders, flags and state helpers.
pub mod block {
    pub use crate::registry::block::*;
    use crate::*;

    #[inline]
    pub fn register(
        namespace: &str,
        path: &str,
        hardness: f32,
        resistance: f32,
        luminance: u8,
    ) -> Result<(), GraftStatus> {
        BlockBuilder::new(namespace, path)
            .hardness(hardness)
            .resistance(resistance)
            .luminance(luminance)
            .register()
    }
}

/// `fabric-block-getter-api-v2`: read/write block access abstraction.
pub mod block_getter {
    #![allow(non_snake_case)]
    use crate::*;
    use crate::world::WorldExt;

    pub trait BlockGetter {
        fn get_block(&self, x: i32, y: i32, z: i32) -> Result<Ident, GraftStatus>;
        fn set_block(&self, x: i32, y: i32, z: i32, block: Ident) -> Result<(), GraftStatus>;
        /// Fabric `BlockGetter.getBlockState(pos)`-style query with state flags.
        fn getBlockState(&self, x: i32, y: i32, z: i32) -> Result<BlockStateInfo, GraftStatus>;
    }

    impl BlockGetter for WorldRef {
        #[inline]
        fn get_block(&self, x: i32, y: i32, z: i32) -> Result<Ident, GraftStatus> {
            Ok(self.getBlockState(x, y, z)?.block)
        }

        #[inline]
        fn getBlockState(&self, x: i32, y: i32, z: i32) -> Result<BlockStateInfo, GraftStatus> {
            WorldExt::getBlockState(*self, x, y, z)
        }

        #[inline]
        fn set_block(&self, x: i32, y: i32, z: i32, block: Ident) -> Result<(), GraftStatus> {
            check_ident(&block)?;
            let req = BlockSetRequest {
                world: *self,
                x,
                y,
                z,
                reserved: 0,
                block,
            };
            host_call_void(HostOp::SetBlock, &req)
        }
    }

    #[inline]
    pub fn get_block(world: WorldRef, x: i32, y: i32, z: i32) -> Result<Ident, GraftStatus> {
        world.get_block(x, y, z)
    }

    /// Block id plus state flags (`BlockStateFlags`), for fluid/air/solid checks.
    #[inline]
    pub fn getBlockState(
        world: WorldRef,
        x: i32,
        y: i32,
        z: i32,
    ) -> Result<BlockStateInfo, GraftStatus> {
        world.getBlockState(x, y, z)
    }

    #[inline]
    pub fn set_block(
        world: WorldRef,
        x: i32,
        y: i32,
        z: i32,
        block: Ident,
    ) -> Result<(), GraftStatus> {
        world.set_block(x, y, z, block)
    }
}

/// `fabric-biome-api-v1`: biome registration and biome modifications.
pub mod biome {
    pub use crate::registry::biome::*;
    use crate::*;

    #[derive(Clone, Copy)]
    pub struct BiomeModificationBuilder {
        entry: RegistryEntry,
    }

    impl BiomeModificationBuilder {
        #[inline]
        pub fn new(namespace: &str, path: &str, phase: u32) -> Self {
            let mut entry = make_entry(
                RegistryKind::BiomeModification,
                Ident::new(namespace, path),
                Ident::empty(),
            );
            entry.value = phase as i64;
            Self { entry }
        }

        #[inline]
        pub fn select_biome(mut self, biome: Ident) -> Self {
            self.entry.key = biome;
            self
        }

        #[inline]
        pub fn operation(mut self, operation: u32, flags: u32) -> Self {
            self.entry.flags = flags;
            self.entry.value2 = operation as i64;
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
    pub fn modify(
        namespace: &str,
        path: &str,
        phase: u32,
        biome: Ident,
        operation: u32,
    ) -> Result<(), GraftStatus> {
        BiomeModificationBuilder::new(namespace, path, phase)
            .select_biome(biome)
            .operation(operation, 0)
            .register()
    }
}

/// `fabric-dimensions-v1`: dimension types and effects.
pub mod dimensions {
    pub use crate::registry::dimension::*;
    use crate::*;

    #[inline]
    pub fn register_effect(
        namespace: &str,
        path: &str,
        dimension: Ident,
        flags: u32,
    ) -> Result<(), GraftStatus> {
        check_ident(&dimension)?;
        let mut entry = make_entry(
            RegistryKind::DimensionEffect,
            Ident::new(namespace, path),
            dimension,
        );
        entry.flags = flags;
        crate::register_entry(&entry)
    }
}

/// `fabric-object-builder-api-v1`: block entity, attribute and builder helpers.
pub mod object_builder {
    pub use crate::registry::biome::*;
    pub use crate::registry::block::*;
    pub use crate::registry::dimension::*;
    pub use crate::registry::entity_type::*;
    pub use crate::registry::item::*;
    pub use crate::registry::sound::*;
    pub use crate::registry::villager_profession::*;
    use crate::*;

    #[derive(Clone, Copy)]
    pub struct BlockEntityBuilder {
        entry: RegistryEntry,
    }

    impl BlockEntityBuilder {
        #[inline]
        pub fn new(namespace: &str, path: &str) -> Self {
            Self {
                entry: make_entry(
                    RegistryKind::BlockEntityType,
                    Ident::new(namespace, path),
                    Ident::empty(),
                ),
            }
        }

        #[inline]
        pub fn for_block(mut self, block: Ident) -> Self {
            self.entry.key = block;
            self
        }

        #[inline]
        pub fn flags(mut self, flags: u32) -> Self {
            self.entry.flags = flags;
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

    #[derive(Clone, Copy)]
    pub struct AttributeBuilder {
        entry: RegistryEntry,
    }

    impl AttributeBuilder {
        #[inline]
        pub fn new(namespace: &str, path: &str, default_value: f64) -> Self {
            let mut entry = make_entry(
                RegistryKind::Attribute,
                Ident::new(namespace, path),
                Ident::empty(),
            );
            entry.value = default_value.to_bits() as i64;
            Self { entry }
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.entry.id)?;
            register_entry(&self.entry)
        }
    }
}

/// `fabric-content-registries-v0`: flammable, compostable, fuel, villager/copper registries.
pub mod content_registries {
    use crate::*;

    #[inline]
    pub fn register_flammable(
        block: Ident,
        burn_odds: u32,
        spread_odds: u32,
    ) -> Result<(), GraftStatus> {
        check_ident(&block)?;
        let mut entry = make_entry(RegistryKind::FlammableBlock, block, Ident::empty());
        entry.value = burn_odds as i64;
        entry.value2 = spread_odds as i64;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn register_compostable(item: Ident, chance: u32) -> Result<(), GraftStatus> {
        check_ident(&item)?;
        let mut entry = make_entry(RegistryKind::CompostableItem, item, Ident::empty());
        entry.value = chance as i64;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn register_fuel(item: Ident, burn_ticks: u32) -> Result<(), GraftStatus> {
        check_ident(&item)?;
        let mut entry = make_entry(RegistryKind::FuelItem, item, Ident::empty());
        entry.value = burn_ticks as i64;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn register_villager_interaction(
        interaction: Ident,
        target: Ident,
        kind: u32,
    ) -> Result<(), GraftStatus> {
        check_ident(&interaction)?;
        check_ident(&target)?;
        let mut entry = make_entry(RegistryKind::VillagerInteraction, interaction, target);
        entry.value = kind as i64;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn register_oxidizable(
        block: Ident,
        result: Ident,
        level: u32,
    ) -> Result<(), GraftStatus> {
        check_ident(&block)?;
        check_ident(&result)?;
        let mut entry = make_entry(RegistryKind::OxidizableBlock, block, result);
        entry.value = level as i64;
        crate::register_entry(&entry)
    }
}

/// `fabric-tag-api-v1`: typed tags and tag queries.
pub mod tag {
    use crate::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct TagKey {
        pub target: u32,
        pub id: Ident,
    }

    impl TagKey {
        #[inline]
        pub const fn new(target: u32, namespace: &str, path: &str) -> Self {
            Self {
                target,
                id: Ident::new(namespace, path),
            }
        }

        #[inline]
        pub fn register_entry(self, entry: Ident) -> Result<(), GraftStatus> {
            check_ident(&self.id)?;
            check_ident(&entry)?;
            let mut reg = make_entry(RegistryKind::Tag, self.id, entry);
            reg.value = self.target as i64;
            register_entry(&reg)
        }

        #[inline]
        pub fn contains(self, entry: Ident) -> Result<bool, GraftStatus> {
            check_ident(&self.id)?;
            check_ident(&entry)?;
            let req = TagQueryRequest {
                tag: self.id,
                key: entry,
                target: self.target,
                flags: 0,
            };
            let mut out = ValueResult {
                present: 0,
                reserved: 0,
                value: 0,
            };
            host_call(HostOp::TagContains, &req, &mut out)?;
            Ok(out.present != 0)
        }
    }

    #[inline]
    pub fn block(namespace: &str, path: &str) -> TagKey {
        TagKey::new(tag_target::BLOCK, namespace, path)
    }
    #[inline]
    pub fn item(namespace: &str, path: &str) -> TagKey {
        TagKey::new(tag_target::ITEM, namespace, path)
    }
    #[inline]
    pub fn entity_type(namespace: &str, path: &str) -> TagKey {
        TagKey::new(tag_target::ENTITY_TYPE, namespace, path)
    }
    #[inline]
    pub fn fluid(namespace: &str, path: &str) -> TagKey {
        TagKey::new(tag_target::FLUID, namespace, path)
    }
    #[inline]
    pub fn biome(namespace: &str, path: &str) -> TagKey {
        TagKey::new(tag_target::BIOME, namespace, path)
    }

    #[inline]
    pub fn on_tag_loaded(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::TagsLoaded, priority, callback, user_data)
    }
}

/// `fabric-convention-tags-v2`: common `c:` tag keys.
pub mod convention_tags {
    pub use crate::tag::TagKey;
    use crate::*;

    #[inline]
    pub fn block(path: &str) -> TagKey {
        TagKey::new(tag_target::BLOCK, "c", path)
    }
    #[inline]
    pub fn item(path: &str) -> TagKey {
        TagKey::new(tag_target::ITEM, "c", path)
    }
    #[inline]
    pub fn biome(path: &str) -> TagKey {
        TagKey::new(tag_target::BIOME, "c", path)
    }
    #[inline]
    pub fn entity_type(path: &str) -> TagKey {
        TagKey::new(tag_target::ENTITY_TYPE, "c", path)
    }
    #[inline]
    pub fn fluid(path: &str) -> TagKey {
        TagKey::new(tag_target::FLUID, "c", path)
    }

    #[inline]
    pub fn ores() -> TagKey {
        block("ores")
    }
    #[inline]
    pub fn ingots() -> TagKey {
        item("ingots")
    }
    #[inline]
    pub fn player_workstations() -> TagKey {
        block("player_workstations")
    }
}

/// `fabric-creative-tab-api-v1`: creative mode tabs and entries.
pub mod creative_tab {
    use crate::*;

    #[derive(Clone, Copy)]
    pub struct CreativeTabBuilder {
        entry: RegistryEntry,
    }

    impl CreativeTabBuilder {
        #[inline]
        pub fn new(namespace: &str, path: &str) -> Self {
            Self {
                entry: make_entry(
                    RegistryKind::CreativeTab,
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
        pub fn icon(mut self, item: Ident) -> Self {
            self.entry.key = item;
            self
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.entry.id)?;
            if self.entry.key.namespace_len != 0 {
                check_ident(&self.entry.key)?;
            }
            if self.entry.text_len as usize > ENTRY_TEXT_MAX {
                return Err(GraftStatus::InvalidArgument);
            }
            register_entry(&self.entry)
        }
    }

    #[inline]
    pub fn add_item(tab: Ident, item: Ident, index: i32) -> Result<(), GraftStatus> {
        check_ident(&tab)?;
        check_ident(&item)?;
        let mut entry = make_entry(RegistryKind::CreativeTabItem, tab, item);
        entry.priority = index;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn on_build(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::CreativeTab, priority, callback, user_data)
    }
}

/// `fabric-item-api-v1`: items, components, tooltips and item stacks.
pub mod item {
    pub use crate::registry::item::*;
    use crate::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ItemStack {
        pub item: Ident,
        pub count: u32,
        pub damage: u32,
    }

    impl ItemStack {
        #[inline]
        pub const fn empty() -> Self {
            Self {
                item: Ident::empty(),
                count: 0,
                damage: 0,
            }
        }

        #[inline]
        pub const fn new(item: Ident, count: u32) -> Self {
            Self {
                item,
                count,
                damage: 0,
            }
        }

        #[inline]
        pub const fn is_empty(&self) -> bool {
            self.count == 0 || self.item.namespace_len == 0
        }
    }

    #[derive(Clone, Copy)]
    pub struct ComponentBuilder {
        entry: RegistryEntry,
    }

    impl ComponentBuilder {
        #[inline]
        pub fn new(namespace: &str, path: &str, kind: u32) -> Self {
            let mut entry = make_entry(
                RegistryKind::ItemComponent,
                Ident::new(namespace, path),
                Ident::empty(),
            );
            entry.value = kind as i64;
            Self { entry }
        }

        #[inline]
        pub fn persistent(mut self, persistent: bool) -> Self {
            self.entry.flags = persistent as u32;
            self
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.entry.id)?;
            register_entry(&self.entry)
        }
    }

    #[inline]
    pub fn register_component(
        namespace: &str,
        path: &str,
        kind: u32,
        persistent: bool,
    ) -> Result<(), GraftStatus> {
        ComponentBuilder::new(namespace, path, kind)
            .persistent(persistent)
            .register()
    }

    #[inline]
    pub fn register_tooltip_provider(
        item_filter: Ident,
        priority: i32,
        flags: u32,
    ) -> Result<(), GraftStatus> {
        check_ident(&item_filter)?;
        let mut entry = make_entry(
            RegistryKind::ItemTooltipProvider,
            item_filter,
            Ident::empty(),
        );
        entry.priority = priority;
        entry.flags = flags;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn on_tooltip(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::ItemTooltip, priority, callback, user_data)
    }
}

/// `fabric-api-lookup-api-v1`: block/entity/item/fluid capacity lookups.
pub mod lookup {
    use crate::*;

    #[derive(Clone, Copy)]
    pub struct ApiLookup {
        pub kind: u32,
    }

    impl ApiLookup {
        #[inline]
        pub const fn new(kind: u32) -> Self {
            Self { kind }
        }

        #[inline]
        pub fn get(
            self,
            context_id: u64,
            generation: u32,
            side: i32,
            key: Ident,
        ) -> Result<Option<i64>, GraftStatus> {
            check_ident(&key)?;
            let req = LookupRequest {
                kind: self.kind,
                side,
                flags: 0,
                reserved: 0,
                context_id,
                generation,
                reserved2: 0,
                key,
            };
            let mut out = LookupResult {
                found: 0,
                reserved: 0,
                value: 0,
            };
            host_call(HostOp::LookupGet, &req, &mut out)?;
            if out.found != 0 {
                Ok(Some(out.value))
            } else {
                Ok(None)
            }
        }
    }

    #[inline]
    pub fn block_lookup(key: Ident) -> ApiLookup {
        let _ = key;
        ApiLookup::new(lookup_kind::BLOCK)
    }
    #[inline]
    pub fn entity_lookup(_key: Ident) -> ApiLookup {
        ApiLookup::new(lookup_kind::ENTITY)
    }
    #[inline]
    pub fn item_lookup(_key: Ident) -> ApiLookup {
        ApiLookup::new(lookup_kind::ITEM)
    }
    #[inline]
    pub fn fluid_lookup(_key: Ident) -> ApiLookup {
        ApiLookup::new(lookup_kind::FLUID)
    }
    #[inline]
    pub fn energy_lookup(_key: Ident) -> ApiLookup {
        ApiLookup::new(lookup_kind::ENERGY)
    }

    #[inline]
    pub fn block_get(lookup: ApiLookup, world: WorldRef, pos_hash: u64, key: Ident) -> Result<Option<i64>, GraftStatus> {
        lookup.get(pos_hash ^ world.id, world.generation, 0, key)
    }
}

/// `fabric-loot-api-v3`: loot table modifiers and lookup metadata.
pub mod loot {
    use crate::*;

    #[derive(Clone, Copy)]
    pub struct LootTableModifier {
        entry: RegistryEntry,
    }

    impl LootTableModifier {
        #[inline]
        pub fn new(namespace: &str, path: &str, target_table: Ident) -> Self {
            Self {
                entry: make_entry(
                    RegistryKind::LootModifier,
                    Ident::new(namespace, path),
                    target_table,
                ),
            }
        }

        #[inline]
        pub fn priority(mut self, priority: i32) -> Self {
            self.entry.priority = priority;
            self
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.entry.id)?;
            check_ident(&self.entry.key)?;
            register_entry(&self.entry)
        }
    }

    #[inline]
    pub fn on_modify(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::LootModify, priority, callback, user_data)
    }
}

/// `fabric-recipe-api-v1`: recipe registration and sync events.
pub mod recipe {
    use crate::*;

    #[derive(Clone, Copy)]
    pub struct RecipeBuilder {
        entry: RegistryEntry,
    }

    impl RecipeBuilder {
        #[inline]
        pub fn new(namespace: &str, path: &str) -> Self {
            Self {
                entry: make_entry(
                    RegistryKind::Recipe,
                    Ident::new(namespace, path),
                    Ident::empty(),
                ),
            }
        }

        #[inline]
        pub fn category(mut self, category: &str) -> Self {
            self.entry.text_len = fill_entry_text(&mut self.entry.text, category);
            self
        }

        #[inline]
        pub fn output(mut self, item: Ident, count: u32) -> Self {
            self.entry.key = item;
            self.entry.value = count as i64;
            self
        }

        #[inline]
        pub fn input_count(mut self, count: u32) -> Self {
            self.entry.value2 = count as i64;
            self
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.entry.id)?;
            if self.entry.key.namespace_len != 0 {
                check_ident(&self.entry.key)?;
            }
            if self.entry.text_len as usize > ENTRY_TEXT_MAX {
                return Err(GraftStatus::InvalidArgument);
            }
            register_entry(&self.entry)
        }
    }

    #[inline]
    pub fn on_sync(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::RecipeSync, priority, callback, user_data)
    }
}

/// `fabric-particles-v1`: particle type registration and spawning.
pub mod particles {
    use crate::*;

    #[inline]
    pub fn register(particle: Ident, flags: u32) -> Result<(), GraftStatus> {
        check_ident(&particle)?;
        let mut entry = make_entry(RegistryKind::ParticleType, particle, Ident::empty());
        entry.flags = flags;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn spawn(
        particle: Ident,
        x: f64,
        y: f64,
        z: f64,
        count: u32,
        dx: f32,
        dy: f32,
        dz: f32,
        speed: f32,
    ) -> Result<(), GraftStatus> {
        check_ident(&particle)?;
        let req = ParticleSpawnRequest {
            particle,
            count,
            flags: 0,
            x,
            y,
            z,
            dx,
            dy,
            dz,
            speed,
        };
        host_call_void(HostOp::ParticleSpawn, &req)
    }
}

/// `fabric-advancement-api-v1`: advancement registration and awarding.
pub mod advancement {
    use crate::*;

    #[derive(Clone, Copy)]
    pub struct AdvancementBuilder {
        entry: RegistryEntry,
    }

    impl AdvancementBuilder {
        #[inline]
        pub fn new(namespace: &str, path: &str) -> Self {
            Self {
                entry: make_entry(
                    RegistryKind::Advancement,
                    Ident::new(namespace, path),
                    Ident::empty(),
                ),
            }
        }

        #[inline]
        pub fn parent(mut self, parent: Ident) -> Self {
            self.entry.key = parent;
            self
        }

        #[inline]
        pub fn title(mut self, title: &str) -> Self {
            self.entry.text_len = fill_entry_text(&mut self.entry.text, title);
            self
        }

        #[inline]
        pub fn frame(mut self, frame: u32) -> Self {
            self.entry.value = frame as i64;
            self
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.entry.id)?;
            if self.entry.key.namespace_len != 0 {
                check_ident(&self.entry.key)?;
            }
            if self.entry.text_len as usize > ENTRY_TEXT_MAX {
                return Err(GraftStatus::InvalidArgument);
            }
            register_entry(&self.entry)
        }
    }

    #[inline]
    pub fn award(player: PlayerRef, advancement: Ident) -> Result<(), GraftStatus> {
        check_ident(&advancement)?;
        let req = AdvancementAwardRequest { player, advancement };
        host_call_void(HostOp::AdvancementAward, &req)
    }
}

/// `fabric-data-generation-api-v1`: build-time provider registration metadata.
pub mod data_generation {
    use crate::*;

    pub trait DataGeneratorEntrypoint {
        fn on_initialize_data_gen(&self, namespace: &str);
    }

    #[inline]
    pub fn register_provider(
        namespace: &str,
        path: &str,
        provider_kind: u32,
        flags: u32,
    ) -> Result<(), GraftStatus> {
        let mut entry = make_entry(
            RegistryKind::DataGenerationProvider,
            Ident::new(namespace, path),
            Ident::empty(),
        );
        entry.value = provider_kind as i64;
        entry.flags = flags;
        crate::register_entry(&entry)
    }
}

/// `fabric-gametest-api-v1` and `fabric-client-gametest-api-v1`: test registration metadata.
pub mod gametest {
    use crate::*;

    #[inline]
    pub fn register(id: Ident, flags: u32) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        let mut entry = make_entry(RegistryKind::Gametest, id, Ident::empty());
        entry.flags = flags;
        crate::register_entry(&entry)
    }
}

pub mod client_gametest {
    use crate::*;

    #[inline]
    pub fn register(id: Ident, flags: u32) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        let mut entry = make_entry(RegistryKind::ClientGametest, id, Ident::empty());
        entry.flags = flags;
        crate::register_entry(&entry)
    }
}

/// `fabric-transfer-api-v1`: allocation-free item/fluid storage traits and single-slot storage.
pub mod transfer {
    use crate::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ItemVariant {
        pub item: Ident,
        pub count: u32,
    }

    impl ItemVariant {
        #[inline]
        pub const fn new(item: Ident, count: u32) -> Self {
            Self { item, count }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct FluidVariant {
        pub fluid: Ident,
        pub amount: u64,
    }

    impl FluidVariant {
        #[inline]
        pub const fn new(fluid: Ident, amount: u64) -> Self {
            Self { fluid, amount }
        }
    }

    /// Minimal transaction marker; real host transactions can attach a version later.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Transaction {
        pub version: u32,
    }

    impl Transaction {
        #[inline]
        pub const fn new() -> Self {
            Self { version: 1 }
        }
    }

    impl Default for Transaction {
        fn default() -> Self {
            Self::new()
        }
    }

    pub trait Storage<T: Copy> {
        fn capacity(&self) -> u64;
        fn amount(&self) -> u64;
        fn get(&self) -> Option<T>;
        fn can_insert(&self, value: &T) -> bool;
        fn insert(&mut self, max_amount: u64, value: T) -> u64;
        fn extract(&mut self, max_amount: u64) -> (T, u64);
    }

    pub trait ItemStorage: Storage<ItemVariant> {}
    pub trait FluidStorage: Storage<FluidVariant> {}

    #[derive(Clone, Copy)]
    pub struct SingleItemStorage {
        slot: Option<ItemVariant>,
    }

    impl SingleItemStorage {
        #[inline]
        pub const fn empty() -> Self {
            Self { slot: None }
        }

        #[inline]
        pub fn new(item: Ident, count: u32) -> Self {
            Self {
                slot: Some(ItemVariant::new(item, count)),
            }
        }
    }

    impl Storage<ItemVariant> for SingleItemStorage {
        #[inline]
        fn capacity(&self) -> u64 {
            u32::MAX as u64
        }

        #[inline]
        fn amount(&self) -> u64 {
            match self.slot {
                Some(v) => v.count as u64,
                None => 0,
            }
        }

        #[inline]
        fn get(&self) -> Option<ItemVariant> {
            self.slot
        }

        #[inline]
        fn can_insert(&self, value: &ItemVariant) -> bool {
            check_ident(&value.item).is_ok()
                && value.count > 0
                && match self.slot {
                    None => true,
                    Some(slot) => slot.item == value.item,
                }
        }

        #[inline]
        fn insert(&mut self, max_amount: u64, value: ItemVariant) -> u64 {
            if !self.can_insert(&value) || max_amount == 0 {
                return 0;
            }
            let current = self.amount();
            let room = self.capacity() - current;
            let limit = core::cmp::min(max_amount, room);
            let moved = core::cmp::min(limit, value.count as u64);
            let new_count = (current + moved) as u32;
            self.slot = Some(ItemVariant::new(value.item, new_count));
            moved
        }

        #[inline]
        fn extract(&mut self, max_amount: u64) -> (ItemVariant, u64) {
            let Some(slot) = self.slot else {
                return (ItemVariant::new(Ident::empty(), 0), 0);
            };
            let moved = core::cmp::min(max_amount, slot.count as u64);
            let remain = slot.count - moved as u32;
            if remain == 0 {
                self.slot = None;
            } else {
                self.slot = Some(ItemVariant::new(slot.item, remain));
            }
            (slot, moved)
        }
    }

    impl ItemStorage for SingleItemStorage {}

    #[derive(Clone, Copy)]
    pub struct SingleFluidStorage {
        slot: Option<FluidVariant>,
    }

    impl SingleFluidStorage {
        #[inline]
        pub const fn empty() -> Self {
            Self { slot: None }
        }

        #[inline]
        pub fn new(fluid: Ident, amount: u64) -> Self {
            Self {
                slot: Some(FluidVariant::new(fluid, amount)),
            }
        }
    }

    impl Storage<FluidVariant> for SingleFluidStorage {
        #[inline]
        fn capacity(&self) -> u64 {
            81_000
        }

        #[inline]
        fn amount(&self) -> u64 {
            match self.slot {
                Some(v) => v.amount,
                None => 0,
            }
        }

        #[inline]
        fn get(&self) -> Option<FluidVariant> {
            self.slot
        }

        #[inline]
        fn can_insert(&self, value: &FluidVariant) -> bool {
            check_ident(&value.fluid).is_ok()
                && value.amount > 0
                && match self.slot {
                    None => true,
                    Some(slot) => slot.fluid == value.fluid,
                }
        }

        #[inline]
        fn insert(&mut self, max_amount: u64, value: FluidVariant) -> u64 {
            if !self.can_insert(&value) || max_amount == 0 {
                return 0;
            }
            let current = self.amount();
            let room = self.capacity() - current;
            let moved = core::cmp::min(core::cmp::min(max_amount, room), value.amount);
            self.slot = Some(FluidVariant::new(value.fluid, current + moved));
            moved
        }

        #[inline]
        fn extract(&mut self, max_amount: u64) -> (FluidVariant, u64) {
            let Some(slot) = self.slot else {
                return (FluidVariant::new(Ident::empty(), 0), 0);
            };
            let moved = core::cmp::min(max_amount, slot.amount);
            let remain = slot.amount - moved;
            if remain == 0 {
                self.slot = None;
            } else {
                self.slot = Some(FluidVariant::new(slot.fluid, remain));
            }
            (slot, moved)
        }
    }

    impl FluidStorage for SingleFluidStorage {}
}
