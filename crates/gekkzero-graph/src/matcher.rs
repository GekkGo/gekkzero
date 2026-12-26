//! Tier 3 pure `#![no_std]` zero-alloc 3D HMM road-graph matcher (`K_max = 16`).
//!
//! A hypothesis is a directed edge and an arc length. Pose errors are correlated over
//! `tau = POSE_ERROR_TAU_S`. The likelihood of a constant offset under such an error counts the
//! first and the last pose half each and every pose between them by `tanh(dt / 2 tau)`, so the
//! result depends on elapsed time and not on how often `step` is called. `log_w` holds the history;
//! the half of the current pose is added when the posterior is needed.
//!
//! Only the history prunes, so a branch that looks wrong for a moment, because the matcher is a few
//! metres ahead of the turn, survives until the evidence lasts. Once a second the tile is searched
//! for a road that fits better than the best hypothesis. It enters at the pruning threshold,
//! replacing the weakest hypothesis when the pool is full, and needs evidence of 10,000:1 to take
//! over.

use crate::format::EdgeRecordV2;
use crate::tile::TileView;

pub const K_MAX: usize = 16;
/// `ln(10,000) = 9.21034` on negative log-likelihood (`Δ(-ln L)`), ≡ `Δχ² = 18.42`.
pub const PRUNE_NEG_LOG_LIK: f64 = 9.210_34;
/// Weight of the first and of the current pose; see the module documentation.
const END_POSE_WEIGHT: f64 = 0.5;
const MERGE_ARC_LEN_M: f64 = 10.0;
/// Enough for 50 m/s at 1 Hz over 1 m edges; also ends a cycle of zero-length edges.
const MAX_HOPS_PER_STEP: usize = 50;
/// RFC-0001 §5.2 gives an AR(1) coefficient of up to 0.9. Between 1 Hz fixes that is `-1 / ln(0.9)`.
const POSE_ERROR_TAU_S: f64 = 9.5;
/// A parked car keeps receiving the same multipath, so time adds no evidence below this speed.
const PARKED_MPS: f64 = 0.3;
/// Rate at which `s_m` follows a GNSS-aided pose: a 2 % speed error at 30 m/s lags by 1.2 m.
const ALONG_TRACK_GAIN_PER_S: f64 = 0.5;
/// The search reads the whole tile, and GNSS brings news about once a second.
const SEARCH_PERIOD_S: f64 = 1.0;
/// Centrelines differ by 2 to 8 m between maps (RFC-0001 §7.3).
const MIN_SIGMA_XY_M: f64 = 4.0;
const MIN_SIGMA_XY_DR_M: f64 = 25.0;
const MIN_SIGMA_Z_M: f64 = 2.2;
const SIGMA_YAW_RAD: f64 = 0.25;
const SIGMA_YAW_RATE_RAD_S: f64 = 0.08;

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

/// Vehicle pose in tile-local ENU and the weights used to score it.
struct Pose {
    pos_m: [f64; 3],
    yaw_enu_rad: f64,
    v_fwd_mps: f64,
    omega_up_rad_s: f64,
    inv_var_xy: f64,
    inv_var_z: f64,
}

impl Pose {
    /// Negative log-likelihood of this pose for a car at `pos_m` on a road with this yaw and curvature.
    fn misfit(&self, pos_m: [f64; 3], yaw_enu_rad: f64, curvature: f64) -> f64 {
        let ex = self.pos_m[0] - pos_m[0];
        let ey = self.pos_m[1] - pos_m[1];
        let ez = self.pos_m[2] - pos_m[2];
        let eyaw = wrap_pi(self.yaw_enu_rad - yaw_enu_rad) / SIGMA_YAW_RAD;
        let erate = (self.omega_up_rad_s - curvature * self.v_fwd_mps) / SIGMA_YAW_RATE_RAD_S;
        0.5 * ((ex * ex + ey * ey) * self.inv_var_xy
            + ez * ez * self.inv_var_z
            + eyaw * eyaw
            + erate * erate)
    }

    fn misfit_of(&self, tile: &TileView<'_>, h: &Hypothesis) -> f64 {
        tile.sample_edge_pose(h.edge_id, h.s_m)
            .map_or(f64::INFINITY, |(pos, yaw, curv, _, _)| {
                self.misfit(pos, yaw, curv)
            })
    }
}

