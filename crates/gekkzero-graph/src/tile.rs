//! Zero-copy `#![no_std]` `.ggtile` v2 tile-payload decoder & 3D edge projection.
//!
//! Fixed Geospatial Audit #1, #6, #9, #16:
//! - Rejects `adj_count > u16::MAX`, non-monotonic CSR (`next_adj_off < adj_off`),
//!   node degree `> 255`, and out-of-range `edge_id` in `outgoing_edge`.
//! - Rejects `NaN`/`Inf` coordinates and `s_m`.
//! - `mean_curv` consistently scaled at **`1e-4 rad/m`**.
//! - Returns `grade_rad` from `sample_edge_pose` and drops redundant `interpolate_xy` call.

use crate::format::{EDGE_RECORD_V2_LEN, EdgeRecordV2, NodeType};

pub const TILE_HEADER_LEN: usize = 32;
pub const NODE_RECORD_LEN: usize = 16;
pub const VERTEX_RECORD_LEN: usize = 6;

/// Quantized node record (16 bytes LE).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileNode {
    pub x_cm: i32,
    pub y_cm: i32,
    pub z_cm: i32,
    pub node_type: NodeType,
    pub layer: i8,
    pub adj_off: u16,
    /// Derived on decode from CSR offsets (ignored by `encode`).
    pub adj_deg: u8,
}

impl TileNode {
    pub fn encode(&self, out: &mut [u8; NODE_RECORD_LEN]) {
        *out = [0u8; NODE_RECORD_LEN];
        out[0..4].copy_from_slice(&self.x_cm.to_le_bytes());
        out[4..8].copy_from_slice(&self.y_cm.to_le_bytes());
        out[8..12].copy_from_slice(&self.z_cm.to_le_bytes());
        out[12] = self.node_type as u8;
        out[13] = self.layer as u8;
        out[14..16].copy_from_slice(&self.adj_off.to_le_bytes());
    }

