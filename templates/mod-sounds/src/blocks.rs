//! Block sound groups on Relink-H (official `BlockSoundMixin` + `TagPair`).
//!
//! The official native mod attached a `BlockPart` trait object to every block
//! and tag; in Relink-H the baseline-side bridge owns one C-ABI part per
//! block/tag and calls this mod with the block id (and the tag, when the part
//! was attached through a tag) plus the sound cause. `sound_type` returns the
//! group's event/pitch/volume for that cause; `play_hit_sound` reproduces the
//! scaled mining-hit sound and cancels the vanilla one.

use crate::audio::{self, ItemContext};
use crate::config;
use crate::data::{BlockGroup, BLOCK_GROUPS};
use crate::ffi::{self, SoundDefOut};
use crate::util;

/// Sound cause codes shared with the bridge (independent of Rust enum layout).
pub const CAUSE_STEP: u32 = 1;
pub const CAUSE_FALL: u32 = 2;
pub const CAUSE_PLACE: u32 = 3;
pub const CAUSE_BREAK: u32 = 4;
pub const CAUSE_DIG: u32 = 5;

/// Vanilla block tags referenced by the current block groups, expanded from
/// Horizon 26.3's item/block tag data. `BLOCK_GROUPS` keeps the raw tag in
/// `tags` (the bridge passes the tag for tag-attached parts), while this table
/// lets BlockItem fallback find a group by block id.
const CAULDRON_BLOCKS: &[&str] = &[
    "minecraft:cauldron",
    "minecraft:water_cauldron",
    "minecraft:lava_cauldron",
    "minecraft:powder_snow_cauldron",
];

/// Attaches a part to every block and tag each enabled group names.
///
/// The block registry is read first: an id a build no longer has is skipped
/// instead of refused at load, so a block renamed since 26.3 cannot take the
/// whole mod down. Attaching happens regardless of `disableBlocksEntirely`,
/// because that official option is checked live on each call.
pub fn register() {
    for group in BLOCK_GROUPS {
        if !group.enabled {
            continue;
        }
        for block in group.blocks {
            if ffi::registryHas(block) {
                ffi::attachBlock(block);
            }
        }
        for tag in group.tags {
            ffi::attachTag(tag);
        }
    }
}

/// Official `BlockSoundMixin` excludes every `LiquidBlock` before consulting
/// the group table. The v0 ABI only passes ids, so cover the vanilla liquids.
fn isLiquidBlock(block: &str) -> bool {
    util::eq(block, "minecraft:water") || util::eq(block, "minecraft:lava")
}

fn blockTagMatches(tag: &str, block: &str) -> bool {
    if util::eq(tag, "minecraft:cauldrons") {
        util::contains(CAULDRON_BLOCKS, block)
    } else {
        false
    }
}

/// The group a block/tag belongs to: the last enabled group that names it
/// wins, matching the port's registration/data order (the official cache is a
/// HashMap, so its winner for the six overlapping blocks is arbitrary; the
/// generated table order reproduces the observed winners).
fn findGroup(block: &str, tag: &str) -> Option<&'static BlockGroup> {
    if isLiquidBlock(block) {
        return None;
    }
    let mut found = None;
    for group in BLOCK_GROUPS {
        if !group.enabled {
            continue;
        }
        let named = util::contains(group.blocks, block)
            || (!tag.is_empty() && util::contains(group.tags, tag))
            || (!block.is_empty() && group.tags.iter().any(|t| blockTagMatches(t, block)));
        if named {
            found = Some(group);
        }
    }
    found
}

/// The block group covering a `BlockItem` id, used for the official
/// `ItemStackSoundContext` fallback (event only). Blocks outside the generated
/// custom groups use the vanilla SoundType fallback below.
pub fn groupForItem(item: &str) -> Option<&'static BlockGroup> {
    findGroup(item, "")
}

/// Resolves the group event for an item context. Kept here so `audio.rs` does
/// not need to know the field names of `BlockGroup`.
pub fn eventForItem(item: &str, context: ItemContext) -> Option<&'static str> {
    let group = groupForItem(item)?;
    let event = match context {
        ItemContext::Place => group.place,
        ItemContext::Step => group.step,
        ItemContext::Fall => group.fall,
        ItemContext::Hit => group.hit,
    };
    if event.is_empty() { None } else { Some(event) }
}

