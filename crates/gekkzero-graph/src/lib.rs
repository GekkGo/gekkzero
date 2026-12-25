//! `gekkzero-graph` — Pure `#![no_std]`, zero-alloc `.ggtile` v2 (`GGGT`) decoder &
//! S2-Hilbert adaptive cell indexer (L13–L15).
//!
//! Design invariant (RFC-0001 §6):
//! - `s2rst` stays strictly inside the offline `std` compiler (`gekkzero-graphc`).
//! - ODbL road graphs live in `.ggtile`; proprietary sidecars (`.ggmag`, `.ggbump`,
//!   `.ggspoof`) remain physically separate archives joined only in RAM via geometry hash.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod format;
pub mod hilbert;

pub use format::{
    EdgeRecordV2, EdgeStructure, GGTILE_HEADER_LEN, GGTILE_MAGIC, GGTILE_VERSION, MAX_ROOT_DIR_LEN,
    NodeType, TileHeaderV2,
};
pub use hilbert::{MAX_S2_LEVEL, MIN_S2_LEVEL, lat_lon_to_s2_hilbert};
