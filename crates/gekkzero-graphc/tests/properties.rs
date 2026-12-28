//! Properties of the tile reader and the matcher on seeded random input. CONTRIBUTING.md says how to repeat a failing seed.

use gekkzero_core::rng::ChaCha8Rng;
use gekkzero_graph::{
    EdgeStructure, GGTILE_HEADER_LEN, GGTILE_VERSION, GraphMatcher, K_MAX, MAX_ROOT_DIR_LEN,
    MatchEstimate, NodeType, ROOT_DIR_ENTRY_LEN, TileHeaderV2, TileView,
};
use gekkzero_graphc::{SourceEdge, SourceNode, compile_single_tile};

/// `0..n`, or the range in `GEKKZERO_SEEDS`.
fn seeds(n: u64) -> std::ops::Range<u64> {
    let Ok(range) = std::env::var("GEKKZERO_SEEDS") else {
        return 0..n;
    };
    let (from, to) = range.split_once("..").expect("a range such as 17..18");
    from.parse().unwrap()..to.parse().unwrap()
}

struct Gen(ChaCha8Rng);

impl Gen {
    /// Prints the seed, which the output of a failing test ends with.
    fn new(seed: u64) -> Self {
        println!("seed {seed}");
        Self(ChaCha8Rng::from_seed_u64(seed))
    }

    fn bits(&mut self) -> u64 {
        (u64::from(self.0.next_u32()) << 32) | u64::from(self.0.next_u32())
    }

    fn below(&mut self, n: usize) -> usize {
        self.0.next_u32() as usize % n
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.0.next_f64()
    }

    /// Any size from a few bytes to most of the `u64` range.
    fn size(&mut self) -> u64 {
        let shift = self.below(64);
        self.bits() >> shift
    }

    /// `v`, or now and then a number that no host should send.
    fn hostile(&mut self, v: f64) -> f64 {
        if !self.one_in(20) {
            return v;
        }
        let any = f64::from_bits(self.bits());
        let odd = [f64::NAN, f64::INFINITY, 0.0, -v, 1e160, f64::MAX, 5e-324];
        *odd.get(self.below(odd.len() + 1)).unwrap_or(&any)
    }

    fn damage(&mut self, bytes: &mut [u8]) {
        for _ in 0..=self.below(4) {
            let i = self.below(bytes.len());
            let flipped = bytes[i] ^ (1 << self.below(8));
            bytes[i] = [0, 0x7f, 0x80, 0xff, flipped][self.below(5)];
        }
    }
}

fn valid_header(g: &mut Gen) -> TileHeaderV2 {
    let first = GGTILE_HEADER_LEN as u64;
    let compression = g.below(3) as u8;
    let align = |off: u64| {
        if compression == 0 {
            off.next_multiple_of(64)
        } else {
            off
        }
    };
    let entries = g.below(MAX_ROOT_DIR_LEN / ROOT_DIR_ENTRY_LEN + 1);
    let root_dir_len = (entries * ROOT_DIR_ENTRY_LEN) as u64;
    let (root_dir_off, tile_data_off, tile_data_len);
    let gap = g.size() >> 2;
    if g.one_in(2) {
        root_dir_off = first + gap;
        tile_data_off = align(root_dir_off + root_dir_len + (g.size() >> 2));
        tile_data_len = g.size().min(u64::MAX - tile_data_off);
    } else {
        tile_data_off = align(first + gap);
        tile_data_len = g.size() >> 2;
        root_dir_off = tile_data_off + tile_data_len + (g.size() >> 2);
    }
    let mut section = || {
        let off = g.size();
        (off, g.size().min(u64::MAX - off))
    };
    let (leaf_dir_off, leaf_dir_len) = section();
    let (meta_cbor_off, meta_cbor_len) = section();
    let (dict_off, dict_len) = section();
    TileHeaderV2 {
        version: GGTILE_VERSION,
        flags: g.bits() as u16,
        crs_flags: g.bits() as u8,
        tile_scheme: g.bits() as u8,
        compression,
        digest_algo: g.below(2) as u8,
        root_dir_off,
        root_dir_len,
        leaf_dir_off,
        leaf_dir_len,
        meta_cbor_off,
        meta_cbor_len,
        tile_data_off,
        tile_data_len,
        dict_off,
        dict_len,
        content_digest: std::array::from_fn(|_| g.bits() as u8),
    }
}

#[test]
fn a_header_keeps_its_fields_and_a_damaged_one_its_bytes() {
    let mut refused = 0;
    for seed in seeds(5_000) {
        let mut g = Gen::new(seed);
        let header = valid_header(&mut g);
        let mut bytes = [0; GGTILE_HEADER_LEN];
        header.encode(&mut bytes);
        assert_eq!(TileHeaderV2::decode(&bytes), Some(header));

        g.damage(&mut bytes);
        let Some(damaged) = TileHeaderV2::decode(&bytes) else {
            refused += 1;
            continue;
        };
        damaged.validate_archive(&bytes);
        damaged.verify_digest(&bytes);
        damaged.lookup_tile_slice(&bytes, g.bits());
        bytes[12..16].fill(0); // Reserved
        let mut again = [0; GGTILE_HEADER_LEN];
        damaged.encode(&mut again);
        assert_eq!(again, bytes);
    }
    assert!(refused > 0 || std::env::var("GEKKZERO_SEEDS").is_ok());
}