// -----------------------------------------------------------------------------
// Vanilla SoundType fallback for BlockItems
// -----------------------------------------------------------------------------
//
// Official `ItemStackSoundContext` starts from the block's own SoundType for a
// `BlockItem` (`BlockState.getSoundType()`), then lets the mod's custom block
// groups replace it and finally lets explicit item definitions win. The v0
// host ABI used here has no `block_state_sound` query, so blocks outside the
// generated custom groups previously fell all the way back to the configured
// item sound (every dropped dirt/stone/planks item sounded identical). The
// table below reproduces vanilla's SoundType families for common blocks; the
// `block_state_sound` host query can later replace it with exact game data.

#[derive(Clone, Copy)]
enum VanillaKind {
    Stone,
    Wood,
    Gravel,
    Grass,
    Sand,
    Wool,
    Glass,
    Metal,
    Snow,
    Anvil,
    Slime,
    Honey,
    Ladder,
    Bamboo,
    Scaffolding,
}

struct VanillaSound {
    step: &'static str,
    place: &'static str,
    fall: &'static str,
    hit: &'static str,
}

macro_rules! vanillaSound {
    ($name:literal) => {
        VanillaSound {
            step: concat!("minecraft:block.", $name, ".step"),
            place: concat!("minecraft:block.", $name, ".place"),
            fall: concat!("minecraft:block.", $name, ".fall"),
            hit: concat!("minecraft:block.", $name, ".hit"),
        }
    };
}

const STONE: VanillaSound = vanillaSound!("stone");
const WOOD: VanillaSound = vanillaSound!("wood");
const GRAVEL: VanillaSound = vanillaSound!("gravel");
const GRASS: VanillaSound = vanillaSound!("grass");
const SAND: VanillaSound = vanillaSound!("sand");
const WOOL: VanillaSound = vanillaSound!("wool");
const GLASS: VanillaSound = vanillaSound!("glass");
const METAL: VanillaSound = vanillaSound!("metal");
const SNOW: VanillaSound = vanillaSound!("snow");
const ANVIL: VanillaSound = vanillaSound!("anvil");
const SLIME: VanillaSound = vanillaSound!("slime_block");
const HONEY: VanillaSound = vanillaSound!("honey_block");
const LADDER: VanillaSound = vanillaSound!("ladder");
const BAMBOO: VanillaSound = vanillaSound!("bamboo");
const SCAFFOLDING: VanillaSound = vanillaSound!("scaffolding");

const WOOD_PREFIXES: &[&str] = &[
    "oak_",
    "spruce_",
    "birch_",
    "jungle_",
    "acacia_",
    "dark_oak_",
    "mangrove_",
    "cherry_",
    "pale_oak_",
    "bamboo_",
    "crimson_",
    "warped_",
];

const WOOD_WORDS: &[&str] = &[
    "planks",
    "log",
    "wood",
    "fence",
    "door",
    "trapdoor",
    "sign",
    "chest",
    "crafting_table",
    "barrel",
    "bookshelf",
    "lectern",
    "composter",
    "loom",
    "cartography_table",
    "fletching_table",
    "smithing_table",
    "grindstone",
    "note_block",
    "jukebox",
    "beehive",
    "bee_nest",
    "campfire",
    "banner",
    "torch",
    "ladder",
    "pumpkin",
    "melon",
    "mushroom_block",
    "mushroom_stem",
];

const STONE_WORDS: &[&str] = &[
    "stone",
    "cobble",
    "granite",
    "diorite",
    "andesite",
    "deepslate",
    "tuff",
    "calcite",
    "dripstone",
    "brick",
    "terracotta",
    "concrete",
    "ore",
    "furnace",
    "piston",
    "dispenser",
    "dropper",
    "observer",
    "lever",
    "repeater",
    "comparator",
    "magma",
    "obsidian",
    "basalt",
    "blackstone",
    "prismarine",
    "purpur",
    "end_",
    "netherrack",
    "quartz",
    "shulker",
    "beacon",
    "enchanting",
    "brewing",
    "spawner",
    "sculk",
    "respawn_anchor",
    "lodestone",
    "stonecutter",
    "glazed",
];

const GRASS_WORDS: &[&str] = &[
    "leaves",
    "sapling",
    "flower",
    "tulip",
    "dandelion",
    "poppy",
    "orchid",
    "allium",
    "bluet",
    "daisy",
    "sunflower",
    "lilac",
    "rose_bush",
    "peony",
    "azalea",
    "cornflower",
    "lily",
    "wither_rose",
    "fern",
    "grass",
    "moss",
    "vine",
    "kelp",
    "sugar_cane",
    "dead_bush",
    "hay_block",
    "wheat",
    "target",
    "mushroom",
    "roots",
    "sprouts",
    "lichen",
    "nylium",
    "wart",
];

