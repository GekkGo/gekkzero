//! `gekkzero` CLI — benchmark scorecard, trace recording, inspection and replay.

use std::cmp::Ordering;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use gekkzero_core::types::{CapabilityTier, IntegrityState, SensorEvent, fault_reasons};
use gekkzero_replay::{
    ScenarioKind, evaluate_scenario, generate_scenario, read_events_jsonl, read_scenario_mcap,
    replay_events, write_events_mcap,
};

const HELP: &str = "\
Usage: gekkzero [COMMAND] [OPTIONS]

Commands:
  bench          Score the engine on the synthetic scenarios (default command)
                   --verify-determinism   run everything twice and compare
                   --seed N               noise seed (default 42)
                   --tier TIER            default raw-gnss
  record-mcap    Write a trace
                   --scenario NAME        synthetic scenario (default shindagha_tunnel_60s)
                   --seed N               noise seed of the scenario (default 42)
                   --events FILE          instead: your own events, one JSON object per line
                   --out FILE             default: named after the scenario or the events file
  inspect-mcap FILE
                 Show what a trace contains
                   --timing              show timestamp repeats, reversals and gaps per sensor
  replay FILE    Run the engine on a trace and show when and why its trust state changed
                   --tier TIER            default raw-gnss, or pvt-only without raw GNSS events

Options:
  -h, --help     Show this help
  -V, --version  Show the version

TIER is pvt-only, raw-gnss or multi-ant.
";

enum Error {
    /// Wrong command line, exit code 2.
    Usage(String),
    /// Exit code 1.
    Failed(String),
    /// Standard output cannot be written.
    Output(io::Error),
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Output(e)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let (message, code) = match run(&args, &mut io::stdout().lock()) {
        Ok(()) => return ExitCode::SUCCESS,
        // The reader has seen enough, as in `gekkzero bench | head -4`.
        Err(Error::Output(e)) if e.kind() == ErrorKind::BrokenPipe => return ExitCode::SUCCESS,
        Err(Error::Output(e)) => (format!("cannot write the output: {e}"), 1),
        Err(Error::Failed(m)) => (m, 1),
        Err(Error::Usage(m)) => (format!("{m}\nSee 'gekkzero --help'."), 2),
    };
    let _ = writeln!(io::stderr(), "error: {message}");
    ExitCode::from(code)
}

fn run(args: &[String], out: &mut impl Write) -> Result<(), Error> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        return Ok(out.write_all(HELP.as_bytes())?);
    }
    let (command, rest) = match args.split_first() {
        Some((command, rest)) => (command.as_str(), rest),
        None => ("bench", args),
    };
    match command {
        "-V" | "--version" => Ok(writeln!(out, "gekkzero {}", env!("CARGO_PKG_VERSION"))?),
        "bench" => {
            let options = ["--seed", "--tier"];
            bench(
                &Args::parse(rest, &options, &["--verify-determinism"], 0)?,
                out,
            )
        }
        "record-mcap" => {
            let options = ["--scenario", "--seed", "--events", "--out"];
            record(&Args::parse(rest, &options, &[], 0)?, out)
        }
        "inspect-mcap" => inspect(&Args::parse(rest, &[], &["--timing"], 1)?, out),
        "replay" => replay(&Args::parse(rest, &["--tier"], &[], 1)?, out),
        other => Err(Error::Usage(format!("unknown command '{other}'"))),
    }
}

#[derive(Default)]
struct Args<'a> {
    options: Vec<(&'a str, &'a str)>,
    files: Vec<&'a str>,
}

impl<'a> Args<'a> {
    fn parse(
        args: &'a [String],
        options: &[&str],
        flags: &[&str],
        max_files: usize,
    ) -> Result<Self, Error> {
        let mut parsed = Self::default();
        let mut args = args.iter().map(String::as_str);
        while let Some(arg) = args.next() {
            if flags.contains(&arg) {
                parsed.options.push((arg, ""));
            } else if options.contains(&arg) {
                let value = match args.next() {
                    Some(value) if !value.starts_with("--") => value,
                    _ => return Err(Error::Usage(format!("{arg} needs a value"))),
                };
                // A script that passes the option twice cannot tell which value took effect.
                if parsed.options.iter().any(|(name, _)| *name == arg) {
                    return Err(Error::Usage(format!("{arg} is given more than once")));
                }
                parsed.options.push((arg, value));
            } else if arg.starts_with('-') || parsed.files.len() == max_files {
                return Err(Error::Usage(format!("unexpected argument '{arg}'")));
            } else {
                parsed.files.push(arg);
            }
        }
        Ok(parsed)
    }

