//! `.ggtile` v2 (`GGGT`) cache-line-aligned single-file 3D road-graph archive structures
//! (RFC-0001 §6.1). Little-endian zero-copy codecs — no `serde`, no `alloc`, no `unsafe`.

pub const GGTILE_MAGIC: [u8; 4] = *b"GGGT";
pub const GGTILE_VERSION: u16 = 2;
pub const GGTILE_HEADER_LEN: usize = 128;
/// Guarantees a single cold HTTP GET (`Range: bytes=0-16383`) boots header + root dir.
pub const MAX_ROOT_DIR_LEN: usize = 16_256;
pub const EDGE_RECORD_V2_LEN: usize = 36;

/// Mutually exclusive physical road structure (fixes v1 overlapping tunnel+bridge bools).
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

/// Transit / edge flags inside `EdgeRecordV2::transit_flags`.
pub mod edge_flags {
    pub const IS_FERRY: u16 = 1 << 0; // Triggers TRANSIT_AMBIGUITY
    pub const IS_RAIL_OR_SHUTTLE: u16 = 1 << 1;
    pub const IS_PARKING_AISLE: u16 = 1 << 2;
    pub const IS_RAMP: u16 = 1 << 3;
    pub const IS_ROUNDABOUT: u16 = 1 << 4;
    pub const ONEWAY_FWD: u16 = 1 << 5;
    pub const ONEWAY_REV: u16 = 1 << 6;
    pub const TURN_RESTR_PRESENT: u16 = 1 << 7;
    /// Bits 8..11 = `svf_prior` (0..7 sky-view class); bit 11 = `svf_source` (`1 = observed_3d`).
    pub const SVF_PRIOR_SHIFT: u16 = 8;
    pub const SVF_OBSERVED_3D: u16 = 1 << 11;
}

/// 128-byte cache-line-aligned `.ggtile` v2 archive header.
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
    pub content_blake3: [u8; 32],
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
        out[12..20].copy_from_slice(&self.root_dir_off.to_le_bytes());
        out[20..28].copy_from_slice(&self.root_dir_len.to_le_bytes());
        out[28..36].copy_from_slice(&self.leaf_dir_off.to_le_bytes());
        out[36..44].copy_from_slice(&self.leaf_dir_len.to_le_bytes());
        out[44..52].copy_from_slice(&self.meta_cbor_off.to_le_bytes());
        out[52..60].copy_from_slice(&self.meta_cbor_len.to_le_bytes());
        out[60..68].copy_from_slice(&self.tile_data_off.to_le_bytes());
        out[68..76].copy_from_slice(&self.tile_data_len.to_le_bytes());
        out[76..84].copy_from_slice(&self.dict_off.to_le_bytes());
        out[84..92].copy_from_slice(&self.dict_len.to_le_bytes());
        out[92..124].copy_from_slice(&self.content_blake3);
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < GGTILE_HEADER_LEN || bytes[0..4] != GGTILE_MAGIC {
            return None;
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != GGTILE_VERSION {
            return None;
        }
        let root_dir_len = u64_le(&bytes[20..28]);
        if root_dir_len as usize > MAX_ROOT_DIR_LEN {
            return None;
        }
        let mut content_blake3 = [0u8; 32];
        content_blake3.copy_from_slice(&bytes[92..124]);
        Some(Self {
            version,
            flags: u16::from_le_bytes([bytes[6], bytes[7]]),
            crs_flags: bytes[8],
            tile_scheme: bytes[9],
            compression: bytes[10],
            root_dir_off: u64_le(&bytes[12..20]),
            root_dir_len,
            leaf_dir_off: u64_le(&bytes[28..36]),
            leaf_dir_len: u64_le(&bytes[36..44]),
            meta_cbor_off: u64_le(&bytes[44..52]),
            meta_cbor_len: u64_le(&bytes[52..60]),
            tile_data_off: u64_le(&bytes[60..68]),
            tile_data_len: u64_le(&bytes[68..76]),
            dict_off: u64_le(&bytes[76..84]),
            dict_len: u64_le(&bytes[84..92]),
            content_blake3,
        })
    }
}

