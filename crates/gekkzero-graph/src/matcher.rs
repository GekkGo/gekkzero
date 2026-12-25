//! Tier 3 Pure `#![no_std]` Zero-Alloc 3D HMM-Graph Multi-Hypothesis Matcher (`K_max = 16`).
//!
//! Audit fixes applied (Positioning #9 & Geospatial #13):
//! - Returns seeded estimate immediately on `!self.initialized` (no `+ds` fall-through!).
//! - Carries remaining overshoot across chains of short edges (skipping immediate U-turns).
//! - Scales `ds` by `cos(grade_rad)` so body-forward speed matches 2D horizontal `s_m`.
//! - Computes **edge-marginal** entropy `H_edge` and MAP edge (no false fork flag from
//!   sub-hypotheses on the same edge!).
//! - Uses probability-weighted `s_m` average inside `push_or_merge`.
//! - Guards `wrap_pi` against non-finite floats via exact `libm::remainder`.

use crate::tile::TileView;

pub const K_MAX: usize = 16;
/// `ln(10,000) = 9.21034` on negative log-likelihood (`Δ(-ln L)`), ≡ `Δχ² = 18.42`.
pub const PRUNE_NEG_LOG_LIK: f64 = 9.210_34;
const MERGE_ARC_LEN_M: f64 = 10.0;
const MAX_HOPS_PER_STEP: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct Hypothesis {
    pub active: bool,
    pub edge_id: u16,
    pub s_m: f64,
    pub layer: i8,
    pub log_w: f64,
}