    fn get(&self, name: &str) -> Option<&'a str> {
        self.options
            .iter()
            .rfind(|(n, _)| *n == name)
            .map(|(_, v)| *v)
    }

    fn file(&self) -> Result<&'a str, Error> {
        let file = self.files.first().copied();
        file.ok_or_else(|| Error::Usage("missing FILE".into()))
    }

    fn seed(&self) -> Result<u64, Error> {
        self.get("--seed").map_or(Ok(42), |v| {
            v.parse()
                .map_err(|_| Error::Usage(format!("--seed '{v}' is not a whole number")))
        })
    }

    fn tier(&self) -> Result<Option<CapabilityTier>, Error> {
        match self.get("--tier") {
            None => Ok(None),
            Some("pvt-only") => Ok(Some(CapabilityTier::PvtOnly)),
            Some("raw-gnss") => Ok(Some(CapabilityTier::RawGnss)),
            Some("multi-ant") => Ok(Some(CapabilityTier::MultiAntOrOsnma)),
            Some(v) => Err(Error::Usage(format!(
                "unknown tier '{v}', known are pvt-only, raw-gnss and multi-ant"
            ))),
        }
    }
}

fn bench(args: &Args, out: &mut impl Write) -> Result<(), Error> {
    let seed = args.seed()?;
    let tier = args.tier()?.unwrap_or(CapabilityTier::RawGnss);
    let verify = args.get("--verify-determinism").is_some();
    writeln!(
        out,
        "GekkZero v{} Benchmark Scorecard (CapabilityTier::{tier:?}, deterministic seed={seed})",
        env!("CARGO_PKG_VERSION")
    )?;
    writeln!(
        out,
        "{:<24} {:>8} {:>8} {:>8} {:>8} {:>6} {:>6} {:>9} {:>16} {:>9} {:>9}",
        "Scenario",
        "ATE2D_m",
        "Max_m",
        "Exit_m",
        "TTD_s",
        "FP_Spf",
        "Jam/MP",
        "p99_us",
        "Digest",
        "HPL_miss",
        "VPL_miss"
    )?;
    writeln!(out, "{}", "-".repeat(124))?;
    for kind in ScenarioKind::ALL {
        let (score, _) = evaluate_scenario(&generate_scenario(kind, seed), tier);
        if verify {
            let (again, _) = evaluate_scenario(&generate_scenario(kind, seed), tier);
            if score.digest_hex != again.digest_hex {
                return Err(Error::Failed(format!(
                    "{} is not deterministic: digest {}, then {}",
                    score.name, score.digest_hex, again.digest_hex
                )));
            }
        }
        let optional = |v: Option<f64>| v.map_or("-".into(), |v| format!("{v:.1}"));
        writeln!(
            out,
            "{:<24} {:>8.2} {:>8.2} {:>8} {:>8} {:>6} {:>6} {:>9.1} {:>16} {:>9} {:>9}",
            score.name,
            score.ate_2d_rmse_m,
            score.ate_2d_max_m,
            optional(score.tunnel_exit_err_m),
            optional(score.spoof_ttd_s),
            score.false_confirmed_spoofs,
            format!(
                "{}/{}",
                if score.saw_jammed_denied { "J" } else { "-" },
                if score.saw_multipath_degraded {
                    "M"
                } else {
                    "-"
                }
            ),
            score.tick_p99_us,
            score.digest_hex,
            format!("{}/{}", score.hpl_violations, score.overbound_samples),
            format!("{}/{}", score.vpl_violations, score.overbound_samples)
        )?;
    }
    if verify {
        writeln!(out, "\nBit-exact replay determinism: PASS")?;
    }
    Ok(())
}

fn record(args: &Args, out: &mut impl Write) -> Result<(), Error> {
    let (events, name, default_out) = if let Some(file) = args.get("--events") {
        if args.get("--scenario").or(args.get("--seed")).is_some() {
            return Err(Error::Usage(
                "--events cannot be combined with --scenario or --seed".into(),
            ));
        }
        let events = read_events_jsonl(Path::new(file)).map_err(|e| cannot_read(file, &e))?;
        if events.is_empty() {
            return Err(cannot_read(file, "it contains no sensor events"));
        }
        (events, file, PathBuf::from(file).with_extension("mcap"))
    } else {
        let name = args.get("--scenario");
        let kind = match name {
            None => ScenarioKind::TunnelBlackout60s,
            Some(name) => ScenarioKind::ALL
                .into_iter()
                .find(|k| k.name() == name)
                .ok_or_else(|| {
                    let known = ScenarioKind::ALL.map(ScenarioKind::name).join("\n  ");
                    Error::Usage(format!("unknown scenario '{name}', known are\n  {known}"))
                })?,
        };
        let default_out = name.map_or("gekkzero_tunnel_demo.mcap".into(), |n| format!("{n}.mcap"));
        let events = generate_scenario(kind, args.seed()?).events;
        (events, kind.name(), default_out.into())
    };
    let path = args.get("--out").map_or(default_out, PathBuf::from);
    if args.get("--events").is_some_and(|f| is_same_file(f, &path)) {
        return Err(Error::Failed(format!(
            "cannot write {}: it is the file with the events, choose another --out",
            path.display()
        )));
    }
    let n = write_events_mcap(&path, &events, name)
        .map_err(|e| Error::Failed(format!("cannot write {}: {e}", path.display())))?;
    writeln!(out, "Wrote {n} MCAP events to {}", path.display())?;
    Ok(())
}

