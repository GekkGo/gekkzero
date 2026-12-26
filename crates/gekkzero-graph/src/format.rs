//! `.ggtile` v2 (`GGGT`) 8-byte-aligned single-file 3D road-graph archive structures.
//!
//! Fixed Geospatial Audit #2, #3, #4, #5, #8, #9, #12, #19, #20:
//! - 64-bit bounds check (`root_dir_len > MAX_ROOT_DIR_LEN as u64`, safe on `wasm32`).
//! - All ten `u64` fields aligned at offsets `16..96`; `content_digest` 32B-aligned at `96..128`.
//! - Explicit `digest_algo: u8` (`0 = none/dev_fnv1a256`, `1 = BLAKE3` over header metadata and length-framed sections).
//! - Real sorted 24-byte Hilbert `RootDirEntry` (`cell_id, rel_off, len, flags`) + zero-alloc binary search!
//! - Explicit **CW+ from True North** bearing docs (`bearing_start_q`/`bearing_end_q`) + `yaw_enu_start_rad()`.
//! - `mean_curv` standardized at **`1e-4 rad/m`** (covers `R >= 78.7 m`).

pub const GGTILE_MAGIC: [u8; 4] = *b"GGGT";
pub const GGTILE_VERSION: u16 = 2;
pub const GGTILE_HEADER_LEN: usize = 128;
pub const MAX_ROOT_DIR_LEN: usize = 16_256;
pub const ROOT_DIR_ENTRY_LEN: usize = 24;
pub const EDGE_RECORD_V2_LEN: usize = 36;

/// Digest algorithm stored in `TileHeaderV2::content_digest`.
pub mod digest_algo {
    pub const NONE_OR_DEV_FNV1A256: u8 = 0;
    pub const BLAKE3: u8 = 1;
}

/// Mutually exclusive physical road structure.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeStructure {
    Surface = 0,
    Bridge = 1,
    Tunnel = 2,
    Covered = 3,
    StackedDeck = 4,
    GarageDeck = 5,
    GarageRamp = 6,
    UndergroundParking = 7,
}

impl EdgeStructure {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Surface),
            1 => Some(Self::Bridge),
            2 => Some(Self::Tunnel),
            3 => Some(Self::Covered),
            4 => Some(Self::StackedDeck),
            5 => Some(Self::GarageDeck),
            6 => Some(Self::GarageRamp),
            7 => Some(Self::UndergroundParking),
            _ => None,
        }
    }
}

/// Topological node classification for Tier 3 fork splitting & baro portal masking.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeType {
    Intersection = 0,
    Fork = 1,
    Merge = 2,
    PortalEntry = 3,
    PortalExit = 4,
    RampTransition = 5,
    GarageLevelAnchor = 6,
}

impl NodeType {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Intersection),
            1 => Some(Self::Fork),
            2 => Some(Self::Merge),
            3 => Some(Self::PortalEntry),
            4 => Some(Self::PortalExit),
            5 => Some(Self::RampTransition),
            6 => Some(Self::GarageLevelAnchor),
            _ => None,
        }
    }
}

/// Transit / edge flags inside `EdgeRecordV2::transit_flags`.
pub mod edge_flags {
    pub const IS_FERRY: u16 = 1 << 0;
    pub const IS_RAIL_OR_SHUTTLE: u16 = 1 << 1;
    pub const IS_PARKING_AISLE: u16 = 1 << 2;
    pub const IS_RAMP: u16 = 1 << 3;
    pub const IS_ROUNDABOUT: u16 = 1 << 4;
    pub const ONEWAY_FWD: u16 = 1 << 5;
    pub const ONEWAY_REV: u16 = 1 << 6;
    pub const TURN_RESTR_PRESENT: u16 = 1 << 7;
    pub const SVF_PRIOR_SHIFT: u16 = 8;
    pub const SVF_PRIOR_MASK: u16 = 0b111 << SVF_PRIOR_SHIFT;
    /// Open-source-derived 3D building visibility (`1`); proprietary observations live in sidecars!
    pub const SVF_OBSERVED_3D: u16 = 1 << 11;
}

