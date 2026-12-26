#[cfg(test)]
mod tests {
    use gekkzero_graph::{GraphMatcher, TileHeaderV2, TileView, lat_lon_to_s2_hilbert};
    use gekkzero_graphc::build_dubai_demo_corridor;

    #[test]
    fn dubai_fork_continuous_drive_disambiguates_onto_curved_ramp() {
        let (archive, tile_bytes, qa) = build_dubai_demo_corridor();
        assert!(qa.steep_grade_warnings.is_empty());
        assert!(qa.long_edge_warnings.is_empty());
        assert!(qa.unclosed_portal_warnings.is_empty());

        let hdr = TileHeaderV2::decode(&archive).expect("encoded archive must decode");
        assert_eq!(hdr.tile_data_off % 64, 0, "raw mmap must be 64B-aligned");
        let cell = lat_lon_to_s2_hilbert(25.20, 55.27, 13).unwrap();
        let looked_up = hdr
            .lookup_tile_slice(&archive, cell)
            .expect("root_dir Hilbert lookup must find Dubai demo tile");
        assert_eq!(looked_up, tile_bytes.as_slice());

        let tile = TileView::parse(looked_up).expect("tile payload must parse");
        // Verify bearing encoding: Edge 0 runs East (90° CW from North)
        assert!((tile.edge(0).unwrap().bearing_start_deg() - 90.0).abs() < 0.01);

        let mut matcher = GraphMatcher::new();
        // Seed on Edge 0 at x=160 m (do NOT advance +ds on seed tick!)
        let m0 = matcher
            .step(
                &tile, 160.0, 0.0, -9.6, 0.0, 20.0, 0.0, 0.5, 5.0, 2.0, false,
            )
            .expect("seed on edge 0");
        assert_eq!(m0.edge_id, 0);
        assert!(
            (m0.s_m - 160.0).abs() < 0.5,
            "seed fell through! s_m={}",
            m0.s_m
        );

        // Drive continuously from x=160 -> 200 (fork node 1) -> along curving ramp Edge 2!
        let mut saw_fork = false;
        let mut final_m = m0;
        let mut prev_pos = [160.0_f64, 0.0, -9.6];
        for step in 1..=26 {
            let (px, py, pz, yaw, omega) = if step <= 4 {
                let x = 160.0 + (step as f64) * 10.0;
                (x, 0.0, -0.06 * x, 0.0, 0.0)
            } else {
                let u = ((step - 4) as f64 * 0.042).min(0.95);
                let x = 200.0 + 240.0 * u;
                let y = 160.0 * u * u;
                let z = -12.0 + 12.0 * u;
                let dy_dx = (320.0 * u) / 240.0;
                let yaw = libm::atan2(dy_dx, 1.0);
                let kappa = (320.0 / (240.0 * 240.0)) / libm::pow(1.0 + dy_dx * dy_dx, 1.5);
                (x, y, z, yaw, kappa * 20.0)
            };
            let dx = px - prev_pos[0];
            let dy = py - prev_pos[1];
            let v_xy = libm::sqrt(dx * dx + dy * dy) / 0.5;
            prev_pos = [px, py, pz];

            if let Some(m) = matcher.step(&tile, px, py, pz, yaw, v_xy, omega, 0.5, 10.0, 2.0, true)
            {
                if m.is_fork_ambiguous {
                    saw_fork = true;
                }
                final_m = m;
            }
        }
        assert!(
            saw_fork,
            "must enter multi-hypothesis ambiguity at Y-fork node 1"
        );
        assert_eq!(
            final_m.edge_id, 2,
            "must disambiguate onto curving ramp edge 2"
        );
        assert!(
            final_m.cross_track_m < 15.0,
            "continuous drive cross-track too large: {}",
            final_m.cross_track_m
        );
    }

    #[test]
    fn stacked_deck_separates_elevated_highway_from_tunnel_directly_below() {
        let (_, tile_bytes, _) = build_dubai_demo_corridor();
        let tile = TileView::parse(&tile_bytes).unwrap();
        let mut matcher_upper = GraphMatcher::new();
        let upper = matcher_upper
            .step(&tile, 300.0, 0.0, 8.0, 0.0, 25.0, 0.0, 0.5, 5.0, 2.0, false)
            .unwrap();
        assert_eq!(upper.edge_id, 3);
        assert_eq!(upper.layer, 1);

        let mut matcher_lower = GraphMatcher::new();
        let lower = matcher_lower
            .step(
                &tile, 300.0, 0.0, -12.0, 0.0, 20.0, 0.0, 0.5, 5.0, 2.0, true,
            )
            .unwrap();
        assert_eq!(lower.edge_id, 1);
        assert_eq!(lower.layer, -1);
    }

