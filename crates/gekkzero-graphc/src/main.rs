//! `gekkzero-graphc` CLI — generates validated `.ggtile` v2 archives.

use std::fs;
use std::path::Path;

use gekkzero_graph::TileHeaderV2;
use gekkzero_graphc::build_dubai_demo_corridor;

fn main() {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "dubai_corridor.ggtile".into());
    let (archive, tile, qa) = build_dubai_demo_corridor();
    let hdr = TileHeaderV2::decode(&archive).expect("encoded header must decode");
    fs::write(Path::new(&out), &archive).expect("write .ggtile failed");
    println!(
        "Wrote {} bytes ({} B tile payload) to {out} [GGGT v{}, digest_algo={}, steep_warns={}, long_warns={}, unclosed_portals={}]",
        archive.len(),
        tile.len(),
        hdr.version,
        hdr.digest_algo,
        qa.steep_grade_warnings.len(),
        qa.long_edge_warnings.len(),
        qa.unclosed_portal_warnings.len()
    );
}
