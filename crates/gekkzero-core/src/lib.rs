//! `gekkzero-core` — Zero-allocation, `#![no_std]` mathematical & estimator kernel for GekkZero.
//!
//! Canonical conventions (enforced across every crate and binding):
//! - World frame (`N`): **ENU** (East `x`, North `y`, Up `z`).
//! - Vehicle body frame (`V`): **FLU** (Forward `x`, Left `y`, Up `z`, ROS 2 REP-103 `base_link`).
//! - Quaternions: Hamilton convention laid out explicitly as `{ w, x, y, z }`.
//! - Attitude error perturbation: right-multiplicative (`true = hat ⊕ δx`),
//!   `R = R_hat * exp([δθ]_×)`.
//! - Time domain: strictly monotonic boot-continuous nanoseconds (`CLOCK_BOOTTIME` /
//!   `mach_continuous_time`). Never pass wall-clock UTC for `Δt`.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod eskf;
mod geoid;
pub mod integrity;
pub mod math;
pub mod rng;
pub mod types;

pub use eskf::{ERR_DIM, EskfConfig, FejEskf, NhcUpdateResult, ShadowPropagator};
pub use math::{Mat3, Quat, Vec3};
pub use rng::ChaCha8Rng;
pub use types::*;
