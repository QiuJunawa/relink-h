//! No_std mock host for `graft-*` ABI functions.
//!
//! Purpose:
//! - unit tests for `graft-api` can link without Horizon;
//! - `templates/synthetic-baseline` exports every `graft_*` symbol so `relink-h build` can
//!   resolve a real Graft-shaped mod object into `.relink`;
//! - it is a reference for the real Horizon bridge adapter (replace storage with Horizon APIs).
//!
//! It keeps only counters and one subscriber; it is not a game runtime.

#![no_std]

use core::ffi::c_void;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering};

use graft_abi::*;

static TOTAL_CALLS: AtomicU32 = AtomicU32::new(0);
static CHAT_LEN: AtomicU32 = AtomicU32::new(0);
static DEBUG_LEN: AtomicU32 = AtomicU32::new(0);
static REGISTER_COUNT: AtomicU32 = AtomicU32::new(0);
static KEY_REGISTER_COUNT: AtomicU32 = AtomicU32::new(0);
static KEY_PRESSED: AtomicU32 = AtomicU32::new(0);
static SETTING_RENDER_DISTANCE: AtomicU32 = AtomicU32::new(0);
static SUB_ACTIVE: AtomicU32 = AtomicU32::new(0);
static SUB_KIND: AtomicU32 = AtomicU32::new(0);
static SUB_CALLBACK: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());
static SUB_USER: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

const MAX_REGISTRY: usize = 256;
const MAX_ATTACHMENTS: usize = 128;
const EMPTY_ENTRY: RegistryEntry = RegistryEntry::new(
    RegistryKind::NetworkChannel,
    Ident::empty(),
    Ident::empty(),
);

struct RegistryStore {
    entries: UnsafeCell<[RegistryEntry; MAX_REGISTRY]>,
    len: AtomicU32,
}

// The mock host is only used by single-threaded tests (serialized by TEST_LOCK) and by the
// synthetic game loop; all mutations happen on the game thread in real gameplay.
unsafe impl Sync for RegistryStore {}

impl RegistryStore {
    const fn new() -> Self {
        Self {
            entries: UnsafeCell::new([EMPTY_ENTRY; MAX_REGISTRY]),
            len: AtomicU32::new(0),
        }
    }

    fn reset(&self) {
        self.len.store(0, Ordering::Relaxed);
    }

    fn len(&self) -> u32 {
        self.len.load(Ordering::Relaxed)
    }

    fn same_slot(kind: u32, a: &RegistryEntry, b: &RegistryEntry) -> bool {
        if a.kind != kind {
            return false;
        }
        if kind == RegistryKind::Tag as u32 || kind == RegistryKind::CreativeTabItem as u32 {
            a.id == b.id && a.key == b.key
        } else {
            a.id == b.id
        }
    }

    fn find_index(&self, kind: u32, id: &Ident) -> i32 {
        let n = self.len() as usize;
        let base = self.entries.get() as *const RegistryEntry;
        let mut i = 0usize;
        while i < n {
            let e = unsafe { &*base.add(i) };
            if e.kind == kind && &e.id == id {
                return i as i32;
            }
            i += 1;
        }
        -1
    }

    fn push(&self, entry: RegistryEntry) -> GraftStatus {
        let n = self.len() as usize;
        if n >= MAX_REGISTRY {
            return GraftStatus::InternalError;
        }
        let base = self.entries.get() as *mut RegistryEntry;
        let mut i = 0usize;
        while i < n {
            let existing = unsafe { &*base.add(i) };
            if Self::same_slot(entry.kind, existing, &entry) {
                return GraftStatus::AlreadyExists;
            }
            i += 1;
        }
        unsafe { base.add(n).write(entry) };
        self.len.store((n + 1) as u32, Ordering::Relaxed);
        GraftStatus::Ok
    }

    unsafe fn entry_mut(&self, index: usize) -> &mut RegistryEntry {
        unsafe { &mut *(self.entries.get() as *mut RegistryEntry).add(index) }
    }
}

#[derive(Clone, Copy)]
struct AttachmentSlot {
    target: AttachmentRef,
    value: i64,
    blob_len: u32,
    blob: [u8; ATTACHMENT_BLOB_MAX],
}

const EMPTY_ATTACHMENT: AttachmentSlot = AttachmentSlot {
    target: AttachmentRef {
        target_kind: 0,
        reserved: 0,
        target_id: 0,
        generation: 0,
        reserved2: 0,
        attachment: Ident::empty(),
    },
    value: 0,
    blob_len: 0,
    blob: [0u8; ATTACHMENT_BLOB_MAX],
};

struct AttachmentStore {
    slots: UnsafeCell<[AttachmentSlot; MAX_ATTACHMENTS]>,
    len: AtomicU32,
}

unsafe impl Sync for AttachmentStore {}

impl AttachmentStore {
    const fn new() -> Self {
        Self {
            slots: UnsafeCell::new([EMPTY_ATTACHMENT; MAX_ATTACHMENTS]),
            len: AtomicU32::new(0),
        }
    }

    fn reset(&self) {
        self.len.store(0, Ordering::Relaxed);
    }

    fn len(&self) -> u32 {
        self.len.load(Ordering::Relaxed)
    }

    fn key_eq(a: &AttachmentRef, b: &AttachmentRef) -> bool {
        a.target_kind == b.target_kind
            && a.target_id == b.target_id
            && a.generation == b.generation
            && a.attachment == b.attachment
    }

    fn find_index(&self, target: &AttachmentRef) -> i32 {
        let n = self.len() as usize;
        let base = self.slots.get() as *const AttachmentSlot;
        let mut i = 0usize;
        while i < n {
            let slot = unsafe { &*base.add(i) };
            if Self::key_eq(&slot.target, target) {
                return i as i32;
            }
            i += 1;
        }
        -1
    }

    fn set(&self, target: AttachmentRef, value: i64) -> GraftStatus {
        let idx = self.find_index(&target);
        if idx >= 0 {
            let base = self.slots.get() as *mut AttachmentSlot;
            unsafe { (*base.add(idx as usize)).value = value };
            return GraftStatus::Ok;
        }
        let n = self.len() as usize;
        if n >= MAX_ATTACHMENTS {
            return GraftStatus::InternalError;
        }
        let mut slot = EMPTY_ATTACHMENT;
        slot.target = target;
        slot.value = value;
        let base = self.slots.get() as *mut AttachmentSlot;
        unsafe { base.add(n).write(slot) };
        self.len.store((n + 1) as u32, Ordering::Relaxed);
        GraftStatus::Ok
    }

    fn get(&self, target: &AttachmentRef) -> Option<i64> {
        let idx = self.find_index(target);
        if idx < 0 {
            return None;
        }
        let base = self.slots.get() as *const AttachmentSlot;
        Some(unsafe { (*base.add(idx as usize)).value })
    }