fn is_same_file(a: &str, b: &Path) -> bool {
    matches!((Path::new(a).canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

fn cannot_read(file: &str, reason: &str) -> Error {
    Error::Failed(format!("cannot read {file}: {reason}"))
}

fn read_trace(file: &str) -> Result<Vec<SensorEvent>, Error> {
    let events = read_scenario_mcap(Path::new(file)).map_err(|e| cannot_read(file, &e))?;
    if events.is_empty() {
        return Err(cannot_read(file, "it contains no GekkZero sensor events"));
    }
    Ok(events)
}

fn inspect(args: &Args, out: &mut impl Write) -> Result<(), Error> {
    let file = args.file()?;
    let events = read_trace(file)?;
    writeln!(out, "Read {} events from {file}", events.len())?;
    writeln!(
        out,
        "{:<14} {:>8} {:>8} {:>9} {:>9}",
        "Kind", "Events", "Hz", "First_s", "Last_s"
    )?;
    let start_ns = events.iter().map(SensorEvent::mono_ns).min().unwrap_or(0);
    let seconds = |ns: u64| (ns - start_ns) as f64 * 1e-9;
    let kinds = [
        "Imu",
        "Baro",
        "Mag",
        "Speed",
        "CoarseAnchor",
        "Gnss",
        "RawGnss",
    ];
    let times = |kind: &'static str| {
        let same = events.iter().filter(move |e| kind_name(e) == kind);
        same.map(SensorEvent::mono_ns)
    };
    for kind in kinds {
        let (Some(first), Some(last)) = (times(kind).min(), times(kind).max()) else {
            continue;
        };
        let n = times(kind).count();
        // One sample has no interval and keeps its 0.0. Samples that share one instant have no
        // interval either: no rate can be read from them.
        let hz = match n {
            1 => "0.0".to_string(),
            _ if first == last => "-".to_string(),
            // Subtracted as integers: as f64 seconds, two late and close times can become equal.
            _ => format!("{:.1}", (n - 1) as f64 / ((last - first) as f64 * 1e-9)),
        };
        writeln!(
            out,
            "{kind:<14} {n:>8} {hz:>8} {:>9.2} {:>9.2}",
            seconds(first),
            seconds(last)
        )?;
    }
    if args.get("--timing").is_some() {
        writeln!(
            out,
            "\n{:<14} {:>8} {:>9} {:>12}",
            "Kind", "Equal", "Backwards", "Max_gap_ns"
        )?;
        for kind in kinds {
            let mut arrivals = times(kind);
            let Some(mut previous) = arrivals.next() else {
                continue;
            };
            let (mut equal, mut backwards, mut max_gap) = (0_usize, 0_usize, 0);
            for now in arrivals {
                match now.cmp(&previous) {
                    Ordering::Equal => equal += 1,
                    Ordering::Less => backwards += 1,
                    Ordering::Greater => max_gap = max_gap.max(now - previous),
                }
                // A late sample is still the predecessor of the next arrival.
                previous = now;
            }
            let gap = if max_gap == 0 {
                "-".to_string()
            } else {
                max_gap.to_string()
            };
            writeln!(out, "{kind:<14} {equal:>8} {backwards:>9} {gap:>12}")?;
        }
    }
    Ok(())
}

fn kind_name(ev: &SensorEvent) -> &'static str {
    match ev {
        SensorEvent::Imu(_) => "Imu",
        SensorEvent::Baro(_) => "Baro",
        SensorEvent::Mag(_) => "Mag",
        SensorEvent::Speed(_) => "Speed",
        SensorEvent::CoarseAnchor(_) => "CoarseAnchor",
        SensorEvent::Gnss(_) => "Gnss",
        SensorEvent::RawGnss(_) => "RawGnss",
    }
}

fn replay(args: &Args, out: &mut impl Write) -> Result<(), Error> {
    let file = args.file()?;
    let given_tier = args.tier()?;
    let events = read_trace(file)?;
    let has_raw = events.iter().any(|e| matches!(e, SensorEvent::RawGnss(_)));
    let tier = given_tier.unwrap_or(if has_raw {
        CapabilityTier::RawGnss
    } else {
        CapabilityTier::PvtOnly
    });
    let replay = replay_events(&events, tier);
    let solutions = &replay.solutions;
    let start_ns = solutions[0].mono_ns;
    let seconds = |ns: u64| (ns - start_ns) as f64 * 1e-9;
    let end_ns = solutions[solutions.len() - 1].mono_ns;
    writeln!(
        out,
        "{file}: {} events, {:.1} s, CapabilityTier::{tier:?}",
        events.len(),
        seconds(end_ns)
    )?;
    writeln!(
        out,
        "{:>9} {:>8}  {:<20} {:>9} {:>9}  Reasons",
        "From_s", "For_s", "Trust", "HPL_max_m", "VPL_max_m"
    )?;
    let runs: Vec<_> = solutions
        .chunk_by(|a, b| a.integrity == b.integrity)
        .collect();
    for (i, run) in runs.iter().enumerate() {
        let from_ns = run[0].mono_ns;
        let until_ns = runs.get(i + 1).map_or(end_ns, |next| next[0].mono_ns);
        let max = |values: &mut dyn Iterator<Item = f32>| match run[0].integrity {
            IntegrityState::Uninit => "-".into(),
            _ => format!("{:.1}", values.fold(0.0, f32::max)),
        };
        writeln!(
            out,
            "{:>9.2} {:>8.2}  {:<20} {:>9} {:>9}  {}",
            seconds(from_ns),
            seconds(until_ns) - seconds(from_ns),
            format!("{:?}", run[0].integrity),
            max(&mut run.iter().map(|s| s.hpl_m)),
            max(&mut run.iter().map(|s| s.vpl_m)),
            reason_names(run[0].active_fault_reasons)
        )?;
    }
    if replay.refused > 0 {
        writeln!(
            out,
            "Refused events: {} (impossible values, for example a pressure that is not in Pa)",
            replay.refused
        )?;
    }
    if replay.dropped > 0 {
        writeln!(
            out,
            "Dropped events: {} (stamped more than 1 s ahead of the others, for example by another \
             clock, or not logged in the order in which they arrived)",
            replay.dropped
        )?;
    }
    Ok(())
}

/// Names of the bits set in `active_fault_reasons`; bits without a name are given in hex.
fn reason_names(mut bits: u64) -> String {
    macro_rules! names {
        ($($name:ident),* $(,)?) => { [$((fault_reasons::$name, stringify!($name))),*] };
    }
    let mut found = Vec::new();
    for (bit, name) in names![
        MOCK_LOCATION,
        OSNMA_FAIL,
        UTC_TIME_JUMP,
        CLOCK_JUMP_UNEXPLAINED,
        RF_BROADBAND_JAMMING,
        RF_CW_OR_NOTCHED_JAM,
        RF_OVERPOWER_SPOOF,
        RF_CROSS_SV_CORR,
        RAIM_CHI2_EXCEEDED,
        SOL_SEP_DIVERGENCE,
        RAIM_SYNTHETIC_LOW,
        NIS_POS_GATE,
        NIS_VEL_GATE,
        SHADOW_CUSUM_RAMP,
        IMU_BIAS_POISON,
        SPECIFIC_FORCE_MISMATCH,
        GYRO_COURSE_MISMATCH,
        ZUPT_GNSS_CONFLICT,
        BARO_VERT_MISMATCH,
        TELEPORT_VELOCITY,
        CELL_WIFI_CONFLICT,
        GRAPH_IMPLAUSIBLE,
    ] {
        if bits & bit != 0 {
            found.push(name.to_string());
            bits &= !bit;
        }
    }
    if bits != 0 {
        found.push(format!("{bits:#x}"));
    }
    if found.is_empty() {
        return "-".into();
    }
    found.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNKNOWN: u64 = 1 << 63;

    #[test]
    fn reason_names_keep_unknown_bits() {
        assert_eq!(reason_names(0), "-");
        assert_eq!(reason_names(fault_reasons::MOCK_LOCATION), "MOCK_LOCATION");
        assert_eq!(
            reason_names(fault_reasons::MOCK_LOCATION | UNKNOWN),
            "MOCK_LOCATION 0x8000000000000000"
        );
        assert_eq!(reason_names(UNKNOWN), "0x8000000000000000");
    }
}