/// Sorted 24-byte root directory entry mapping an S2-Hilbert `cell_id` to tile bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootDirEntry {
    pub cell_id: u64,
    pub rel_off: u64,
    pub len: u32,
    pub flags: u32,
}

impl RootDirEntry {
    pub fn encode(&self, out: &mut [u8; ROOT_DIR_ENTRY_LEN]) {
        out[0..8].copy_from_slice(&self.cell_id.to_le_bytes());
        out[8..16].copy_from_slice(&self.rel_off.to_le_bytes());
        out[16..20].copy_from_slice(&self.len.to_le_bytes());
        out[20..24].copy_from_slice(&self.flags.to_le_bytes());
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < ROOT_DIR_ENTRY_LEN {
            return None;
        }
        Some(Self {
            cell_id: u64_le(&bytes[0..8]),
            rel_off: u64_le(&bytes[8..16]),
            len: u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
            flags: u32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]),
        })
    }
}

/// 128-byte `.ggtile` v2 archive header (all `u64` fields strictly 8B-aligned at `16..96`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileHeaderV2 {
    pub version: u16,
    pub flags: u16,
    /// `0 = WGS84 + EGM2008`
    pub crs_flags: u8,
    /// `0 = adaptive S2 Hilbert L13–L15`
    pub tile_scheme: u8,
    /// `0 = raw 64B-aligned mmap`, `1 = LZ4`, `2 = Zstd+dict`
    pub compression: u8,
    /// `0 = dev/FNV1a-256`, `1 = cryptographic BLAKE3`
    pub digest_algo: u8,
    pub root_dir_off: u64,
    pub root_dir_len: u64,
    pub leaf_dir_off: u64,
    pub leaf_dir_len: u64,
    pub meta_cbor_off: u64,
    pub meta_cbor_len: u64,
    pub tile_data_off: u64,
    pub tile_data_len: u64,
    pub dict_off: u64,
    pub dict_len: u64,
    pub content_digest: [u8; 32],
}

