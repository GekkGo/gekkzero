//! Canonical MCAP (`0.26.x`) trace recording and inspection (`gekkzero.v1.raw`).
//!
//! Fixed Systems Audit #7, #8, #24:
//! - File-size cap (`MAX_MCAP_BYTES = 256 MiB`) prevents OOM DoS on untrusted inputs.
//! - Filters strictly on topic `"/gekkzero/raw_events"`, schema `"gekkzero.v1.raw"`, encoding `"json"`.
//! - Supports ALL `SensorEvent` variants (`Imu`, `Baro`, `Mag`, `Speed`, `CoarseAnchor`, `Gnss`, `RawGnss`).
//! - Wraps `die_temp_c` as `Option<f32>` so `NaN` round-trips cleanly.
//! - Validates `osnma_status <= 2` and `band_id < 4` on decode.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Read};
use std::path::Path;
use std::sync::Arc;

use gekkzero_core::types::{
    BaroSample, CoarseAnchor, GnssFix, ImuSample, MagSample, RawGnssSummary, SensorEvent,
    SpeedSample,
};
use mcap::{Channel, Message, Schema, Writer};
use serde::{Deserialize, Serialize};

pub const MAX_MCAP_BYTES: u64 = 256 * 1024 * 1024;
const TOPIC_RAW: &str = "/gekkzero/raw_events";
const SCHEMA_NAME: &str = "gekkzero.v1.raw";

#[derive(Serialize, Deserialize)]
enum WireEvent {
    Imu {
        mono_ns: u64,
        accel_mps2: [f64; 3],
        gyro_rad_s: [f64; 3],
        die_temp_c: Option<f32>,
    },
    Baro {
        mono_ns: u64,
        pressure_pa: f64,
        ambient_temp_c: f32,
        relative_humidity_pct: f32,
    },
    Mag {
        mono_ns: u64,
        field_ut: [f32; 3],
    },
    Speed {
        mono_ns: u64,
        speed_mps: f64,
        std_mps: f64,
    },
    CoarseAnchor {
        mono_ns: u64,
        lat_deg: f64,
        lon_deg: f64,
        radius_m: f32,
    },
    Gnss {
        mono_ns: u64,
        utc_ns: u64,
        lat_deg: f64,
        lon_deg: f64,
        alt_ellipsoid_m: f64,
        h_acc_m: f32,
        v_acc_m: f32,
        vel_enu_mps: [f32; 3],
        speed_acc_mps: f32,
        has_velocity: bool,
        is_mock_or_simulated: bool,
        is_accessory_gnss: bool,
        ext_time_delta_s: Option<f32>,
    },
    RawGnss {
        mono_ns: u64,
        time_nanos: i64,
        full_bias_nanos: i64,
        bias_nanos: f64,
        bias_unc_nanos: f64,
        drift_ns_per_s: f64,
        hw_clock_discontinuity_count: u32,
        band_id: u8,
        has_agc: bool,
        agc_level_db: Option<f32>,
        median_cn0_resid_dbhz: f32,
        cn0_mad_dbhz: f32,
        cross_sv_fading_corr: Option<f32>,
        raim_t_stat: Option<f32>,
        raim_dof: u16,
        sol_sep_d2: Option<f32>,
        sol_sep_dof: u16,
        osnma_status: u8,
        sv_count: u16,
    },
}

fn opt_f32(v: f32) -> Option<f32> {
    if v.is_finite() { Some(v) } else { None }
}

