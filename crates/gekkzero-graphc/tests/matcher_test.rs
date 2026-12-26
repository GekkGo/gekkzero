//! Drives over small compiled tiles that exercise `GraphMatcher` as a host would call it.

use std::f64::consts::{FRAC_PI_2, PI};

use gekkzero_graph::{EdgeStructure, GraphMatcher, MatchEstimate, NodeType, TileView};
use gekkzero_graphc::{SourceEdge, SourceNode, compile_single_tile};

struct Drive {
    tile: Vec<u8>,
    matcher: GraphMatcher,
    dead_reckoning: bool,
}

impl Drive {
    /// `roads` are directed edges between `nodes`; a road without points is straight.
    fn new(nodes: &[[f64; 2]], roads: &[(u16, u16, &[[f64; 2]])]) -> Self {
        let flat = |p: [f64; 2]| [p[0], p[1], 0.0];
        let edges: Vec<SourceEdge> = roads
            .iter()
            .map(|&(u, v, via)| {
                let mut pts = vec![flat(nodes[u as usize])];
                pts.extend(via.iter().copied().map(flat));
                pts.push(flat(nodes[v as usize]));
                SourceEdge {
                    u,
                    v,
                    pts,
                    layer: 0,
                    structure: EdgeStructure::Surface,
                    width_m: 7.0,
                    speed_kph: 50,
                    portal_id: 0,
                    banking_deg: 0.0,
                    transit_flags: 0,
                }
            })
            .collect();
        let nodes: Vec<SourceNode> = nodes
            .iter()
            .map(|p| SourceNode {
                x_m: p[0],
                y_m: p[1],
                z_m: 0.0,
                node_type: NodeType::Intersection,
                layer: 0,
            })
            .collect();
        let (_, tile, _) = compile_single_tile(25.2, 55.27, 0.0, &nodes, &edges).unwrap();
        Self {
            tile,
            matcher: GraphMatcher::new(),
            dead_reckoning: false,
        }
    }

    fn step(&mut self, xy: [f64; 2], yaw: f64, v: f64, dt: f64) -> Option<MatchEstimate> {
        let tile = TileView::parse(&self.tile).unwrap();
        self.matcher.step(
            &tile,
            xy[0],
            xy[1],
            0.0,
            yaw,
            v,
            0.0,
            dt,
            5.0,
            2.0,
            self.dead_reckoning,
        )
    }
}

/// Two eastbound roads 12 m apart. Road 0 is on `y = 0`.
fn parallel_roads() -> Drive {
    Drive::new(
        &[
            [-1600.0, 0.0],
            [1600.0, 0.0],
            [-1600.0, 12.0],
            [1600.0, 12.0],
        ],
        &[(0, 1, &[]), (2, 3, &[])],
    )
}

/// Drives east at 20 m/s and 10 Hz with a sideways error `y`, returning the last match.
fn drive_east(d: &mut Drive, from_s: f64, to_s: f64, y: f64) -> MatchEstimate {
    let mut last = None;
    for k in (from_s * 10.0) as i32..(to_s * 10.0) as i32 {
        last = d.step([-1500.0 + 2.0 * f64::from(k), y], 0.0, 20.0, 0.1);
    }
    last.unwrap()
}

#[test]
fn evidence_depends_on_time_and_not_on_step_rate() {
    let entropy_after_20_s = |hz: i32| {
        let mut d = parallel_roads();
        let mut last = None;
        for k in 0..=20 * hz {
            let t = f64::from(k) / f64::from(hz);
            last = d.step([-1500.0 + 20.0 * t, 5.0], 0.0, 20.0, 1.0 / f64::from(hz));
        }
        last.unwrap().entropy_nats
    };
    // Roads 5 m and 7 m away under sigma 5 m. An error with correlation time tau makes 20 s worth
    // 1 + 20 / (2 tau) independent samples.
    let log_ratio = (49.0 - 25.0) / (2.0 * 25.0) * (1.0 + 20.0 / 19.0);
    let p = 1.0 / (1.0 + f64::exp(-log_ratio));
    let expected = -p * p.ln() - (1.0 - p) * (1.0 - p).ln();
    for hz in [1, 10, 100] {
        let h = entropy_after_20_s(hz);
        assert!((h - expected).abs() < 0.01, "{hz} Hz: {h} vs {expected}");
    }
}

