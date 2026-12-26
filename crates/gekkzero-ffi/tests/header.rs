//! `gekkzero.h` is written by hand. These tests read it as text and compare it with the Rust types.

use std::collections::BTreeMap;
use std::mem::{offset_of, size_of};

use gekkzero_core::types::{BaroSample, CoarseAnchor, ImuSample, SpeedSample};
use gekkzero_ffi::*;

const HEADER: &str = include_str!("../include/gekkzero.h");
const TYPES: &str = include_str!("../../gekkzero-core/src/types.rs");
const LIB: &str = include_str!("../src/lib.rs");

/// `value` as written in either language: `3`, `(-1)`, `1 << 4`, `(UINT64_C(1) << 4)`.
fn eval(value: &str) -> i64 {
    let value: String = value
        .replace("UINT64_C", "")
        .replace("1u", "1")
        .chars()
        .filter(|c| !"() ".contains(*c))
        .collect();
    match value.split_once("<<") {
        Some((one, shift)) => one.parse::<i64>().unwrap() << shift.parse::<u32>().unwrap(),
        None => value.parse().unwrap(),
    }
}

fn header_constants() -> BTreeMap<String, i64> {
    HEADER
        .lines()
        .filter_map(|l| l.strip_prefix("#define GEKKZERO_"))
        .filter_map(|l| l.split("/*").next()?.split_once(' '))
        .filter(|(name, _)| !name.contains('('))
        .map(|(name, value)| (name.to_string(), eval(value)))
        .collect()
}

/// The text between `start` and the first line that closes the block.
fn block<'a>(src: &'a str, start: &str) -> &'a str {
    let body = &src[src.find(start).unwrap_or_else(|| panic!("{start}")) + start.len()..];
    &body[..body.find("\n}").unwrap()]
}

/// `MultiAntOrOsnma` -> `MULTI_ANT_OR_OSNMA`
fn screaming(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push('_');
        }
        out.push(c.to_ascii_uppercase());
    }
    out
}

fn rust_constants() -> BTreeMap<String, i64> {
    let mut all = BTreeMap::new();
    for (name, prefix) in [
        ("CapabilityTier", "TIER_"),
        ("ThermalState", "THERMAL_"),
        ("IntegrityState", "INTEGRITY_"),
        ("NavMode", "NAV_"),
    ] {
        for line in block(TYPES, &format!("pub enum {name} {{")).lines() {
            if let Some((variant, value)) = line.trim().trim_end_matches(',').split_once(" = ") {
                all.insert(format!("{prefix}{}", screaming(variant)), eval(value));
            }
        }
    }
    let consts = |src: &str, prefix: &str, all: &mut BTreeMap<String, i64>| {
        for line in src.lines() {
            let Some(line) = line.trim().strip_prefix("pub const ") else {
                continue;
            };
            let (name, value) = line.split_once(": ").unwrap();
            let value = value.split_once(" = ").unwrap().1.split(';').next();
            all.insert(format!("{prefix}{name}"), eval(value.unwrap()));
        }
    };
    consts(block(TYPES, "pub mod context_flags {"), "CTX_", &mut all);
    consts(block(TYPES, "pub mod observability {"), "OBS_", &mut all);
    consts(block(TYPES, "pub mod fault_reasons {"), "FAULT_", &mut all);
    consts(&LIB.replace("GEKKZERO_", ""), "", &mut all);
    // The one name that was shortened in C.
    let tier = all.remove("TIER_MULTI_ANT_OR_OSNMA").unwrap();
    all.insert("TIER_MULTI_ANT_OSNMA".into(), tier);
    all
}

#[test]
fn constants_match_the_rust_types() {
    let rust = rust_constants();
    assert!(rust.len() > 60, "{rust:?}");
    assert_eq!(header_constants(), rust);
}

