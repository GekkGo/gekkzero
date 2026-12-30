//! `gekkzero-graphc` CLI: writes the demo `.ggtile` v2 archive and checks existing archives.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::process::ExitCode;

use gekkzero_graph::{ROOT_DIR_ENTRY_LEN, RootDirEntry, TileHeaderV2, TileView};
use gekkzero_graphc::build_dubai_demo_corridor;

const USAGE: &str = "\
Usage:
  gekkzero-graphc [OUT.ggtile]          Write the Dubai demo corridor (default: dubai_corridor.ggtile)
  gekkzero-graphc inspect FILE.ggtile   Check an archive and list its tiles
  gekkzero-graphc --help | --version
";

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let result = run(&args).and_then(|text| {
        std::io::stdout()
            .write_all(text.as_bytes())
            .map_err(|e| format!("cannot write to standard output: {e}"))
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[OsString]) -> Result<String, String> {
    let first = args.first().map(|a| a.to_string_lossy());
    match (first.as_deref(), args.len()) {
        (Some("-h" | "--help"), 1) => Ok(USAGE.into()),
        (Some("-V" | "--version"), 1) => {
            Ok(format!("gekkzero-graphc {}\n", env!("CARGO_PKG_VERSION")))
        }
        (Some("inspect"), 2) => inspect(Path::new(&args[1])),
        (Some("inspect"), 1) => Err(format!("inspect needs a file\n\n{USAGE}")),
        (Some("inspect"), n) => Err(format!(
            "inspect expects one file, but got {}\n\n{USAGE}",
            n - 1
        )),
        (Some(option), _) if option.starts_with('-') => {
            Err(format!("unknown option {option}\n\n{USAGE}"))
        }
        (None, _) => write_demo(Path::new("dubai_corridor.ggtile")),
        (Some(_), 1) => write_demo(Path::new(&args[0])),
        _ => Err(format!("too many arguments\n\n{USAGE}")),
    }
}

fn write_demo(out: &Path) -> Result<String, String> {
    let (archive, tile, qa) = build_dubai_demo_corridor();
    let name = out.display();
    std::fs::write(out, &archive).map_err(|e| format!("cannot write {name}: {e}"))?;
    Ok(format!(
        "Wrote {} bytes ({} B tile payload) to {name} [steep_warns={}, long_warns={}, unclosed_portals={}]\n\
         The archive holds one tile, stored under the S2 cell of its origin (25.20, 55.27). Roads that\n\
         leave this cell are in the same tile: look it up with the origin, not with the vehicle position.\n",
        archive.len(),
        tile.len(),
        qa.steep_grade_warnings.len(),
        qa.long_edge_warnings.len(),
        qa.unclosed_portal_warnings.len()
    ))
}

fn inspect(path: &Path) -> Result<String, String> {
    let name = path.display();
    let archive = std::fs::read(path).map_err(|e| format!("cannot read {name}: {e}"))?;
    let hdr = TileHeaderV2::decode(&archive)
        .ok_or_else(|| format!("{name} does not start with a valid .ggtile v2 header"))?;
    if !hdr.validate_archive(&archive) {
        return Err(format!("{name} is truncated or its directory is damaged"));
    }
    let digest = match hdr.verify_digest(&archive) {
        Some(true) => "matches",
        Some(false) => return Err(format!("{name} is damaged: the digest does not match")),
        None => "absent",
    };
    let compression = ["none", "LZ4", "Zstd"][usize::from(hdr.compression)];
    let mut text = format!(
        "{name}: .ggtile v{}, {} bytes, compression {compression}, digest {digest}\n",
        hdr.version,
        archive.len()
    );
    // Both fit: `validate_archive` found the directory inside the file.
    let dir = &archive[hdr.root_dir_off as usize..][..hdr.root_dir_len as usize];
    for entry in dir
        .chunks_exact(ROOT_DIR_ENTRY_LEN)
        .filter_map(RootDirEntry::decode)
    {
        let summary = if hdr.compression == 0 {
            hdr.lookup_tile_slice(&archive, entry.cell_id)
                .and_then(TileView::parse)
                .filter(TileView::validate)
                .map(|t| summarize(&t))
                .ok_or_else(|| format!("{name}: tile {:#018x} is not valid", entry.cell_id))?
        } else {
            "compressed, contents not checked".into()
        };
        let _ = writeln!(
            text,
            "  cell {:#018x}, {} bytes: {summary}",
            entry.cell_id, entry.len
        );
    }
    Ok(text)
}

fn summarize(tile: &TileView<'_>) -> String {
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in (0..tile.vertex_count).filter_map(|i| tile.vertex_m(i)) {
        for axis in 0..3 {
            min[axis] = min[axis].min(p[axis]);
            max[axis] = max[axis].max(p[axis]);
        }
    }
    let length_dm: u64 = (0..tile.edge_count)
        .filter_map(|i| tile.edge(i))
        .map(|e| u64::from(e.len_dm))
        .sum();
    let mut text = format!(
        "origin {:.7}, {:.7}, {} nodes, {} edges, {:.2} km",
        f64::from(tile.origin_lat_e7) * 1e-7,
        f64::from(tile.origin_lon_e7) * 1e-7,
        tile.node_count,
        tile.edge_count,
        length_dm as f64 * 1e-4
    );
    if tile.vertex_count > 0 {
        let _ = write!(
            text,
            ", east {:.0} to {:.0} m, north {:.0} to {:.0} m, up {:.0} to {:.0} m",
            min[0], max[0], min[1], max[1], min[2], max[2]
        );
    }
    text
}