#[test]
fn returns_to_the_right_road_after_a_lasting_position_bias() {
    let mut d = parallel_roads();
    // 90 s exactly on the wrong road: any matcher follows, and the right road is long pruned.
    let biased = drive_east(&mut d, 0.0, 90.0, 12.0);
    assert_eq!((biased.edge_id, biased.active_hypotheses), (1, 1));
    assert_eq!(drive_east(&mut d, 90.0, 150.0, 0.0).edge_id, 0);
}

#[test]
fn a_passing_error_does_not_move_the_match_to_a_parallel_road() {
    let mut d = parallel_roads();
    assert_eq!(drive_east(&mut d, 0.0, 60.0, 0.0).edge_id, 0);
    for t in 60..70 {
        let m = drive_east(&mut d, f64::from(t), f64::from(t + 1), 12.0);
        assert_eq!(m.edge_id, 0, "left the road after {} s", t - 59);
    }
}

#[test]
fn a_parked_car_keeps_both_roads_until_it_moves() {
    let mut d = parallel_roads();
    let first = d.step([0.0, 7.0], 0.0, 0.0, 0.1).unwrap();
    let mut last = first;
    for _ in 0..6000 {
        last = d.step([0.0, 7.0], 0.0, 0.0, 0.1).unwrap();
    }
    assert_eq!(last.active_hypotheses, 2);
    assert!((last.entropy_nats - first.entropy_nats).abs() < 1e-9);
}

#[test]
fn a_turn_survives_a_matcher_that_is_five_metres_ahead() {
    // Eastbound road, then straight on or left.
    let mut d = Drive::new(
        &[[-300.0, 0.0], [0.0, 0.0], [300.0, 0.0], [0.0, 300.0]],
        &[(0, 1, &[]), (1, 2, &[]), (1, 3, &[])],
    );
    d.dead_reckoning = true;
    let mut last = None;
    for k in 0..1000 {
        let s = -40.0 + 0.08 * f64::from(k);
        let (xy, yaw) = if s < 0.0 {
            ([s + 5.0, 0.0], 0.0)
        } else {
            ([5.0, s], FRAC_PI_2)
        };
        last = d.step(xy, yaw, 8.0, 0.01);
    }
    assert_eq!(last.unwrap().edge_id, 2);
}

#[test]
fn a_u_turn_in_mid_block_is_noticed_with_and_without_gnss() {
    for dead_reckoning in [false, true] {
        let mut d = Drive::new(
            &[[-1000.0, 0.0], [1000.0, 0.0]],
            &[(0, 1, &[]), (1, 0, &[])],
        );
        d.dead_reckoning = dead_reckoning;
        for k in 0..50 {
            d.step([f64::from(k), 0.0], 0.0, 10.0, 0.1);
        }
        let mut last = None;
        for k in 0..30 {
            last = d.step([50.0 - f64::from(k), 0.0], PI, 10.0, 0.1);
        }
        let m = last.unwrap();
        assert_eq!(m.edge_id, 1, "dead_reckoning = {dead_reckoning}");
        assert!((m.pos_m[0] - 21.0).abs() < 10.0, "x = {}", m.pos_m[0]);
    }
}

#[test]
fn reversing_moves_the_match_backwards() {
    let mut d = parallel_roads();
    d.dead_reckoning = true;
    d.step([0.0, 0.0], 0.0, 0.0, 0.1);
    let mut last = None;
    for k in 1..=100 {
        last = d.step([-0.3 * f64::from(k), 0.0], 0.0, -3.0, 0.1);
    }
    let x = last.unwrap().pos_m[0];
    assert!((x + 30.0).abs() < 0.5, "x = {x}");
}

#[test]
fn position_along_the_road_follows_a_gnss_aided_pose() {
    let mut d = parallel_roads();
    let mut last = None;
    for k in 0..1000 {
        // The speed input reads 5 % high.
        last = d.step([-1500.0 + 2.0 * f64::from(k), 0.0], 0.0, 21.0, 0.1);
    }
    let m = last.unwrap();
    assert!(m.cross_track_m < 3.0, "{} m off", m.cross_track_m);
}

