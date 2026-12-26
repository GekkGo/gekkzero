//! `gekkzero-graphc` — Offline `.ggtile` v2 (`GGGT`) tile compiler & topology QA checker.
//!
//! Fixed Geospatial Audit #1, #3, #4, #5, #7, #8, #9, #10, #11, #14, #15, #18:
//! - Hard errors on `edges > u16::MAX`, `adj_flat > u16::MAX`, node degree `> 255`,
//!   non-finite values, or vertex offset `> 1638.35 m` (NO silent `i16` clipping!).
//! - 64-byte aligned `tile_data_off` (`192 % 64 == 0`) when `compression == 0`.
//! - Real sorted 24-byte `RootDirEntry` with `lat_lon_to_s2_hilbert`.
//! - BLAKE3 content digest (`digest_algo::BLAKE3`) over header metadata and length-framed sections.
//! - `mean_curv` consistently scaled in **`1e-4 rad/m`**, fixed `prev_yaw: Option<f64>`.
//! - Wrapped `enu_yaw_to_bearing_u16` (CW+ from True North, zero saturation at `359.999°`).
//! - Closed Dubai demo corridor ramp portal (`PortalExit` node + valid surface continuation).

#![deny(clippy::all)]

use gekkzero_graph::{
    EDGE_RECORD_V2_LEN, EdgeRecordV2, EdgeStructure, GGTILE_HEADER_LEN, GGTILE_HEADER_METADATA_LEN,
    GGTILE_VERSION, NODE_RECORD_LEN, NodeType, ROOT_DIR_ENTRY_LEN, RootDirEntry, TILE_HEADER_LEN,
    TileHeaderV2, TileNode, TileView, blake3_content_digest, digest_algo, edge_flags,
    lat_lon_to_s2_hilbert,
};

const MAX_I16_COORD_M: f64 = 1638.35;
/// Larger gaps between a polyline and its nodes are not rounding, and a match would jump across them.
const MAX_ENDPOINT_GAP_M: f64 = 1.0;

#[derive(Clone, Debug)]
pub struct SourceNode {
    pub x_m: f64,
    pub y_m: f64,
    pub z_m: f64,
    pub node_type: NodeType,
    pub layer: i8,
}

#[derive(Clone, Debug)]
pub struct SourceEdge {
    pub u: u16,
    pub v: u16,
    pub pts: Vec<[f64; 3]>,
    pub layer: i8,
    pub structure: EdgeStructure,
    pub width_m: f64,
    pub speed_kph: u8,
    pub portal_id: u16,
    pub banking_deg: f64,
    pub transit_flags: u16,
}

#[derive(Clone, Debug, Default)]
pub struct QaReport {
    pub steep_grade_warnings: Vec<String>,
    pub long_edge_warnings: Vec<String>,
    pub unclosed_portal_warnings: Vec<String>,
}

