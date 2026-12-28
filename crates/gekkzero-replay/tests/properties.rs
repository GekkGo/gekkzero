//! Properties of the trace readers on seeded random input. CONTRIBUTING.md says how to repeat a failing seed.

use std::path::{Path, PathBuf};

use gekkzero_core::rng::ChaCha8Rng;
use gekkzero_core::types::{
    BaroSample, CoarseAnchor, GnssFix, ImuSample, MagSample, RawGnssSummary, SensorEvent,
    SpeedSample,
};
use gekkzero_replay::{read_events_jsonl, read_scenario_mcap, write_events_mcap};

/// `0..n`, or the range in `GEKKZERO_SEEDS`.
fn seeds(n: u64) -> std::ops::Range<u64> {
    let Ok(range) = std::env::var("GEKKZERO_SEEDS") else {
        return 0..n;
    };
    let (from, to) = range.split_once("..").expect("a range such as 17..18");
    from.parse().unwrap()..to.parse().unwrap()
}

fn temp_file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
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

    fn f64(&mut self) -> f64 {
        f64::from_bits(self.bits())
    }

    fn f32(&mut self) -> f32 {
        f32::from_bits(self.0.next_u32())
    }

    fn flag(&mut self) -> bool {
        self.below(2) == 0
    }

    /// An event with any bits in its fields.
    fn event(&mut self) -> SensorEvent {
        let mono_ns = self.bits();
        match self.below(7) {
            0 => SensorEvent::Imu(ImuSample {
                mono_ns,
                accel_mps2: [self.f64(), self.f64(), self.f64()],
                gyro_rad_s: [self.f64(), self.f64(), self.f64()],
                die_temp_c: self.f32(),
            }),
            1 => SensorEvent::Baro(BaroSample {
                mono_ns,
                pressure_pa: self.f64(),
                ambient_temp_c: self.f32(),
                relative_humidity_pct: self.f32(),
            }),
            2 => SensorEvent::Mag(MagSample {
                mono_ns,
                field_ut: [self.f32(), self.f32(), self.f32()],
            }),
            3 => SensorEvent::Speed(SpeedSample {
                mono_ns,
                speed_mps: self.f64(),
                std_mps: self.f64(),
            }),
            4 => SensorEvent::CoarseAnchor(CoarseAnchor {
                mono_ns,
                lat_deg: self.f64(),
                lon_deg: self.f64(),
                radius_m: self.f32(),
            }),
            5 => SensorEvent::Gnss(GnssFix {
                mono_ns,
                utc_ns: self.bits(),
                lat_deg: self.f64(),
                lon_deg: self.f64(),
                alt_ellipsoid_m: self.f64(),
                h_acc_m: self.f32(),
                v_acc_m: self.f32(),
                vel_enu_mps: [self.f32(), self.f32(), self.f32()],
                speed_acc_mps: self.f32(),
                has_velocity: self.flag(),
                is_mock_or_simulated: self.flag(),
                is_accessory_gnss: self.flag(),
                ext_time_delta_s: self.f32(),
            }),
            _ => SensorEvent::RawGnss(RawGnssSummary {
                mono_ns,
                time_nanos: self.bits() as i64,
                full_bias_nanos: self.bits() as i64,
                bias_nanos: self.f64(),
                bias_unc_nanos: self.f64(),
                drift_ns_per_s: self.f64(),
                hw_clock_discontinuity_count: self.0.next_u32(),
                band_id: self.bits() as u8,
                has_agc: self.flag(),
                agc_level_db: self.f32(),
                median_cn0_resid_dbhz: self.f32(),
                cn0_mad_dbhz: self.f32(),
                cross_sv_fading_corr: self.f32(),
                raim_t_stat: self.f32(),
                raim_dof: self.bits() as u16,
                sol_sep_d2: self.f32(),
                sol_sep_dof: self.bits() as u16,
                osnma_status: self.bits() as u8,
                sv_count: self.bits() as u16,
            }),
        }
    }

    fn events(&mut self) -> Vec<SensorEvent> {
        (0..1 + self.below(40)).map(|_| self.event()).collect()
    }

    /// Changes a few bytes, and now and then cuts the end off or writes one part over another.
    fn damage(&mut self, bytes: &mut Vec<u8>) {
        for _ in 0..=self.below(4) {
            let i = self.below(bytes.len());
            let flipped = bytes[i] ^ (1 << self.below(8));
            bytes[i] = [0, 0x7f, 0x80, 0xff, b'9', b'"', flipped][self.below(7)];
        }
        if self.below(4) == 0 {
            let len = self.below(bytes.len().min(200)) + 1;
            let from = self.below(bytes.len() - len + 1);
            let to = self.below(bytes.len() - len + 1);
            bytes.copy_within(from..from + len, to);
        }
        if self.below(8) == 0 {
            bytes.truncate(1 + self.below(bytes.len()));
        }
    }
}

/// `Debug` prints the shortest text that identifies a float, so equal text means equal bits.
fn text(events: &[SensorEvent]) -> Vec<String> {
    events.iter().map(|e| format!("{e:?}")).collect()
}

#[test]
fn mcap_gives_back_any_event_and_a_damaged_file_no_other() {
    let path = temp_file("property.mcap");
    let mut refused = 0;
    for seed in seeds(150) {
        let mut g = Gen::new(seed);
        let events = g.events();
        assert_eq!(
            write_events_mcap(&path, &events, "property"),
            Ok(events.len())
        );
        assert_eq!(text(&read_scenario_mcap(&path).unwrap()), text(&events));

        let good = std::fs::read(&path).unwrap();
        for _ in 0..10 {
            let mut bad = good.clone();
            g.damage(&mut bad);
            std::fs::write(&path, &bad).unwrap();
            match read_scenario_mcap(&path) {
                Ok(back) => assert_eq!(text(&back), text(&events)),
                Err(_) => refused += 1,
            }
        }
    }
    assert!(refused > 0 || std::env::var("GEKKZERO_SEEDS").is_ok());
}

/// Damage inside a number gives another number, so only the count and the message can be checked.
#[test]
fn damaged_json_lines_are_read_or_refused_by_line() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/events.jsonl");
    let good = std::fs::read(example).unwrap();
    let path = temp_file("property.jsonl");
    let (mut read, mut refused) = (0, 0);
    for seed in seeds(2_000) {
        let mut g = Gen::new(seed);
        let mut bad = good.clone();
        g.damage(&mut bad);
        if g.below(8) == 0 {
            // Deep nesting, a long number or a long text
            let part = [&b"["[..], b"{\"Imu\":", b"9", b"x"][g.below(4)];
            let at = g.below(bad.len());
            let run = part.repeat(1 + g.below(80_000 / part.len()));
            bad.splice(at..at, run);
        }
        std::fs::write(&path, &bad).unwrap();
        let lines = bad.split(|&b| b == b'\n').count();
        match read_events_jsonl(&path) {
            Ok(events) => {
                assert!(events.len() <= lines);
                read += 1;
            }
            Err(e) => {
                let number = e.strip_prefix("line ").and_then(|e| e.split_once(':'));
                let number = number.and_then(|(n, _)| n.parse::<usize>().ok());
                assert!(number.is_some_and(|n| (1..=lines).contains(&n)), "{e}");
                refused += 1;
            }
        }
    }
    assert!(read > 0 && refused > 0 || std::env::var("GEKKZERO_SEEDS").is_ok());
}
