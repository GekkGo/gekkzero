//! Fixed-capacity monotonic timestamp jitter buffer (zero heap allocation).

use gekkzero_core::types::SensorEvent;

pub const REORDER_CAP: usize = 256;

/// Insertion-sorted bounded ring/array returning the oldest event older than `cutoff_ns`.
#[derive(Clone, Debug)]
pub struct ReorderQueue {
    buf: [Option<SensorEvent>; REORDER_CAP],
    len: usize,
    pub dropped_count: u64,
}

impl Default for ReorderQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl ReorderQueue {
    pub const fn new() -> Self {
        Self {
            buf: [None; REORDER_CAP],
            len: 0,
            dropped_count: 0,
        }
    }

    pub fn push(&mut self, ev: SensorEvent) {
        if self.len >= REORDER_CAP {
            // Drop oldest entry to avoid blocking OS sensor callbacks.
            for i in 1..REORDER_CAP {
                self.buf[i - 1] = self.buf[i];
            }
            self.buf[REORDER_CAP - 1] = None;
            self.len -= 1;
            self.dropped_count = self.dropped_count.saturating_add(1);
        }
        let ts = ev.mono_ns();
        let mut pos = self.len;
        while pos > 0 {
            if let Some(prev) = self.buf[pos - 1] {
                if prev.mono_ns() <= ts {
                    break;
                }
            }
            self.buf[pos] = self.buf[pos - 1];
            pos -= 1;
        }
        self.buf[pos] = Some(ev);
        self.len += 1;
    }

    /// Pop the earliest event with `mono_ns <= cutoff_ns`.
    pub fn pop_ready(&mut self, cutoff_ns: u64) -> Option<SensorEvent> {
        if self.len == 0 {
            return None;
        }
        let first = self.buf[0]?;
        if first.mono_ns() > cutoff_ns {
            return None;
        }
        for i in 1..self.len {
            self.buf[i - 1] = self.buf[i];
        }
        self.buf[self.len - 1] = None;
        self.len -= 1;
        Some(first)
    }

    /// Drop events stamped after `limit_ns` (a sensor running on a wrong clock).
    ///
    /// They would never become ready, and would pile up until drop-oldest evicts all valid data.
    pub fn discard_after(&mut self, limit_ns: u64) {
        while let Some(last) = self.len.checked_sub(1) {
            if self.buf[last].is_some_and(|ev| ev.mono_ns() <= limit_ns) {
                break;
            }
            self.buf[last] = None;
            self.len = last;
            self.dropped_count = self.dropped_count.saturating_add(1);
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}
