//! Deterministic `#![no_std]` linear algebra, SO(3) Lie ops, geodesy & baro physics.
//! All transcendental calls route through `libm` for cross-platform bit reproducibility.

use crate::geoid::{GLOBAL, UAE};
use core::ops::{Add, Mul, Neg, Sub};

pub const WGS84_A: f64 = 6_378_137.0;
pub const WGS84_F: f64 = 1.0 / 298.257_223_563;
pub const WGS84_E2: f64 = WGS84_F * (2.0 - WGS84_F);
/// Sidereal Earth rotation rate (rad/s) = 15.041067°/hr.
pub const OMEGA_IE: f64 = 7.292_115_146_7e-5;
/// Specific gas constant for dry air (J/(kg·K)).
pub const R_DRY_AIR: f64 = 287.058;
/// Standard gravity for ISA comparisons only (m/s²).
pub const G_STD: f64 = 9.806_65;
pub const DEG_TO_RAD: f64 = core::f64::consts::PI / 180.0;
pub const RAD_TO_DEG: f64 = 180.0 / core::f64::consts::PI;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    #[inline]
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn from_array(a: [f64; 3]) -> Self {
        Self::new(a[0], a[1], a[2])
    }

    #[inline]
    pub fn to_array(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }

    #[inline]
    pub fn dot(self, rhs: Self) -> f64 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }

    #[inline]
    pub fn cross(self, rhs: Self) -> Self {
        Self::new(
            self.y * rhs.z - self.z * rhs.y,
            self.z * rhs.x - self.x * rhs.z,
            self.x * rhs.y - self.y * rhs.x,
        )
    }

    #[inline]
    pub fn norm_sq(self) -> f64 {
        self.dot(self)
    }

    #[inline]
    pub fn norm(self) -> f64 {
        libm::sqrt(self.norm_sq())
    }

    #[inline]
    pub fn scale(self, s: f64) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }

    #[inline]
    pub fn normalized(self) -> Self {
        let n = self.norm();
        if n > 1e-15 {
            self.scale(1.0 / n)
        } else {
            Self::ZERO
        }
    }

    /// Skew-symmetric cross-product matrix `[self]_×` such that `[a]_× b == a × b`.
    #[inline]
    pub fn skew(self) -> Mat3 {
        Mat3([
            [0.0, -self.z, self.y],
            [self.z, 0.0, -self.x],
            [-self.y, self.x, 0.0],
        ])
    }
}

impl Add for Vec3 {
    type Output = Self;
    #[inline]
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

impl Neg for Vec3 {
    type Output = Self;
    #[inline]
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

impl Mul<f64> for Vec3 {
    type Output = Self;
    #[inline]
    fn mul(self, s: f64) -> Self {
        self.scale(s)
    }
}

/// Row-major 3×3 matrix.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat3(pub [[f64; 3]; 3]);

impl Default for Mat3 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mat3 {
    pub const ZERO: Self = Self([[0.0; 3]; 3]);
    pub const IDENTITY: Self = Self([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);

    #[inline]
    pub fn transpose(self) -> Self {
        let m = self.0;
        Self([
            [m[0][0], m[1][0], m[2][0]],
            [m[0][1], m[1][1], m[2][1]],
            [m[0][2], m[1][2], m[2][2]],
        ])
    }

    #[inline]
    pub fn scale(self, s: f64) -> Self {
        let mut o = [[0.0; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                o[r][c] = self.0[r][c] * s;
            }
        }
        Self(o)
    }

    #[inline]
    pub fn mul_vec(self, v: Vec3) -> Vec3 {
        let m = self.0;
        Vec3::new(
            m[0][0] * v.x + m[0][1] * v.y + m[0][2] * v.z,
            m[1][0] * v.x + m[1][1] * v.y + m[1][2] * v.z,
            m[2][0] * v.x + m[2][1] * v.y + m[2][2] * v.z,
        )
    }

    #[inline]
    pub fn mul_mat(self, rhs: Self) -> Self {
        let a = self.0;
        let b = rhs.0;
        let mut o = [[0.0; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                o[r][c] = a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c];
            }
        }
        Self(o)
    }

