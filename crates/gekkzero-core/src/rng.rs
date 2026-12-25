//! Deterministic `#![no_std]` ChaCha8 CSPRNG (zero OS entropy calls).

/// Compact ChaCha8 PRNG for bit-reproducible resampling and fault injection.
#[derive(Clone, Debug)]
pub struct ChaCha8Rng {
    state: [u32; 16],
    buf: [u32; 16],
    idx: usize,
}

impl ChaCha8Rng {
    pub fn from_seed_u64(seed: u64) -> Self {
        let s0 = seed as u32;
        let s1 = (seed >> 32) as u32;
        let state = [
            0x6170_7865,
            0x3320_646e,
            0x7962_2d32,
            0x6b20_6574,
            s0,
            s1,
            0x9e37_79b9,
            0x85eb_ca6b,
            0xc2b2_ae35,
            0x27d4_eb2f,
            0x1656_67b1,
            0xd3a2_646c,
            0,
            0,
            0,
            0,
        ];
        Self {
            state,
            buf: [0; 16],
            idx: 16,
        }
    }

    #[inline]
    fn quarter_round(x: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
        x[a] = x[a].wrapping_add(x[b]);
        x[d] = (x[d] ^ x[a]).rotate_left(16);
        x[c] = x[c].wrapping_add(x[d]);
        x[b] = (x[b] ^ x[c]).rotate_left(12);
        x[a] = x[a].wrapping_add(x[b]);
        x[d] = (x[d] ^ x[a]).rotate_left(8);
        x[c] = x[c].wrapping_add(x[d]);
        x[b] = (x[b] ^ x[c]).rotate_left(7);
    }

    fn refill(&mut self) {
        let mut x = self.state;
        for _ in 0..4 {
            Self::quarter_round(&mut x, 0, 4, 8, 12);
            Self::quarter_round(&mut x, 1, 5, 9, 13);
            Self::quarter_round(&mut x, 2, 6, 10, 14);
            Self::quarter_round(&mut x, 3, 7, 11, 15);
            Self::quarter_round(&mut x, 0, 5, 10, 15);
            Self::quarter_round(&mut x, 1, 6, 11, 12);
            Self::quarter_round(&mut x, 2, 7, 8, 13);
            Self::quarter_round(&mut x, 3, 4, 9, 14);
        }
        for i in 0..16 {
            self.buf[i] = x[i].wrapping_add(self.state[i]);
        }
        self.state[12] = self.state[12].wrapping_add(1);
        if self.state[12] == 0 {
            self.state[13] = self.state[13].wrapping_add(1);
        }
        self.idx = 0;
    }

    pub fn next_u32(&mut self) -> u32 {
        if self.idx >= 16 {
            self.refill();
        }
        let v = self.buf[self.idx];
        self.idx += 1;
        v
    }

    /// Uniform float in `(0, 1]`.
    pub fn next_f64(&mut self) -> f64 {
        ((self.next_u32() as f64) + 1.0) / ((u32::MAX as f64) + 2.0)
    }

    /// Standard normal `N(0, 1)` via Box–Muller using deterministic `libm`.
    pub fn next_normal(&mut self) -> f64 {
        let u1 = self.next_f64();
        let u2 = self.next_f64();
        libm::sqrt(-2.0 * libm::log(u1)) * libm::cos(2.0 * core::f64::consts::PI * u2)
    }
}