/// Expanded 36-byte `.ggtile` v2 edge record (fixes all v1 truncation/overlap flaws).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeRecordV2 {
    pub u_node: u16,
    pub v_node: u16,
    /// Edge length in decimeters (edges split `≤ 6 km` to stay safely inside `u16`).
    pub len_dm: u16,
    /// Heading quantized to `360° / 65536 ≈ 0.0055°` (fixes coarse `1.41°` v1 `u8`!).
    pub hdg_start_q: u16,
    pub hdg_end_q: u16,
    pub mean_curv: i8,
    pub grade_qtr_pct: i8,
    /// Superelevation / banking cross-slope estimate (quarter-degrees).
    pub banking_est: i8,
    /// Stacked deck layer in `-12..=+12` (covers deep Dubai garages & interchanges).
    pub layer: i8,
    /// Physical carriageway width in decimeters (e.g., `37 = 3.7 m`).
    pub width_dm: u8,
    /// `0 = unknown`, `255 = unlimited`.
    pub speed_kph: u8,
    /// Tunnel/garage portal group ID for baro piston blanking & HMM gating.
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
        out[6..8].copy_from_slice(&self.hdg_start_q.to_le_bytes());
        out[8..10].copy_from_slice(&self.hdg_end_q.to_le_bytes());
        out[10] = self.mean_curv as u8;
        out[11] = self.grade_qtr_pct as u8;
        out[12] = self.banking_est as u8;
        out[13] = self.layer as u8;
        out[14] = self.width_dm;
        out[15] = self.speed_kph;
        out[16..18].copy_from_slice(&self.portal_id.to_le_bytes());
        out[18] = self.structure as u8;
        out[20..22].copy_from_slice(&self.transit_flags.to_le_bytes());
        out[22..24].copy_from_slice(&self.road_class_meta.to_le_bytes());
        out[24..28].copy_from_slice(&self.geom_off.to_le_bytes());
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < EDGE_RECORD_V2_LEN {
            return None;
        }
        let structure = EdgeStructure::from_u8(bytes[18])?;
        Some(Self {
            u_node: u16::from_le_bytes([bytes[0], bytes[1]]),
            v_node: u16::from_le_bytes([bytes[2], bytes[3]]),
            len_dm: u16::from_le_bytes([bytes[4], bytes[5]]),
            hdg_start_q: u16::from_le_bytes([bytes[6], bytes[7]]),
            hdg_end_q: u16::from_le_bytes([bytes[8], bytes[9]]),
            mean_curv: bytes[10] as i8,
            grade_qtr_pct: bytes[11] as i8,
            banking_est: bytes[12] as i8,
            layer: bytes[13] as i8,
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
    pub fn heading_start_deg(&self) -> f64 {
        (self.hdg_start_q as f64) * (360.0 / 65_536.0)
    }
}

#[inline]
fn u64_le(s: &[u8]) -> u64 {
    u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_and_edge_v2_roundtrip() {
        let hdr = TileHeaderV2 {
            version: GGTILE_VERSION,
            flags: 0,
            crs_flags: 0,
            tile_scheme: 0,
            compression: 2,
            root_dir_off: 128,
            root_dir_len: 4096,
            leaf_dir_off: 4224,
            leaf_dir_len: 0,
            meta_cbor_off: 4224,
            meta_cbor_len: 512,
            tile_data_off: 4736,
            tile_data_len: 900_000,
            dict_off: 0,
            dict_len: 0,
            content_blake3: [0xAB; 32],
        };
        let mut hbuf = [0u8; GGTILE_HEADER_LEN];
        hdr.encode(&mut hbuf);
        let decoded = TileHeaderV2::decode(&hbuf).unwrap();
        assert_eq!(decoded, hdr);

        let edge = EdgeRecordV2 {
            u_node: 12,
            v_node: 44,
            len_dm: 1850,
            hdg_start_q: 16_384, // exactly 90°
            hdg_end_q: 16_384,
            mean_curv: 4,
            grade_qtr_pct: -12, // -3% tunnel descent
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
        assert!((ed.heading_start_deg() - 90.0).abs() < 1e-6);
    }
}