#[test]
fn passing_a_node_does_not_open_a_u_turn() {
    let mut d = Drive::new(
        &[[-300.0, 0.0], [0.0, 0.0], [300.0, 0.0]],
        &[(0, 1, &[]), (1, 0, &[]), (1, 2, &[]), (2, 1, &[])],
    );
    for k in -30..30 {
        let m = d.step([f64::from(k), 0.0], 0.0, 10.0, 0.1).unwrap();
        assert_eq!(m.active_hypotheses, 1, "x = {k}");
    }
}

#[test]
fn both_halves_of_a_two_arm_roundabout_can_be_driven() {
    let (c, s) = (20.0 * (PI / 6.0).cos(), 20.0 * (PI / 6.0).sin());
    let south = [[-c, -s], [-s, -c], [0.0, -20.0], [s, -c], [c, -s]];
    let north = [[c, s], [s, c], [0.0, 20.0], [-s, c], [-c, s]];
    let mut d = Drive::new(
        &[[-20.0, 0.0], [20.0, 0.0], [-300.0, 0.0], [300.0, 0.0]],
        &[
            (0, 1, &south),
            (1, 0, &north),
            (2, 0, &[]),
            (0, 2, &[]),
            (1, 3, &[]),
            (3, 1, &[]),
        ],
    );
    d.dead_reckoning = true;
    let mut seen = vec![];
    for k in 0..200 {
        let s = -40.0 + 0.8 * f64::from(k);
        let a = PI + s / 20.0;
        let (xy, yaw) = if s < 0.0 {
            ([-20.0 + s, 0.0], 0.0)
        } else if s < 40.0 * PI {
            ([20.0 * a.cos(), 20.0 * a.sin()], a + FRAC_PI_2)
        } else {
            break;
        };
        let m = d.step(xy, yaw, 8.0, 0.1).unwrap();
        assert!(m.cross_track_m < 10.0, "lost at s = {s}");
        if seen.last() != Some(&m.edge_id) {
            seen.push(m.edge_id);
        }
    }
    assert_eq!(seen, [2, 0, 1]);
}

#[test]
fn a_step_can_cross_many_short_edges() {
    let nodes: Vec<[f64; 2]> = (0..200).map(|i| [2.0 * f64::from(i), 0.0]).collect();
    let roads: Vec<(u16, u16, &[[f64; 2]])> = (0..199).map(|i| (i, i + 1, &[][..])).collect();
    let mut d = Drive::new(&nodes, &roads);
    d.dead_reckoning = true;
    let mut last = None;
    for k in 0..10 {
        last = d.step([1.0 + 35.0 * f64::from(k), 0.0], 0.0, 35.0, 1.0);
    }
    let x = last.unwrap().pos_m[0];
    assert!((x - 316.0).abs() < 0.5, "x = {x}");
}

#[test]
fn a_recovered_road_replaces_the_worst_slot_when_the_pool_is_full() {
    // 20 parallel candidates near the first pose fill all 16 slots; the true road at y = 30 is
    // outside the kept set because it fits worse at seed time.
    let ys: Vec<f64> = (0..20).map(|i| 0.2 * f64::from(i)).chain([30.0]).collect();
    let mut nodes = Vec::new();
    for &y in &ys {
        nodes.push([-1600.0, y]);
        nodes.push([1600.0, y]);
    }
    let roads: Vec<(u16, u16, &[[f64; 2]])> = (0..ys.len() as u16)
        .map(|i| (2 * i, 2 * i + 1, &[][..]))
        .collect();
    let mut d = Drive::new(&nodes, &roads);
    d.step([-1500.0, 0.0], 0.0, 20.0, 0.1).unwrap();
    let mut last = None;
    for k in 1..=150 {
        last = d.step([-1500.0 + 2.0 * f64::from(k), 30.0], 0.0, 20.0, 0.1);
    }
    assert_eq!(last.unwrap().edge_id, 20);
}
