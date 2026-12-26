//! Wait-free SPSC ring-buffer host wrapper (`rtrb 0.4.x`) decoupling OS sensor
//! callbacks from the single-owner 100 Hz GekkZero real-time thread (RFC-0001 §3.1).
//!
//! Fixed Systems Audit #11 & #20:
//! - `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`.
//! - Bounded per-tick drain (`MAX_DRAIN_PER_STREAM_PER_TICK` times the number of streams) keeps a
//!   backlog from stalling the RT thread; streams are merged by timestamp.
//! - `total_dropped()` includes `self.engine.reorder.dropped_count`.
//! - Validates capacities (`16..=65_536`).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use gekkzero_core::types::{PositionSolution, SensorEvent, ThermalState};
use gekkzero_fusion::reorder::REORDER_CAP;
use gekkzero_fusion::{EngineConfig, GekkZeroEngine};
use rtrb::{Consumer, Producer, RingBuffer};

pub const MIN_RING_CAP: usize = 16;
pub const MAX_RING_CAP: usize = 65_536;
pub const MAX_DRAIN_PER_STREAM_PER_TICK: usize = 64;

pub struct SensorProducer {
    tx: Producer<SensorEvent>,
    dropped: Arc<AtomicU64>,
}

impl SensorProducer {
    #[inline]
    pub fn try_push(&mut self, ev: SensorEvent) -> bool {
        if self.tx.push(ev).is_ok() {
            true
        } else {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            false
        }
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

pub struct EngineHost {
    engine: GekkZeroEngine,
    rx_streams: Vec<Consumer<SensorEvent>>,
    drops: Vec<Arc<AtomicU64>>,
}

impl EngineHost {
    pub fn new(
        cfg: EngineConfig,
        stream_capacities: &[usize],
    ) -> Result<(Self, Vec<SensorProducer>), &'static str> {
        let mut rx_streams = Vec::with_capacity(stream_capacities.len());
        let mut drops = Vec::with_capacity(stream_capacities.len());
        let mut producers = Vec::with_capacity(stream_capacities.len());
        for &cap in stream_capacities {
            if !(MIN_RING_CAP..=MAX_RING_CAP).contains(&cap) {
                return Err("Stream ring capacity must be within 16..=65536");
            }
            let (tx, rx) = RingBuffer::new(cap);
            let d = Arc::new(AtomicU64::new(0));
            rx_streams.push(rx);
            drops.push(d.clone());
            producers.push(SensorProducer { tx, dropped: d });
        }
        Ok((
            Self {
                engine: GekkZeroEngine::new(cfg),
                rx_streams,
                drops,
            },
            producers,
        ))
    }

    /// Bounded drain across all SPSC streams, then one engine step.
    ///
    /// A backlog larger than the bound is worked off over the following ticks.
    pub fn tick(&mut self, now_mono_ns: u64) -> PositionSolution {
        self.drain_rings(
            MAX_DRAIN_PER_STREAM_PER_TICK * self.rx_streams.len(),
            now_mono_ns,
        );
        self.engine.step(now_mono_ns)
    }

    /// Process everything the producers have queued so far (shutdown, end of a replay).
    pub fn flush(&mut self, now_mono_ns: u64) -> PositionSolution {
        let queued = self.rx_streams.iter().map(Consumer::slots).sum();
        self.drain_rings(queued, now_mono_ns);
        self.engine.flush(now_mono_ns)
    }

    /// Move up to `budget` events into the engine, always taking the oldest stream head next.
    ///
    /// Draining stream by stream would let a GNSS fix overtake the IMU samples that precede it
    /// whenever a stall has left more than one tick's worth of data in a ring.
    fn drain_rings(&mut self, budget: usize, now_mono_ns: u64) {
        for _ in 0..budget {
            let oldest = self
                .rx_streams
                .iter_mut()
                .filter_map(|rx| Some((rx.peek().ok()?.mono_ns(), rx)))
                .min_by_key(|(mono_ns, _)| *mono_ns);
            let Some(ev) = oldest.and_then(|(_, rx)| rx.pop().ok()) else {
                return;
            };
            // A full reorder queue evicts its oldest event, so process what is due first.
            if self.engine.reorder.len() == REORDER_CAP {
                self.engine.drain_until(now_mono_ns);
            }
            self.engine.push_event(ev);
        }
    }

    pub fn set_thermal_state(&mut self, state: ThermalState) {
        self.engine.set_thermal_state(state);
    }

    pub fn set_transit_ambiguity(&mut self, active: bool) {
        self.engine.set_transit_ambiguity(active);
    }

    /// Valid events lost to a full ring, a full reorder queue or a timestamp far in the future.
    pub fn total_dropped(&self) -> u64 {
        let ring_drops: u64 = self.drops.iter().map(|d| d.load(Ordering::Relaxed)).sum();
        ring_drops.saturating_add(self.engine.reorder.dropped_count)
    }

    /// Events the engine refused because they carried non-finite or impossible values.
    pub fn total_rejected(&self) -> u64 {
        self.engine.rejected_count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gekkzero_core::types::{GnssFix, ImuSample, IntegrityState, MagSample};

    const T0: u64 = 1_000_000_000;

    fn imu(mono_ns: u64) -> SensorEvent {
        SensorEvent::Imu(ImuSample {
            mono_ns,
            accel_mps2: [0.0, 0.0, 9.7897],
            gyro_rad_s: [0.0; 3],
            die_temp_c: 30.0,
        })
    }

    /// Fix on a 20 m/s eastbound drive that starts at `T0`.
    fn fix(mono_ns: u64) -> SensorEvent {
        let east_m = (mono_ns - T0) as f64 * 1e-9 * 20.0;
        SensorEvent::Gnss(GnssFix {
            mono_ns,
            utc_ns: 0,
            lat_deg: 25.2,
            lon_deg: 55.27 + east_m / 100_800.0,
            alt_ellipsoid_m: -17.2,
            h_acc_m: 3.0,
            v_acc_m: 5.0,
            vel_enu_mps: [20.0, 0.0, 0.0],
            speed_acc_mps: 0.4,
            has_velocity: true,
            is_mock_or_simulated: false,
            is_accessory_gnss: false,
            ext_time_delta_s: f32::NAN,
        })
    }

    fn host(caps: &[usize]) -> (EngineHost, Vec<SensorProducer>) {
        EngineHost::new(EngineConfig::default(), caps).unwrap()
    }

    #[test]
    fn validates_capacity_and_counts_drops() {
        assert!(EngineHost::new(EngineConfig::default(), &[0]).is_err());
        assert!(EngineHost::new(EngineConfig::default(), &[100_000]).is_err());
        let (mut host, mut prods) = host(&[16]);
        for i in 0..20u64 {
            prods[0].try_push(imu(T0 + i * 10_000_000));
        }
        assert_eq!(host.total_dropped(), 4);
        let _ = host.tick(1_200_000_000);
    }

    #[test]
    fn flush_processes_events_still_in_the_rings() {
        let (mut host, mut prods) = host(&[1024, 16]);
        prods[1].try_push(fix(T0));
        for k in 0..1_000 {
            prods[0].try_push(imu(T0 + k * 2_500_000));
        }
        let sol = host.flush(T0 + 2_500_000_000);
        assert_ne!(sol.integrity, IntegrityState::Uninit);
        assert!((sol.lon_deg - 55.27) * 100_800.0 > 45.0, "{sol:?}");
        assert_eq!(host.total_dropped(), 0);
    }

    #[test]
    fn backlog_after_a_stall_gives_the_same_result_as_live_processing() {
        // 400 Hz IMU and 5 Hz GNSS; the stalled host does not run at all for the first 2 s.
        let run = |stall_ticks: u64| {
            let (mut host, mut prods) = host(&[2048, 64]);
            let mut sol = PositionSolution::default();
            for tick in 0..300u64 {
                let now = T0 + tick * 10_000_000;
                for k in 0..4 {
                    prods[0].try_push(imu(now + k * 2_500_000));
                }
                if tick % 20 == 0 {
                    prods[1].try_push(fix(now));
                }
                if tick >= stall_ticks {
                    sol = host.tick(now + 7_500_000);
                    assert_eq!(sol.active_fault_reasons, 0, "tick {tick}");
                }
            }
            assert_eq!(host.total_dropped(), 0);
            sol
        };
        let (live, stalled) = (run(0), run(200));
        assert_eq!(stalled.lon_deg, live.lon_deg);
        assert_eq!(stalled.cov_enu_m2, live.cov_enu_m2);
    }

    #[test]
    fn one_tick_takes_a_bounded_part_of_a_backlog() {
        let (mut host, mut prods) = host(&[1024]);
        for k in 0..1_000 {
            prods[0].try_push(imu(T0 + k * 2_500_000));
        }
        host.tick(T0 + 2_500_000_000);
        let left = host.rx_streams[0].slots();
        assert_eq!(left, 1_000 - MAX_DRAIN_PER_STREAM_PER_TICK);
    }

    #[test]
    fn many_streams_do_not_overflow_the_reorder_queue() {
        let (mut host, mut prods) = host(&[64; 6]);
        for k in 0..64 {
            for (i, p) in prods.iter_mut().enumerate() {
                assert!(p.try_push(imu(T0 + k * 10_000_000 + i as u64)));
            }
        }
        host.tick(T0 + 640_000_000);
        assert_eq!(host.total_dropped(), 0);
    }

    #[test]
    fn a_stream_with_a_fast_clock_only_loses_its_own_events() {
        let (mut host, mut prods) = host(&[64, 64, 1024]);
        let mut now = T0;
        for tick in 0..1_000u64 {
            now = T0 + tick * 10_000_000;
            prods[0].try_push(imu(now));
            if tick % 100 == 0 {
                prods[1].try_push(fix(now));
            }
            // 500 Hz, 0.9 s ahead: more than the reorder queue can hold until it is due.
            for k in 0..5 {
                prods[2].try_push(SensorEvent::Mag(MagSample {
                    mono_ns: now + 900_000_000 + k * 2_000_000,
                    field_ut: [0.0; 3],
                }));
            }
            host.tick(now);
        }
        let sol = host.flush(now);
        assert_eq!(sol.integrity, IntegrityState::Nominal);
        let east_m = (sol.lon_deg - 55.27) * 100_800.0;
        assert!((east_m - 199.8).abs() < 1.0, "{east_m}");
        assert!(host.total_dropped() > 0);
    }

    #[test]
    fn refused_events_are_counted() {
        let (mut host, mut prods) = host(&[16]);
        let mut bad = fix(T0);
        if let SensorEvent::Gnss(g) = &mut bad {
            g.lat_deg = f64::NAN;
        }
        assert!(prods[0].try_push(bad));
        host.tick(T0);
        assert_eq!((host.total_rejected(), host.total_dropped()), (1, 0));
    }
}