/// Compile one tile and an archive that holds it. Returns `(archive, tile, qa)`.
///
/// The tile is stored under the L13 cell of the origin and holds every road given, including roads
/// that run into neighbouring cells. Look it up with the origin: a lookup with a position in a
/// neighbouring cell finds nothing.
pub fn compile_single_tile(
    origin_lat_deg: f64,
    origin_lon_deg: f64,
    base_z_m: f64,
    nodes: &[SourceNode],
    edges: &[SourceEdge],
) -> Result<(Vec<u8>, Vec<u8>, QaReport), String> {
    if !origin_lat_deg.is_finite()
        || !origin_lon_deg.is_finite()
        || !base_z_m.is_finite()
        || !(-90.0..=90.0).contains(&origin_lat_deg)
        || !(-180.0..=180.0).contains(&origin_lon_deg)
    {
        return Err("Invalid or non-finite tile origin".into());
    }
    if nodes.len() > u16::MAX as usize {
        return Err("Tile exceeds u16 node limit — adaptive L15 split required".into());
    }
    if edges.len() > u16::MAX as usize {
        return Err("Tile exceeds u16 edge limit — adaptive L15 split required".into());
    }
    // The header stores whole decimetres, and vertices must be relative to what a reader adds back.
    let base_z_dm = (base_z_m * 10.0).round();
    if base_z_dm.abs() > f64::from(i32::MAX) {
        return Err("Tile base height is out of range".into());
    }
    let base_z_m = base_z_dm * 0.1;
    let cell_id = lat_lon_to_s2_hilbert(origin_lat_deg, origin_lon_deg, 13)
        .ok_or_else(|| "Failed to compute S2 Hilbert cell_id".to_string())?;

    let mut qa = QaReport::default();
    let mut adj_lists: Vec<Vec<u16>> = vec![Vec::new(); nodes.len()];
    let mut portal_has_entry = std::collections::BTreeSet::new();
    let mut portal_has_exit = std::collections::BTreeSet::new();
    let mut portal_ids = std::collections::BTreeSet::new();

    for (ni, n) in nodes.iter().enumerate() {
        if !n.x_m.is_finite() || !n.y_m.is_finite() || !n.z_m.is_finite() {
            return Err(format!("Node {ni} has non-finite coordinates"));
        }
        if n.x_m.abs() > MAX_I16_COORD_M
            || n.y_m.abs() > MAX_I16_COORD_M
            || (n.z_m - base_z_m).abs() > MAX_I16_COORD_M
        {
            return Err(format!(
                "Node {ni} is more than {MAX_I16_COORD_M} m from the tile origin"
            ));
        }
        if !(-12..=12).contains(&n.layer) {
            return Err(format!("Node {ni} layer {} out of -12..=12", n.layer));
        }
    }

    for (ei, e) in edges.iter().enumerate() {
        if e.u as usize >= nodes.len() || e.v as usize >= nodes.len() {
            return Err(format!("Edge {ei} references invalid node"));
        }
        if e.u == e.v {
            return Err(format!("Edge {ei} is a self-loop"));
        }
        if !(-12..=12).contains(&e.layer) {
            return Err(format!("Edge {ei} layer {} out of -12..=12", e.layer));
        }
        if !e.width_m.is_finite() || e.width_m <= 0.0 || !e.banking_deg.is_finite() {
            return Err(format!("Edge {ei} has invalid width or banking"));
        }
        // Edges are directed, so each one already says which way it may be driven.
        if e.transit_flags & edge_flags::ONEWAY_REV != 0 {
            return Err(format!(
                "Edge {ei} runs against its own one-way flag: swap u and v and set ONEWAY_FWD"
            ));
        }
        adj_lists[e.u as usize].push(ei as u16);
        if e.portal_id != 0 {
            portal_ids.insert(e.portal_id);
            if nodes[e.u as usize].node_type == NodeType::PortalEntry {
                portal_has_entry.insert(e.portal_id);
            }
            if nodes[e.v as usize].node_type == NodeType::PortalExit {
                portal_has_exit.insert(e.portal_id);
            }
        }
    }
    for pid in portal_ids {
        if !portal_has_entry.contains(&pid) || !portal_has_exit.contains(&pid) {
            qa.unclosed_portal_warnings.push(format!(
                "Portal group {pid} missing matching PortalEntry/PortalExit"
            ));
        }
    }

    let mut adj_flat: Vec<u16> = Vec::with_capacity(edges.len());
    let mut adj_offsets: Vec<u16> = Vec::with_capacity(nodes.len());
    for (ni, lst) in adj_lists.iter().enumerate() {
        if lst.len() > 255 {
            return Err(format!("Node {ni} out-degree {} > 255", lst.len()));
        }
        if adj_flat.len() + lst.len() > u16::MAX as usize {
            return Err("CSR adjacency overflows u16".into());
        }
        adj_offsets.push(adj_flat.len() as u16);
        adj_flat.extend_from_slice(lst);
    }

    let mut verts_bytes: Vec<u8> = Vec::new();
    let mut vtx_cursor: u32 = 0;
    let mut edge_recs: Vec<EdgeRecordV2> = Vec::with_capacity(edges.len());

    for (ei, e) in edges.iter().enumerate() {
        if e.pts.len() < 2 {
            return Err(format!("Edge {ei} has fewer than 2 vertices"));
        }
        for (p, ni) in [(e.pts[0], e.u), (e.pts[e.pts.len() - 1], e.v)] {
            let n = &nodes[ni as usize];
            let (dx, dy, dz) = (p[0] - n.x_m, p[1] - n.y_m, p[2] - n.z_m);
            let gap = libm::sqrt(dx * dx + dy * dy + dz * dz);
            if gap > MAX_ENDPOINT_GAP_M {
                return Err(format!(
                    "Edge {ei} polyline ends {gap:.1} m away from node {ni}"
                ));
            }
        }
        let geom_off = TileView::pack_geom_ref(vtx_cursor, e.pts.len() as u32)
            .ok_or_else(|| format!("Edge {ei} vertex range overflow"))?;

        let mut total_len = 0.0;
        let mut total_d_yaw = 0.0;
        let mut prev_yaw: Option<f64> = None;
        let mut max_grade_pct = 0.0_f64;

        for (pi, p) in e.pts.iter().enumerate() {
            let dz_base = p[2] - base_z_m;
            if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() {
                return Err(format!("Edge {ei} vertex {pi} non-finite"));
            }
            if p[0].abs() > MAX_I16_COORD_M
                || p[1].abs() > MAX_I16_COORD_M
                || dz_base.abs() > MAX_I16_COORD_M
            {
                return Err(format!(
                    "Edge {ei} vertex {pi} exceeds ±{MAX_I16_COORD_M} m i16 quantization range"
                ));
            }
            let x_q = (p[0] / 0.05).round() as i16;
            let y_q = (p[1] / 0.05).round() as i16;
            let z_q = (dz_base / 0.05).round() as i16;
            verts_bytes.extend_from_slice(&x_q.to_le_bytes());
            verts_bytes.extend_from_slice(&y_q.to_le_bytes());
            verts_bytes.extend_from_slice(&z_q.to_le_bytes());
            vtx_cursor += 1;

            if pi > 0 {
                let prev = e.pts[pi - 1];
                let dx = p[0] - prev[0];
                let dy = p[1] - prev[1];
                let dz = p[2] - prev[2];
                let seg = libm::sqrt(dx * dx + dy * dy);
                total_len += seg;
                if seg > 0.1 {
                    let yaw = libm::atan2(dy, dx);
                    if let Some(py) = prev_yaw {
                        total_d_yaw += wrap_pi(yaw - py);
                    }
                    prev_yaw = Some(yaw);
                    let gp = (dz / seg).abs() * 100.0;
                    if gp > max_grade_pct {
                        max_grade_pct = gp;
                    }
                }
            }
        }
        if max_grade_pct > 15.0 {
            qa.steep_grade_warnings
                .push(format!("Edge {ei} max grade {max_grade_pct:.1}% > 15%"));
        }
        if total_len < 0.05 {
            return Err(format!("Edge {ei} has no length"));
        }
        if total_len > 6_553.5 {
            return Err(format!(
                "Edge {ei} len {total_len:.1} m exceeds u16 len_dm limit (6553.5 m)"
            ));
        }
        if total_len > 6_000.0 {
            qa.long_edge_warnings
                .push(format!("Edge {ei} len {total_len:.1} m > 6 km split cap"));
        }

        let start = e.pts[0];
        let mut s_yaw = 0.0;
        for w in e.pts.windows(2) {
            let dx = w[1][0] - w[0][0];
            let dy = w[1][1] - w[0][1];
            if dx * dx + dy * dy > 1e-4 {
                s_yaw = libm::atan2(dy, dx);
                break;
            }
        }
        let en = e.pts[e.pts.len() - 1];
        let mut e_yaw = s_yaw;
        for w in e.pts.windows(2).rev() {
            let dx = w[1][0] - w[0][0];
            let dy = w[1][1] - w[0][1];
            if dx * dx + dy * dy > 1e-4 {
                e_yaw = libm::atan2(dy, dx);
                break;
            }
        }
        let bearing_start_q = enu_yaw_to_bearing_u16(s_yaw);
        let bearing_end_q = enu_yaw_to_bearing_u16(e_yaw);
        // Consistent `1e-4 rad/m` units across format, graphc, and tile decoder!
        let mean_curv = if total_len > 1.0 {
            ((total_d_yaw / total_len) / 1e-4)
                .round()
                .clamp(-127.0, 127.0) as i8
        } else {
            -128
        };
        let grade_qtr = if total_len > 1.0 {
            (((en[2] - start[2]) / total_len) * 100.0 * 4.0)
                .round()
                .clamp(-127.0, 127.0) as i8
        } else {
            0
        };

        edge_recs.push(EdgeRecordV2 {
            u_node: e.u,
            v_node: e.v,
            len_dm: (total_len * 10.0).round().clamp(0.0, u16::MAX as f64) as u16,
            bearing_start_q,
            bearing_end_q,
            mean_curv,
            grade_qtr_pct: grade_qtr,
            banking_est: (e.banking_deg * 4.0).round().clamp(-127.0, 127.0) as i8,
            layer: e.layer,
            width_dm: (e.width_m * 10.0).round().clamp(0.0, 255.0) as u8,
            speed_kph: e.speed_kph,
            portal_id: e.portal_id,
            structure: e.structure,
            transit_flags: e.transit_flags,
            road_class_meta: 1,
            geom_off,
        });
    }

    let mut tile = Vec::with_capacity(
        TILE_HEADER_LEN
            + nodes.len() * NODE_RECORD_LEN
            + adj_flat.len() * 2
            + edge_recs.len() * EDGE_RECORD_V2_LEN
            + verts_bytes.len(),
    );
    let mut th = [0u8; TILE_HEADER_LEN];
    th[0..4].copy_from_slice(&((origin_lat_deg * 1e7).round() as i32).to_le_bytes());
    th[4..8].copy_from_slice(&((origin_lon_deg * 1e7).round() as i32).to_le_bytes());
    th[8..12].copy_from_slice(&(base_z_dm as i32).to_le_bytes());
    th[12..14].copy_from_slice(&(nodes.len() as u16).to_le_bytes());
    th[14..16].copy_from_slice(&(edge_recs.len() as u16).to_le_bytes());
    th[16..20].copy_from_slice(&(adj_flat.len() as u32).to_le_bytes());
    th[20..24].copy_from_slice(&vtx_cursor.to_le_bytes());
    tile.extend_from_slice(&th);

    for (ni, n) in nodes.iter().enumerate() {
        let mut nb = [0u8; NODE_RECORD_LEN];
        TileNode {
            x_cm: (n.x_m * 100.0).round() as i32,
            y_cm: (n.y_m * 100.0).round() as i32,
            z_cm: (n.z_m * 100.0).round() as i32,
            node_type: n.node_type,
            layer: n.layer,
            adj_off: adj_offsets[ni],
            adj_deg: adj_lists[ni].len() as u8,
        }
        .encode(&mut nb);
        tile.extend_from_slice(&nb);
    }
    for &eid in &adj_flat {
        tile.extend_from_slice(&eid.to_le_bytes());
    }
    for er in &edge_recs {
        let mut eb = [0u8; EDGE_RECORD_V2_LEN];
        er.encode(&mut eb);
        tile.extend_from_slice(&eb);
    }
    tile.extend_from_slice(&verts_bytes);

    // Pad `tile_data_off` to a strict 64-byte boundary for raw mmap (Audit #5 fix: 192 % 64 == 0!).
    let root_dir_off = GGTILE_HEADER_LEN as u64;
    let root_dir_len = ROOT_DIR_ENTRY_LEN as u64;
    let raw_end = GGTILE_HEADER_LEN + ROOT_DIR_ENTRY_LEN;
    let tile_data_off = ((raw_end + 63) & !63) as u64;

    let entry = RootDirEntry {
        cell_id,
        rel_off: 0,
        len: tile.len() as u32,
        flags: 0,
    };
    let mut dir_bytes = [0u8; ROOT_DIR_ENTRY_LEN];
    entry.encode(&mut dir_bytes);

    let mut hdr = TileHeaderV2 {
        version: GGTILE_VERSION,
        flags: 0,
        crs_flags: 0,
        tile_scheme: 0,
        compression: 0,
        digest_algo: digest_algo::BLAKE3,
        root_dir_off,
        root_dir_len,
        leaf_dir_off: tile_data_off,
        leaf_dir_len: 0,
        meta_cbor_off: tile_data_off,
        meta_cbor_len: 0,
        tile_data_off,
        tile_data_len: tile.len() as u64,
        dict_off: 0,
        dict_len: 0,
        content_digest: [0; 32],
    };
    let mut hb = [0u8; GGTILE_HEADER_LEN];
    hdr.encode(&mut hb);
    hdr.content_digest = blake3_content_digest(
        &hb[..GGTILE_HEADER_METADATA_LEN],
        &[&dir_bytes, &[], &[], &[], &tile],
    );
    hdr.encode(&mut hb);
    let mut archive = Vec::with_capacity(tile_data_off as usize + tile.len());
    archive.extend_from_slice(&hb);
    archive.extend_from_slice(&dir_bytes);
    archive.resize(tile_data_off as usize, 0);
    archive.extend_from_slice(&tile);

    Ok((archive, tile, qa))
}