#[derive(Clone, Debug)]
pub struct GraphMatcher {
    hyps: [Hypothesis; K_MAX],
    initialized: bool,
    search_wait_s: f64,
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
            search_wait_s: 0.0,
            off_graph_gate_m: 45.0,
        }
    }

    pub fn reset(&mut self) {
        self.hyps = [Hypothesis::default(); K_MAX];
        self.initialized = false;
        self.search_wait_s = 0.0;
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
        self.seed(
            tile,
            &Pose {
                pos_m: [px, py, pz],
                yaw_enu_rad,
                v_fwd_mps: 0.0,
                omega_up_rad_s: 0.0,
                inv_var_xy: inv_var(sigma_xy_m, MIN_SIGMA_XY_M),
                inv_var_z: inv_var(sigma_z_m, MIN_SIGMA_Z_M),
            },
        )
    }

    fn seed(&mut self, tile: &TileView<'_>, pose: &Pose) -> usize {
        self.reset();
        self.search_wait_s = SEARCH_PERIOD_S;
        for edge_id in 0..tile.edge_count {
            if let Some((h, misfit)) = self.candidate(tile, pose, edge_id) {
                insert_or_merge(
                    &mut self.hyps,
                    Hypothesis {
                        log_w: -misfit,
                        ..h
                    },
                );
            }
        }
        let alive = self.prune_and_normalize();
        for h in self.hyps.iter_mut().filter(|h| h.active) {
            h.log_w *= END_POSE_WEIGHT;
        }
        self.initialized = alive > 0;
        alive
    }

    /// The point of `edge_id` nearest to the pose and its misfit, or `None` beyond the gate.
    fn candidate(
        &self,
        tile: &TileView<'_>,
        pose: &Pose,
        edge_id: u16,
    ) -> Option<(Hypothesis, f64)> {
        let [px, py, pz] = pose.pos_m;
        let proj = tile.project_onto_edge(edge_id, px, py, pz)?;
        if proj.cross_track_m > self.off_graph_gate_m {
            return None;
        }
        let h = Hypothesis {
            active: true,
            edge_id,
            s_m: proj.s_m,
            layer: proj.layer,
            log_w: 0.0,
        };
        Some((h, pose.misfit_of(tile, &h)))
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
        let min_sigma_xy_m = if is_tunnel_dr {
            MIN_SIGMA_XY_DR_M
        } else {
            MIN_SIGMA_XY_M
        };
        let pose = Pose {
            pos_m: [px, py, pz],
            yaw_enu_rad,
            v_fwd_mps,
            omega_up_rad_s,
            inv_var_xy: inv_var(sigma_xy_m, min_sigma_xy_m),
            inv_var_z: inv_var(sigma_z_m, MIN_SIGMA_Z_M),
        };
        self.search_wait_s -= dt_s;
        if !self.initialized {
            if self.search_wait_s > 0.0 || self.seed(tile, &pose) == 0 {
                return None;
            }
            return self.summarize(tile, &pose, is_tunnel_dr);
        }

        self.propagate(tile, v_fwd_mps * dt_s);
        if !is_tunnel_dr {
            self.follow_pose(tile, &pose, (ALONG_TRACK_GAIN_PER_S * dt_s).min(1.0));
        }

        let moving = v_fwd_mps.abs() >= PARKED_MPS;
        let weight = if moving {
            libm::tanh(0.5 * dt_s / POSE_ERROR_TAU_S)
        } else {
            0.0
        };
        let mut best_misfit = f64::INFINITY;
        let mut best_log_post = f64::NEG_INFINITY;
        for h in self.hyps.iter_mut().filter(|h| h.active) {
            let misfit = pose.misfit_of(tile, h);
            h.log_w -= weight * misfit;
            let log_post = h.log_w - END_POSE_WEIGHT * misfit;
            if log_post > best_log_post {
                best_log_post = log_post;
                best_misfit = misfit;
            }
        }
        if self.prune_and_normalize() == 0 {
            self.reset();
            return None;
        }

        // Dead reckoning drifts sideways off the right road, so there the road graph is trusted
        // until the pose contradicts it outright.
        if moving && self.search_wait_s <= 0.0 && (!is_tunnel_dr || best_misfit > PRUNE_NEG_LOG_LIK)
        {
            self.search_wait_s = SEARCH_PERIOD_S;
            self.admit_better_road(tile, &pose, best_misfit);
        }
        self.summarize(tile, &pose, is_tunnel_dr)
    }

    /// Advance every hypothesis by `ds_m` along its road, splitting at each node it passes.
    fn propagate(&mut self, tile: &TileView<'_>, ds_m: f64) {
        for h in self.hyps.iter_mut().filter(|h| h.active) {
            let grade = tile
                .sample_edge_pose(h.edge_id, h.s_m)
                .map_or(0.0, |(_, _, _, _, grade)| grade);
            // Reversing stops at the start of the edge: the format has no incoming adjacency.
            h.s_m = (h.s_m + ds_m * libm::cos(grade)).max(0.0);
        }
        for _ in 0..MAX_HOPS_PER_STEP {
            let mut next = [Hypothesis::default(); K_MAX];
            let mut hopped = false;
            for h in self.hyps.iter().filter(|h| h.active) {
                hopped |= hop(tile, h, &mut next);
            }
            self.hyps = next;
            if !hopped {
                break;
            }
        }
    }

    /// Pull each arc length toward the pose, which knows the position along the road better than
    /// integrated speed does.
    fn follow_pose(&mut self, tile: &TileView<'_>, pose: &Pose, gain: f64) {
        for h in self.hyps.iter_mut().filter(|h| h.active) {
            let Some((pos, yaw, _, _, _)) = tile.sample_edge_pose(h.edge_id, h.s_m) else {
                continue;
            };
            let along = (pose.pos_m[0] - pos[0]) * libm::cos(yaw)
                + (pose.pos_m[1] - pos[1]) * libm::sin(yaw);
            let len_m = tile
                .edge(h.edge_id)
                .map_or(h.s_m, |e| f64::from(e.len_dm) * 0.1);
            h.s_m = (h.s_m + gain * along).clamp(0.0, len_m);
        }
    }

    /// Add the best road that no hypothesis covers, if it fits the pose better than `misfit_to_beat`.
    fn admit_better_road(&mut self, tile: &TileView<'_>, pose: &Pose, misfit_to_beat: f64) {
        let mut best = None;
        let mut best_misfit = misfit_to_beat;
        for edge_id in 0..tile.edge_count {
            let Some((h, misfit)) = self.candidate(tile, pose, edge_id) else {
                continue;
            };
            if misfit < best_misfit && !self.hyps.iter().any(|o| is_same_place(o, &h)) {
                best = Some(h);
                best_misfit = misfit;
            }
        }
        if let Some(h) = best {
            let max_lw = self.max_log_w();
            let h = Hypothesis {
                log_w: max_lw - PRUNE_NEG_LOG_LIK,
                ..h
            };
            if self.hyps.iter().all(|o| o.active) {
                let mut worst = 0;
                for i in 1..K_MAX {
                    if self.hyps[i].log_w < self.hyps[worst].log_w {
                        worst = i;
                    }
                }
                // Only evict a slot whose current fit is worse than the recovered road's.
                if best_misfit < pose.misfit_of(tile, &self.hyps[worst]) {
                    self.hyps[worst] = h;
                }
            } else {
                insert_or_merge(&mut self.hyps, h);
            }
        }
    }

    fn summarize(
        &mut self,
        tile: &TileView<'_>,
        pose: &Pose,
        is_tunnel_dr: bool,
    ) -> Option<MatchEstimate> {
        let mut log_post = [f64::NEG_INFINITY; K_MAX];
        for (lp, h) in log_post.iter_mut().zip(&self.hyps) {
            if h.active {
                *lp = h.log_w - END_POSE_WEIGHT * pose.misfit_of(tile, h);
            }
        }
        let max_lp = log_post.iter().copied().fold(f64::NEG_INFINITY, f64::max);

        // Aggregate edge-marginal probabilities so sub-hypotheses on one edge never fake a fork!
        let mut edge_ids = [u16::MAX; K_MAX];
        let mut edge_w = [0.0_f64; K_MAX];
        let mut edge_s_num = [0.0_f64; K_MAX];
        let mut n_edges = 0usize;
        let mut active_n = 0u8;
        let mut sum_w = 0.0;

        for (h, lp) in self.hyps.iter().zip(log_post) {
            if !h.active {
                continue;
            }
            active_n += 1;
            let w = libm::exp(lp - max_lp);
            sum_w += w;
            let i = match edge_ids[..n_edges].iter().position(|&id| id == h.edge_id) {
                Some(i) => i,
                None => {
                    edge_ids[n_edges] = h.edge_id;
                    n_edges += 1;
                    n_edges - 1
                }
            };
            edge_w[i] += w;
            edge_s_num[i] += w * h.s_m;
        }
        if n_edges == 0 {
            return None;
        }

        let mut best_ei = 0usize;
        let mut entropy = 0.0_f64;
        for (i, &w) in edge_w.iter().enumerate().take(n_edges) {
            if w > edge_w[best_ei] {
                best_ei = i;
            }
            let p = w / sum_w;
            if p > 1e-12 {
                entropy -= p * libm::log(p);
            }
        }

        let best_edge = edge_ids[best_ei];
        let best_s = edge_s_num[best_ei] / edge_w[best_ei];
        let (pos_m, yaw_enu, curv, layer, _) = tile.sample_edge_pose(best_edge, best_s)?;
        let (ex, ey) = (pose.pos_m[0] - pos_m[0], pose.pos_m[1] - pos_m[1]);
        let ct = libm::sqrt(ex * ex + ey * ey);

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

    fn max_log_w(&self) -> f64 {
        self.hyps
            .iter()
            .filter(|h| h.active)
            .map(|h| h.log_w)
            .fold(f64::NEG_INFINITY, f64::max)
    }

    fn prune_and_normalize(&mut self) -> usize {
        let max_lw = self.max_log_w();
        if !max_lw.is_finite() {
            return 0;
        }
        let mut alive = 0usize;
        for h in self.hyps.iter_mut().filter(|h| h.active) {
            h.log_w -= max_lw;
            h.active = h.log_w >= -PRUNE_NEG_LOG_LIK;
            alive += usize::from(h.active);
        }
        alive
    }
}