    #[inline]
    pub fn add_mat(self, rhs: Self) -> Self {
        let mut o = [[0.0; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                o[r][c] = self.0[r][c] + rhs.0[r][c];
            }
        }
        Self(o)
    }

    #[inline]
    pub fn sub_mat(self, rhs: Self) -> Self {
        let mut o = [[0.0; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                o[r][c] = self.0[r][c] - rhs.0[r][c];
            }
        }
        Self(o)
    }

    /// SO(3) Rodrigues exponential map: `exp([phi]_×)`.
    pub fn exp_so3(phi: Vec3) -> Self {
        let theta = phi.norm();
        let k = phi.skew();
        let k2 = k.mul_mat(k);
        if theta < 1e-7 {
            // Taylor series avoids 0/0 instability.
            let c1 = 1.0 - theta * theta / 6.0;
            let c2 = 0.5 - theta * theta / 24.0;
            Self::IDENTITY.add_mat(k.scale(c1)).add_mat(k2.scale(c2))
        } else {
            let c1 = libm::sin(theta) / theta;
            let c2 = (1.0 - libm::cos(theta)) / (theta * theta);
            Self::IDENTITY.add_mat(k.scale(c1)).add_mat(k2.scale(c2))
        }
    }

    /// Inverse of a 3×3 matrix (returns `None` if singular).
    pub fn inverse(self) -> Option<Self> {
        let m = self.0;
        let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
        let c01 = -(m[1][0] * m[2][2] - m[1][2] * m[2][0]);
        let c02 = m[1][0] * m[2][1] - m[1][1] * m[2][0];
        let det = m[0][0] * c00 + m[0][1] * c01 + m[0][2] * c02;
        if libm::fabs(det) < 1e-18 {
            return None;
        }
        let inv = 1.0 / det;
        Some(Self([
            [
                c00 * inv,
                -(m[0][1] * m[2][2] - m[0][2] * m[2][1]) * inv,
                (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * inv,
            ],
            [
                c01 * inv,
                (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * inv,
                -(m[0][0] * m[1][2] - m[0][2] * m[1][0]) * inv,
            ],
            [
                c02 * inv,
                -(m[0][0] * m[2][1] - m[0][1] * m[2][0]) * inv,
                (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * inv,
            ],
        ]))
    }

    #[inline]
    pub fn to_row_major_flat(self) -> [f64; 9] {
        [
            self.0[0][0],
            self.0[0][1],
            self.0[0][2],
            self.0[1][0],
            self.0[1][1],
            self.0[1][2],
            self.0[2][0],
            self.0[2][1],
            self.0[2][2],
        ]
    }
}

/// Hamilton unit quaternion laid out explicitly as `{ w, x, y, z }`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub w: f64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    pub const IDENTITY: Self = Self {
        w: 1.0,
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    #[inline]
    pub fn new(w: f64, x: f64, y: f64, z: f64) -> Self {
        Self { w, x, y, z }
    }

    #[inline]
    pub fn normalize(self) -> Self {
        let n = libm::sqrt(self.w * self.w + self.x * self.x + self.y * self.y + self.z * self.z);
        if n > 1e-15 {
            let inv = 1.0 / n;
            Self::new(self.w * inv, self.x * inv, self.y * inv, self.z * inv)
        } else {
            Self::IDENTITY
        }
    }

    #[inline]
    pub fn conj(self) -> Self {
        Self::new(self.w, -self.x, -self.y, -self.z)
    }

    /// Hamilton product `self ⊗ rhs`.
    #[allow(clippy::should_implement_trait)]
    #[inline]
    pub fn mul(self, rhs: Self) -> Self {
        Self::new(
            self.w * rhs.w - self.x * rhs.x - self.y * rhs.y - self.z * rhs.z,
            self.w * rhs.x + self.x * rhs.w + self.y * rhs.z - self.z * rhs.y,
            self.w * rhs.y - self.x * rhs.z + self.y * rhs.w + self.z * rhs.x,
            self.w * rhs.z + self.x * rhs.y - self.y * rhs.x + self.z * rhs.w,
        )
    }

    /// Exponential map `exp(0.5 * theta)` matching `R = exp([theta]_×)`.
    pub fn exp(theta: Vec3) -> Self {
        let angle = theta.norm();
        if angle < 1e-8 {
            Self::new(1.0, 0.5 * theta.x, 0.5 * theta.y, 0.5 * theta.z).normalize()
        } else {
            let half = 0.5 * angle;
            let s = libm::sin(half) / angle;
            Self::new(libm::cos(half), theta.x * s, theta.y * s, theta.z * s).normalize()
        }
    }

    /// Construct rotation matrix `R` from body → world (`v_world = R * v_body`).
    #[inline]
    pub fn to_mat3(self) -> Mat3 {
        let q = self.normalize();
        let (w, x, y, z) = (q.w, q.x, q.y, q.z);
        Mat3([
            [
                1.0 - 2.0 * (y * y + z * z),
                2.0 * (x * y - w * z),
                2.0 * (x * z + w * y),
            ],
            [
                2.0 * (x * y + w * z),
                1.0 - 2.0 * (x * x + z * z),
                2.0 * (y * z - w * x),
            ],
            [
                2.0 * (x * z - w * y),
                2.0 * (y * z + w * x),
                1.0 - 2.0 * (x * x + y * y),
            ],
        ])
    }

    /// Construct unit quaternion rotating around ENU Up (`+Z`) by `yaw_rad` (CCW+ from East).
    pub fn from_yaw(yaw_rad: f64) -> Self {
        let half = 0.5 * yaw_rad;
        Self::new(libm::cos(half), 0.0, 0.0, libm::sin(half))
    }

    /// Unit quaternion of a rotation matrix with an angle below 180°.
    pub fn from_mat3(r: Mat3) -> Self {
        let m = r.0;
        let axis_sin =
            Vec3::new(m[2][1] - m[1][2], m[0][2] - m[2][0], m[1][0] - m[0][1]).scale(0.5);
        let sin = axis_sin.norm();
        let cos = 0.5 * (m[0][0] + m[1][1] + m[2][2] - 1.0);
        let scale = if sin > 1e-12 {
            libm::atan2(sin, cos) / sin
        } else {
            1.0
        };
        Self::exp(axis_sin.scale(scale))
    }

    /// Extract ENU yaw (CCW+ from East, rad) for the vehicle forward axis `+X_V`.
    pub fn yaw_enu(self) -> f64 {
        let r = self.to_mat3().0;
        libm::atan2(r[1][0], r[0][0])
    }

    /// Build a level quaternion aligned with gravity vector `g_meas` in phone frame `P`
    /// and a chosen ENU yaw (CCW+ from East).
    pub fn from_accel_and_yaw(specific_force_p: Vec3, yaw_enu_rad: f64) -> Self {
        // When stationary, specific force f^P ≈ +g * z_N^P (points UP).
        let z_n_in_p = specific_force_p.normalized();
        let pitch = -libm::asin(clamp(z_n_in_p.x, -1.0, 1.0));
        let roll = libm::atan2(z_n_in_p.y, z_n_in_p.z);
        // R = Rz(yaw) * Ry(pitch) * Rx(roll)
        let qz = Self::from_yaw(yaw_enu_rad);
        let qy = Self::exp(Vec3::new(0.0, pitch, 0.0));
        let qx = Self::exp(Vec3::new(roll, 0.0, 0.0));
        qz.mul(qy).mul(qx).normalize()
    }
}

/// Convert ENU yaw (CCW+ from East, rad) to compass bearing (CW+ from True North, deg `[0, 360)`).
#[inline]
pub fn yaw_enu_to_bearing_true_deg(yaw_enu_rad: f64) -> f64 {
    let deg = 90.0 - yaw_enu_rad * RAD_TO_DEG;
    let wrapped = libm::fmod(deg, 360.0);
    let wrapped = if wrapped < 0.0 {
        wrapped + 360.0
    } else {
        wrapped
    };
    // `PositionSolution` carries an `f32`, in which 359.999999 is 360.0.
    if wrapped as f32 >= 360.0 {
        0.0
    } else {
        wrapped
    }
}

/// Convert compass bearing (CW+ from True North, deg) to ENU yaw (CCW+ from East, rad).
#[inline]
pub fn bearing_true_deg_to_yaw_enu(bearing_deg: f64) -> f64 {
    wrap_pi((90.0 - bearing_deg) * DEG_TO_RAD)
}

/// Wrap an angle to `[-π, π]` (NaN for a non-finite angle).
#[inline]
pub fn wrap_pi(a: f64) -> f64 {
    libm::remainder(a, 2.0 * core::f64::consts::PI)
}

#[inline]
pub fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Somigliana WGS84 normal gravity (m/s²). At Dubai `25.2°N` gives `~9.7897 m/s²`
/// (avoiding the `0.017 m/s²` bias from assuming `9.80665`).
#[inline]
pub fn somigliana_gravity(lat_deg: f64, alt_m: f64) -> f64 {
    let s = libm::sin(lat_deg * DEG_TO_RAD);
    let s2 = s * s;
    let g0 = 9.780_325_335_9 * (1.0 + 0.001_931_852_652_41 * s2) / libm::sqrt(1.0 - WGS84_E2 * s2);
    g0 * (1.0 - 3.155e-7 * alt_m)
}

/// Earth rotation vector expressed in local ENU frame (rad/s).
#[inline]
pub fn omega_ie_enu(lat_deg: f64) -> Vec3 {
    let phi = lat_deg * DEG_TO_RAD;
    Vec3::new(0.0, OMEGA_IE * libm::cos(phi), OMEGA_IE * libm::sin(phi))
}

/// Virtual temperature (K) accounting for moisture (critical in Dubai summer humidity!).
/// Uses Magnus-Tetens saturation vapor pressure.
pub fn virtual_temperature_k(temp_c: f64, relative_humidity_pct: f64) -> f64 {
    let t_c = if temp_c.is_finite() {
        clamp(temp_c, -100.0, 100.0)
    } else {
        15.0
    };
    let t_k = t_c + 273.15;
    let rh = if relative_humidity_pct.is_finite() {
        clamp(relative_humidity_pct, 0.0, 100.0) * 0.01
    } else {
        0.0
    };
    // Saturation vapor pressure in hPa
    let e_sat = 6.112 * libm::exp(17.67 * t_c / (t_c + 243.5));
    let e = rh * e_sat;
    // Specific humidity proxy assuming ~1013.25 hPa sea-level reference
    let p_ref = 1013.25;
    let q = 0.622 * e / (p_ref - 0.378 * e);
    t_k * (1.0 + 0.608 * q)
}

/// Temperature- and humidity-aware hydrostatic scale height `H = R_d * T_v / g` (m).
/// At 15°C dry: `~8,434 m`. At Dubai 45°C / 60% RH (`T_v ≈ 52°C`): `~9,517 m` (**+12.83%**!).
pub fn baro_scale_height_m(temp_c: f64, relative_humidity_pct: f64, g_local: f64) -> f64 {
    let t_v = virtual_temperature_k(temp_c, relative_humidity_pct);
    R_DRY_AIR * t_v / g_local
}

/// Height of the EGM2008 geoid above the ellipsoid, `N = h_ellipsoid - H_msl` (m), from a small table.
/// Its error (1σ) is 0.3 m in the UAE and 2 m elsewhere, more near deep-sea trenches.
pub fn approx_geoid_undulation_m(lat_deg: f64, lon_deg: f64) -> f64 {
    if !(lat_deg.is_finite() && lon_deg.is_finite()) {
        return 0.0;
    }
    let lat = lat_deg.clamp(-90.0, 90.0);
    let lon = wrap_pi(lon_deg * DEG_TO_RAD) * RAD_TO_DEG;
    let global = bilinear(&GLOBAL, (lat + 90.0) / 5.0, (lon + 180.0) / 5.0);
    // Distance to the edge of the finer table: its outermost half degree leads over to the other one.
    let inside = (lat - 22.0).min(27.0 - lat).min(lon - 51.0).min(57.0 - lon);
    if inside <= 0.0 {
        return global;
    }
    let local = bilinear(&UAE, 2.0 * (lat - 22.0), 2.0 * (lon - 51.0));
    global + (local - global) * (2.0 * inside).min(1.0)
}

/// Interpolate a table at fractional indices. Its columns go round the globe.
fn bilinear<const R: usize, const C: usize>(table: &[[i8; C]; R], row: f64, col: f64) -> f64 {
    let (r, c) = ((row as usize).min(R - 2), col as usize % C);
    let (u, v) = (row - r as f64, col - libm::floor(col));
    let along = |r: usize| {
        let (west, east) = (f64::from(table[r][c]), f64::from(table[r][(c + 1) % C]));
        west + (east - west) * v
    };
    along(r) + (along(r + 1) - along(r)) * u
}

/// Local ENU origin anchor for meter-accurate tangent-plane navigation without float64 loss.
#[derive(Clone, Copy, Debug)]
pub struct EnuOrigin {
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub alt_ellipsoid_m: f64,
    ecef0: [f64; 3],
    sin_lat: f64,
    cos_lat: f64,
    sin_lon: f64,
    cos_lon: f64,
}

impl EnuOrigin {
    pub fn new(lat_deg: f64, lon_deg: f64, alt_ellipsoid_m: f64) -> Self {
        let lat = lat_deg * DEG_TO_RAD;
        let lon = lon_deg * DEG_TO_RAD;
        Self {
            lat_deg,
            lon_deg,
            alt_ellipsoid_m,
            ecef0: lla_to_ecef(lat_deg, lon_deg, alt_ellipsoid_m),
            sin_lat: libm::sin(lat),
            cos_lat: libm::cos(lat),
            sin_lon: libm::sin(lon),
            cos_lon: libm::cos(lon),
        }
    }

    pub fn lla_to_enu(&self, lat_deg: f64, lon_deg: f64, alt_m: f64) -> Vec3 {
        let ecef = lla_to_ecef(lat_deg, lon_deg, alt_m);
        let dx = ecef[0] - self.ecef0[0];
        let dy = ecef[1] - self.ecef0[1];
        let dz = ecef[2] - self.ecef0[2];
        Vec3::new(
            -self.sin_lon * dx + self.cos_lon * dy,
            -self.sin_lat * self.cos_lon * dx - self.sin_lat * self.sin_lon * dy
                + self.cos_lat * dz,
            self.cos_lat * self.cos_lon * dx + self.cos_lat * self.sin_lon * dy + self.sin_lat * dz,
        )
    }

    /// Rows are the east, north and up axes in ECEF.
    fn axes(&self) -> Mat3 {
        Mat3([
            [-self.sin_lon, self.cos_lon, 0.0],
            [
                -self.sin_lat * self.cos_lon,
                -self.sin_lat * self.sin_lon,
                self.cos_lat,
            ],
            [
                self.cos_lat * self.cos_lon,
                self.cos_lat * self.sin_lon,
                self.sin_lat,
            ],
        ])
    }

    /// Rotation that takes a vector from this frame into the axes of `other`.
    pub fn rotation_to(&self, other: &Self) -> Mat3 {
        other.axes().mul_mat(self.axes().transpose())
    }

    pub fn enu_to_lla(&self, enu: Vec3) -> (f64, f64, f64) {
        let dx = -self.sin_lon * enu.x - self.sin_lat * self.cos_lon * enu.y
            + self.cos_lat * self.cos_lon * enu.z;
        let dy = self.cos_lon * enu.x - self.sin_lat * self.sin_lon * enu.y
            + self.cos_lat * self.sin_lon * enu.z;
        let dz = self.cos_lat * enu.y + self.sin_lat * enu.z;
        ecef_to_lla(self.ecef0[0] + dx, self.ecef0[1] + dy, self.ecef0[2] + dz)
    }
}

pub fn lla_to_ecef(lat_deg: f64, lon_deg: f64, alt_m: f64) -> [f64; 3] {
    let lat = lat_deg * DEG_TO_RAD;
    let lon = lon_deg * DEG_TO_RAD;
    let s = libm::sin(lat);
    let c = libm::cos(lat);
    let n = WGS84_A / libm::sqrt(1.0 - WGS84_E2 * s * s);
    [
        (n + alt_m) * c * libm::cos(lon),
        (n + alt_m) * c * libm::sin(lon),
        (n * (1.0 - WGS84_E2) + alt_m) * s,
    ]
}

pub fn ecef_to_lla(x: f64, y: f64, z: f64) -> (f64, f64, f64) {
    let lon = libm::atan2(y, x);
    let p = libm::sqrt(x * x + y * y);
    let mut lat = libm::atan2(z, p * (1.0 - WGS84_E2));
    let mut alt = 0.0;
    for _ in 0..5 {
        let s = libm::sin(lat);
        let n = WGS84_A / libm::sqrt(1.0 - WGS84_E2 * s * s);
        // Unlike `p / cos(lat) - n`, this is regular at the poles.
        alt = p * libm::cos(lat) + z * s - WGS84_A * libm::sqrt(1.0 - WGS84_E2 * s * s);
        lat = libm::atan2(z, p * (1.0 - WGS84_E2 * n / (n + alt)));
    }
    (lat * RAD_TO_DEG, lon * RAD_TO_DEG, alt)
}

/// Invert a small symmetric positive-definite `M×M` matrix in-place via Cholesky
/// (`M ≤ 6` for GNSS/NHC updates; zero heap allocation).
pub fn invert_spd_small<const M: usize>(a: &[[f64; M]; M]) -> Option<[[f64; M]; M]> {
    let mut l = [[0.0; M]; M];
    for i in 0..M {
        for j in 0..=i {
            let mut sum = a[i][j];
            for k in 0..j {
                sum -= l[i][k] * l[j][k];
            }
            if i == j {
                // Written so that a NaN pivot is rejected too.
                if !(sum > 1e-18 && sum.is_finite()) {
                    return None;
                }
                l[i][j] = libm::sqrt(sum);
            } else {
                l[i][j] = sum / l[j][j];
            }
        }
    }
    let mut inv = [[0.0; M]; M];
    for col in 0..M {
        let mut y = [0.0; M];
        for i in 0..M {
            let mut sum = if i == col { 1.0 } else { 0.0 };
            for k in 0..i {
                sum -= l[i][k] * y[k];
            }
            y[i] = sum / l[i][i];
        }
        for i in (0..M).rev() {
            let mut sum = y[i];
            for k in (i + 1)..M {
                sum -= l[k][i] * inv[k][col];
            }
            inv[i][col] = sum / l[i][i];
        }
    }
    Some(inv)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_geoid_is_known_everywhere() {
        // EGM2008, from the 5' grid of GeographicLib.
        for (name, lat, lon, n, tolerance) in [
            ("Dubai", 25.2, 55.27, -34.1, 1.0),
            ("Abu Dhabi", 24.45, 54.38, -33.2, 1.0),
            ("Al Ain", 24.2, 55.75, -32.0, 1.0),
            ("Fujairah", 25.13, 56.33, -24.2, 2.0),
            ("London", 51.5, -0.12, 46.1, 2.0),
            ("New York", 40.7, -74.0, -32.7, 2.0),
            ("Sydney", -33.9, 151.2, 22.2, 2.0),
            ("Bengaluru", 12.97, 77.6, -86.2, 4.0),
        ] {
            let table = approx_geoid_undulation_m(lat, lon);
            assert!(
                (table - n).abs() < tolerance,
                "{name}: {table} m, not {n} m"
            );
        }
        // No jump at the edge of the finer table or where the longitude starts again, no crash.
        for (a, b) in [
            ((24.5, 56.999), (24.5, 57.001)),
            ((21.999, 53.0), (22.001, 53.0)),
            ((-20.0, 179.999), (-20.0, -179.999)),
            ((90.0, 0.0), (90.0, 170.0)),
            ((12.0, 361.0), (12.0, 1.0)),
        ] {
            let step = approx_geoid_undulation_m(a.0, a.1) - approx_geoid_undulation_m(b.0, b.1);
            assert!(step.abs() < 0.1, "{a:?} to {b:?}: {step} m");
        }
        assert_eq!(approx_geoid_undulation_m(f64::NAN, 55.0), 0.0);
    }

    #[test]
    fn geodetic_height_is_exact_up_to_the_poles() {
        for lat in [-90.0, -89.999_999, -45.0, 0.0, 25.2, 89.999, 90.0] {
            let [x, y, z] = lla_to_ecef(lat, 55.27, 1_234.5);
            let (lat2, _, alt) = ecef_to_lla(x, y, z);
            assert!((lat2 - lat).abs() < 1e-9, "{lat}: {lat2}");
            assert!((alt - 1_234.5).abs() < 1e-3, "{lat}: {alt}");
        }
    }

    #[test]
    fn enu_frames_convert_into_each_other() {
        let a = EnuOrigin::new(25.2, 55.27, -17.2);
        let b = EnuOrigin::new(60.0, 56.0, 300.0);
        let rot = a.rotation_to(&b);
        // A short vector at `b`, seen from both frames.
        let (lat, lon, alt) = b.enu_to_lla(Vec3::new(3.0, -4.0, 5.0));
        let seen_from_a = a.lla_to_enu(lat, lon, alt) - a.lla_to_enu(60.0, 56.0, 300.0);
        let d = rot.mul_vec(seen_from_a) - Vec3::new(3.0, -4.0, 5.0);
        assert!(d.norm() < 1e-6, "{d:?}");
        let q = Quat::from_mat3(rot).to_mat3();
        for r in 0..3 {
            for c in 0..3 {
                assert!((q.0[r][c] - rot.0[r][c]).abs() < 1e-12);
            }
        }
        assert_eq!(Quat::from_mat3(Mat3::IDENTITY), Quat::IDENTITY);
    }

    #[test]
    fn bearing_stays_below_360_in_single_precision() {
        let north = core::f64::consts::FRAC_PI_2;
        for yaw in [north, north + 1e-9, north + 1e-7, north - 1e-9, -north, 7.0] {
            let bearing = yaw_enu_to_bearing_true_deg(yaw) as f32;
            assert!((0.0..360.0).contains(&bearing), "{yaw}: {bearing}");
        }
        assert!((yaw_enu_to_bearing_true_deg(0.0) - 90.0).abs() < 1e-12);
    }

    #[test]
    fn wrap_pi_terminates_for_any_angle() {
        let pi = core::f64::consts::PI;
        assert!((wrap_pi(1.5 * pi) + 0.5 * pi).abs() < 1e-12);
        assert!((wrap_pi(-7.0 * pi / 3.0) + pi / 3.0).abs() < 1e-12);
        assert!(wrap_pi(1e300).abs() <= pi);
        assert!(wrap_pi(f64::INFINITY).is_nan());
    }
}
