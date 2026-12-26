//! End-to-end integration test: `.ggtile` v2 road graph compiled by `gekkzero-graphc`
//! wired into `GekkZeroEngine` during a 60 s GPS tunnel blackout with gyro bias drift.

use gekkzero_core::math::{EnuOrigin, Quat, Vec3};
use gekkzero_core::types::{
    GnssFix, ImuSample, IntegrityState, RawGnssSummary, SensorEvent, observability,
};
use gekkzero_fusion::{EngineConfig, GekkZeroEngine};
use gekkzero_graph::{EdgeStructure, NodeType, TileHeaderV2, TileView, edge_flags};
use gekkzero_graphc::{SourceEdge, SourceNode, compile_single_tile};

fn straight_corridor_archive(origin_lat: f64, origin_lon: f64, base_z_m: f64) -> Vec<u8> {
    let nodes = [
        SourceNode {
            x_m: 0.0,
            y_m: 0.0,
            z_m: 0.0,
            node_type: NodeType::Intersection,
            layer: 0,
        },
        SourceNode {
            x_m: 1_500.0,
            y_m: 0.0,
            z_m: 0.0,
            node_type: NodeType::Intersection,
            layer: 0,
        },
    ];
    let edges = [SourceEdge {
        u: 0,
        v: 1,
        pts: vec![[0.0, 0.0, 0.0], [750.0, 0.0, 0.0], [1_500.0, 0.0, 0.0]],
        layer: 0,
        structure: EdgeStructure::Tunnel,
        width_m: 7.0,
        speed_kph: 60,
        portal_id: 1,
        banking_deg: 0.0,
        transit_flags: edge_flags::ONEWAY_FWD,
    }];
    let (archive, _tile, _qa) =
        compile_single_tile(origin_lat, origin_lon, base_z_m, &nodes, &edges)
            .expect("corridor tile compiles cleanly");
    archive
}

fn drive_tunnel(with_map: bool, tile: &TileView<'_>) -> (f64, u32, bool) {
    let origin = EnuOrigin::new(25.20, 55.27, 0.0);
    let cfg = EngineConfig {
        mount: Some(Quat::IDENTITY),
        has_map_graph: with_map,
        ..EngineConfig::default()
    };
    let mut engine = GekkZeroEngine::new(cfg);

    let mut matched = false;
    let speed_mps = 15.0;
    for tick in 0..9_000u64 {
        let t = tick as f64 * 0.01;
        let mono_ns = 1_000_000_000 + tick * 10_000_000;
        let east_m = speed_mps * t;
        let in_tunnel = (30.0..90.0).contains(&t);
        // Inject a constant yaw-rate bias during the tunnel so pure DR curves north.
        let gyro_z = if in_tunnel { 0.008 } else { 0.0 };
        engine.push_event(SensorEvent::Imu(ImuSample {
            mono_ns,
            accel_mps2: [0.0, 0.0, 9.7897],
            gyro_rad_s: [0.0, 0.0, gyro_z],
            die_temp_c: f32::NAN,
        }));
        if tick % 100 == 0 && !in_tunnel {
            engine.push_event(SensorEvent::RawGnss(RawGnssSummary {
                mono_ns,
                time_nanos: mono_ns as i64,
                full_bias_nanos: -1_400_000_000_000_000_000,
                bias_unc_nanos: 15.0,
                has_agc: true,
                agc_level_db: 0.0,
                median_cn0_resid_dbhz: 0.0,
                cn0_mad_dbhz: 2.0,
                sv_count: 11,
                ..RawGnssSummary::default()
            }));
            let (lat_deg, lon_deg, alt_ellipsoid_m) =
                origin.enu_to_lla(Vec3::new(east_m, 0.0, 0.0));
            engine.push_event(SensorEvent::Gnss(GnssFix {
                mono_ns,
                utc_ns: mono_ns,
                lat_deg,
                lon_deg,
                alt_ellipsoid_m,
                h_acc_m: 3.0,
                v_acc_m: 5.0,
                vel_enu_mps: [speed_mps as f32, 0.0, 0.0],
                speed_acc_mps: 0.4,
                has_velocity: true,
                is_mock_or_simulated: false,
                is_accessory_gnss: false,
                ext_time_delta_s: f32::NAN,
            }));
        }
        engine.step(mono_ns);
        if with_map && tick % 100 == 0 && tick >= 200 {
            if let Some(est) = engine.apply_map_match_tile(tile) {
                if !est.is_fork_ambiguous
                    && engine.last_solution().integrity == IntegrityState::JammedDenied
                {
                    matched = true;
                }
            }
        }
    }
    let sol = engine.last_solution();
    let enu = origin.lla_to_enu(sol.lat_deg, sol.lon_deg, sol.alt_ellipsoid_m);
    (enu.y.abs(), sol.observability_mask, matched)
}

#[test]
fn map_match_reduces_cross_track_drift_in_60s_tunnel() {
    let archive = straight_corridor_archive(25.20, 55.27, 0.0);
    let header = TileHeaderV2::decode(&archive).expect("valid header");
    let cell = gekkzero_graph::lat_lon_to_s2_hilbert(25.20, 55.27, 13).expect("valid cell");
    let tile_slice = header
        .lookup_tile_slice(&archive, cell)
        .expect("tile found");
    let tile = TileView::parse(tile_slice).expect("valid tile");

    let (cross_no_map, mask_no_map, _) = drive_tunnel(false, &tile);
    let (cross_with_map, mask_with_map, matched) = drive_tunnel(true, &tile);

    assert_eq!(mask_no_map & observability::HAS_MAP_GRAPH, 0);
    assert_ne!(mask_with_map & observability::HAS_MAP_GRAPH, 0);
    assert!(matched, "expected unambiguous tunnel match during outage");
    assert!(
        cross_with_map < cross_no_map,
        "expected map-aided cross-track drift ({cross_with_map:.2} m) < graph-free ({cross_no_map:.2} m)"
    );
}