/// Deterministic **Dubai Demo Corridor** with closed tunnel portal, fork, and stacked deck.
/// One tile with its origin at 25.20, 55.27; its roads run up to 500 m east into the next cell.
pub fn build_dubai_demo_corridor() -> (Vec<u8>, Vec<u8>, QaReport) {
    let nodes = vec![
        SourceNode {
            x_m: 0.0,
            y_m: 0.0,
            z_m: 0.0,
            node_type: NodeType::PortalEntry,
            layer: 0,
        },
        SourceNode {
            x_m: 200.0,
            y_m: 0.0,
            z_m: -12.0,
            node_type: NodeType::Fork,
            layer: -1,
        },
        SourceNode {
            x_m: 500.0,
            y_m: 0.0,
            z_m: -12.0,
            node_type: NodeType::PortalExit,
            layer: -1,
        },
        SourceNode {
            x_m: 440.0,
            y_m: 160.0,
            z_m: 0.0,
            node_type: NodeType::PortalExit,
            layer: 0,
        },
        SourceNode {
            x_m: 200.0,
            y_m: 0.0,
            z_m: 8.0,
            node_type: NodeType::Intersection,
            layer: 1,
        },
        SourceNode {
            x_m: 500.0,
            y_m: 0.0,
            z_m: 8.0,
            node_type: NodeType::Intersection,
            layer: 1,
        },
    ];
    let mut ramp_pts = Vec::new();
    for i in 0..=20 {
        let u = i as f64 / 20.0;
        let x = 200.0 + 240.0 * u;
        let y = 160.0 * u * u;
        let z = -12.0 + 12.0 * u;
        ramp_pts.push([x, y, z]);
    }
    let edges = vec![
        SourceEdge {
            u: 0,
            v: 1,
            pts: vec![[0.0, 0.0, 0.0], [100.0, 0.0, -6.0], [200.0, 0.0, -12.0]],
            layer: -1,
            structure: EdgeStructure::Tunnel,
            width_m: 11.0,
            speed_kph: 80,
            portal_id: 1,
            banking_deg: 0.0,
            transit_flags: edge_flags::ONEWAY_FWD,
        },
        SourceEdge {
            u: 1,
            v: 2,
            pts: vec![
                [200.0, 0.0, -12.0],
                [350.0, 0.0, -12.0],
                [500.0, 0.0, -12.0],
            ],
            layer: -1,
            structure: EdgeStructure::Tunnel,
            width_m: 11.0,
            speed_kph: 80,
            portal_id: 1,
            banking_deg: 0.0,
            transit_flags: edge_flags::ONEWAY_FWD,
        },
        SourceEdge {
            u: 1,
            v: 3,
            pts: ramp_pts,
            layer: -1,
            structure: EdgeStructure::GarageRamp,
            width_m: 7.0,
            speed_kph: 60,
            portal_id: 1,
            banking_deg: -3.5,
            transit_flags: edge_flags::ONEWAY_FWD | edge_flags::IS_RAMP,
        },
        SourceEdge {
            u: 4,
            v: 5,
            pts: vec![[200.0, 0.0, 8.0], [350.0, 0.0, 8.0], [500.0, 0.0, 8.0]],
            layer: 1,
            structure: EdgeStructure::StackedDeck,
            width_m: 14.0,
            speed_kph: 100,
            portal_id: 0,
            banking_deg: 0.0,
            transit_flags: edge_flags::ONEWAY_FWD,
        },
    ];
    compile_single_tile(25.20, 55.27, -20.0, &nodes, &edges).expect("demo corridor valid")
}

#[inline]
fn enu_yaw_to_bearing_u16(yaw_rad: f64) -> u16 {
    if !yaw_rad.is_finite() {
        return 0;
    }
    let deg = (90.0 - yaw_rad * (180.0 / core::f64::consts::PI)).rem_euclid(360.0);
    // Exact wrap modulo 65536 (avoids saturating 359.999° to 65535!).
    (((deg / 360.0) * 65_536.0).round() as i32).rem_euclid(65_536) as u16
}

#[inline]
fn wrap_pi(a: f64) -> f64 {
    if !a.is_finite() {
        return 0.0;
    }
    libm::remainder(a, 2.0 * core::f64::consts::PI)
}