const GRAVEL_BLOCKS: &[&str] = &[
    "dirt",
    "coarse_dirt",
    "rooted_dirt",
    "farmland",
    "clay",
    "gravel",
    "suspicious_gravel",
];

const GRASS_BLOCKS: &[&str] = &[
    "grass_block",
    "podzol",
    "mycelium",
    "dirt_path",
    "short_grass",
    "tall_grass",
    "large_fern",
    "brown_mushroom",
    "red_mushroom",
    "crimson_fungus",
    "warped_fungus",
    "crimson_roots",
    "warped_roots",
    "nether_sprouts",
    "weeping_vines",
    "twisting_vines",
];

fn containsAny(name: &str, words: &[&str]) -> bool {
    let mut i = 0;
    while i < words.len() {
        if util::containsStr(name, words[i]) {
            return true;
        }
        i += 1;
    }
    false
}

fn startsWithAny(name: &str, prefixes: &[&str]) -> bool {
    let mut i = 0;
    while i < prefixes.len() {
        if util::startsWith(name, prefixes[i]) {
            return true;
        }
        i += 1;
    }
    false
}

fn vanillaKind(name: &str) -> Option<VanillaKind> {
    if util::contains(&["anvil", "chipped_anvil", "damaged_anvil", "bell"], name) {
        return Some(VanillaKind::Anvil);
    }
    if util::eq(name, "slime_block") || util::eq(name, "honey_block") {
        return if util::eq(name, "slime_block") {
            Some(VanillaKind::Slime)
        } else {
            Some(VanillaKind::Honey)
        };
    }
    if util::contains(&["ladder", "scaffolding", "bamboo", "bamboo_sapling"], name) {
        return Some(match name.as_bytes()[0] {
            b'l' => VanillaKind::Ladder,
            b's' => VanillaKind::Scaffolding,
            _ => VanillaKind::Bamboo,
        });
    }
    if util::contains(GRAVEL_BLOCKS, name) {
        return Some(VanillaKind::Gravel);
    }
    if util::contains(GRASS_BLOCKS, name) {
        return Some(VanillaKind::Grass);
    }
    // Liquids, fire, portals and air have no SoundType item fallback worth
    // faking; leave them to the configured item sound.
    if util::contains(&["water", "lava", "fire", "air", "portal"], name) {
        return None;
    }
    if containsAny(name, &["wool", "carpet"]) || util::contains(&["cactus", "cake"], name) {
        return Some(VanillaKind::Wool);
    }
    if containsAny(name, &["glass"])
        || util::contains(
            &[
                "glowstone",
                "sea_lantern",
                "ice",
                "packed_ice",
                "blue_ice",
                "redstone_lamp",
            ],
            name,
        )
    {
        return Some(VanillaKind::Glass);
    }
    if util::contains(&["sand", "red_sand", "suspicious_sand", "soul_sand", "soul_soil"], name)
        || util::containsStr(name, "concrete_powder")
    {
        return Some(VanillaKind::Sand);
    }
    if util::containsStr(name, "snow") {
        return Some(VanillaKind::Snow);
    }
    if containsAny(name, GRASS_WORDS) {
        return Some(VanillaKind::Grass);
    }
    if util::endsWith(name, "_ore") {
        return Some(VanillaKind::Stone);
    }
    if util::startsWith(name, "iron_")
        || util::startsWith(name, "gold_")
        || util::startsWith(name, "diamond_")
        || util::startsWith(name, "emerald_")
        || util::startsWith(name, "netherite_")
        || util::startsWith(name, "copper_")
        || util::startsWith(name, "waxed_")
        || util::startsWith(name, "raw_")
        || util::contains(
            &[
                "hopper",
                "cauldron",
                "water_cauldron",
                "lava_cauldron",
                "powder_snow_cauldron",
                "chain",
                "lantern",
                "soul_lantern",
                "rail",
                "powered_rail",
                "detector_rail",
                "activator_rail",
                "heavy_core",
                "light_weighted_pressure_plate",
                "heavy_weighted_pressure_plate",
            ],
            name,
        )
        || util::containsStr(name, "copper")
    {
        return Some(VanillaKind::Metal);
    }
    if startsWithAny(name, WOOD_PREFIXES) || containsAny(name, WOOD_WORDS) {
        return Some(VanillaKind::Wood);
    }
    if containsAny(name, STONE_WORDS) {
        return Some(VanillaKind::Stone);
    }
    None
}