impl TileHeaderV2 {
    pub fn encode(&self, out: &mut [u8; GGTILE_HEADER_LEN]) {
        *out = [0u8; GGTILE_HEADER_LEN];
        out[0..4].copy_from_slice(&GGTILE_MAGIC);
        out[4..6].copy_from_slice(&self.version.to_le_bytes());
        out[6..8].copy_from_slice(&self.flags.to_le_bytes());
        out[8] = self.crs_flags;
        out[9] = self.tile_scheme;
        out[10] = self.compression;
        out[11] = self.digest_algo;
        // Bytes 12..16 reserved = 0; all u64s aligned on 8B boundaries at 16..96!
        out[16..24].copy_from_slice(&self.root_dir_off.to_le_bytes());
        out[24..32].copy_from_slice(&self.root_dir_len.to_le_bytes());
        out[32..40].copy_from_slice(&self.leaf_dir_off.to_le_bytes());
        out[40..48].copy_from_slice(&self.leaf_dir_len.to_le_bytes());
        out[48..56].copy_from_slice(&self.meta_cbor_off.to_le_bytes());
        out[56..64].copy_from_slice(&self.meta_cbor_len.to_le_bytes());
        out[64..72].copy_from_slice(&self.tile_data_off.to_le_bytes());
        out[72..80].copy_from_slice(&self.tile_data_len.to_le_bytes());
        out[80..88].copy_from_slice(&self.dict_off.to_le_bytes());
        out[88..96].copy_from_slice(&self.dict_len.to_le_bytes());
        out[96..128].copy_from_slice(&self.content_digest);
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < GGTILE_HEADER_LEN || bytes[0..4] != GGTILE_MAGIC {
            return None;
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != GGTILE_VERSION {
            return None;
        }
        let compression = bytes[10];
        let digest_algo = bytes[11];
        if compression > 2 || digest_algo > 1 {
            return None;
        }
        let root_dir_off = u64_le(&bytes[16..24]);
        let root_dir_len = u64_le(&bytes[24..32]);
        let leaf_dir_off = u64_le(&bytes[32..40]);
        let leaf_dir_len = u64_le(&bytes[40..48]);
        let meta_cbor_off = u64_le(&bytes[48..56]);
        let meta_cbor_len = u64_le(&bytes[56..64]);
        let tile_data_off = u64_le(&bytes[64..72]);
        let tile_data_len = u64_le(&bytes[72..80]);
        let dict_off = u64_le(&bytes[80..88]);
        let dict_len = u64_le(&bytes[88..96]);
        // Compare in u64 (never truncate `u64 as usize` on wasm32 — Audit #2!).
        if root_dir_off < GGTILE_HEADER_LEN as u64
            || root_dir_len > MAX_ROOT_DIR_LEN as u64
            || root_dir_len % (ROOT_DIR_ENTRY_LEN as u64) != 0
        {
            return None;
        }
        if tile_data_off < GGTILE_HEADER_LEN as u64 {
            return None;
        }
        if compression == 0 && (tile_data_off % 64 != 0) {
            return None;
        }
        let root_end = root_dir_off.checked_add(root_dir_len)?;
        let tile_end = tile_data_off.checked_add(tile_data_len)?;
        leaf_dir_off.checked_add(leaf_dir_len)?;
        meta_cbor_off.checked_add(meta_cbor_len)?;
        dict_off.checked_add(dict_len)?;
        // Reject overlapping `root_dir` and `tile_data` regions.
        if root_dir_len > 0
            && tile_data_len > 0
            && !(root_end <= tile_data_off || tile_end <= root_dir_off)
        {
            return None;
        }

        let mut content_digest = [0u8; 32];
        content_digest.copy_from_slice(&bytes[96..128]);
        Some(Self {
            version,
            flags: u16::from_le_bytes([bytes[6], bytes[7]]),
            crs_flags: bytes[8],
            tile_scheme: bytes[9],
            compression,
            digest_algo,
            root_dir_off,
            root_dir_len,
            leaf_dir_off,
            leaf_dir_len,
            meta_cbor_off,
            meta_cbor_len,
            tile_data_off,
            tile_data_len,
            dict_off,
            dict_len,
            content_digest,
        })
    }

    /// Check that every section lies inside the archive without overlapping another, and that the root
    /// directory is strictly ascending with every tile inside `tile_data`, apart from the others and,
    /// if raw, on a 64-byte boundary. Contents are not checked: see [`Self::verify_digest`].
    pub fn validate_archive(&self, archive: &[u8]) -> bool {
        let sections = [
            (0, GGTILE_HEADER_LEN as u64),
            (self.root_dir_off, self.root_dir_len),
            (self.leaf_dir_off, self.leaf_dir_len),
            (self.meta_cbor_off, self.meta_cbor_len),
            (self.dict_off, self.dict_len),
            (self.tile_data_off, self.tile_data_len),
        ];
        for (i, &(off, len)) in sections.iter().enumerate() {
            if len > 0
                && (section(archive, off, len).is_none()
                    || sections[..i].iter().any(|&s| overlap(s, (off, len))))
            {
                return false;
            }
        }
        let Some(dir) = section(archive, self.root_dir_off, self.root_dir_len) else {
            return false;
        };
        if dir.len() % ROOT_DIR_ENTRY_LEN != 0 {
            return false;
        }
        let entries = || {
            dir.chunks_exact(ROOT_DIR_ENTRY_LEN)
                .filter_map(RootDirEntry::decode)
        };
        let mut prev_id: Option<u64> = None;
        for (i, e) in entries().enumerate() {
            let tile = (e.rel_off, u64::from(e.len));
            if prev_id.is_some_and(|p| e.cell_id <= p)
                || !e
                    .rel_off
                    .checked_add(tile.1)
                    .is_some_and(|end| end <= self.tile_data_len)
                || (self.compression == 0 && e.rel_off % 64 != 0)
                || entries()
                    .take(i)
                    .any(|o| overlap((o.rel_off, u64::from(o.len)), tile))
            {
                return false;
            }
            prev_id = Some(e.cell_id);
        }
        true
    }

    /// Recompute `content_digest` over the header metadata and declared sections. This reads the
    /// whole archive, so run it once after a download. `None` means it cannot be checked: the
    /// archive carries no digest (all zeros) or has sections out of bounds.
    ///
    /// `digest_algo = 1` (BLAKE3) covers the 96-byte header prefix (magic through `dict_len`, every
    /// header byte before `content_digest`) and the `root_dir`, `leaf_dir`, `meta_cbor`, `dict` and
    /// `tile_data` sections in that order, each framed with its little-endian `u64` length. See
    /// [`blake3_content_digest`]. `digest_algo = 0` is the legacy FNV-1a digest over
    /// `root_dir || tile_data`; it finds corruption but does not protect against a deliberate change.
    pub fn verify_digest(&self, archive: &[u8]) -> Option<bool> {
        if self.content_digest == [0; 32] {
            return None;
        }
        let computed = match self.digest_algo {
            digest_algo::NONE_OR_DEV_FNV1A256 => {
                let dir = section(archive, self.root_dir_off, self.root_dir_len)?;
                let tiles = section(archive, self.tile_data_off, self.tile_data_len)?;
                fnv1a_256(&[dir, tiles])
            }
            digest_algo::BLAKE3 => {
                let header = archive.get(..GGTILE_HEADER_METADATA_LEN)?;
                let root_dir = section(archive, self.root_dir_off, self.root_dir_len)?;
                let leaf_dir = section(archive, self.leaf_dir_off, self.leaf_dir_len)?;
                let meta_cbor = section(archive, self.meta_cbor_off, self.meta_cbor_len)?;
                let dict = section(archive, self.dict_off, self.dict_len)?;
                let tile_data = section(archive, self.tile_data_off, self.tile_data_len)?;
                blake3_content_digest(header, &[root_dir, leaf_dir, meta_cbor, dict, tile_data])
            }
            _ => return None,
        };
        Some(computed == self.content_digest)
    }

    /// Zero-alloc binary search in the archive's sorted root directory for raw (`compression == 0`) tiles.
    pub fn lookup_tile_slice<'a>(&self, archive: &'a [u8], cell_id: u64) -> Option<&'a [u8]> {
        if self.compression != 0 {
            return None;
        }
        let dir_start = usize::try_from(self.root_dir_off).ok()?;
        let dir_len = usize::try_from(self.root_dir_len).ok()?;
        let dir_end = dir_start.checked_add(dir_len)?;
        if dir_end > archive.len() || dir_len % ROOT_DIR_ENTRY_LEN != 0 {
            return None;
        }
        let dir = &archive[dir_start..dir_end];
        let count = dir_len / ROOT_DIR_ENTRY_LEN;
        let mut lo = 0usize;
        let mut hi = count;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let entry = RootDirEntry::decode(&dir[mid * ROOT_DIR_ENTRY_LEN..])?;
            match entry.cell_id.cmp(&cell_id) {
                core::cmp::Ordering::Less => lo = mid + 1,
                core::cmp::Ordering::Greater => hi = mid,
                core::cmp::Ordering::Equal => {
                    let rel_end = entry.rel_off.checked_add(entry.len as u64)?;
                    if rel_end > self.tile_data_len {
                        return None;
                    }
                    let abs_start =
                        usize::try_from(self.tile_data_off.checked_add(entry.rel_off)?).ok()?;
                    let abs_end = abs_start.checked_add(entry.len as usize)?;
                    return archive.get(abs_start..abs_end);
                }
            }
        }
        None
    }
}

