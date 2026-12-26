//! What `compile_single_tile` accepts, and what comes back out of the tile.

use gekkzero_graph::{EdgeStructure, NodeType, TileView, edge_flags};
use gekkzero_graphc::{SourceEdge, SourceNode, build_dubai_demo_corridor, compile_single_tile};

fn node(p: [f64; 3]) -> SourceNode {
    SourceNode {
        x_m: p[0],
        y_m: p[1],
        z_m: p[2],
        node_type: NodeType::Intersection,
        layer: 0,
    }
}

/// One road between two nodes, `pts` being its polyline.
fn compile(
    base_z_m: f64,
    u: [f64; 3],
    v: [f64; 3],
    pts: &[[f64; 3]],
    flags: u16,
) -> Result<Vec<u8>, String> {
    let edge = SourceEdge {
        u: 0,
        v: 1,
        pts: pts.to_vec(),
        layer: 0,
        structure: EdgeStructure::Surface,
        width_m: 7.0,
        speed_kph: 50,
        portal_id: 0,
        banking_deg: 0.0,
        transit_flags: flags,
    };
    compile_single_tile(25.2, 55.27, base_z_m, &[node(u), node(v)], &[edge])
        .map(|(_, tile, _)| tile)
}

#[test]
fn roads_that_do_not_meet_their_nodes_are_refused() {
    let (a, b) = ([0.0, 0.0, 0.0], [100.0, 0.0, 0.0]);
    let refused = |pts: &[[f64; 3]]| compile(0.0, a, b, pts, 0).unwrap_err();
    assert!(compile(0.0, a, b, &[a, b], 0).is_ok());
    assert!(compile(0.0, a, b, &[[0.02, 0.0, 0.0], b], 0).is_ok());
    // One kilometre away, drawn the wrong way round, and ending on another deck.
    assert!(
        refused(&[[1000.0, 0.0, 0.0], [1100.0, 0.0, 0.0]]).contains("1000.0 m away from node 0")
    );
    assert!(refused(&[b, a]).contains("node 0"));
    assert!(refused(&[a, [100.0, 0.0, 6.0]]).contains("6.0 m away from node 1"));
}

#[test]
fn nodes_outside_the_tile_are_refused() {
    let b = [100.0, 0.0, 0.0];
    for far in [[-1700.0, 0.0, 0.0], [0.0, 3e7, 0.0], [0.0, 0.0, 1700.0]] {
        let e = compile(0.0, far, b, &[far, b], 0).unwrap_err();
        assert!(e.starts_with("Node 0"), "{e}");
    }
}

#[test]
fn a_road_without_length_is_refused() {
    let a = [5.0, 5.0, 0.0];
    assert!(compile(0.0, a, a, &[a, a], 0).is_err());
}

#[test]
fn a_road_against_its_one_way_flag_is_refused() {
    let (a, b) = ([0.0, 0.0, 0.0], [100.0, 0.0, 0.0]);
    let (fwd, rev) = (edge_flags::ONEWAY_FWD, edge_flags::ONEWAY_REV);
    assert!(compile(0.0, a, b, &[a, b], fwd).is_ok());
    assert!(compile(0.0, a, b, &[a, b], rev).is_err());
    assert!(compile(0.0, a, b, &[a, b], fwd | rev).is_err());
}

#[test]
fn heights_survive_a_base_height_that_is_not_a_whole_decimetre() {
    for i in 0..100 {
        let base = -20.0 + 0.01 * f64::from(i);
        let z = base + 1.0;
        let (a, b) = ([0.0, 0.0, z], [100.0, 0.0, z]);
        let tile = compile(base, a, b, &[a, b], 0).unwrap();
        let stored = TileView::parse(&tile).unwrap().vertex_m(0).unwrap()[2];
        // Vertices are stored in steps of 5 cm.
        assert!((stored - z).abs() < 0.0251, "base {base}: {stored} for {z}");
    }
}

#[test]
fn compiled_tiles_validate() {
    let (_, tile, _) = build_dubai_demo_corridor();
    assert!(TileView::parse(&tile).unwrap().validate());
    // A winding road with 1000 vertices, each rounded on its own.
    let pts: Vec<[f64; 3]> = (0..1000)
        .map(|i| {
            let x = f64::from(i) * 0.7;
            [x, 20.0 * (x / 15.0).sin(), 0.01 * x]
        })
        .collect();
    let tile = compile(0.0, pts[0], pts[999], &pts, 0).unwrap();
    assert!(TileView::parse(&tile).unwrap().validate());
}