/// Move `h` into `out`, replaced by its successors if it has run past the end of its edge.
/// Returns whether it changed edge.
fn hop(tile: &TileView<'_>, h: &Hypothesis, out: &mut [Hypothesis; K_MAX]) -> bool {
    let Some(edge) = tile.edge(h.edge_id) else {
        return false;
    };
    let len_m = f64::from(edge.len_dm) * 0.1;
    if h.s_m <= len_m {
        insert_or_merge(out, *h);
        return false;
    }
    let degree = tile.node(edge.v_node).map_or(0, |n| n.adj_deg as usize);
    let successors = || {
        (0..degree)
            .filter_map(|k| tile.outgoing_edge(edge.v_node, k))
            .filter_map(|id| tile.edge(id).map(|e| (id, e)))
            .filter(|(_, e)| !is_u_turn(&edge, e))
    };
    let count = successors().count();
    if count == 0 {
        insert_or_merge(out, Hypothesis { s_m: len_m, ..*h });
        return false;
    }
    let log_w = h.log_w - libm::log(count as f64);
    for (edge_id, e) in successors() {
        insert_or_merge(
            out,
            Hypothesis {
                active: true,
                edge_id,
                s_m: h.s_m - len_m,
                layer: e.layer,
                log_w,
            },
        );
    }
    true
}