/// Expanded 36-byte `.ggtile` v2 edge record.
///
/// Heading fields `bearing_start_q` / `bearing_end_q` are **CW+ from True North** in
/// `[0, 360)` quantized to `360° / 65536 ≈ 0.0055°`. `mean_curv` is signed **`1e-4 rad/m`**
/// (`-127..=+127`, `-128` reserved for unknown).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeRecordV2 {
    pub u_node: u16,
    pub v_node: u16,
    pub len_dm: u16,
    pub bearing_start_q: u16,
    pub bearing_end_q: u16,
    pub mean_curv: i8,
    pub grade_qtr_pct: i8,
    pub banking_est: i8,
    /// Stacked deck layer in `-12..=+12`.
    pub layer: i8,
    pub width_dm: u8,
    /// `0 = unknown`, `255 = unlimited`.
    pub speed_kph: u8,
    pub portal_id: u16,
    pub structure: EdgeStructure,
    pub transit_flags: u16,
    pub road_class_meta: u16,
    pub geom_off: u32,
}

impl EdgeRecordV2 {
    pub fn encode(&self, out: &mut [u8; EDGE_RECORD_V2_LEN]) {
        *out = [0u8; EDGE_RECORD_V2_LEN];
        out[0..2].copy_from_slice(&self.u_node.to_le_bytes());
        out[2..4].copy_from_slice(&self.v_node.to_le_bytes());
        out[4..6].copy_from_slice(&self.len_dm.to_le_bytes());
        out[6..8].copy_from_slice(&self.bearing_start_q.to_le_bytes());
        out[8..10].copy_from_slice(&self.bearing_end_q.to_le_bytes());
        out[10] = self.mean_curv as u8;
        out[11] = self.grade_qtr_pct as u8;
        out[12] = self.banking_est as u8;
        out[13] = self.layer as u8;
        out[14] = self.width_dm;
        out[15] = self.speed_kph;
        out[16..18].copy_from_slice(&self.portal_id.to_le_bytes());
        out[18] = self.structure as u8;
        // Byte 19 reserved = 0; bytes 28..36 reserved = 0 (C1 Hermite block in v2.x).
        out[20..22].copy_from_slice(&self.transit_flags.to_le_bytes());
        out[22..24].copy_from_slice(&self.road_class_meta.to_le_bytes());
        out[24..28].copy_from_slice(&self.geom_off.to_le_bytes());
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < EDGE_RECORD_V2_LEN {
            return None;
        }
        let structure = EdgeStructure::from_u8(bytes[18])?;
        let layer = bytes[13] as i8;
        if !(-12..=12).contains(&layer) {
            return None;
        }
        Some(Self {
            u_node: u16::from_le_bytes([bytes[0], bytes[1]]),
            v_node: u16::from_le_bytes([bytes[2], bytes[3]]),
            len_dm: u16::from_le_bytes([bytes[4], bytes[5]]),
            bearing_start_q: u16::from_le_bytes([bytes[6], bytes[7]]),
            bearing_end_q: u16::from_le_bytes([bytes[8], bytes[9]]),
            mean_curv: bytes[10] as i8,
            grade_qtr_pct: bytes[11] as i8,
            banking_est: bytes[12] as i8,
            layer,
            width_dm: bytes[14],
            speed_kph: bytes[15],
            portal_id: u16::from_le_bytes([bytes[16], bytes[17]]),
            structure,
            transit_flags: u16::from_le_bytes([bytes[20], bytes[21]]),
            road_class_meta: u16::from_le_bytes([bytes[22], bytes[23]]),
            geom_off: u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]),
        })
    }

    #[inline]
    pub fn bearing_start_deg(&self) -> f64 {
        (self.bearing_start_q as f64) * (360.0 / 65_536.0)
    }

    #[inline]
    pub fn bearing_end_deg(&self) -> f64 {
        (self.bearing_end_q as f64) * (360.0 / 65_536.0)
    }

    #[inline]
    pub fn yaw_enu_start_rad(&self) -> f64 {
        let raw = (90.0 - self.bearing_start_deg()) * (core::f64::consts::PI / 180.0);
        libm::remainder(raw, 2.0 * core::f64::consts::PI)
    }
}