    pub fn decode(bytes: &[u8], next_adj_off: u16) -> Option<Self> {
        if bytes.len() < NODE_RECORD_LEN {
            return None;
        }
        let node_type = NodeType::from_u8(bytes[12])?;
        let layer = bytes[13] as i8;
        if !(-12..=12).contains(&layer) {
            return None;
        }
        let adj_off = u16::from_le_bytes([bytes[14], bytes[15]]);
        // Reject non-monotonic CSR corruption and degree > 255 truncation (Audit #6!).
        if next_adj_off < adj_off {
            return None;
        }
        let deg_u16 = next_adj_off - adj_off;
        if deg_u16 > 255 {
            return None;
        }
        Some(Self {
            x_cm: i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            y_cm: i32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            z_cm: i32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
            node_type,
            layer,
            adj_off,
            adj_deg: deg_u16 as u8,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct EdgeProjection {
    pub edge_id: u16,
    /// 2D horizontal arc length (m).
    pub s_m: f64,
    pub len_m: f64,
    pub cross_track_m: f64,
    pub yaw_enu_rad: f64,
    pub z_m: f64,
    pub grade_rad: f64,
    pub curvature_rad_per_m: f64,
    pub layer: i8,
}

#[derive(Clone, Copy, Debug)]
pub struct TileView<'a> {
    pub origin_lat_e7: i32,
    pub origin_lon_e7: i32,
    pub base_z_dm: i32,
    pub node_count: u16,
    pub edge_count: u16,
    pub adj_count: u16,
    pub vertex_count: u32,
    nodes_bytes: &'a [u8],
    adj_bytes: &'a [u8],
    edges_bytes: &'a [u8],
    verts_bytes: &'a [u8],
}

impl<'a> TileView<'a> {
    pub fn parse(buf: &'a [u8]) -> Option<Self> {
        if buf.len() < TILE_HEADER_LEN {
            return None;
        }
        let origin_lat_e7 = i32_le(&buf[0..4]);
        let origin_lon_e7 = i32_le(&buf[4..8]);
        if !(-900_000_000..=900_000_000).contains(&origin_lat_e7)
            || !(-1_800_000_000..=1_800_000_000).contains(&origin_lon_e7)
        {
            return None;
        }
        let base_z_dm = i32_le(&buf[8..12]);
        let node_count = u16::from_le_bytes([buf[12], buf[13]]);
        let edge_count = u16::from_le_bytes([buf[14], buf[15]]);
        let adj_count_u32 = u32_le(&buf[16..20]);
        if adj_count_u32 > u16::MAX as u32 {
            return None;
        }
        let adj_count = adj_count_u32 as u16;
        let vertex_count = u32_le(&buf[20..24]);

        let nodes_len = (node_count as usize).checked_mul(NODE_RECORD_LEN)?;
        let adj_len = (adj_count as usize).checked_mul(2)?;
        let edges_len = (edge_count as usize).checked_mul(EDGE_RECORD_V2_LEN)?;
        let verts_len = (vertex_count as usize).checked_mul(VERTEX_RECORD_LEN)?;

        let off_nodes = TILE_HEADER_LEN;
        let off_adj = off_nodes.checked_add(nodes_len)?;
        let off_edges = off_adj.checked_add(adj_len)?;
        let off_verts = off_edges.checked_add(edges_len)?;
        let end = off_verts.checked_add(verts_len)?;
        if end > buf.len() {
            return None;
        }

        Some(Self {
            origin_lat_e7,
            origin_lon_e7,
            base_z_dm,
            node_count,
            edge_count,
            adj_count,
            vertex_count,
            nodes_bytes: &buf[off_nodes..off_adj],
            adj_bytes: &buf[off_adj..off_edges],
            edges_bytes: &buf[off_edges..off_verts],
            verts_bytes: &buf[off_verts..end],
        })
    }

    /// Check that every record decodes, that adjacency lists name edges leaving their node, that
    /// `len_dm` agrees with the polyline, and that edges do not use more vertices than the tile has,
    /// which bounds the cost of a search. `parse` checks only the section sizes. This reads the
    /// whole tile, so run it once after a download.
    pub fn validate(&self) -> bool {
        let mut vertices = 0u64;
        for id in 0..self.edge_count {
            let Some(e) = self.edge(id) else {
                return false;
            };
            let Some(len_m) = self.polyline_len_m(&e) else {
                return false;
            };
            let count = Self::unpack_geom_ref(e.geom_off).1;
            vertices += u64::from(count);
            // Rounding a vertex to 5 cm moves it by at most 3.5 cm.
            let tolerance_m = 0.06 + 0.071 * f64::from(count - 1);
            if e.u_node >= self.node_count
                || e.v_node >= self.node_count
                || (f64::from(e.len_dm) * 0.1 - len_m).abs() > tolerance_m
            {
                return false;
            }
        }
        let leaves = |node: u16, k| {
            self.outgoing_edge(node, k)
                .and_then(|id| self.edge(id))
                .is_some_and(|e| e.u_node == node)
        };
        vertices <= u64::from(self.vertex_count)
            && (0..self.node_count).all(|id| {
                self.node(id)
                    .is_some_and(|n| (0..usize::from(n.adj_deg)).all(|k| leaves(id, k)))
            })
    }

    fn polyline_len_m(&self, e: &EdgeRecordV2) -> Option<f64> {
        let (first, count) = Self::unpack_geom_ref(e.geom_off);
        if count < 2 {
            return None;
        }
        let mut prev = self.vertex_m(first)?;
        let mut len_m = 0.0;
        for i in first + 1..first.checked_add(count)? {
            let v = self.vertex_m(i)?;
            let (dx, dy) = (v[0] - prev[0], v[1] - prev[1]);
            len_m += libm::sqrt(dx * dx + dy * dy);
            prev = v;
        }
        Some(len_m)
    }

    pub fn node(&self, idx: u16) -> Option<TileNode> {
        if idx >= self.node_count {
            return None;
        }
        let off = (idx as usize) * NODE_RECORD_LEN;
        let next_adj_off = if idx + 1 < self.node_count {
            let noff = ((idx + 1) as usize) * NODE_RECORD_LEN + 14;
            u16::from_le_bytes([self.nodes_bytes[noff], self.nodes_bytes[noff + 1]])
        } else {
            self.adj_count
        };
        TileNode::decode(&self.nodes_bytes[off..off + NODE_RECORD_LEN], next_adj_off)
    }

    pub fn edge(&self, idx: u16) -> Option<EdgeRecordV2> {
        if idx >= self.edge_count {
            return None;
        }
        let off = (idx as usize) * EDGE_RECORD_V2_LEN;
        EdgeRecordV2::decode(&self.edges_bytes[off..off + EDGE_RECORD_V2_LEN])
    }

    pub fn outgoing_edge(&self, node_idx: u16, k: usize) -> Option<u16> {
        let node = self.node(node_idx)?;
        if k >= node.adj_deg as usize {
            return None;
        }
        let ai = (node.adj_off as usize).checked_add(k)?;
        if ai >= self.adj_count as usize {
            return None;
        }
        let off = ai * 2;
        let eid = u16::from_le_bytes([self.adj_bytes[off], self.adj_bytes[off + 1]]);
        if eid >= self.edge_count {
            return None;
        }
        Some(eid)
    }

    pub fn vertex_m(&self, idx: u32) -> Option<[f64; 3]> {
        if idx >= self.vertex_count {
            return None;
        }
        let off = (idx as usize) * VERTEX_RECORD_LEN;
        let x =
            i16::from_le_bytes([self.verts_bytes[off], self.verts_bytes[off + 1]]) as f64 * 0.05;
        let y = i16::from_le_bytes([self.verts_bytes[off + 2], self.verts_bytes[off + 3]]) as f64
            * 0.05;
        let z = i16::from_le_bytes([self.verts_bytes[off + 4], self.verts_bytes[off + 5]]) as f64
            * 0.05;
        Some([x, y, z + (self.base_z_dm as f64) * 0.1])
    }

    #[inline]
    pub fn unpack_geom_ref(geom_off: u32) -> (u32, u32) {
        (geom_off & 0x003F_FFFF, geom_off >> 22)
    }

    #[inline]
    pub fn pack_geom_ref(start_vtx: u32, count: u32) -> Option<u32> {
        if start_vtx > 0x003F_FFFF || !(2..=1023).contains(&count) {
            return None;
        }
        Some((count << 22) | start_vtx)
    }

    /// Project 3D point `(px, py, pz)` in tile-local ENU meters onto `edge_id`.
    pub fn project_onto_edge(
        &self,
        edge_id: u16,
        px: f64,
        py: f64,
        pz: f64,
    ) -> Option<EdgeProjection> {
        if !px.is_finite() || !py.is_finite() || !pz.is_finite() {
            return None;
        }
        let e = self.edge(edge_id)?;
        let (v0, cnt) = Self::unpack_geom_ref(e.geom_off);
        if cnt < 2 || v0.checked_add(cnt)? > self.vertex_count {
            return None;
        }
        let mut best_dist_sq = f64::MAX;
        let mut best_s = 0.0;
        let mut best_qx = 0.0;
        let mut best_qy = 0.0;
        let mut best_yaw = e.yaw_enu_start_rad();
        let mut best_z = 0.0;
        let mut best_grade = 0.0;
        let mut last_valid_yaw = best_yaw;
        let mut accum_s = 0.0;

        let mut prev = self.vertex_m(v0)?;
        for k in 1..cnt {
            let curr = self.vertex_m(v0 + k)?;
            let dx = curr[0] - prev[0];
            let dy = curr[1] - prev[1];
            let dz = curr[2] - prev[2];
            let seg_len_sq = dx * dx + dy * dy;
            let seg_len_xy = libm::sqrt(seg_len_sq);
            let t = if seg_len_sq > 1e-6 {
                (((px - prev[0]) * dx + (py - prev[1]) * dy) / seg_len_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            if seg_len_sq > 1e-6 {
                last_valid_yaw = libm::atan2(dy, dx);
            }
            let qx = prev[0] + t * dx;
            let qy = prev[1] + t * dy;
            let qz = prev[2] + t * dz;
            let ex = px - qx;
            let ey = py - qy;
            let ez = pz - qz;
            let d_sq = ex * ex + ey * ey + 4.0 * ez * ez;
            if d_sq < best_dist_sq {
                best_dist_sq = d_sq;
                best_s = accum_s + t * seg_len_xy;
                best_qx = qx;
                best_qy = qy;
                best_yaw = last_valid_yaw;
                best_z = qz;
                best_grade = if seg_len_xy > 0.1 {
                    libm::atan2(dz, seg_len_xy)
                } else {
                    0.0
                };
            }
            accum_s += seg_len_xy;
            prev = curr;
        }
        let ct = libm::sqrt((px - best_qx) * (px - best_qx) + (py - best_qy) * (py - best_qy));
        let curv = if e.mean_curv == -128 {
            0.0
        } else {
            (e.mean_curv as f64) * 1e-4
        };
        Some(EdgeProjection {
            edge_id,
            s_m: best_s,
            len_m: accum_s,
            cross_track_m: ct,
            yaw_enu_rad: best_yaw,
            z_m: best_z,
            grade_rad: best_grade,
            curvature_rad_per_m: curv,
            layer: e.layer,
        })
    }

    /// Interpolate full 3D point, ENU yaw, local curvature, layer, and grade at 2D arc-length `s_m`.
    pub fn sample_edge_pose(
        &self,
        edge_id: u16,
        s_m: f64,
    ) -> Option<([f64; 3], f64, f64, i8, f64)> {
        if !s_m.is_finite() {
            return None;
        }
        let e = self.edge(edge_id)?;
        let (v0, cnt) = Self::unpack_geom_ref(e.geom_off);
        if cnt < 2 || v0.checked_add(cnt)? > self.vertex_count {
            return None;
        }
        let target = s_m.max(0.0);
        let mut accum = 0.0;
        let mut prev = self.vertex_m(v0)?;
        let mut last_yaw = e.yaw_enu_start_rad();
        let curv = if e.mean_curv == -128 {
            0.0
        } else {
            (e.mean_curv as f64) * 1e-4
        };
        for k in 1..cnt {
            let curr = self.vertex_m(v0 + k)?;
            let dx = curr[0] - prev[0];
            let dy = curr[1] - prev[1];
            let dz = curr[2] - prev[2];
            let seg_sq = dx * dx + dy * dy;
            let seg = libm::sqrt(seg_sq);
            if seg_sq > 1e-6 {
                last_yaw = libm::atan2(dy, dx);
            }
            if accum + seg >= target || k + 1 == cnt {
                let t = if seg > 1e-6 {
                    ((target - accum) / seg).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let grade = if seg > 0.1 { libm::atan2(dz, seg) } else { 0.0 };
                return Some((
                    [prev[0] + t * dx, prev[1] + t * dy, prev[2] + t * dz],
                    last_yaw,
                    curv,
                    e.layer,
                    grade,
                ));
            }
            accum += seg;
            prev = curr;
        }
        None
    }
}

#[inline]
fn i32_le(s: &[u8]) -> i32 {
    i32::from_le_bytes([s[0], s[1], s[2], s[3]])
}

#[inline]
fn u32_le(s: &[u8]) -> u32 {
    u32::from_le_bytes([s[0], s[1], s[2], s[3]])
}
