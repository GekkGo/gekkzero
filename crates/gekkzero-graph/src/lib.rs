//! `gekkzero-graph` — Pure `#![no_std]`, zero-alloc `.ggtile` v2 (`GGGT`) decoder,
//! S2-Hilbert adaptive cell indexer (L13–L15), 3D edge projection, and Tier 3
//! multi-hypothesis HMM-Graph matcher (`K_max = 16`).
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
pub mod matcher;
pub mod tile;

pub use format::{
    EDGE_RECORD_V2_LEN, EdgeRecordV2, EdgeStructure, GGTILE_HEADER_LEN, GGTILE_MAGIC,
    GGTILE_VERSION, MAX_ROOT_DIR_LEN, NodeType, ROOT_DIR_ENTRY_LEN, RootDirEntry, TileHeaderV2,
    digest_algo, edge_flags, fnv1a_256,
};
pub use hilbert::{MAX_S2_LEVEL, MIN_S2_LEVEL, lat_lon_to_s2_hilbert};
pub use matcher::{GraphMatcher, Hypothesis, K_MAX, MatchEstimate, PRUNE_NEG_LOG_LIK};
pub use tile::{
    EdgeProjection, NODE_RECORD_LEN, TILE_HEADER_LEN, TileNode, TileView, VERTEX_RECORD_LEN,
};