    fn set_blob(&self, target: AttachmentRef, data: &[u8]) -> GraftStatus {
        if data.len() > ATTACHMENT_BLOB_MAX {
            return GraftStatus::BufferTooSmall;
        }
        let idx = self.find_index(&target);
        if idx >= 0 {
            let base = self.slots.get() as *mut AttachmentSlot;
            let slot = unsafe { &mut *base.add(idx as usize) };
            slot.blob_len = data.len() as u32;
            slot.blob = [0u8; ATTACHMENT_BLOB_MAX];
            unsafe {
                core::ptr::copy_nonoverlapping(
                    data.as_ptr(),
                    slot.blob.as_mut_ptr(),
                    data.len(),
                );
            }
            return GraftStatus::Ok;
        }
        let n = self.len() as usize;
        if n >= MAX_ATTACHMENTS {
            return GraftStatus::InternalError;
        }
        let mut slot = EMPTY_ATTACHMENT;
        slot.target = target;
        slot.blob_len = data.len() as u32;
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), slot.blob.as_mut_ptr(), data.len());
        }
        let base = self.slots.get() as *mut AttachmentSlot;
        unsafe { base.add(n).write(slot) };
        self.len.store((n + 1) as u32, Ordering::Relaxed);
        GraftStatus::Ok
    }

    fn get_blob(&self, target: &AttachmentRef) -> Option<(u32, [u8; ATTACHMENT_BLOB_MAX])> {
        let idx = self.find_index(target);
        if idx < 0 {
            return None;
        }
        let base = self.slots.get() as *const AttachmentSlot;
        let slot = unsafe { &*base.add(idx as usize) };
        if slot.blob_len == 0 {
            return None;
        }
        Some((slot.blob_len, slot.blob))
    }
}

static REGISTRY: RegistryStore = RegistryStore::new();
static ATTACHMENTS: AttachmentStore = AttachmentStore::new();

const MAX_ENTITIES: u32 = 64;
const MAX_BLOCKS: usize = 128;
const MAX_ENTITY_TAGS: usize = 8;
const FIRST_MOCK_ENTITY_ID: u64 = 1000;

#[derive(Clone, Copy)]
struct MockEntity {
    handle: EntityRef,
    entity_type: Ident,
    x: f64,
    y: f64,
    z: f64,
    vx: f64,
    vy: f64,
    vz: f64,
    yaw: f32,
    pitch: f32,
    half_width: f32,
    health: f32,
    flags: u32,
    name: [u8; SHORT_NAME_MAX],
    name_len: u32,
    tag_count: u32,
    tag_lens: [u32; MAX_ENTITY_TAGS],
    tags: [[u8; ENTITY_TAG_MAX]; MAX_ENTITY_TAGS],
}

const EMPTY_ENTITY: MockEntity = MockEntity {
    handle: EntityRef::empty(),
    entity_type: Ident::empty(),
    x: 0.0,
    y: 0.0,
    z: 0.0,
    vx: 0.0,
    vy: 0.0,
    vz: 0.0,
    yaw: 0.0,
    pitch: 0.0,
    half_width: 0.25,
    health: 20.0,
    flags: 0,
    name: [0u8; SHORT_NAME_MAX],
    name_len: 0,
    tag_count: 0,
    tag_lens: [0u32; MAX_ENTITY_TAGS],
    tags: [[0u8; ENTITY_TAG_MAX]; MAX_ENTITY_TAGS],
};

struct EntityStore {
    slots: UnsafeCell<[MockEntity; MAX_ENTITIES as usize]>,
    len: UnsafeCell<u32>,
    next_id: UnsafeCell<u64>,
}

// Mock host access is serialized on the game/test thread.
unsafe impl Sync for EntityStore {}

impl EntityStore {
    const fn new() -> Self {
        Self {
            slots: UnsafeCell::new([EMPTY_ENTITY; MAX_ENTITIES as usize]),
            len: UnsafeCell::new(0),
            next_id: UnsafeCell::new(FIRST_MOCK_ENTITY_ID),
        }
    }

    fn reset(&self) {
        unsafe {
            *self.len.get() = 0;
            *self.next_id.get() = FIRST_MOCK_ENTITY_ID;
        }
    }

    fn len(&self) -> u32 {
        unsafe { *self.len.get() }
    }

    fn find_index(&self, handle: &EntityRef) -> i32 {
        let base = self.slots.get() as *const MockEntity;
        let len = self.len();
        let mut i = 0u32;
        while i < len {
            let e = unsafe { &*base.add(i as usize) };
            if e.handle.id == handle.id
                && (handle.generation == 0 || e.handle.generation == handle.generation)
            {
                return i as i32;
            }
            i += 1;
        }
        -1
    }

    fn get(&self, handle: &EntityRef) -> Option<MockEntity> {
        let idx = self.find_index(handle);
        if idx < 0 {
            return None;
        }
        let base = self.slots.get() as *const MockEntity;
        Some(unsafe { *base.add(idx as usize) })
    }

    fn spawn(&self, entity_type: Ident, x: f64, y: f64, z: f64) -> Option<EntityRef> {
        let len = self.len();
        if len >= MAX_ENTITIES {
            return None;
        }
        let id = unsafe { *self.next_id.get() };
        unsafe { *self.next_id.get() = id + 1; }
        let handle = EntityRef {
            id,
            generation: 1,
            reserved: 0,
        };
        let mut slot = EMPTY_ENTITY;
        slot.handle = handle;
        slot.entity_type = entity_type;
        slot.x = x;
        slot.y = y;
        slot.z = z;
        slot.flags = EntityStateFlags::ALIVE;
        let base = self.slots.get() as *mut MockEntity;
        unsafe { base.add(len as usize).write(slot) };
        unsafe { *self.len.get() = len + 1; }
        Some(handle)
    }

    fn update<F: FnOnce(&mut MockEntity)>(&self, handle: &EntityRef, f: F) -> bool {
        let idx = self.find_index(handle);
        if idx < 0 {
            return false;
        }
        let base = self.slots.get() as *mut MockEntity;
        let e = unsafe { &mut *base.add(idx as usize) };
        f(e);
        true
    }