impl Default for Hypothesis {
    fn default() -> Self {
        Self {
            active: false,
            edge_id: 0,
            s_m: 0.0,
            layer: 0,
            log_w: -1e9,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MatchEstimate {
    pub edge_id: u16,
    pub s_m: f64,
    pub pos_m: [f64; 3],
    pub yaw_enu_rad: f64,
    pub curvature_rad_per_m: f64,
    pub layer: i8,
    pub cross_track_m: f64,
    pub active_hypotheses: u8,
    pub entropy_nats: f64,
    pub is_fork_ambiguous: bool,
}

#[derive(Clone, Debug)]
pub struct GraphMatcher {
    hyps: [Hypothesis; K_MAX],
    initialized: bool,
    pub off_graph_gate_m: f64,
}

impl Default for GraphMatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl GraphMatcher {
    pub const fn new() -> Self {
        Self {
            hyps: [Hypothesis {
                active: false,
                edge_id: 0,
                s_m: 0.0,
                layer: 0,
                log_w: -1e9,
            }; K_MAX],
            initialized: false,
            off_graph_gate_m: 45.0,
        }
    }

    pub fn reset(&mut self) {
        self.hyps = [Hypothesis::default(); K_MAX];
        self.initialized = false;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn seed_from_pose(
        &mut self,
        tile: &TileView<'_>,
        px: f64,
        py: f64,
        pz: f64,
        yaw_enu_rad: f64,
        sigma_xy_m: f64,
        sigma_z_m: f64,
    ) -> usize {
        self.reset();
        if !px.is_finite() || !py.is_finite() || !pz.is_finite() || !yaw_enu_rad.is_finite() {
            return 0;
        }
        let sig_xy = if sigma_xy_m.is_finite() {
            sigma_xy_m.max(4.0)
        } else {
            4.0
        };
        let sig_z = if sigma_z_m.is_finite() {
            sigma_z_m.max(2.2)
        } else {
            2.2
        };
        for edge_id in 0..tile.edge_count {
            let Some(proj) = tile.project_onto_edge(edge_id, px, py, pz) else {
                continue;
            };
            if proj.cross_track_m > self.off_graph_gate_m {
                continue;
            }
            let dyaw = wrap_pi(yaw_enu_rad - proj.yaw_enu_rad);
            let dz = pz - proj.z_m;
            let lw = -0.5 * (proj.cross_track_m / sig_xy) * (proj.cross_track_m / sig_xy)
                - 0.5 * (dyaw / 0.45) * (dyaw / 0.45)
                - 0.5 * (dz / sig_z) * (dz / sig_z);
            self.insert_hyp(Hypothesis {
                active: true,
                edge_id,
                s_m: proj.s_m,
                layer: proj.layer,
                log_w: lw,
            });
        }
        let alive = self.prune_and_normalize();
        self.initialized = alive > 0;
        alive
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        tile: &TileView<'_>,
        px: f64,
        py: f64,
        pz: f64,
        yaw_enu_rad: f64,
        v_fwd_mps: f64,
        omega_up_rad_s: f64,
        dt_s: f64,
        sigma_xy_m: f64,
        sigma_z_m: f64,
        is_tunnel_dr: bool,
    ) -> Option<MatchEstimate> {
        if !px.is_finite()
            || !py.is_finite()
            || !pz.is_finite()
            || !yaw_enu_rad.is_finite()
            || !v_fwd_mps.is_finite()
            || !omega_up_rad_s.is_finite()
            || !dt_s.is_finite()
            || dt_s <= 0.0
        {
            return None;
        }
        if !self.initialized {
            if self.seed_from_pose(tile, px, py, pz, yaw_enu_rad, sigma_xy_m, sigma_z_m) == 0 {
                return None;
            }
            // Return seeded pose immediately — do NOT fall through and advance +ds on seed tick!
            return self.summarize(tile, px, py, is_tunnel_dr);
        }

        // Step 1: Propagate & fork-split (carrying overshoot across short edges!)
        let mut next = [Hypothesis::default(); K_MAX];
        let mut next_len = 0usize;

        for h in self.hyps.iter().copied() {
            if !h.active {
                continue;
            }
            let grade = tile
                .sample_edge_pose(h.edge_id, h.s_m)
                .map(|t| t.4)
                .unwrap_or(0.0);
            let ds_xy = (v_fwd_mps * dt_s * libm::cos(grade)).max(0.0);
            let mut expansions = 0usize;
            propagate_hyp(tile, h, ds_xy, 0, &mut expansions, &mut next, &mut next_len);
        }
        if next_len == 0 {
            self.initialized = false;
            return None;
        }
        self.hyps = next;

        // Step 2: Score emissions (respect full filter sigma_xy_m inside tunnels!)
        let sig_xy = if is_tunnel_dr {
            sigma_xy_m.max(25.0)
        } else {
            sigma_xy_m.max(4.0)
        };
        let sig_z = sigma_z_m.max(2.2);
        let sig_yaw = 0.25;
        let sig_curv_omega = 0.08;

        for h in &mut self.hyps {
            if !h.active {
                continue;
            }
            let Some((epos, eyaw, ecurv, elayer, _)) = tile.sample_edge_pose(h.edge_id, h.s_m)
            else {
                h.active = false;
                continue;
            };
            h.layer = elayer;
            let ex = px - epos[0];
            let ey = py - epos[1];
            let ct = libm::sqrt(ex * ex + ey * ey);
            let dz = pz - epos[2];
            let dyaw = wrap_pi(yaw_enu_rad - eyaw);
            let domega = omega_up_rad_s - ecurv * v_fwd_mps;

            let ll = -0.5 * (ct / sig_xy) * (ct / sig_xy)
                - 0.5 * (dyaw / sig_yaw) * (dyaw / sig_yaw)
                - 0.5 * (dz / sig_z) * (dz / sig_z)
                - 0.5 * (domega / sig_curv_omega) * (domega / sig_curv_omega);
            h.log_w += ll;
        }

        if self.prune_and_normalize() == 0 {
            self.initialized = false;
            return None;
        }
        self.summarize(tile, px, py, is_tunnel_dr)
    }

    fn summarize(
        &mut self,
        tile: &TileView<'_>,
        px: f64,
        py: f64,
        is_tunnel_dr: bool,
    ) -> Option<MatchEstimate> {
        // Aggregate edge-marginal probabilities so sub-hypotheses on one edge never fake a fork!
        let mut edge_ids = [u16::MAX; K_MAX];
        let mut edge_w = [0.0_f64; K_MAX];
        let mut edge_s_num = [0.0_f64; K_MAX];
        let mut n_edges = 0usize;
        let mut active_n = 0u8;

        for h in &self.hyps {
            if !h.active {
                continue;
            }
            active_n += 1;
            let w = libm::exp(h.log_w);
            if let Some(pos) = edge_ids[..n_edges].iter().position(|&id| id == h.edge_id) {
                edge_w[pos] += w;
                edge_s_num[pos] += w * h.s_m;
            } else if n_edges < K_MAX {
                edge_ids[n_edges] = h.edge_id;
                edge_w[n_edges] = w;
                edge_s_num[n_edges] = w * h.s_m;
                n_edges += 1;
            }
        }
        if n_edges == 0 {
            return None;
        }

        let mut best_ei = 0usize;
        let mut best_w = -1.0_f64;
        let mut entropy = 0.0_f64;
        for (i, &wi) in edge_w.iter().enumerate().take(n_edges) {
            if wi > best_w {
                best_w = wi;
                best_ei = i;
            }
            if wi > 1e-12 {
                entropy -= wi * libm::log(wi);
            }
        }

        let best_edge = edge_ids[best_ei];
        let best_s = if best_w > 0.0 {
            edge_s_num[best_ei] / best_w
        } else {
            0.0
        };
        let (pos_m, yaw_enu, curv, layer, _) = tile.sample_edge_pose(best_edge, best_s)?;
        let ct = libm::sqrt((px - pos_m[0]) * (px - pos_m[0]) + (py - pos_m[1]) * (py - pos_m[1]));

        if !is_tunnel_dr && ct > self.off_graph_gate_m {
            self.reset();
            return None;
        }

        Some(MatchEstimate {
            edge_id: best_edge,
            s_m: best_s,
            pos_m,
            yaw_enu_rad: yaw_enu,
            curvature_rad_per_m: curv,
            layer,
            cross_track_m: ct,
            active_hypotheses: active_n,
            entropy_nats: entropy.max(0.0),
            is_fork_ambiguous: n_edges >= 2 && entropy > 0.25,
        })
    }

    fn insert_hyp(&mut self, h: Hypothesis) {
        if let Some(slot) = self.hyps.iter_mut().find(|s| !s.active) {
            *slot = h;
            return;
        }
        let mut min_i = 0;
        for i in 1..K_MAX {
            if self.hyps[i].log_w < self.hyps[min_i].log_w {
                min_i = i;
            }
        }
        if h.log_w > self.hyps[min_i].log_w {
            self.hyps[min_i] = h;
        }
    }

    fn prune_and_normalize(&mut self) -> usize {
        let mut max_lw = -1e12_f64;
        for h in &self.hyps {
            if h.active && h.log_w > max_lw {
                max_lw = h.log_w;
            }
        }
        if max_lw <= -1e11 {
            return 0;
        }
        let mut sum_w = 0.0;
        for h in &mut self.hyps {
            if !h.active {
                continue;
            }
            if max_lw - h.log_w > PRUNE_NEG_LOG_LIK {
                h.active = false;
            } else {
                sum_w += libm::exp(h.log_w - max_lw);
            }
        }
        if sum_w <= 0.0 {
            return 0;
        }
        let log_norm = max_lw + libm::log(sum_w);
        let mut alive = 0usize;
        for h in &mut self.hyps {
            if h.active {
                h.log_w -= log_norm;
                alive += 1;
            }
        }
        alive
    }
}

const MAX_EXPANSIONS_PER_HYP: usize = 32;

fn propagate_hyp(
    tile: &TileView<'_>,
    h: Hypothesis,
    ds: f64,
    depth: usize,
    expansions: &mut usize,
    out: &mut [Hypothesis; K_MAX],
    out_len: &mut usize,
) {
    let Some(edge) = tile.edge(h.edge_id) else {
        return;
    };
    let len_m = (edge.len_dm as f64) * 0.1;
    let s_new = h.s_m + ds;
    if s_new <= len_m || depth >= MAX_HOPS_PER_STEP || *expansions >= MAX_EXPANSIONS_PER_HYP {
        push_or_merge(
            out,
            out_len,
            Hypothesis {
                s_m: s_new.min(len_m),
                ..h
            },
        );
        return;
    }
    *expansions += 1;
    let overshoot = s_new - len_m;
    let Some(node) = tile.node(edge.v_node) else {
        push_or_merge(out, out_len, Hypothesis { s_m: len_m, ..h });
        return;
    };
    let deg = node.adj_deg as usize;
    if deg == 0 {
        push_or_merge(out, out_len, Hypothesis { s_m: len_m, ..h });
        return;
    }
    // Skip immediate U-turn (`oe.v_node == edge.u_node`) without blocking 3-node loops/roundabouts!
    let mut valid_out = 0usize;
    for k in 0..deg {
        if let Some(eid) = tile.outgoing_edge(edge.v_node, k) {
            if let Some(oe) = tile.edge(eid) {
                if oe.v_node != edge.u_node {
                    valid_out += 1;
                }
            }
        }
    }
    if valid_out == 0 {
        push_or_merge(out, out_len, Hypothesis { s_m: len_m, ..h });
        return;
    }
    let split_penalty = -libm::log(valid_out as f64);
    for k in 0..deg {
        let Some(eid) = tile.outgoing_edge(edge.v_node, k) else {
            continue;
        };
        let Some(oe) = tile.edge(eid) else {
            continue;
        };
        if oe.v_node == edge.u_node {
            continue;
        }
        propagate_hyp(
            tile,
            Hypothesis {
                active: true,
                edge_id: eid,
                s_m: 0.0,
                layer: oe.layer,
                log_w: h.log_w + split_penalty,
            },
            overshoot,
            depth + 1,
            expansions,
            out,
            out_len,
        );
    }
}

fn push_or_merge(pool: &mut [Hypothesis; K_MAX], len: &mut usize, h: Hypothesis) {
    for existing in pool.iter_mut() {
        if existing.active
            && existing.edge_id == h.edge_id
            && (existing.s_m - h.s_m).abs() < MERGE_ARC_LEN_M
        {
            // Probability-weighted arc-length merge (prevents tiny tail hyp from dragging MAP!)
            let m = existing.log_w.max(h.log_w);
            let w0 = libm::exp(existing.log_w - m);
            let w1 = libm::exp(h.log_w - m);
            let ws = w0 + w1;
            existing.s_m = (w0 * existing.s_m + w1 * h.s_m) / ws;
            existing.log_w = m + libm::log(ws);
            return;
        }
    }
    if *len < K_MAX {
        pool[*len] = h;
        *len += 1;
    } else {
        let mut min_i = 0;
        for i in 1..K_MAX {
            if pool[i].log_w < pool[min_i].log_w {
                min_i = i;
            }
        }
        if h.log_w > pool[min_i].log_w {
            pool[min_i] = h;
        }
    }
}

#[inline]
fn wrap_pi(a: f64) -> f64 {
    if !a.is_finite() {
        return 0.0;
    }
    libm::remainder(a, 2.0 * core::f64::consts::PI)
}