pub fn write_scenario_mcap(path: &Path, sc: &crate::scenarios::Scenario) -> Result<usize, String> {
    let file = File::create(path).map_err(|e| e.to_string())?;
    let mut writer = Writer::new(BufWriter::new(file)).map_err(|e| e.to_string())?;

    let schema = Arc::new(Schema {
        id: 1,
        name: SCHEMA_NAME.into(),
        encoding: "jsonschema".into(),
        data: br#"{"type":"object","title":"gekkzero.v1.raw","oneOf":[{"required":["Imu"]},{"required":["Baro"]},{"required":["Mag"]},{"required":["Speed"]},{"required":["CoarseAnchor"]},{"required":["Gnss"]},{"required":["RawGnss"]}]}"#
            .to_vec()
            .into(),
    });
    let channel = Arc::new(Channel {
        id: 1,
        topic: TOPIC_RAW.into(),
        schema: Some(schema),
        message_encoding: "json".into(),
        metadata: BTreeMap::from([
            ("scenario".into(), sc.kind.name().into()),
            ("frame".into(), "ENU/FLU".into()),
            ("version".into(), "0.1.0".into()),
        ]),
    });

    let mut written = 0usize;
    for ev in &sc.events {
        let seq = u32::try_from(written).map_err(|_| "MCAP sequence overflow (> u32::MAX)")?;
        let wire = match *ev {
            SensorEvent::Imu(s) => WireEvent::Imu {
                mono_ns: s.mono_ns,
                accel_mps2: s.accel_mps2,
                gyro_rad_s: s.gyro_rad_s,
                die_temp_c: opt_f32(s.die_temp_c),
            },
            SensorEvent::Baro(s) => WireEvent::Baro {
                mono_ns: s.mono_ns,
                pressure_pa: s.pressure_pa,
                ambient_temp_c: s.ambient_temp_c,
                relative_humidity_pct: s.relative_humidity_pct,
            },
            SensorEvent::Mag(s) => WireEvent::Mag {
                mono_ns: s.mono_ns,
                field_ut: s.field_ut,
            },
            SensorEvent::Speed(s) => WireEvent::Speed {
                mono_ns: s.mono_ns,
                speed_mps: s.speed_mps,
                std_mps: s.std_mps,
            },
            SensorEvent::CoarseAnchor(a) => WireEvent::CoarseAnchor {
                mono_ns: a.mono_ns,
                lat_deg: a.lat_deg,
                lon_deg: a.lon_deg,
                radius_m: a.radius_m,
            },
            SensorEvent::Gnss(g) => WireEvent::Gnss {
                mono_ns: g.mono_ns,
                utc_ns: g.utc_ns,
                lat_deg: g.lat_deg,
                lon_deg: g.lon_deg,
                alt_ellipsoid_m: g.alt_ellipsoid_m,
                h_acc_m: g.h_acc_m,
                v_acc_m: g.v_acc_m,
                vel_enu_mps: g.vel_enu_mps,
                speed_acc_mps: g.speed_acc_mps,
                has_velocity: g.has_velocity,
                is_mock_or_simulated: g.is_mock_or_simulated,
                is_accessory_gnss: g.is_accessory_gnss,
                ext_time_delta_s: opt_f32(g.ext_time_delta_s),
            },
            SensorEvent::RawGnss(r) => WireEvent::RawGnss {
                mono_ns: r.mono_ns,
                time_nanos: r.time_nanos,
                full_bias_nanos: r.full_bias_nanos,
                bias_nanos: r.bias_nanos,
                bias_unc_nanos: r.bias_unc_nanos,
                drift_ns_per_s: r.drift_ns_per_s,
                hw_clock_discontinuity_count: r.hw_clock_discontinuity_count,
                band_id: r.band_id,
                has_agc: r.has_agc,
                agc_level_db: opt_f32(r.agc_level_db),
                median_cn0_resid_dbhz: r.median_cn0_resid_dbhz,
                cn0_mad_dbhz: r.cn0_mad_dbhz,
                cross_sv_fading_corr: opt_f32(r.cross_sv_fading_corr),
                raim_t_stat: opt_f32(r.raim_t_stat),
                raim_dof: r.raim_dof,
                sol_sep_d2: opt_f32(r.sol_sep_d2),
                sol_sep_dof: r.sol_sep_dof,
                osnma_status: r.osnma_status,
                sv_count: r.sv_count,
            },
        };
        let payload = serde_json::to_vec(&wire).map_err(|e| e.to_string())?;
        let msg = Message {
            channel: channel.clone(),
            sequence: seq,
            log_time: ev.mono_ns(),
            publish_time: ev.mono_ns(),
            data: payload.into(),
        };
        writer.write(&msg).map_err(|e| e.to_string())?;
        written += 1;
    }
    writer.finish().map_err(|e| e.to_string())?;
    Ok(written)
}