    fn tag_index(e: &MockEntity, tag: &[u8]) -> Option<usize> {
        let n = e.tag_count as usize;
        let lens = e.tag_lens.as_ptr();
        let tags = e.tags.as_ptr();
        let mut i = 0usize;
        while i < n {
            // Safety: tag_count and tag_lens are only mutated through this store.
            let len = unsafe { lens.add(i).read() } as usize;
            let stored = unsafe {
                core::slice::from_raw_parts(tags.add(i) as *const u8, len)
            };
            if len == tag.len() && stored == tag {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn add_tag(&self, handle: &EntityRef, tag: &[u8]) -> GraftStatus {
        let idx = self.find_index(handle);
        if idx < 0 {
            return GraftStatus::NotFound;
        }
        let base = self.slots.get() as *mut MockEntity;
        let e = unsafe { &mut *base.add(idx as usize) };
        if Self::tag_index(e, tag).is_some() {
            return GraftStatus::Ok;
        }
        let count = e.tag_count as usize;
        if count >= MAX_ENTITY_TAGS || tag.len() > ENTITY_TAG_MAX {
            return GraftStatus::InternalError;
        }
        unsafe {
            e.tag_lens.as_mut_ptr().add(count).write(tag.len() as u32);
            let dst = e.tags.as_mut_ptr().add(count) as *mut u8;
            core::ptr::write_bytes(dst, 0, ENTITY_TAG_MAX);
            core::ptr::copy_nonoverlapping(tag.as_ptr(), dst, tag.len());
        }
        e.tag_count = (count + 1) as u32;
        GraftStatus::Ok
    }

    fn remove_tag(&self, handle: &EntityRef, tag: &[u8]) -> GraftStatus {
        let idx = self.find_index(handle);
        if idx < 0 {
            return GraftStatus::NotFound;
        }
        let base = self.slots.get() as *mut MockEntity;
        let e = unsafe { &mut *base.add(idx as usize) };
        let Some(slot) = Self::tag_index(e, tag) else {
            return GraftStatus::Ok;
        };
        let last = e.tag_count as usize - 1;
        unsafe {
            let lens = e.tag_lens.as_mut_ptr();
            let tags = e.tags.as_mut_ptr();
            if slot != last {
                lens.add(slot).write(lens.add(last).read());
                core::ptr::copy_nonoverlapping(tags.add(last), tags.add(slot), 1);
            }
            lens.add(last).write(0);
            core::ptr::write_bytes(tags.add(last), 0, 1);
        }
        e.tag_count = last as u32;
        GraftStatus::Ok
    }

    fn has_tag(&self, handle: &EntityRef, tag: &[u8]) -> Option<bool> {
        let e = self.get(handle)?;
        Some(Self::tag_index(&e, tag).is_some())
    }

    fn query(
        &self,
        entity_type: Option<&Ident>,
        bounds: Option<(f64, f64, f64, f64, f64, f64)>,
        tag: Option<&[u8]>,
    ) -> (u32, bool, [EntityRef; ENTITY_QUERY_LIMIT]) {
        let mut out = [EntityRef::empty(); ENTITY_QUERY_LIMIT];
        let mut count = 0u32;
        let mut truncated = false;
        let base = self.slots.get() as *const MockEntity;
        let len = self.len();
        let mut i = 0u32;
        while i < len {
            let e = unsafe { &*base.add(i as usize) };
            if (e.flags & EntityStateFlags::ALIVE) == 0
                || (e.flags & EntityStateFlags::REMOVED) != 0
            {
                i += 1;
                continue;
            }
            if let Some(wanted) = entity_type {
                if &e.entity_type != wanted {
                    i += 1;
                    continue;
                }
            }
            if let Some((min_x, min_y, min_z, max_x, max_y, max_z)) = bounds {
                if e.x < min_x || e.x > max_x
                    || e.y < min_y || e.y > max_y
                    || e.z < min_z || e.z > max_z
                {
                    i += 1;
                    continue;
                }
            }
            if let Some(wanted_tag) = tag {
                if Self::tag_index(e, wanted_tag).is_none() {
                    i += 1;
                    continue;
                }
            }
            if count < ENTITY_QUERY_LIMIT as u32 {
                unsafe { out.as_mut_ptr().add(count as usize).write(e.handle) };
                count += 1;
            } else {
                truncated = true;
            }
            i += 1;
        }
        (count, truncated, out)
    }
}

#[derive(Clone, Copy)]
struct MockBlock {
    x: i32,
    y: i32,
    z: i32,
    block: Ident,
    flags: u32,
}

const EMPTY_BLOCK: MockBlock = MockBlock {
    x: 0,
    y: 0,
    z: 0,
    block: Ident::empty(),
    flags: 0,
};

struct BlockStore {
    slots: UnsafeCell<[MockBlock; MAX_BLOCKS]>,
    len: UnsafeCell<u32>,
}

unsafe impl Sync for BlockStore {}

impl BlockStore {
    const fn new() -> Self {
        Self {
            slots: UnsafeCell::new([EMPTY_BLOCK; MAX_BLOCKS]),
            len: UnsafeCell::new(0),
        }
    }

    fn reset(&self) {
        unsafe { *self.len.get() = 0; }
    }

    fn get(&self, x: i32, y: i32, z: i32) -> Option<(Ident, u32)> {
        let base = self.slots.get() as *const MockBlock;
        let len = unsafe { *self.len.get() };
        let mut i = 0u32;
        while i < len {
            let b = unsafe { &*base.add(i as usize) };
            if b.x == x && b.y == y && b.z == z {
                return Some((b.block, b.flags));
            }
            i += 1;
        }
        None
    }

    fn set(&self, x: i32, y: i32, z: i32, block: Ident, flags: u32) -> bool {
        let base = self.slots.get() as *mut MockBlock;
        let len = unsafe { *self.len.get() };
        let mut i = 0u32;
        while i < len {
            let b = unsafe { &mut *base.add(i as usize) };
            if b.x == x && b.y == y && b.z == z {
                b.block = block;
                b.flags = flags;
                return true;
            }
            i += 1;
        }
        if len as usize >= MAX_BLOCKS {
            return false;
        }
        let slot = MockBlock { x, y, z, block, flags };
        unsafe { base.add(len as usize).write(slot) };
        unsafe { *self.len.get() = len + 1; }
        true
    }
}

struct BorderState {
    values: UnsafeCell<[f64; 3]>,
}

unsafe impl Sync for BorderState {}

impl BorderState {
    const fn new() -> Self {
        Self { values: UnsafeCell::new([0.0, 0.0, 256.0]) }
    }
    fn reset(&self) {
        unsafe { *self.values.get() = [0.0, 0.0, 256.0] };
    }
    fn set(&self, center_x: f64, center_z: f64, size: f64) {
        unsafe { *self.values.get() = [center_x, center_z, size] };
    }
    fn get(&self) -> [f64; 3] {
        unsafe { *self.values.get() }
    }
}

static ENTITIES: EntityStore = EntityStore::new();
static BLOCKS: BlockStore = BlockStore::new();
static BORDER: BorderState = BorderState::new();

fn mock_floor_i32(v: f64) -> i32 {
    let t = v as i32;
    if v < t as f64 { t - 1 } else { t }
}

fn mock_block_flags(block: &Ident) -> u32 {
    if ident_eq(block, b"minecraft", b"water") || ident_eq(block, b"minecraft", b"bubble_column") {
        BlockStateFlags::LIQUID | BlockStateFlags::WATER
    } else if ident_eq(block, b"minecraft", b"air")
        || ident_eq(block, b"minecraft", b"cave_air")
        || ident_eq(block, b"minecraft", b"void_air")
    {
        BlockStateFlags::AIR
    } else if ident_eq(block, b"minecraft", b"lava") {
        BlockStateFlags::LIQUID | BlockStateFlags::LAVA
    } else {
        BlockStateFlags::SOLID
    }
}

fn hit() {
    TOTAL_CALLS.fetch_add(1, Ordering::Relaxed);
}

fn valid_ident(id: &Ident) -> bool {
    id.validate().is_ok()
}

fn ident_eq(id: &Ident, ns: &[u8], path: &[u8]) -> bool {
    id.namespace_len as usize == ns.len()
        && id.path_len as usize == path.len()
        && id.namespace_bytes() == ns
        && id.path_bytes() == path
}

fn copy_bytes(dst: &mut [u8], src: &[u8]) -> u32 {
    let mut i = 0usize;
    while i < src.len() && i < dst.len() {
        dst[i] = src[i];
        i += 1;
    }
    src.len() as u32
}

/// Clears all mock state between tests.
pub fn reset() {
    TOTAL_CALLS.store(0, Ordering::Relaxed);
    CHAT_LEN.store(0, Ordering::Relaxed);
    DEBUG_LEN.store(0, Ordering::Relaxed);
    REGISTER_COUNT.store(0, Ordering::Relaxed);
    KEY_REGISTER_COUNT.store(0, Ordering::Relaxed);
    KEY_PRESSED.store(0, Ordering::Relaxed);
    SETTING_RENDER_DISTANCE.store(0, Ordering::Relaxed);
    SUB_ACTIVE.store(0, Ordering::Relaxed);
    SUB_KIND.store(0, Ordering::Relaxed);
    SUB_CALLBACK.store(core::ptr::null_mut(), Ordering::Relaxed);
    SUB_USER.store(core::ptr::null_mut(), Ordering::Relaxed);
    REGISTRY.reset();
    ATTACHMENTS.reset();
    ENTITIES.reset();
    BLOCKS.reset();
    BORDER.reset();
}

/// Forces all `#[no_mangle]` host functions into the baseline link unit.
pub fn install() {
    let fns: [*mut (); 26] = [
        graft_current_player as *mut (),
        graft_current_world as *mut (),
        graft_player_info as *mut (),
        graft_entity_info as *mut (),
        graft_world_info as *mut (),
        graft_player_set_health as *mut (),
        graft_player_set_game_mode as *mut (),
        graft_chat_send as *mut (),
        graft_debug_overlay_line as *mut (),
        graft_key_register as *mut (),
        graft_key_is_pressed as *mut (),
        graft_subscribe as *mut (),
        graft_unsubscribe as *mut (),
        graft_setting_set_bool as *mut (),
        graft_setting_get_bool as *mut (),
        graft_register_block as *mut (),
        graft_register_item as *mut (),
        graft_register_entity_type as *mut (),
        graft_register_biome as *mut (),
        graft_register_dimension as *mut (),
        graft_register_villager_profession as *mut (),
        graft_register_sound as *mut (),
        graft_gui_register_screen as *mut (),
        graft_shader_register as *mut (),
        graft_audio_play as *mut (),
        graft_host_call as *mut (),
    ];
    core::hint::black_box(fns);
}

/// C entry point for synthetic baselines so the mock host object is retained by the linker.
#[unsafe(no_mangle)]
pub extern "C" fn graft_mock_host_install() {
    install();
}

pub fn total_calls() -> u32 {
    TOTAL_CALLS.load(Ordering::Relaxed)
}
pub fn last_chat_len() -> u32 {
    CHAT_LEN.load(Ordering::Relaxed)
}
pub fn last_debug_len() -> u32 {
    DEBUG_LEN.load(Ordering::Relaxed)
}
pub fn registration_count() -> u32 {
    REGISTER_COUNT.load(Ordering::Relaxed)
}
pub fn key_register_count() -> u32 {
    KEY_REGISTER_COUNT.load(Ordering::Relaxed)
}
pub fn subscriber_count() -> u32 {
    SUB_ACTIVE.load(Ordering::Relaxed)
}
pub fn set_key_pressed(pressed: bool) {
    KEY_PRESSED.store(pressed as u32, Ordering::Relaxed);
}

/// Configures the mock world border (used by simulation tests).
pub fn set_world_border(center_x: f64, center_z: f64, size: f64) {
    BORDER.set(center_x, center_z, size);
}

/// Sets the mock on-ground flag for an entity (no physics simulation in the mock host).
pub fn set_entity_on_ground(entity: EntityRef, on_ground: bool) {
    ENTITIES.update(&entity, |e| {
        if on_ground {
            e.flags |= EntityStateFlags::ON_GROUND;
        } else {
            e.flags &= !EntityStateFlags::ON_GROUND;
        }
    });
}

/// Number of live mock entities (test helper).
pub fn entity_count() -> u32 {
    ENTITIES.len()
}

/// Fires a synthetic chat event to the current subscriber, if any.
pub fn fire_chat(text: &[u8]) -> bool {
    if SUB_ACTIVE.load(Ordering::Relaxed) == 0
        || SUB_KIND.load(Ordering::Relaxed) != EventKind::ChatMessage as u32
    {
        return false;
    }
    let ptr = SUB_CALLBACK.load(Ordering::Relaxed);
    if ptr.is_null() {
        return false;
    }
    let mut payload = EventPayload {
        kind: EventKind::ChatMessage,
        flags: 0,
        world: WorldRef::empty(),
        entity: EntityRef::empty(),
        key_binding: KeyBindingId { id: 0 },
        reserved_u32: 0,
        value: 0,
        text: [0u8; EVENT_TEXT_MAX],
        text_len: 0,
        reserved_u32_tail: 0,
    };
    payload.text_len = copy_bytes(&mut payload.text, text);
    let user = SUB_USER.load(Ordering::Relaxed);
    // Safety: subscriber registered an `EventCallback`-compatible pointer.
    let cb: EventCallback = unsafe { core::mem::transmute(ptr) };
    unsafe { cb(&payload, user) };
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_current_player(out: *mut PlayerRef) -> GraftStatus {
    hit();
    if out.is_null() {
        return GraftStatus::InvalidArgument;
    }
    // Safety: pointer was checked non-null.
    unsafe {
        out.write(PlayerRef::from_entity(EntityRef {
            id: 1,
            generation: 1,
            reserved: 0,
        }));
    }
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_current_world(out: *mut WorldRef) -> GraftStatus {
    hit();
    if out.is_null() {
        return GraftStatus::InvalidArgument;
    }
    unsafe {
        out.write(WorldRef {
            id: 1,
            generation: 1,
            reserved: 0,
        });
    }
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_player_info(player: PlayerRef, out: *mut PlayerInfo) -> GraftStatus {
    hit();
    if out.is_null() || player.entity.id == 0 {
        return if out.is_null() {
            GraftStatus::InvalidArgument
        } else {
            GraftStatus::NotFound
        };
    }
    let mut info = PlayerInfo {
        handle: player,
        name: [0u8; SHORT_NAME_MAX],
        name_len: 0,
        game_mode: 1,
        health: 20.0,
        x: 1.5,
        y: 64.0,
        z: -3.25,
        flags: 0,
        reserved: 0,
    };
    info.name_len = copy_bytes(&mut info.name, b"Steve");
    unsafe { out.write(info) };
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_entity_info(entity: EntityRef, out: *mut EntityInfo) -> GraftStatus {
    hit();
    if out.is_null() {
        return GraftStatus::InvalidArgument;
    }
    if entity.id == 0 {
        return GraftStatus::NotFound;
    }
    let info = if let Some(e) = ENTITIES.get(&entity) {
        let mut info = EntityInfo {
            handle: entity,
            entity_type: e.entity_type,
            name: [0u8; SHORT_NAME_MAX],
            name_len: 0,
            health: e.health,
            x: e.x,
            y: e.y,
            z: e.z,
            flags: e.flags,
            reserved: 0,
        };
        info.name_len = e.name_len;
        info.name = e.name;
        info
    } else {
        let mut info = EntityInfo {
            handle: entity,
            entity_type: Ident::new("minecraft", "zombie"),
            name: [0u8; SHORT_NAME_MAX],
            name_len: 0,
            health: 20.0,
            x: 4.0,
            y: 64.0,
            z: 2.0,
            flags: EntityStateFlags::ALIVE,
            reserved: 0,
        };
        info.name_len = copy_bytes(&mut info.name, b"Zombie");
        info
    };
    unsafe { out.write(info) };
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_world_info(world: WorldRef, out: *mut WorldInfo) -> GraftStatus {
    hit();
    if out.is_null() {
        return GraftStatus::InvalidArgument;
    }
    if world.id == 0 {
        return GraftStatus::NotFound;
    }
    unsafe {
        out.write(WorldInfo {
            handle: world,
            dimension: Ident::new("minecraft", "overworld"),
            day_time: 1000,
            flags: 0,
            reserved: 0,
        });
    }
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_player_set_health(player: PlayerRef, _health: f32) -> GraftStatus {
    hit();
    if player.entity.id == 0 {
        GraftStatus::NotFound
    } else {
        GraftStatus::Ok
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_player_set_game_mode(player: PlayerRef, _mode: u32) -> GraftStatus {
    hit();
    if player.entity.id == 0 {
        GraftStatus::NotFound
    } else {
        GraftStatus::Ok
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_chat_send(ptr: *const u8, len: usize, channel: u32) -> GraftStatus {
    hit();
    if ptr.is_null() && len != 0 {
        return GraftStatus::InvalidArgument;
    }
    if channel > 2 || len > 4096 {
        return GraftStatus::InvalidArgument;
    }
    CHAT_LEN.store(len as u32, Ordering::Relaxed);
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_debug_overlay_line(ptr: *const u8, len: usize) -> GraftStatus {
    hit();
    if ptr.is_null() && len != 0 {
        return GraftStatus::InvalidArgument;
    }
    if len > 1024 {
        return GraftStatus::InvalidArgument;
    }
    DEBUG_LEN.store(len as u32, Ordering::Relaxed);
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_key_register(
    desc: *const KeyBindingDesc,
    out: *mut KeyBindingId,
) -> GraftStatus {
    hit();
    if desc.is_null() || out.is_null() {
        return GraftStatus::InvalidArgument;
    }
    let d = unsafe { &*desc };
    if !valid_ident(&d.id)
        || d.translation_len as usize > SHORT_NAME_MAX
        || d.category_len as usize > 32
    {
        return GraftStatus::InvalidArgument;
    }
    let n = KEY_REGISTER_COUNT.fetch_add(1, Ordering::Relaxed);
    unsafe { out.write(KeyBindingId { id: n + 1 }) };
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_key_is_pressed(_key: KeyBindingId) -> u32 {
    hit();
    KEY_PRESSED.load(Ordering::Relaxed)
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_subscribe(
    kind: EventKind,
    _priority: i32,
    callback: EventCallback,
    user_data: *mut c_void,
    out: *mut SubscriptionId,
) -> GraftStatus {
    hit();
    if out.is_null() {
        return GraftStatus::InvalidArgument;
    }
    SUB_ACTIVE.store(1, Ordering::Relaxed);
    SUB_KIND.store(kind as u32, Ordering::Relaxed);
    SUB_CALLBACK.store(callback as *mut (), Ordering::Relaxed);
    SUB_USER.store(user_data, Ordering::Relaxed);
    unsafe { out.write(SubscriptionId { id: 1 }) };
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_unsubscribe(sub: SubscriptionId) -> GraftStatus {
    hit();
    if sub.id != 1 || SUB_ACTIVE.load(Ordering::Relaxed) == 0 {
        return GraftStatus::NotFound;
    }
    SUB_ACTIVE.store(0, Ordering::Relaxed);
    SUB_CALLBACK.store(core::ptr::null_mut(), Ordering::Relaxed);
    SUB_USER.store(core::ptr::null_mut(), Ordering::Relaxed);
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_setting_set_bool(id: *const Ident, value: u32) -> GraftStatus {
    hit();
    if id.is_null() {
        return GraftStatus::InvalidArgument;
    }
    let id = unsafe { &*id };
    if !ident_eq(id, b"options", b"renderDistance") {
        return GraftStatus::NotAllowed;
    }
    SETTING_RENDER_DISTANCE.store(value & 1, Ordering::Relaxed);
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_setting_get_bool(id: *const Ident, out: *mut u32) -> GraftStatus {
    hit();
    if id.is_null() || out.is_null() {
        return GraftStatus::InvalidArgument;
    }
    let id = unsafe { &*id };
    if !ident_eq(id, b"options", b"renderDistance") {
        return GraftStatus::NotAllowed;
    }
    unsafe { out.write(SETTING_RENDER_DISTANCE.load(Ordering::Relaxed)) };
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_register_block(desc: *const BlockDescriptor) -> GraftStatus {
    hit();
    if desc.is_null() {
        return GraftStatus::InvalidArgument;
    }
    let d = unsafe { &*desc };
    if !valid_ident(&d.id) || d.display_name_len as usize > SHORT_NAME_MAX {
        return GraftStatus::InvalidArgument;
    }
    REGISTER_COUNT.fetch_add(1, Ordering::Relaxed);
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_register_item(desc: *const ItemDescriptor) -> GraftStatus {
    hit();
    if desc.is_null() {
        return GraftStatus::InvalidArgument;
    }
    let d = unsafe { &*desc };
    if !valid_ident(&d.id) || d.component_count as usize > 4 {
        return GraftStatus::InvalidArgument;
    }
    REGISTER_COUNT.fetch_add(1, Ordering::Relaxed);
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_register_entity_type(desc: *const EntityTypeDescriptor) -> GraftStatus {
    hit();
    if desc.is_null() {
        return GraftStatus::InvalidArgument;
    }
    if !valid_ident(unsafe { &(*desc).id }) {
        return GraftStatus::InvalidArgument;
    }
    REGISTER_COUNT.fetch_add(1, Ordering::Relaxed);
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_register_biome(desc: *const BiomeDescriptor) -> GraftStatus {
    hit();
    if desc.is_null() {
        return GraftStatus::InvalidArgument;
    }
    if !valid_ident(unsafe { &(*desc).id }) {
        return GraftStatus::InvalidArgument;
    }
    REGISTER_COUNT.fetch_add(1, Ordering::Relaxed);
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_register_dimension(desc: *const DimensionDescriptor) -> GraftStatus {
    hit();
    if desc.is_null() {
        return GraftStatus::InvalidArgument;
    }
    if !valid_ident(unsafe { &(*desc).id }) {
        return GraftStatus::InvalidArgument;
    }
    REGISTER_COUNT.fetch_add(1, Ordering::Relaxed);
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_register_villager_profession(
    desc: *const VillagerProfessionDescriptor,
) -> GraftStatus {
    hit();
    if desc.is_null() {
        return GraftStatus::InvalidArgument;
    }
    let d = unsafe { &*desc };
    if !valid_ident(&d.id) {
        return GraftStatus::InvalidArgument;
    }
    if d.workstation.namespace_len != 0 && !valid_ident(&d.workstation) {
        return GraftStatus::InvalidArgument;
    }
    REGISTER_COUNT.fetch_add(1, Ordering::Relaxed);
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_register_sound(desc: *const SoundDescriptor) -> GraftStatus {
    hit();
    if desc.is_null() {
        return GraftStatus::InvalidArgument;
    }
    if !valid_ident(unsafe { &(*desc).id }) {
        return GraftStatus::InvalidArgument;
    }
    REGISTER_COUNT.fetch_add(1, Ordering::Relaxed);
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_gui_register_screen(desc: *const GuiScreenDescriptor) -> GraftStatus {
    hit();
    if desc.is_null() {
        return GraftStatus::InvalidArgument;
    }
    let d = unsafe { &*desc };
    if !valid_ident(&d.id) || d.title_len as usize > SHORT_NAME_MAX {
        return GraftStatus::InvalidArgument;
    }
    REGISTER_COUNT.fetch_add(1, Ordering::Relaxed);
    GraftStatus::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_shader_register(desc: *const ShaderDescriptor) -> GraftStatus {
    hit();
    if desc.is_null() {
        return GraftStatus::InvalidArgument;
    }
    let d = unsafe { &*desc };
    if !valid_ident(&d.id) || d.entry_point_len as usize > SHORT_NAME_MAX {
        return GraftStatus::InvalidArgument;
    }
    // Shader pipeline injection is explicitly outside the Phase-A capability set.
    GraftStatus::Unsupported
}

#[unsafe(no_mangle)]
pub extern "C" fn graft_audio_play(id: *const Ident, _volume: f32, _pitch: f32) -> GraftStatus {
    hit();
    if id.is_null() {
        return GraftStatus::InvalidArgument;
    }
    if !valid_ident(unsafe { &*id }) {
        return GraftStatus::InvalidArgument;
    }
    GraftStatus::Ok
}

/// Generic ABI v2 dispatcher used by all new Fabric-shaped API modules.
///
/// The mock keeps a small fixed-capacity registration table and one attachment table so API
/// unit tests can exercise registration, lookup, game rules, permissions and attachments
/// without Horizon. It is intentionally not a full game runtime.
#[unsafe(no_mangle)]
pub extern "C" fn graft_host_call(call: *const HostCall) -> GraftStatus {
    hit();
    if call.is_null() {
        return GraftStatus::InvalidArgument;
    }
    let call = unsafe { &*call };
    if call.op == HostOp::RegisterEntry as u32 {
        if call.request.is_null() || call.request_len < core::mem::size_of::<RegistryEntry>() as u32 {
            return GraftStatus::InvalidArgument;
        }
        let entry = unsafe { &*(call.request as *const RegistryEntry) };
        if entry.kind == 0
            || entry.kind > RegistryKind::PolytoneCompat as u32
            || !valid_ident(&entry.id)
            || (entry.key.namespace_len != 0 && !valid_ident(&entry.key))
            || entry.text_len as usize > ENTRY_TEXT_MAX
        {
            return GraftStatus::InvalidArgument;
        }
        return REGISTRY.push(*entry);
    }
    match call.op {
        x if x == HostOp::GetBlock as u32 => {
            if call.response.is_null()
                || call.response_len < core::mem::size_of::<BlockStateInfo>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<BlockPosRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const BlockPosRequest) };
            if req.world.id == 0 {
                return GraftStatus::NotFound;
            }
            let (block, flags) = BLOCKS.get(req.x, req.y, req.z).unwrap_or((
                Ident::new("minecraft", "stone"),
                BlockStateFlags::SOLID,
            ));
            let out = BlockStateInfo {
                block,
                flags,
                reserved: 0,
            };
            unsafe { (call.response as *mut BlockStateInfo).write(out) };
            GraftStatus::Ok
        }
        x if x == HostOp::SetBlock as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<BlockSetRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const BlockSetRequest) };
            if req.world.id == 0 {
                return GraftStatus::NotFound;
            }
            if !valid_ident(&req.block) {
                return GraftStatus::InvalidArgument;
            }
            let flags = mock_block_flags(&req.block);
            if !BLOCKS.set(req.x, req.y, req.z, req.block, flags) {
                return GraftStatus::InternalError;
            }
            GraftStatus::Ok
        }
        x if x == HostOp::EntityDamage as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<EntityDamageRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const EntityDamageRequest) };
            if req.entity.id == 0 {
                return GraftStatus::NotFound;
            }
            if !req.amount.is_finite() || req.amount < 0.0 || !valid_ident(&req.source) {
                return GraftStatus::InvalidArgument;
            }
            ENTITIES.update(&req.entity, |e| {
                if e.flags & EntityStateFlags::ALIVE != 0 {
                    e.health -= req.amount;
                    if e.health <= 0.0 {
                        e.health = 0.0;
                        e.flags &= !EntityStateFlags::ALIVE;
                    }
                }
            });
            GraftStatus::Ok
        }
        x if x == HostOp::EntityTeleport as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<EntityTeleportRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const EntityTeleportRequest) };
            if req.entity.id == 0 {
                return GraftStatus::NotFound;
            }
            if !req.x.is_finite() || !req.y.is_finite() || !req.z.is_finite() {
                return GraftStatus::InvalidArgument;
            }
            ENTITIES.update(&req.entity, |e| {
                e.x = req.x;
                e.y = req.y;
                e.z = req.z;
            });
            GraftStatus::Ok
        }
        // ---- simulation / entity + world-border ops (ABI v2 additive) ----
        x if x == HostOp::EntitySpawn as u32 => {
            if call.response.is_null()
                || call.response_len < core::mem::size_of::<EntityRef>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<EntitySpawnRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const EntitySpawnRequest) };
            if req.world.id == 0 {
                return GraftStatus::NotFound;
            }
            if !valid_ident(&req.entity_type)
                || !req.x.is_finite()
                || !req.y.is_finite()
                || !req.z.is_finite()
            {
                return GraftStatus::InvalidArgument;
            }
            match ENTITIES.spawn(req.entity_type, req.x, req.y, req.z) {
                Some(handle) => {
                    unsafe { (call.response as *mut EntityRef).write(handle) };
                    GraftStatus::Ok
                }
                None => GraftStatus::InternalError,
            }
        }
        x if x == HostOp::EntityMotionGet as u32 => {
            if call.response.is_null()
                || call.response_len < core::mem::size_of::<EntityMotionInfo>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<EntityHandleRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const EntityHandleRequest) };
            let Some(e) = ENTITIES.get(&req.entity) else {
                return GraftStatus::NotFound;
            };
            if (e.flags & EntityStateFlags::REMOVED) != 0 {
                return GraftStatus::NotFound;
            }
            let mut flags = e.flags;
            // Water state is derived from the mock block at the entity's feet.
            let at = BLOCKS.get(mock_floor_i32(e.x), mock_floor_i32(e.y), mock_floor_i32(e.z));
            if let Some((_, bflags)) = at {
                if bflags & BlockStateFlags::WATER != 0 {
                    flags |= EntityStateFlags::IN_WATER;
                } else {
                    flags &= !EntityStateFlags::IN_WATER;
                }
            }
            let out = EntityMotionInfo {
                handle: e.handle,
                x: e.x,
                y: e.y,
                z: e.z,
                vx: e.vx,
                vy: e.vy,
                vz: e.vz,
                yaw: e.yaw,
                pitch: e.pitch,
                half_width: e.half_width,
                health: e.health,
                flags,
                reserved: 0,
            };
            unsafe { (call.response as *mut EntityMotionInfo).write(out) };
            GraftStatus::Ok
        }
        x if x == HostOp::EntitySetVelocity as u32 || x == HostOp::EntityAddVelocity as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<EntityVelocityRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const EntityVelocityRequest) };
            if !req.vx.is_finite() || !req.vy.is_finite() || !req.vz.is_finite() {
                return GraftStatus::InvalidArgument;
            }
            let add = x == HostOp::EntityAddVelocity as u32;
            let found = ENTITIES.update(&req.entity, |e| {
                if add {
                    e.vx += req.vx;
                    e.vy += req.vy;
                    e.vz += req.vz;
                } else {
                    e.vx = req.vx;
                    e.vy = req.vy;
                    e.vz = req.vz;
                }
            });
            if found { GraftStatus::Ok } else { GraftStatus::NotFound }
        }
        x if x == HostOp::EntitySetRotation as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<EntityRotationRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const EntityRotationRequest) };
            if !req.yaw.is_finite() || !req.pitch.is_finite() {
                return GraftStatus::InvalidArgument;
            }
            let found = ENTITIES.update(&req.entity, |e| {
                e.yaw = req.yaw;
                e.pitch = req.pitch;
            });
            if found { GraftStatus::Ok } else { GraftStatus::NotFound }
        }
        x if x == HostOp::EntityRemove as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<EntityHandleRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const EntityHandleRequest) };
            let found = ENTITIES.update(&req.entity, |e| {
                e.flags = EntityStateFlags::REMOVED;
                e.vx = 0.0;
                e.vy = 0.0;
                e.vz = 0.0;
            });
            if found { GraftStatus::Ok } else { GraftStatus::NotFound }
        }
        x if x == HostOp::WorldBorderGet as u32 => {
            if call.response.is_null()
                || call.response_len < core::mem::size_of::<WorldBorderInfo>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<WorldQueryRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const WorldQueryRequest) };
            if req.world.id == 0 {
                return GraftStatus::NotFound;
            }
            let [cx, cz, size] = BORDER.get();
            let half = size * 0.5;
            let out = WorldBorderInfo {
                center_x: cx,
                center_z: cz,
                size,
                min_x: cx - half,
                min_z: cz - half,
                max_x: cx + half,
                max_z: cz + half,
                damage_per_block: 0.2,
                safe_zone: 5.0,
                warning_blocks: 5,
                warning_time: 15,
                reserved: 0,
            };
            unsafe { (call.response as *mut WorldBorderInfo).write(out) };
            GraftStatus::Ok
        }
        x if x == HostOp::EntityTagAdd as u32
            || x == HostOp::EntityTagRemove as u32
            || x == HostOp::EntityTagContains as u32 =>
        {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<EntityTagRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const EntityTagRequest) };
            let len = req.len as usize;
            if len == 0 || len > ENTITY_TAG_MAX {
                return GraftStatus::InvalidArgument;
            }
            let tag = unsafe { core::slice::from_raw_parts(req.tag.as_ptr(), len) };
            if x == HostOp::EntityTagContains as u32 {
                if call.response.is_null()
                    || call.response_len < core::mem::size_of::<ValueResult>() as u32
                {
                    return GraftStatus::InvalidArgument;
                }
                let Some(present) = ENTITIES.has_tag(&req.entity, tag) else {
                    return GraftStatus::NotFound;
                };
                let out = ValueResult {
                    present: if present { 1 } else { 0 },
                    reserved: 0,
                    value: if present { 1 } else { 0 },
                };
                unsafe { (call.response as *mut ValueResult).write(out) };
                GraftStatus::Ok
            } else if x == HostOp::EntityTagAdd as u32 {
                ENTITIES.add_tag(&req.entity, tag)
            } else {
                ENTITIES.remove_tag(&req.entity, tag)
            }
        }
        x if x == HostOp::EntityQuery as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<EntityQueryRequest>() as u32
                || call.response.is_null()
                || call.response_len < core::mem::size_of::<EntityQueryResult>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const EntityQueryRequest) };
            if req.world.id == 0 || req.flags & !0b111 != 0 {
                return GraftStatus::InvalidArgument;
            }
            let entity_type = if req.flags & entity_query_filter::ENTITY_TYPE != 0 {
                if !valid_ident(&req.entity_type) {
                    return GraftStatus::InvalidArgument;
                }
                Some(&req.entity_type)
            } else {
                None
            };
            let bounds = if req.flags & entity_query_filter::BOUNDS != 0 {
                let values = [
                    req.min_x, req.min_y, req.min_z, req.max_x, req.max_y, req.max_z,
                ];
                let mut valid = true;
                let mut i = 0;
                while i < values.len() {
                    if !values[i].is_finite() {
                        valid = false;
                    }
                    i += 1;
                }
                if req.min_x > req.max_x || req.min_y > req.max_y || req.min_z > req.max_z {
                    valid = false;
                }
                if !valid {
                    return GraftStatus::InvalidArgument;
                }
                Some((
                    req.min_x, req.min_y, req.min_z, req.max_x, req.max_y, req.max_z,
                ))
            } else {
                None
            };
            let tag = if req.flags & entity_query_filter::COMMAND_TAG != 0 {
                let len = req.tag_len as usize;
                if len == 0 || len > ENTITY_TAG_MAX {
                    return GraftStatus::InvalidArgument;
                }
                Some(unsafe { core::slice::from_raw_parts(req.tag.as_ptr(), len) })
            } else {
                None
            };
            let (count, truncated, entities) = ENTITIES.query(entity_type, bounds, tag);
            let out = EntityQueryResult {
                count,
                truncated: if truncated { 1 } else { 0 },
                entities,
            };
            unsafe { (call.response as *mut EntityQueryResult).write(out) };
            GraftStatus::Ok
        }
        x if x == HostOp::AttachmentBlobGet as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<AttachmentRef>() as u32
                || call.response.is_null()
                || call.response_len < core::mem::size_of::<AttachmentBlobInfo>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let target = unsafe { &*(call.request as *const AttachmentRef) };
            if !valid_ident(&target.attachment) {
                return GraftStatus::InvalidArgument;
            }
            let out = match ATTACHMENTS.get_blob(target) {
                Some((len, data)) => AttachmentBlobInfo {
                    found: 1,
                    len,
                    flags: 0,
                    data,
                },
                None => AttachmentBlobInfo {
                    found: 0,
                    len: 0,
                    flags: 0,
                    data: [0u8; ATTACHMENT_BLOB_MAX],
                },
            };
            unsafe { (call.response as *mut AttachmentBlobInfo).write(out) };
            GraftStatus::Ok
        }
        x if x == HostOp::AttachmentBlobSet as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<AttachmentBlobRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const AttachmentBlobRequest) };
            if !valid_ident(&req.target.attachment) || req.len as usize > ATTACHMENT_BLOB_MAX {
                return GraftStatus::InvalidArgument;
            }
            let idx = REGISTRY.find_index(
                RegistryKind::Attachment as u32,
                &req.target.attachment,
            );
            if idx < 0 {
                return GraftStatus::NotFound;
            }
            let data_len = req.len as usize;
            let data = unsafe { core::slice::from_raw_parts(req.data.as_ptr(), data_len) };
            ATTACHMENTS.set_blob(req.target, data)
        }
        x if x == HostOp::NetworkSendClient as u32 || x == HostOp::NetworkSendServer as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<NetworkSendRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const NetworkSendRequest) };
            if !valid_ident(&req.channel) || req.len as usize > NETWORK_PAYLOAD_MAX {
                return GraftStatus::InvalidArgument;
            }
            if x == HostOp::NetworkSendClient as u32 && req.player.entity.id == 0 {
                return GraftStatus::NotFound;
            }
            let channel = RegistryEntry::new(RegistryKind::NetworkChannel, req.channel, Ident::empty());
            if REGISTRY.find_index(RegistryKind::NetworkChannel as u32, &channel.id) < 0 {
                return GraftStatus::NotFound;
            }
            GraftStatus::Ok
        }
        x if x == HostOp::TagContains as u32 => {
            if call.response.is_null()
                || call.response_len < core::mem::size_of::<ValueResult>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<TagQueryRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const TagQueryRequest) };
            if !valid_ident(&req.tag) || !valid_ident(&req.key) {
                return GraftStatus::InvalidArgument;
            }
            let mut found = false;
            let n = REGISTRY.len() as usize;
            let base = REGISTRY.entries.get() as *const RegistryEntry;
            let mut i = 0usize;
            while i < n {
                let e = unsafe { &*base.add(i) };
                if e.kind == RegistryKind::Tag as u32
                    && e.id == req.tag
                    && e.key == req.key
                    && e.value == req.target as i64
                {
                    found = true;
                    break;
                }
                i += 1;
            }
            let out = ValueResult {
                present: found as u32,
                reserved: 0,
                value: 0,
            };
            unsafe { (call.response as *mut ValueResult).write(out) };
            GraftStatus::Ok
        }
        x if x == HostOp::GameRuleGet as u32 => {
            if call.response.is_null()
                || call.response_len < core::mem::size_of::<ValueResult>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<RuleGetRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const RuleGetRequest) };
            if !valid_ident(&req.id) {
                return GraftStatus::InvalidArgument;
            }
            let mut idx = REGISTRY.find_index(RegistryKind::GameRuleBool as u32, &req.id);
            if idx < 0 {
                idx = REGISTRY.find_index(RegistryKind::GameRuleInt as u32, &req.id);
            }
            if idx < 0 {
                return GraftStatus::NotFound;
            }
            let value = unsafe { REGISTRY.entry_mut(idx as usize).value };
            let out = ValueResult {
                present: 1,
                reserved: 0,
                value,
            };
            unsafe { (call.response as *mut ValueResult).write(out) };
            GraftStatus::Ok
        }
        x if x == HostOp::GameRuleSet as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<RuleSetRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const RuleSetRequest) };
            if !valid_ident(&req.id) {
                return GraftStatus::InvalidArgument;
            }
            let mut idx = REGISTRY.find_index(RegistryKind::GameRuleBool as u32, &req.id);
            if idx < 0 {
                idx = REGISTRY.find_index(RegistryKind::GameRuleInt as u32, &req.id);
            }
            if idx < 0 {
                return GraftStatus::NotFound;
            }
            let entry = unsafe { REGISTRY.entry_mut(idx as usize) };
            if entry.kind == RegistryKind::GameRuleBool as u32 && req.value != 0 && req.value != 1 {
                return GraftStatus::InvalidArgument;
            }
            entry.value = if entry.kind == RegistryKind::GameRuleBool as u32 {
                req.value & 1
            } else {
                req.value
            };
            GraftStatus::Ok
        }
        x if x == HostOp::PermissionCheck as u32 => {
            if call.response.is_null()
                || call.response_len < core::mem::size_of::<ValueResult>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<PermissionCheckRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const PermissionCheckRequest) };
            if req.player.entity.id == 0 {
                return GraftStatus::NotFound;
            }
            if !valid_ident(&req.node) {
                return GraftStatus::InvalidArgument;
            }
            let mut value: i64 = 0;
            let mut present = 0u32;
            let idx = REGISTRY.find_index(RegistryKind::PermissionNode as u32, &req.node);
            if idx >= 0 {
                present = 1;
                value = unsafe { REGISTRY.entry_mut(idx as usize).value };
            }
            let out = ValueResult {
                present,
                reserved: 0,
                value,
            };
            unsafe { (call.response as *mut ValueResult).write(out) };
            GraftStatus::Ok
        }
        x if x == HostOp::AttachmentGet as u32 => {
            if call.response.is_null()
                || call.response_len < core::mem::size_of::<AttachmentValue>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<AttachmentRef>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const AttachmentRef) };
            if !valid_ident(&req.attachment) {
                return GraftStatus::InvalidArgument;
            }
            let (found, value) = match ATTACHMENTS.get(req) {
                Some(v) => (1u32, v),
                None => (0u32, 0i64),
            };
            let out = AttachmentValue {
                found,
                reserved: 0,
                value,
            };
            unsafe { (call.response as *mut AttachmentValue).write(out) };
            GraftStatus::Ok
        }
        x if x == HostOp::AttachmentSet as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<AttachmentSetRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const AttachmentSetRequest) };
            if !valid_ident(&req.target.attachment) {
                return GraftStatus::InvalidArgument;
            }
            let idx = REGISTRY.find_index(RegistryKind::Attachment as u32, &req.target.attachment);
            if idx < 0 {
                return GraftStatus::NotFound;
            }
            ATTACHMENTS.set(req.target, req.value)
        }
        x if x == HostOp::ParticleSpawn as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<ParticleSpawnRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const ParticleSpawnRequest) };
            if !valid_ident(&req.particle) || req.count > 10000 {
                return GraftStatus::InvalidArgument;
            }
            if !req.x.is_finite() || !req.y.is_finite() || !req.z.is_finite() {
                return GraftStatus::InvalidArgument;
            }
            GraftStatus::Ok
        }
        x if x == HostOp::ScreenOpen as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<ScreenOpenRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const ScreenOpenRequest) };
            if !valid_ident(&req.screen) {
                return GraftStatus::InvalidArgument;
            }
            if REGISTRY.find_index(RegistryKind::Screen as u32, &req.screen) < 0 {
                return GraftStatus::NotFound;
            }
            GraftStatus::Ok
        }
        x if x == HostOp::MenuOpen as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<MenuOpenRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const MenuOpenRequest) };
            if req.player.entity.id == 0 {
                return GraftStatus::NotFound;
            }
            if !valid_ident(&req.menu) {
                return GraftStatus::InvalidArgument;
            }
            if REGISTRY.find_index(RegistryKind::Menu as u32, &req.menu) < 0 {
                return GraftStatus::NotFound;
            }
            GraftStatus::Ok
        }
        x if x == HostOp::AdvancementAward as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<AdvancementAwardRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const AdvancementAwardRequest) };
            if req.player.entity.id == 0 {
                return GraftStatus::NotFound;
            }
            if !valid_ident(&req.advancement) {
                return GraftStatus::InvalidArgument;
            }
            if REGISTRY.find_index(RegistryKind::Advancement as u32, &req.advancement) < 0 {
                return GraftStatus::NotFound;
            }
            GraftStatus::Ok
        }
        x if x == HostOp::ResourceReload as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<ResourceReloadRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const ResourceReloadRequest) };
            if valid_ident(&req.id) {
                GraftStatus::Ok
            } else {
                GraftStatus::InvalidArgument
            }
        }
        x if x == HostOp::ModProtocolQuery as u32 => {
            if call.response.is_null()
                || call.response_len < core::mem::size_of::<VersionResult>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<ModProtocolQueryRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const ModProtocolQueryRequest) };
            if !valid_ident(&req.id) {
                return GraftStatus::InvalidArgument;
            }
            let idx = REGISTRY.find_index(RegistryKind::ModProtocol as u32, &req.id);
            let mut out = VersionResult {
                version: 0,
                present: 0,
            };
            if idx >= 0 {
                out.present = 1;
                out.version = unsafe { REGISTRY.entry_mut(idx as usize).value as u32 };
            }
            unsafe { (call.response as *mut VersionResult).write(out) };
            GraftStatus::Ok
        }
        x if x == HostOp::RegistryQuery as u32 => {
            if call.response.is_null()
                || call.response_len < core::mem::size_of::<RegistryQueryResult>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<RegistryQueryRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const RegistryQueryRequest) };
            if !valid_ident(&req.id) || req.kind == 0 {
                return GraftStatus::InvalidArgument;
            }
            let mut present = 0u32;
            let mut count = 0u32;
            let mut value = 0i64;
            let n = REGISTRY.len() as usize;
            let base = REGISTRY.entries.get() as *const RegistryEntry;
            let mut i = 0usize;
            while i < n {
                let e = unsafe { &*base.add(i) };
                if e.kind == req.kind && e.id == req.id {
                    if present == 0 {
                        value = e.value;
                    }
                    present = 1;
                    count += 1;
                }
                i += 1;
            }
            let out = RegistryQueryResult {
                present,
                count,
                value,
            };
            unsafe { (call.response as *mut RegistryQueryResult).write(out) };
            GraftStatus::Ok
        }
        x if x == HostOp::LookupGet as u32 => {
            if call.response.is_null()
                || call.response_len < core::mem::size_of::<LookupResult>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<LookupRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const LookupRequest) };
            if req.kind == 0 || !valid_ident(&req.key) {
                return GraftStatus::InvalidArgument;
            }
            let out = LookupResult {
                found: 0,
                reserved: 0,
                value: 0,
            };
            unsafe { (call.response as *mut LookupResult).write(out) };
            GraftStatus::Ok
        }
        x if x == HostOp::CommandDispatch as u32 => {
            if call.request.is_null()
                || call.request_len < core::mem::size_of::<CommandDispatchRequest>() as u32
            {
                return GraftStatus::InvalidArgument;
            }
            let req = unsafe { &*(call.request as *const CommandDispatchRequest) };
            if req.player.entity.id == 0 {
                return GraftStatus::NotFound;
            }
            if !valid_ident(&req.command) || req.arg_count as usize > COMMAND_ARG_MAX {
                return GraftStatus::InvalidArgument;
            }
            if REGISTRY.find_index(RegistryKind::Command as u32, &req.command) < 0 {
                return GraftStatus::NotFound;
            }
            GraftStatus::Ok
        }
        _ => GraftStatus::Unsupported,
    }
}

/// Number of entries registered through `HostOp::RegisterEntry` (test helper).
pub fn registry_count() -> u32 {
    REGISTRY.len()
}
