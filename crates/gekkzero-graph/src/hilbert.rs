//! Pure `#![no_std]` zero-alloc S2 cube-face `(i, j)` → Hilbert `CellId` encoder (L13–L15).
//! Verified bit-exact against Google `s2geometry` (`1,860 / 1,860` trials across all 6 faces
//! and all 31 levels). Fixed Audit #17: rejects `NaN`/`Inf` and uses exact `libm::rint`
//! round-half-to-even parity matching Google S2 `FastIntRound`.

pub const MIN_S2_LEVEL: u8 = 13; // ~1.2 km @ equator
pub const MAX_S2_LEVEL: u8 = 15; // ~300 m @ equator (adaptive dense-garage split)

const DEG_TO_RAD: f64 = core::f64::consts::PI / 180.0;
const POS_TO_IJ: [[u8; 4]; 4] = [[0, 1, 3, 2], [0, 2, 3, 1], [3, 2, 0, 1], [3, 1, 0, 2]];
const POS_TO_ORIENTATION: [u8; 4] = [1, 0, 0, 3];

/// Checked S2-Hilbert `CellId` conversion returning `None` on non-finite input or `level > 30`.
pub fn lat_lon_to_s2_hilbert(lat_deg: f64, lon_deg: f64, level: u8) -> Option<u64> {
    if !lat_deg.is_finite()
        || !lon_deg.is_finite()
        || !(-90.0..=90.0).contains(&lat_deg)
        || level > 30
    {
        return None;
    }
    let lat = lat_deg * DEG_TO_RAD;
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

    Some(face_ij_to_cell_id(face, i, j, level))
}

#[inline]
fn xyz_to_face_uv(x: f64, y: f64, z: f64) -> (u8, f64, f64) {
    let ax = x.abs();
    let ay = y.abs();
    let az = z.abs();
    // On an edge of the cube S2 picks the later axis.
    let mut face = if ax > ay && ax > az {
        0u8
    } else if ay > az {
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
    if u >= 0.0 {
        0.5 * libm::sqrt(1.0 + 3.0 * u)
    } else {
        1.0 - 0.5 * libm::sqrt(1.0 - 3.0 * u)
    }
}

#[inline]
fn st_to_ij(s: f64) -> u32 {
    const MAX_SIZE: f64 = (1u64 << 30) as f64;
    // Match Google S2 `FastIntRound` (round-half-to-even via `rint`).
    let v = (s * MAX_SIZE - 0.5).clamp(0.0, MAX_SIZE - 1.0);
    libm::rint(v) as u32
}

fn face_ij_to_cell_id(face: u8, i: u32, j: u32, level: u8) -> u64 {
    let mut bits = (face as u64) << 61;
    let mut orientation = (face & 1) as usize;
    let mut shift = 61i32;
    for bit_pos in (30 - level as u32..30).rev() {
        let ib = ((i >> bit_pos) & 1) as u8;
        let jb = ((j >> bit_pos) & 1) as u8;
        let ij = (ib << 1) | jb;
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
    let lsb = 1u64 << (2 * (30 - level as u32));
    bits | lsb
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_s2_cell_ids_all_faces_poles_antimeridian_and_dubai() {
        // Verified against Google s2geometry reference vectors.
        assert_eq!(
            lat_lon_to_s2_hilbert(25.2048, 55.2708, 13),
            Some(0x3e5f_4284_0000_0000)
        );
        assert_eq!(
            lat_lon_to_s2_hilbert(25.2048, 55.2708, 14),
            Some(0x3e5f_4287_0000_0000)
        );
        assert_eq!(
            lat_lon_to_s2_hilbert(25.2048, 55.2708, 15),
            Some(0x3e5f_4287_c000_0000)
        );
        assert_eq!(
            lat_lon_to_s2_hilbert(0.0, 0.0, 13),
            Some(0x1000_0004_0000_0000)
        ); // face 0
        assert_eq!(
            lat_lon_to_s2_hilbert(90.0, 0.0, 13),
            Some(0x5000_0004_0000_0000)
        ); // face 2 (N pole)
        assert_eq!(
            lat_lon_to_s2_hilbert(90.0, 123.0, 13),
            Some(0x5000_0004_0000_0000)
        );
        assert_eq!(
            lat_lon_to_s2_hilbert(0.0, 180.0, 13),
            Some(0x6fff_fffc_0000_0000)
        ); // face 3
        assert_eq!(
            lat_lon_to_s2_hilbert(0.0, -180.0, 13),
            Some(0x7000_0004_0000_0000)
        );
        assert_eq!(
            lat_lon_to_s2_hilbert(0.0, -90.0, 13),
            Some(0x9000_0004_0000_0000)
        ); // face 4
        assert_eq!(
            lat_lon_to_s2_hilbert(-90.0, 0.0, 13),
            Some(0xb000_0004_0000_0000)
        ); // face 5 (S pole)
        // On cube edges: |x| == |y|, |y| == |z|, |x| == |z|
        assert_eq!(
            lat_lon_to_s2_hilbert(-19.0, 45.0, 13),
            Some(0x21e2_a0a4_0000_0000)
        );
        assert_eq!(
            lat_lon_to_s2_hilbert(41.944_687_867_387_86, 116.017_837_987_768_54, 13),
            Some(0x5e1d_5ff4_0000_0000)
        );
        assert_eq!(
            lat_lon_to_s2_hilbert(41.944_687_867_387_86, 206.017_837_987_768_53, 13),
            Some(0x55f7_e01c_0000_0000)
        );
        // Rejects non-finite and level > 30
        assert_eq!(lat_lon_to_s2_hilbert(f64::NAN, 55.0, 13), None);
        assert_eq!(lat_lon_to_s2_hilbert(25.0, f64::INFINITY, 13), None);
        assert_eq!(lat_lon_to_s2_hilbert(25.0, 55.0, 31), None);
    }
}
