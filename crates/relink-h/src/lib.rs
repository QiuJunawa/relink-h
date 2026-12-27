//! Relink-H core library: manifest/resolve, baseline slot scan, COFF/PE processing, patch
//! pack building and applying.

pub mod apply;
pub mod coff;
pub mod manifest;
pub mod merge;
pub mod pack;
pub mod patch;
pub mod pe;
pub mod resolve;
pub mod site;
pub mod symbols;
pub mod util;
pub mod version;

/// Magic at the start of every baseline slot record (must match `relink_site::SLOT_MAGIC`).
pub const SLOT_MAGIC_FIELD: [u8; 8] = *b"RLHSLOT1";