/// A few nodes within 400 m, with straight and bent roads between them in both directions.
fn random_roads(g: &mut Gen) -> (Vec<u8>, Vec<[f64; 3]>) {
    let points: Vec<[f64; 3]> = (0..2 + g.below(7))
        .map(|i| {
            // 50 m apart from west to east, so that every road has a length.
            let x = 50.0 * i as f64 + g.range(-10.0, 10.0);
            [x, g.range(-200.0, 200.0), g.range(-10.0, 10.0)]
        })
        .collect();
    let edges: Vec<SourceEdge> = (0..1 + g.below(24))
        .map(|_| {
            let u = g.below(points.len());
            let v = (u + 1 + g.below(points.len() - 1)) % points.len();
            let mut pts = vec![points[u]];
            for _ in 0..g.below(4) {
                pts.push([g.range(-400.0, 800.0), g.range(-400.0, 400.0), 0.0]);
            }
            pts.push(points[v]);
            SourceEdge {
                u: u as u16,
                v: v as u16,
                pts,
                layer: g.below(25) as i8 - 12,
                structure: EdgeStructure::Surface,
                width_m: 7.0,
                speed_kph: 50,
                portal_id: 0,
                banking_deg: 0.0,
                transit_flags: 0,
            }
        })
        .collect();
    let nodes: Vec<SourceNode> = points
        .iter()
        .map(|p| SourceNode {
            x_m: p[0],
            y_m: p[1],
            z_m: p[2],
            node_type: NodeType::Intersection,
            layer: 0,
        })
        .collect();
    let (_, tile, _) = compile_single_tile(25.2, 55.27, 0.0, &nodes, &edges).unwrap();
    (tile, points)
}

fn check(tile: &TileView<'_>, est: &MatchEstimate) {
    let numbers = [
        est.s_m,
        est.yaw_enu_rad,
        est.curvature_rad_per_m,
        est.cross_track_m,
        est.entropy_nats,
    ];
    assert!(
        numbers.iter().chain(&est.pos_m).all(|v| v.is_finite()),
        "{est:?}"
    );
    assert!(est.s_m >= 0.0 && est.cross_track_m >= 0.0, "{est:?}");
    let edge = tile.edge(est.edge_id);
    assert_eq!(edge.map(|e| e.layer), Some(est.layer), "{est:?}");
    let active = usize::from(est.active_hypotheses);
    assert!((1..=K_MAX).contains(&active), "{est:?}");
    assert!(!est.is_fork_ambiguous || active >= 2, "{est:?}");
}

/// Drives near `points` for a while. Returns how many steps gave a match.
fn drive(g: &mut Gen, matcher: &mut GraphMatcher, tile: &[u8], points: &[[f64; 3]]) -> usize {
    let Some(tile) = TileView::parse(tile) else {
        return 0;
    };
    tile.validate();
    let mut matched = 0;
    let mut p = points[g.below(points.len())];
    let yaw = g.range(-3.2, 3.2);
    let v = [0.0, 0.2, 15.0, 60.0][g.below(4)];
    for _ in 0..40 {
        let dt = [0.01, 0.1, 1.0, 30.0][g.below(4)];
        p[0] += v * dt * yaw.cos();
        p[1] += v * dt * yaw.sin();
        if g.one_in(10) {
            p = points[g.below(points.len())];
        }
        let est = matcher.step(
            &tile,
            g.hostile(p[0]),
            g.hostile(p[1]),
            g.hostile(p[2]),
            g.hostile(yaw),
            g.hostile(v),
            g.hostile(0.1),
            g.hostile(dt),
            g.hostile(5.0),
            g.hostile(3.0),
            g.one_in(3),
        );
        if let Some(est) = est {
            check(&tile, &est);
            matched += 1;
        }
    }
    matched
}

/// The same matcher goes on with the damaged tile, as after an update of the map.
#[test]
fn the_matcher_gives_a_sane_estimate_or_none() {
    let (mut matched, mut on_damaged) = (0, 0);
    for seed in seeds(400) {
        let mut g = Gen::new(seed);
        let (mut tile, points) = random_roads(&mut g);
        assert!(TileView::parse(&tile).unwrap().validate());
        let mut matcher = GraphMatcher::new();
        matched += drive(&mut g, &mut matcher, &tile, &points);
        for _ in 0..4 {
            g.damage(&mut tile);
            on_damaged += drive(&mut g, &mut matcher, &tile, &points);
        }
    }
    println!("{matched} matches, {on_damaged} on damaged tiles");
    assert!(matched > 0 && on_damaged > 0 || std::env::var("GEKKZERO_SEEDS").is_ok());
}
