//! Wait-free SPSC ring-buffer host wrapper (`rtrb 0.4.x`) decoupling OS sensor
//! callbacks from the single-owner 100 Hz GekkZero real-time thread (RFC-0001 §3.1).
//!
//! Fixed Systems Audit #11 & #20:
//! - `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`.
//! - Bounded per-tick drain (`MAX_DRAIN_PER_STREAM_PER_TICK`) prevents noisy streams
//!   from starving other sensors or stalling the RT thread.
//! - `total_dropped()` includes `self.engine.reorder.dropped_count`.
//! - Validates capacities (`16..=65_536`).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use gekkzero_core::types::{PositionSolution, SensorEvent, ThermalState};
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

    /// Bounded drain across all SPSC streams (prevents single-stream starvation!).
    pub fn tick(&mut self, now_mono_ns: u64) -> PositionSolution {
        for rx in &mut self.rx_streams {
            let mut drained = 0usize;
            while drained < MAX_DRAIN_PER_STREAM_PER_TICK {
                match rx.pop() {
                    Ok(ev) => {
                        self.engine.push_event(ev);
                        drained += 1;
                    }
                    Err(_) => break,
                }
            }
        }
        self.engine.step(now_mono_ns)
    }

    pub fn flush(&mut self, now_mono_ns: u64) -> PositionSolution {
        self.engine.flush(now_mono_ns)
    }

    pub fn set_thermal_state(&mut self, state: ThermalState) {
        self.engine.set_thermal_state(state);
    }

    pub fn set_transit_ambiguity(&mut self, active: bool) {
        self.engine.set_transit_ambiguity(active);
    }

    pub fn total_dropped(&self) -> u64 {
        let ring_drops: u64 = self.drops.iter().map(|d| d.load(Ordering::Relaxed)).sum();
        ring_drops.saturating_add(self.engine.reorder.dropped_count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gekkzero_core::types::ImuSample;

    #[test]
    fn validates_capacity_and_counts_drops() {
        assert!(EngineHost::new(EngineConfig::default(), &[0]).is_err());
        assert!(EngineHost::new(EngineConfig::default(), &[100_000]).is_err());
        let (mut host, mut prods) = EngineHost::new(EngineConfig::default(), &[16]).unwrap();
        for i in 0..20u64 {
            prods[0].try_push(SensorEvent::Imu(ImuSample {
                mono_ns: 1_000_000_000 + i * 10_000_000,
                accel_mps2: [0.0, 0.0, 9.7897],
                gyro_rad_s: [0.0, 0.0, 0.0],
                die_temp_c: 30.0,
            }));
        }
        assert_eq!(host.total_dropped(), 4);
        let _ = host.tick(1_200_000_000);
    }
}
