//! Wait-free SPSC ring-buffer host wrapper (`rtrb 0.4.x`) decoupling OS sensor
//! callbacks from the single-owner 100 Hz GekkZero real-time thread (RFC-0001 §3.1).

use std::sync::atomic::{AtomicU64, Ordering};

use rtrb::{Consumer, Producer, RingBuffer};
use gekkzero_core::types::{PositionSolution, SensorEvent};
use gekkzero_fusion::{EngineConfig, GekkZeroEngine};

/// Wait-free producer handle passed to an OS sensor callback queue (1 per stream).
pub struct SensorProducer {
    tx: Producer<SensorEvent>,
    dropped: std::sync::Arc<AtomicU64>,
}

impl SensorProducer {
    /// Non-blocking push. Never blocks the OS callback thread; counts overflow drops.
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

/// Single-owner consumer host running `GekkZeroEngine` on a dedicated thread.
pub struct EngineHost {
    engine: GekkZeroEngine,
    rx_streams: Vec<Consumer<SensorEvent>>,
    drops: Vec<std::sync::Arc<AtomicU64>>,
}

impl EngineHost {
    pub fn new(cfg: EngineConfig, stream_capacities: &[usize]) -> (Self, Vec<SensorProducer>) {
        let mut rx_streams = Vec::with_capacity(stream_capacities.len());
        let mut drops = Vec::with_capacity(stream_capacities.len());
        let mut producers = Vec::with_capacity(stream_capacities.len());
        for &cap in stream_capacities {
            let (tx, rx) = RingBuffer::new(cap.max(16));
            let d = std::sync::Arc::new(AtomicU64::new(0));
            rx_streams.push(rx);
            drops.push(d.clone());
            producers.push(SensorProducer { tx, dropped: d });
        }
        (
            Self {
                engine: GekkZeroEngine::new(cfg),
                rx_streams,
                drops,
            },
            producers,
        )
    }

    /// Drain all SPSC streams into the zero-alloc reorder buffer and step the engine.
    pub fn tick(&mut self, now_mono_ns: u64) -> PositionSolution {
        for rx in &mut self.rx_streams {
            while let Ok(ev) = rx.pop() {
                self.engine.push_event(ev);
            }
        }
        self.engine.step(now_mono_ns)
    }

    pub fn total_dropped(&self) -> u64 {
        self.drops.iter().map(|d| d.load(Ordering::Relaxed)).sum()
    }
}