/// Header bytes before `content_digest` (magic, version, flags and section descriptors).
pub const GGTILE_HEADER_METADATA_LEN: usize = 96;

/// `digest_algo = 1`: BLAKE3 over the 96-byte header prefix and each section in order, all framed
/// with their little-endian `u64` length. The sections are `root_dir`, `leaf_dir`, `meta_cbor`,
/// `dict` and `tile_data`; alignment padding is not covered.
pub fn blake3_content_digest(header_prefix: &[u8], sections: &[&[u8]]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&(header_prefix.len() as u64).to_le_bytes());
    hasher.update(header_prefix);
    for s in sections {
        hasher.update(&(s.len() as u64).to_le_bytes());
        hasher.update(s);
    }
    *hasher.finalize().as_bytes()
}

/// `digest_algo = 0` (legacy): four 64-bit FNV-1a lanes with different offsets over the concatenated `sections`.
pub fn fnv1a_256(sections: &[&[u8]]) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (lane, chunk) in out.chunks_exact_mut(8).enumerate() {
        let mut h = 0xcbf2_9ce4_8422_2325u64 ^ (lane as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        for &b in sections.iter().copied().flatten() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        chunk.copy_from_slice(&h.to_le_bytes());
    }
    out
}

fn section(archive: &[u8], off: u64, len: u64) -> Option<&[u8]> {
    if len == 0 {
        return Some(&[]);
    }
    let start = usize::try_from(off).ok()?;
    let end = usize::try_from(off.checked_add(len)?).ok()?;
    archive.get(start..end)
}