/// `next` is the opposite carriageway of `edge`: it leaves straight back (within 45 degrees) and
/// arrives where `edge` came from. Another road to the same node, such as the second half of a
/// two-arm roundabout, is not a U-turn.
fn is_u_turn(edge: &EdgeRecordV2, next: &EdgeRecordV2) -> bool {
    let opposite = |a: u16, b: u16| (a.wrapping_sub(b) as i16).unsigned_abs() > 24_576;
    next.v_node == edge.u_node
        && opposite(next.bearing_start_q, edge.bearing_end_q)
        && opposite(next.bearing_end_q, edge.bearing_start_q)
}

fn is_same_place(a: &Hypothesis, b: &Hypothesis) -> bool {
    a.active && a.edge_id == b.edge_id && (a.s_m - b.s_m).abs() < MERGE_ARC_LEN_M
}

fn insert_or_merge(pool: &mut [Hypothesis; K_MAX], h: Hypothesis) {
    if let Some(existing) = pool.iter_mut().find(|e| is_same_place(e, &h)) {
        // Probability-weighted arc-length merge (prevents tiny tail hyp from dragging MAP!)
        let m = existing.log_w.max(h.log_w);
        let w0 = libm::exp(existing.log_w - m);
        let w1 = libm::exp(h.log_w - m);
        let ws = w0 + w1;
        existing.s_m = (w0 * existing.s_m + w1 * h.s_m) / ws;
        existing.log_w = m + libm::log(ws);
        return;
    }
    let mut slot = 0;
    for (i, e) in pool.iter().enumerate() {
        if !e.active {
            slot = i;
            break;
        }
        if e.log_w < pool[slot].log_w {
            slot = i;
        }
    }
    if !pool[slot].active || h.log_w > pool[slot].log_w {
        pool[slot] = h;
    }
}

/// `1 / sigma^2` with a floor on `sigma`. An infinite sigma gives no weight, NaN gives the floor.
fn inv_var(sigma_m: f64, min_m: f64) -> f64 {
    let s = sigma_m.max(min_m);
    1.0 / (s * s)
}

#[inline]
fn wrap_pi(a: f64) -> f64 {
    if !a.is_finite() {
        return 0.0;
    }
    libm::remainder(a, 2.0 * core::f64::consts::PI)
}