pub fn read_scenario_mcap(path: &Path) -> Result<Vec<SensorEvent>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if meta.len() > MAX_MCAP_BYTES {
        return Err(format!(
            "MCAP file {} bytes exceeds {MAX_MCAP_BYTES} byte safety cap",
            meta.len()
        ));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_MCAP_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for msg in mcap::MessageStream::new(&bytes).map_err(|e| e.to_string())? {
        let msg = msg.map_err(|e| e.to_string())?;
        if msg.channel.topic != TOPIC_RAW || msg.channel.message_encoding != "json" {
            continue;
        }
        if msg.channel.schema.as_ref().map(|s| s.name.as_str()) != Some(SCHEMA_NAME) {
            continue;
        }
        if msg.data.len() > 65_536 {
            return Err("Oversized MCAP message payload".into());
        }
        let wire: WireEvent = serde_json::from_slice(&msg.data).map_err(|e| e.to_string())?;
        let ev = match wire {
            WireEvent::Imu {
                mono_ns,
                accel_mps2,
                gyro_rad_s,
                die_temp_c,
            } => SensorEvent::Imu(ImuSample {
                mono_ns,
                accel_mps2,
                gyro_rad_s,
                die_temp_c: die_temp_c.unwrap_or(f32::NAN),
            }),
            WireEvent::Baro {
                mono_ns,
                pressure_pa,
                ambient_temp_c,
                relative_humidity_pct,
            } => SensorEvent::Baro(BaroSample {
                mono_ns,
                pressure_pa,
                ambient_temp_c,
                relative_humidity_pct,
            }),
            WireEvent::Mag { mono_ns, field_ut } => {
                SensorEvent::Mag(MagSample { mono_ns, field_ut })
            }
            WireEvent::Speed {
                mono_ns,
                speed_mps,
                std_mps,
            } => SensorEvent::Speed(SpeedSample {
                mono_ns,
                speed_mps,
                std_mps,
            }),
            WireEvent::CoarseAnchor {
                mono_ns,
                lat_deg,
                lon_deg,
                radius_m,
            } => SensorEvent::CoarseAnchor(CoarseAnchor {
                mono_ns,
                lat_deg,
                lon_deg,
                radius_m,
            }),
            WireEvent::Gnss {
                mono_ns,
                utc_ns,
                lat_deg,
                lon_deg,
                alt_ellipsoid_m,
                h_acc_m,
                v_acc_m,
                vel_enu_mps,
                speed_acc_mps,
                has_velocity,
                is_mock_or_simulated,
                is_accessory_gnss,
                ext_time_delta_s,
            } => SensorEvent::Gnss(GnssFix {
                mono_ns,
                utc_ns,
                lat_deg,
                lon_deg,
                alt_ellipsoid_m,
                h_acc_m,
                v_acc_m,
                vel_enu_mps,
                speed_acc_mps,
                has_velocity,
                is_mock_or_simulated,
                is_accessory_gnss,
                ext_time_delta_s: ext_time_delta_s.unwrap_or(f32::NAN),
            }),
            WireEvent::RawGnss {
                mono_ns,
                time_nanos,
                full_bias_nanos,
                bias_nanos,
                bias_unc_nanos,
                drift_ns_per_s,
                hw_clock_discontinuity_count,
                band_id,
                has_agc,
                agc_level_db,
                median_cn0_resid_dbhz,
                cn0_mad_dbhz,
                cross_sv_fading_corr,
                raim_t_stat,
                raim_dof,
                sol_sep_d2,
                sol_sep_dof,
                osnma_status,
                sv_count,
            } => {
                if band_id >= 4 || osnma_status > 2 {
                    return Err("Invalid RawGnss band_id or osnma_status in MCAP".into());
                }
                SensorEvent::RawGnss(RawGnssSummary {
                    mono_ns,
                    time_nanos,
                    full_bias_nanos,
                    bias_nanos,
                    bias_unc_nanos,
                    drift_ns_per_s,
                    hw_clock_discontinuity_count,
                    band_id,
                    has_agc,
                    agc_level_db: agc_level_db.unwrap_or(f32::NAN),
                    median_cn0_resid_dbhz,
                    cn0_mad_dbhz,
                    cross_sv_fading_corr: cross_sv_fading_corr.unwrap_or(f32::NAN),
                    raim_t_stat: raim_t_stat.unwrap_or(f32::NAN),
                    raim_dof,
                    sol_sep_d2: sol_sep_d2.unwrap_or(f32::NAN),
                    sol_sep_dof,
                    osnma_status,
                    sv_count,
                })
            }
        };
        out.push(ev);
    }
    Ok(out)
}