/// Whether two `(offset, length)` ranges that do not wrap share a byte.
fn overlap(a: (u64, u64), b: (u64, u64)) -> bool {
    a.0 < b.0 + b.1 && b.0 < a.0 + a.1 && a.1 > 0 && b.1 > 0
}

#[inline]
fn u64_le(s: &[u8]) -> u64 {
    u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_and_edge_v2_roundtrip_and_wasm32_overflow_guard() {
        let hdr = TileHeaderV2 {
            version: GGTILE_VERSION,
            flags: 0,
            crs_flags: 0,
            tile_scheme: 0,
            compression: 0,
            digest_algo: digest_algo::NONE_OR_DEV_FNV1A256,
            root_dir_off: 128,
            root_dir_len: 24,
            leaf_dir_off: 192,
            leaf_dir_len: 0,
            meta_cbor_off: 192,
            meta_cbor_len: 0,
            tile_data_off: 192, // 192 % 64 == 0!
            tile_data_len: 460,
            dict_off: 0,
            dict_len: 0,
            content_digest: [0xAB; 32],
        };
        let mut hbuf = [0u8; GGTILE_HEADER_LEN];
        hdr.encode(&mut hbuf);
        assert_eq!(TileHeaderV2::decode(&hbuf).unwrap(), hdr);

        // Reject > MAX_ROOT_DIR_LEN in upper 32 bits (wasm32 truncation attack!)
        let mut bad = hbuf;
        bad[24..32].copy_from_slice(&0x0000_0001_0000_0018_u64.to_le_bytes());
        assert!(TileHeaderV2::decode(&bad).is_none());

        // Reject unaligned tile_data_off when compression == 0
        let mut unaligned = hbuf;
        unaligned[64..72].copy_from_slice(&144_u64.to_le_bytes());
        assert!(TileHeaderV2::decode(&unaligned).is_none());

        // Reject tile_data_off < GGTILE_HEADER_LEN even when divisible by 64 (e.g. 64)
        let mut low_td = hbuf;
        low_td[64..72].copy_from_slice(&64_u64.to_le_bytes());
        assert!(TileHeaderV2::decode(&low_td).is_none());

        // Reject overlapping root_dir and tile_data
        let mut overlap = hbuf;
        overlap[64..72].copy_from_slice(&128_u64.to_le_bytes());
        assert!(TileHeaderV2::decode(&overlap).is_none());

        // Validate root dir sort/uniqueness, tile bounds, alignment and overlap
        let mut archive = [0u8; 320];
        let mut h2 = hdr;
        h2.root_dir_len = 48;
        h2.tile_data_len = 128;
        h2.encode((&mut archive[0..128]).try_into().unwrap());
        let mut set = |i: usize, cell_id, rel_off, len| {
            let e = RootDirEntry {
                cell_id,
                rel_off,
                len,
                flags: 0,
            };
            e.encode((&mut archive[128 + 24 * i..][..24]).try_into().unwrap());
            let dec = TileHeaderV2::decode(&archive).unwrap();
            (
                dec.validate_archive(&archive),
                dec.lookup_tile_slice(&archive, 20).map(<[u8]>::len),
            )
        };
        set(0, 10, 0, 32);
        assert_eq!(set(1, 20, 64, 32), (true, Some(32)));
        assert_eq!(set(1, 20, 64, 65), (false, None)); // Past the end of tile_data
        assert_eq!(set(1, 20, u64::MAX, 32), (false, None)); // Offset wraps
        assert!(!set(1, 20, 32, 32).0); // Unaligned raw tile
        assert!(!set(1, 20, 0, 32).0); // Overlaps the first tile
        assert!(!set(1, 10, 64, 32).0); // Duplicate cell

        let edge = EdgeRecordV2 {
            u_node: 12,
            v_node: 44,
            len_dm: 1850,
            bearing_start_q: 16_384, // 90° True North (East)
            bearing_end_q: 16_384,
            mean_curv: 30, // 0.0030 rad/m (1e-4 units!)
            grade_qtr_pct: -12,
            banking_est: -8,
            layer: -2,
            width_dm: 110,
            speed_kph: 80,
            portal_id: 7,
            structure: EdgeStructure::Tunnel,
            transit_flags: edge_flags::ONEWAY_FWD | edge_flags::SVF_OBSERVED_3D,
            road_class_meta: 3,
            geom_off: 128,
        };
        let mut ebuf = [0u8; EDGE_RECORD_V2_LEN];
        edge.encode(&mut ebuf);
        let ed = EdgeRecordV2::decode(&ebuf).unwrap();
        assert_eq!(ed, edge);
        assert!((ed.bearing_start_deg() - 90.0).abs() < 1e-6);
        assert!(ed.yaw_enu_start_rad().abs() < 1e-6);
    }

    #[test]
    fn blake3_digest_covers_header_and_frames_sections() {
        let header = [0x42u8; GGTILE_HEADER_METADATA_LEN];
        let framed = blake3_content_digest(&header, &[b"ab", b"c"]);
        assert_ne!(framed, blake3_content_digest(&header, &[b"a", b"bc"]));
        assert_ne!(framed, blake3_content_digest(&header, &[b"abc"]));
        assert_ne!(framed, blake3_content_digest(&header, &[b"ab", b"c", b""]));
        let mut other = header;
        other[0] ^= 1;
        assert_ne!(framed, blake3_content_digest(&other, &[b"ab", b"c"]));
    }

    #[test]
    fn sections_outside_the_archive_or_overlapping_are_rejected() {
        let mut hdr = TileHeaderV2 {
            version: GGTILE_VERSION,
            flags: 0,
            crs_flags: 0,
            tile_scheme: 0,
            compression: 0,
            digest_algo: digest_algo::NONE_OR_DEV_FNV1A256,
            root_dir_off: 128,
            root_dir_len: 0,
            leaf_dir_off: 128,
            leaf_dir_len: 16,
            meta_cbor_off: 144,
            meta_cbor_len: 16,
            tile_data_off: 192,
            tile_data_len: 64,
            dict_off: 160,
            dict_len: 32,
            content_digest: [0; 32],
        };
        let archive = [0u8; 256];
        assert!(hdr.validate_archive(&archive));
        assert!(!hdr.validate_archive(&archive[..255]));
        for (off, len) in [
            (200, 57),         // One byte past the end
            (1 << 40, 1),      // Far past the end
            (u64::MAX - 1, 8), // Wraps
            (127, 1),          // In the header
            (255, 1),          // In the tile data
            (159, 1),          // In another optional section
        ] {
            let good = hdr;
            (hdr.dict_off, hdr.dict_len) = (off, len);
            assert!(!hdr.validate_archive(&archive), "dict at {off}+{len}");
            hdr = good;
        }
    }
}