/// Field names and offsets of a struct in the header, and its size, by the usual C layout rules.
fn c_layout(name: &str) -> (Vec<(String, usize)>, usize) {
    let end = HEADER.find(&format!("}} {name};")).unwrap();
    let start = HEADER[..end].rfind("typedef struct {").unwrap();
    let body = HEADER[start..end].lines().skip(1);
    let (mut fields, mut offset, mut max_align) = (Vec::new(), 0usize, 1);
    for decl in body.filter_map(|l| l.split(';').next()?.trim().split_once(' ')) {
        let (ty, field) = decl;
        let align = match ty {
            "uint8_t" | "int8_t" => 1,
            "uint16_t" => 2,
            "uint32_t" | "float" => 4,
            "uint64_t" | "int64_t" | "double" => 8,
            other => panic!("unknown type {other}"),
        };
        let (field, len) = match field.trim_end_matches(']').split_once('[') {
            Some((field, len)) => (field, len.parse().unwrap()),
            None => (field, 1),
        };
        offset = offset.next_multiple_of(align);
        fields.push((field.to_string(), offset));
        offset += align * len;
        max_align = max_align.max(align);
    }
    (fields, offset.next_multiple_of(max_align))
}

macro_rules! assert_layout {
    ($rust:ty, $c:literal, $($field:ident)+) => {{
        let rust = vec![$((stringify!($field).to_string(), offset_of!($rust, $field))),+];
        assert_eq!(c_layout($c), (rust, size_of::<$rust>()), "{}", $c);
        let size_check = format!("GEKKZERO_ASSERT_SIZE({}, {});", $c, size_of::<$rust>());
        assert!(HEADER.contains(&size_check), "{size_check}");
    }};
}

#[test]
#[cfg(not(target_arch = "x86"))]
fn struct_layouts_match_the_rust_types() {
    assert_layout!(ImuSample, "GekkZeroImuSample", mono_ns accel_mps2 gyro_rad_s die_temp_c);
    assert_layout!(BaroSample, "GekkZeroBaroSample",
        mono_ns pressure_pa ambient_temp_c relative_humidity_pct);
    assert_layout!(FfiGnssFix, "GekkZeroGnssFix",
        mono_ns utc_ns lat_deg lon_deg alt_ellipsoid_m h_acc_m v_acc_m vel_enu_mps speed_acc_mps
        has_velocity is_mock_or_simulated is_accessory_gnss ext_time_delta_s);
    assert_layout!(FfiRawGnssSummary, "GekkZeroRawGnssSummary",
        mono_ns time_nanos full_bias_nanos bias_nanos bias_unc_nanos drift_ns_per_s
        hw_clock_discontinuity_count band_id has_agc agc_level_db median_cn0_resid_dbhz
        cn0_mad_dbhz cross_sv_fading_corr raim_t_stat raim_dof sol_sep_d2 sol_sep_dof
        osnma_status sv_count);
    assert_layout!(SpeedSample, "GekkZeroSpeedSample", mono_ns speed_mps std_mps);
    assert_layout!(CoarseAnchor, "GekkZeroCoarseAnchor", mono_ns lat_deg lon_deg radius_m);
    assert_layout!(FfiPositionSolution, "GekkZeroPositionSolution",
        mono_ns utc_ns lat_deg lon_deg alt_ellipsoid_m alt_msl_m cov_enu_m2 vel_enu_mps
        yaw_enu_rad bearing_true_deg yaw_std_rad hpl_m vpl_m hpl_is_overbound
        integrity_confidence spoof_score matched_tile_id matched_edge_id edge_progress_m
        deck_layer integrity nav_mode capability_tier continuity_break context_flags
        observability_mask active_fault_reasons);
}

#[test]
fn every_exported_function_is_declared() {
    let exported = |l: &str| {
        Some(
            l.split_once("extern \"C\" fn ")?
                .1
                .split_once('(')?
                .0
                .to_string(),
        )
    };
    let mut rust: Vec<_> = LIB.lines().filter_map(exported).collect();
    let declared = |l: &str| {
        let name = l.split_once('(')?.0.rsplit([' ', '*']).next()?;
        (name.starts_with("gekkzero_") && l.ends_with(");")).then(|| name.to_string())
    };
    let mut c: Vec<_> = HEADER.lines().filter_map(declared).collect();
    rust.sort();
    c.sort();
    assert_eq!(c, rust);
}