/// Vanilla `BlockState.getSoundType()` fallback event for a `BlockItem` id.
/// Used only after explicit item definitions and the mod's custom block groups
/// both miss; non-block items return None and keep the configured sound.
pub fn vanillaEventForItem(item: &str, context: ItemContext) -> Option<&'static str> {
    let name = util::stripPrefix(item, "minecraft:")?;
    let kind = vanillaKind(name)?;
    let sound = match kind {
        VanillaKind::Stone => &STONE,
        VanillaKind::Wood => &WOOD,
        VanillaKind::Gravel => &GRAVEL,
        VanillaKind::Grass => &GRASS,
        VanillaKind::Sand => &SAND,
        VanillaKind::Wool => &WOOL,
        VanillaKind::Glass => &GLASS,
        VanillaKind::Metal => &METAL,
        VanillaKind::Snow => &SNOW,
        VanillaKind::Anvil => &ANVIL,
        VanillaKind::Slime => &SLIME,
        VanillaKind::Honey => &HONEY,
        VanillaKind::Ladder => &LADDER,
        VanillaKind::Bamboo => &BAMBOO,
        VanillaKind::Scaffolding => &SCAFFOLDING,
    };
    Some(match context {
        ItemContext::Step => sound.step,
        ItemContext::Place => sound.place,
        ItemContext::Fall => sound.fall,
        ItemContext::Hit => sound.hit,
    })
}

/// Writes the group's event for `cause` into `out`; returns false when the mod
/// leaves the vanilla sound alone (disabled, unknown block, liquid, unknown
/// cause, or null out pointer).
pub fn soundType(block: &str, tag: &str, cause: u32, out: *mut SoundDefOut) -> bool {
    // The baseline bridge does NOT enter a HostGuard for `block.sound_type`
    // (only `block.play_hit_sound` does), so this hook must never call a host
    // function. It only reads the atomic config cache and writes `out`.
    if config::blocksDisabled() || out.is_null() {
        return false;
    }
    let Some(group) = findGroup(block, tag) else {
        return false;
    };
    let event = match cause {
        CAUSE_STEP => group.step,
        CAUSE_FALL => group.fall,
        CAUSE_PLACE => group.place,
        CAUSE_BREAK => group.break_sound,
        CAUSE_DIG => group.hit,
        _ => return false,
    };
    if event.is_empty() {
        return false;
    }
    let out = unsafe { &mut *out };
    out.event = event.as_ptr();
    out.event_len = event.len();
    // SoundType pitch/volume are passed through raw; Horizon applies the same
    // per-cause volume/pitch scaling as vanilla when it plays the event.
    out.pitch = group.pitch;
    out.volume = group.volume;
    true
}

/// The hit while a block is mined: plays the group's hit sound and returns
/// true (cancel the vanilla hit sound).
///
/// Horizon's `Game::play_mining_hit_sound` plays the base-state `hit` sound at
/// `pitch * 0.5` and `volume = (volume + 1.0) / 8.0`; cancelling the hook must
/// reproduce that scaling for the custom group (and does not apply
/// `globalVolume`, just like official block sounds).
pub fn playHitSound(block: &str, tag: &str) -> bool {
    if config::blocksDisabled() || !ffi::enabled() {
        return false;
    }
    let Some(group) = findGroup(block, tag) else {
        return false;
    };
    if group.hit.is_empty() {
        return false;
    }
    let pitch = group.pitch * 0.5;
    let volume = (group.volume + 1.0) / 8.0;
    audio::playRaw(group.hit, pitch, volume, true);
    true
}

/// Convenience for tests: the event written for a block/cause.
#[cfg(test)]
pub fn eventFor(block: &str, tag: &str, cause: u32) -> Option<&'static str> {
    let mut out = SoundDefOut {
        event: core::ptr::null(),
        event_len: 0,
        pitch: 0.0,
        volume: 0.0,
    };
    if soundType(block, tag, cause, &mut out) {
        Some(unsafe { ffi::strFromRaw(out.event, out.event_len) })
    } else {
        None
    }
}

/// Convenience for tests: the full definition written for a block/cause.
#[cfg(test)]
pub fn defFor(block: &str, tag: &str, cause: u32) -> Option<(&'static str, f32, f32)> {
    let mut out = SoundDefOut {
        event: core::ptr::null(),
        event_len: 0,
        pitch: 0.0,
        volume: 0.0,
    };
    if soundType(block, tag, cause, &mut out) {
        Some((
            unsafe { ffi::strFromRaw(out.event, out.event_len) },
            out.pitch,
            out.volume,
        ))
    } else {
        None
    }
}