    #[test]
    fn two_way_road_skips_immediate_uturn_and_allows_three_node_loop() {
        use gekkzero_graph::{EdgeStructure, NodeType};
        use gekkzero_graphc::{SourceEdge, SourceNode, compile_single_tile};

        // 3-node triangle A(0,0)->B(20,0)->C(10,17)->A(0,0) plus reverse B->A (two-way segment!).
        let nodes = vec![
            SourceNode {
                x_m: 0.0,
                y_m: 0.0,
                z_m: 0.0,
                node_type: NodeType::Intersection,
                layer: 0,
            },
            SourceNode {
                x_m: 20.0,
                y_m: 0.0,
                z_m: 0.0,
                node_type: NodeType::Intersection,
                layer: 0,
            },
            SourceNode {
                x_m: 10.0,
                y_m: 17.32,
                z_m: 0.0,
                node_type: NodeType::Intersection,
                layer: 0,
            },
        ];
        let edges = vec![
            SourceEdge {
                u: 0,
                v: 1,
                pts: vec![[0.0, 0.0, 0.0], [20.0, 0.0, 0.0]],
                layer: 0,
                structure: EdgeStructure::Surface,
                width_m: 7.0,
                speed_kph: 40,
                portal_id: 0,
                banking_deg: 0.0,
                transit_flags: 0,
            },
            // Immediate reverse B -> A (must be skipped at node B when arriving from A -> B!)
            SourceEdge {
                u: 1,
                v: 0,
                pts: vec![[20.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
                layer: 0,
                structure: EdgeStructure::Surface,
                width_m: 7.0,
                speed_kph: 40,
                portal_id: 0,
                banking_deg: 0.0,
                transit_flags: 0,
            },
            SourceEdge {
                u: 1,
                v: 2,
                pts: vec![[20.0, 0.0, 0.0], [10.0, 17.32, 0.0]],
                layer: 0,
                structure: EdgeStructure::Surface,
                width_m: 7.0,
                speed_kph: 40,
                portal_id: 0,
                banking_deg: 0.0,
                transit_flags: 0,
            },
            SourceEdge {
                u: 2,
                v: 0,
                pts: vec![[10.0, 17.32, 0.0], [0.0, 0.0, 0.0]],
                layer: 0,
                structure: EdgeStructure::Surface,
                width_m: 7.0,
                speed_kph: 40,
                portal_id: 0,
                banking_deg: 0.0,
                transit_flags: 0,
            },
        ];
        let (_archive, tile_bytes, _) =
            compile_single_tile(25.20, 55.27, 0.0, &nodes, &edges).unwrap();
        let tile = TileView::parse(&tile_bytes).unwrap();
        let mut matcher = GraphMatcher::new();
        // Seed on edge 0 (A->B) at s=15 m, then drive 30 m -> must hop onto B->C (2), NOT B->A (1),
        // then carry onto C->A (3), 5 m past C and heading for A.
        assert_eq!(
            matcher
                .step(&tile, 15.0, 0.0, 0.0, 0.0, 10.0, 0.0, 0.5, 5.0, 2.0, false)
                .unwrap()
                .edge_id,
            0
        );
        let m1 = matcher
            .step(
                &tile, 7.5, 12.99, 0.0, -2.094, 30.0, 0.0, 1.0, 5.0, 2.0, false,
            )
            .unwrap();
        assert_eq!(
            m1.edge_id, 3,
            "3-node loop must pass B->C onto C->A without taking U-turn B->A"
        );
        // Non-finite omega must return None cleanly.
        assert!(
            matcher
                .step(
                    &tile,
                    10.0,
                    17.32,
                    0.0,
                    2.09,
                    10.0,
                    f64::NAN,
                    0.5,
                    5.0,
                    2.0,
                    false
                )
                .is_none()
        );
    }
}
