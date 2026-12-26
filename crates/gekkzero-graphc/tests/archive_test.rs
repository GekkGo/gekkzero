//! Damaged archives and tiles: nothing may panic, and corruption may not pass unnoticed.

use gekkzero_graph::{
    RootDirEntry, TileHeaderV2, TileView, digest_algo, fnv1a_256, lat_lon_to_s2_hilbert,
};
use gekkzero_graphc::build_dubai_demo_corridor;

const ROOT_DIR: std::ops::Range<usize> = 128..152;

#[test]
fn digest_finds_every_flipped_bit_in_header_directory_and_tile() {
    let (mut archive, tile, _) = build_dubai_demo_corridor();
    let hdr = TileHeaderV2::decode(&archive).unwrap();
    assert_eq!(hdr.digest_algo, digest_algo::BLAKE3);
    assert!(hdr.validate_archive(&archive));
    assert_eq!(hdr.verify_digest(&archive), Some(true));

    // Header metadata (flags, CRS, tile scheme) keeps decoding but changes the digest.
    for i in [6usize, 7, 8, 9] {
        for bit in 0..8 {
            archive[i] ^= 1 << bit;
            let h = TileHeaderV2::decode(&archive).unwrap();
            assert!(h.validate_archive(&archive));
            assert_eq!(
                h.verify_digest(&archive),
                Some(false),
                "header byte {i} bit {bit}"
            );
            archive[i] ^= 1 << bit;
        }
    }
    // Every other header bit that leaves a structurally valid archive must also fail the digest.
    for i in 0..96 {
        if [6, 7, 8, 9].contains(&i) {
            continue;
        }
        for bit in 0..8 {
            archive[i] ^= 1 << bit;
            if let Some(h) = TileHeaderV2::decode(&archive)
                && h.validate_archive(&archive)
            {
                assert_eq!(
                    h.verify_digest(&archive),
                    Some(false),
                    "header byte {i} bit {bit}"
                );
            }
            archive[i] ^= 1 << bit;
        }
    }

    let tile_start = archive.len() - tile.len();
    for i in ROOT_DIR.chain(tile_start..archive.len()) {
        for bit in 0..8 {
            archive[i] ^= 1 << bit;
            assert_eq!(hdr.verify_digest(&archive), Some(false), "byte {i}");
            archive[i] ^= 1 << bit;
        }
    }
    // The digest itself.
    archive[96] ^= 1;
    let hdr = TileHeaderV2::decode(&archive).unwrap();
    assert_eq!(hdr.verify_digest(&archive), Some(false));
}

#[test]
fn a_digest_that_cannot_be_checked_is_not_reported_as_good() {
    let (mut archive, _, _) = build_dubai_demo_corridor();
    let hdr = TileHeaderV2::decode(&archive).unwrap();
    assert_eq!(hdr.verify_digest(&archive[..archive.len() - 1]), None);
    archive[11] = digest_algo::NONE_OR_DEV_FNV1A256;
    let hdr = TileHeaderV2::decode(&archive).unwrap();
    assert_eq!(hdr.verify_digest(&archive), Some(false));
    archive[11] = digest_algo::BLAKE3;
    archive[96..128].fill(0); // No digest
    let hdr = TileHeaderV2::decode(&archive).unwrap();
    assert_eq!(hdr.verify_digest(&archive), None);
}

#[test]
fn legacy_fnv1a_digest_still_verifies() {
    let (mut archive, tile, _) = build_dubai_demo_corridor();
    let fnv = fnv1a_256(&[&archive[ROOT_DIR], &tile]);
    archive[11] = digest_algo::NONE_OR_DEV_FNV1A256;
    archive[96..128].copy_from_slice(&fnv);
    let hdr = TileHeaderV2::decode(&archive).unwrap();
    assert_eq!(hdr.verify_digest(&archive), Some(true));
    archive[ROOT_DIR.start] ^= 1;
    assert_eq!(hdr.verify_digest(&archive), Some(false));
}

#[test]
fn truncated_archives_and_tiles_are_refused() {
    let (archive, tile, _) = build_dubai_demo_corridor();
    let cell = lat_lon_to_s2_hilbert(25.20, 55.27, 13).unwrap();
    for len in 0..archive.len() {
        let cut = &archive[..len];
        if let Some(hdr) = TileHeaderV2::decode(cut) {
            assert!(!hdr.validate_archive(cut), "{len} bytes");
            assert!(hdr.lookup_tile_slice(cut, cell).is_none(), "{len} bytes");
        }
    }
    for len in 0..tile.len() {
        assert!(TileView::parse(&tile[..len]).is_none(), "{len} bytes");
    }
}

#[test]
fn tile_validation_finds_wrong_counts_and_references() {
    let (_, tile, _) = build_dubai_demo_corridor();
    let (nodes, edges) = (6, 4);
    let adj = 32 + 16 * nodes;
    let edge = adj + 2 * edges;
    let valid = |tile: &[u8]| TileView::parse(tile).is_some_and(|t| t.validate());
    assert!(valid(&tile));
    for (what, offset, value) in [
        ("node count", 12, 5u16),
        ("edge count", 14, 3),
        ("adjacency count", 16, 3),
        ("vertex count", 20, 29),
        ("degree of node 0", 32 + 16 + 14, 2),
        ("edge in adjacency", adj, 9),
        ("edge that leaves another node", adj, 1),
        ("start node", edge, 6),
        ("end node", edge + 2, 6),
        ("edge length", edge + 4, 1900),
        ("vertex 8 m aside", edge + 36 * edges + 6 + 2, 160),
    ] {
        let mut bad = tile.clone();
        let old = [bad[offset], bad[offset + 1]];
        bad[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        assert_ne!(old, value.to_le_bytes(), "{what} did not change");
        assert!(!valid(&bad), "{what}");
    }
    // The upper deck borrows the polyline of the tunnel below it, and its own three vertices go.
    let mut shared = tile.clone();
    shared.copy_within(edge + 36 + 24..edge + 36 + 28, edge + 3 * 36 + 24);
    assert!(valid(&shared));
    shared[20] -= 3;
    assert!(!valid(&shared));
}

/// Random damage to a valid archive with a fixed seed: every accessor stays in bounds.
#[test]
fn damaged_archives_never_panic() {
    let (archive, _, _) = build_dubai_demo_corridor();
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut random = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 16) as usize % n
    };
    for _ in 0..3000 {
        let mut a = archive.clone();
        for _ in 0..=random(4) {
            let i = random(a.len());
            a[i] = [0, 0x7f, 0x80, 0xff, a[i] ^ (1 << random(8))][random(5)];
        }
        let Some(hdr) = TileHeaderV2::decode(&a) else {
            continue;
        };
        hdr.validate_archive(&a);
        hdr.verify_digest(&a);
        let Some(cell) = a
            .get(ROOT_DIR)
            .and_then(RootDirEntry::decode)
            .map(|e| e.cell_id)
        else {
            continue;
        };
        let Some(tile) = hdr.lookup_tile_slice(&a, cell).and_then(TileView::parse) else {
            continue;
        };
        tile.validate();
        for id in (0..8).chain([u16::MAX]) {
            tile.node(id);
            tile.outgoing_edge(id, random(300));
            tile.project_onto_edge(id, 250.0, 10.0, -12.0);
            tile.sample_edge_pose(id, 1e9);
        }
    }
}
