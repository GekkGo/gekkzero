//! Pure `#![no_std]` zero-alloc S2 cube-face `(i, j)` → Hilbert `CellId` encoder (L13–L15).
//! Eliminates `s2rst` (`std`/`alloc`) from the embedded/WASM runtime (RFC-0001 C7 fix).

pub const MIN_S2_LEVEL: u8 = 13; // ~1.2 km @ equator
pub const MAX_S2_LEVEL: u8 = 15; // ~300 m @ equator (adaptive dense-garage split)

const DEG_TO_RAD: f64 = core::f64::consts::PI / 180.0;
const POS_TO_IJ: [[u8; 4]; 4] = [[0, 1, 3, 2], [0, 2, 3, 1], [3, 2, 0, 1], [3, 1, 0, 2]];
const POS_TO_ORIENTATION: [u8; 4] = [1, 0, 0, 3];

/// Convert WGS84 `(lat_deg, lon_deg)` to an S2-Hilbert `CellId` at `level ∈ [0, 30]`.
pub fn lat_lon_to_s2_hilbert(lat_deg: f64, lon_deg: f64, level: u8) -> u64 {
    let lvl = level.min(30);
    let lat = lat_deg.clamp(-90.0, 90.0) * DEG_TO_RAD;
    let lon = lon_deg * DEG_TO_RAD;
    let cos_lat = libm::cos(lat);
    let x = cos_lat * libm::cos(lon);
    let y = cos_lat * libm::sin(lon);
    let z = libm::sin(lat);

    let (face, u, v) = xyz_to_face_uv(x, y, z);
    let s = uv_to_st(u);
    let t = uv_to_st(v);
    let i = st_to_ij(s);
    let j = st_to_ij(t);

    face_ij_to_cell_id(face, i, j, lvl)
}

#[inline]
fn xyz_to_face_uv(x: f64, y: f64, z: f64) -> (u8, f64, f64) {
    let ax = x.abs();
    let ay = y.abs();
    let az = z.abs();
    let mut face = if ax >= ay && ax >= az {
        0u8
    } else if ay >= az {
        1u8
    } else {
        2u8
    };
    if (face == 0 && x < 0.0) || (face == 1 && y < 0.0) || (face == 2 && z < 0.0) {
        face += 3;
    }
    let (u, v) = match face {
        0 => (y / x, z / x),
        1 => (-x / y, z / y),
        2 => (-x / z, -y / z),
        3 => (z / x, y / x),
        4 => (z / y, -x / y),
        _ => (-y / z, -x / z),
    };
    (face, u, v)
}

#[inline]
fn uv_to_st(u: f64) -> f64 {
    // S2 quadratic transform for near-uniform cell area.
    if u >= 0.0 {
        0.5 * libm::sqrt(1.0 + 3.0 * u)
    } else {
        1.0 - 0.5 * libm::sqrt(1.0 - 3.0 * u)
    }
}

#[inline]
fn st_to_ij(s: f64) -> u32 {
    const MAX_SIZE: f64 = (1u64 << 30) as f64;
    let v = (s * MAX_SIZE - 0.5).clamp(0.0, MAX_SIZE - 1.0);
    libm::floor(v + 0.5) as u32
}

fn face_ij_to_cell_id(face: u8, i: u32, j: u32, level: u8) -> u64 {
    let mut bits = (face as u64) << 61;
    let mut orientation = (face & 1) as usize;
    let mut shift = 61i32;
    for l in (0..level).rev() {
        let bit_pos = 29 - (level - 1 - l) as u32;
        let ib = ((i >> bit_pos) & 1) as u8;
        let jb = ((j >> bit_pos) & 1) as u8;
        let ij = (ib << 1) | jb;
        // Find position along Hilbert curve for `(orientation, ij)`
        let mut pos = 0u8;
        for (p, &val) in POS_TO_IJ[orientation].iter().enumerate() {
            if val == ij {
                pos = p as u8;
                break;
            }
        }
        shift -= 2;
        bits |= (pos as u64) << (shift as u32);
        orientation ^= POS_TO_ORIENTATION[pos as usize] as usize;
    }
    // Set sentinel bit right below the `level` pairs.
    let lsb = 1u64 << (2 * (30 - level as u32));
    bits | lsb
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dubai_hilbert_locality_and_adaptive_levels() {
        let c1 = lat_lon_to_s2_hilbert(25.2048, 55.2708, 13);
        let c2 = lat_lon_to_s2_hilbert(25.2051, 55.2710, 13); // ~40 m away
        let c_ad = lat_lon_to_s2_hilbert(24.4539, 54.3773, 13); // Abu Dhabi ~120 km away
        assert_eq!(c1, c2, "40 m apart should land in same L13 cell (~1.2 km)");
        assert_ne!(c1, c_ad, "Dubai and Abu Dhabi must differ");
        // Verify level sentinel bit encoding
        let c_l15 = lat_lon_to_s2_hilbert(25.1972, 55.2796, 15); // Dubai Mall
        assert_eq!(c_l15.trailing_zeros(), 2 * (30 - 15));
    }
}
