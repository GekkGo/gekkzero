//! JSON form of [`SensorEvent`] used inside traces: `{"Baro":{"mono_ns":1,"pressure_pa":101325.0,…}}`.
//!
//! Every value survives the round trip bit for bit. JSON has no NaN or infinity, so those are
//! written as the strings `"NaN"`, `"Infinity"` and `"-Infinity"`, the convention of protobuf JSON.

use gekkzero_core::types::{
    BaroSample, CoarseAnchor, GnssFix, ImuSample, MagSample, RawGnssSummary, SensorEvent,
    SpeedSample,
};
use serde::{Deserialize, Serialize};

pub(crate) fn to_json(ev: &SensorEvent) -> serde_json::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(256);
    WireEvent::serialize(ev, &mut serde_json::Serializer::new(&mut out))?;
    Ok(out)
}

pub(crate) fn from_json(json: &[u8]) -> serde_json::Result<SensorEvent> {
    let mut de = serde_json::Deserializer::from_slice(json);
    let ev = WireEvent::deserialize(&mut de)?;
    de.end()?;
    Ok(ev)
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "SensorEvent")]
enum WireEvent {
    Imu(#[serde(with = "Imu")] ImuSample),
    Gnss(#[serde(with = "Gnss")] GnssFix),
    RawGnss(#[serde(with = "RawGnss")] RawGnssSummary),
    Baro(#[serde(with = "Baro")] BaroSample),
    Mag(#[serde(with = "Mag")] MagSample),
    Speed(#[serde(with = "Speed")] SpeedSample),
    CoarseAnchor(#[serde(with = "Anchor")] CoarseAnchor),
}

// Fields for which NaN means "not available" may be left out.

#[derive(Serialize, Deserialize)]
#[serde(remote = "ImuSample")]
struct Imu {
    mono_ns: u64,
    #[serde(with = "vector")]
    accel_mps2: [f64; 3],
    #[serde(with = "vector")]
    gyro_rad_s: [f64; 3],
    #[serde(with = "number", default = "missing")]
    die_temp_c: f32,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "BaroSample")]
struct Baro {
    mono_ns: u64,
    #[serde(with = "number")]
    pressure_pa: f64,
    #[serde(with = "number", default = "missing")]
    ambient_temp_c: f32,
    #[serde(with = "number", default = "missing")]
    relative_humidity_pct: f32,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "MagSample")]
struct Mag {
    mono_ns: u64,
    #[serde(with = "vector")]
    field_ut: [f32; 3],
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "SpeedSample")]
struct Speed {
    mono_ns: u64,
    #[serde(with = "number")]
    speed_mps: f64,
    #[serde(with = "number")]
    std_mps: f64,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "CoarseAnchor")]
struct Anchor {
    mono_ns: u64,
    #[serde(with = "number")]
    lat_deg: f64,
    #[serde(with = "number")]
    lon_deg: f64,
    #[serde(with = "number")]
    radius_m: f32,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "GnssFix")]
struct Gnss {
    mono_ns: u64,
    utc_ns: u64,
    #[serde(with = "number")]
    lat_deg: f64,
    #[serde(with = "number")]
    lon_deg: f64,
    #[serde(with = "number")]
    alt_ellipsoid_m: f64,
    #[serde(with = "number")]
    h_acc_m: f32,
    #[serde(with = "number")]
    v_acc_m: f32,
    #[serde(with = "vector")]
    vel_enu_mps: [f32; 3],
    #[serde(with = "number")]
    speed_acc_mps: f32,
    has_velocity: bool,
    is_mock_or_simulated: bool,
    is_accessory_gnss: bool,
    #[serde(with = "number", default = "missing")]
    ext_time_delta_s: f32,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "RawGnssSummary")]
struct RawGnss {
    mono_ns: u64,
    time_nanos: i64,
    full_bias_nanos: i64,
    #[serde(with = "number")]
    bias_nanos: f64,
    #[serde(with = "number")]
    bias_unc_nanos: f64,
    #[serde(with = "number")]
    drift_ns_per_s: f64,
    hw_clock_discontinuity_count: u32,
    band_id: u8,
    has_agc: bool,
    #[serde(with = "number", default = "missing")]
    agc_level_db: f32,
    #[serde(with = "number")]
    median_cn0_resid_dbhz: f32,
    #[serde(with = "number")]
    cn0_mad_dbhz: f32,
    #[serde(with = "number", default = "missing")]
    cross_sv_fading_corr: f32,
    #[serde(with = "number", default = "missing")]
    raim_t_stat: f32,
    raim_dof: u16,
    #[serde(with = "number", default = "missing")]
    sol_sep_d2: f32,
    sol_sep_dof: u16,
    osnma_status: u8,
    sv_count: u16,
}

fn missing() -> f32 {
    f32::NAN
}

trait Float: Copy + Into<f64> {
    fn from_f64(v: f64) -> Self;
}
impl Float for f64 {
    fn from_f64(v: f64) -> Self {
        v
    }
}
impl Float for f32 {
    fn from_f64(v: f64) -> Self {
        v as f32
    }
}

struct Number<T>(T);

impl<T: Float> Serialize for Number<T> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let v: f64 = self.0.into();
        if v.is_finite() {
            // Also for `f32`: its own shortest text, read back through `f64`, can be rounded twice.
            s.serialize_f64(v)
        } else if v.is_nan() {
            s.serialize_str("NaN")
        } else if v > 0.0 {
            s.serialize_str("Infinity")
        } else {
            s.serialize_str("-Infinity")
        }
    }
}

impl<'de, T: Float> Deserialize<'de> for Number<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(
            untagged,
            expecting = "expected a number, \"NaN\", \"Infinity\" or null"
        )]
        enum Json {
            Number(f64),
            Text(String),
            Null(()),
        }
        let v = match Json::deserialize(d)? {
            Json::Number(v) => v,
            Json::Text(s) => s.parse().map_err(serde::de::Error::custom)?,
            // Written by earlier versions for every non-finite value.
            Json::Null(()) => f64::NAN,
        };
        Ok(Self(T::from_f64(v)))
    }
}

mod number {
    use super::{Deserialize, Float, Number, Serialize};

    pub fn serialize<T: Float, S: serde::Serializer>(v: &T, s: S) -> Result<S::Ok, S::Error> {
        Number(*v).serialize(s)
    }
    pub fn deserialize<'de, T: Float, D: serde::Deserializer<'de>>(d: D) -> Result<T, D::Error> {
        Number::deserialize(d).map(|n| n.0)
    }
}

mod vector {
    use super::{Deserialize, Float, Number, Serialize};

    pub fn serialize<T: Float, S: serde::Serializer>(v: &[T; 3], s: S) -> Result<S::Ok, S::Error> {
        v.map(Number).serialize(s)
    }
    pub fn deserialize<'de, T: Float, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<[T; 3], D::Error> {
        <[Number<T>; 3]>::deserialize(d).map(|a| a.map(|n| n.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(ev: &SensorEvent) -> SensorEvent {
        let json = to_json(ev).unwrap();
        from_json(&json).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&json)))
    }

    /// One event of every kind, with every floating-point field set to `v`.
    fn events_with(v: f64) -> [SensorEvent; 7] {
        let f = v as f32;
        [
            SensorEvent::Imu(ImuSample {
                mono_ns: u64::MAX,
                accel_mps2: [v, -v, 0.1],
                gyro_rad_s: [1.0 / 3.0, v, -v],
                die_temp_c: f,
            }),
            SensorEvent::Baro(BaroSample {
                mono_ns: 0,
                pressure_pa: v,
                ambient_temp_c: f,
                relative_humidity_pct: f,
            }),
            SensorEvent::Mag(MagSample {
                mono_ns: 1,
                field_ut: [f, -f, 0.1],
            }),
            SensorEvent::Speed(SpeedSample {
                mono_ns: 1,
                speed_mps: v,
                std_mps: v,
            }),
            SensorEvent::CoarseAnchor(CoarseAnchor {
                mono_ns: 1,
                lat_deg: v,
                lon_deg: v,
                radius_m: f,
            }),
            SensorEvent::Gnss(GnssFix {
                mono_ns: 1,
                utc_ns: u64::MAX,
                lat_deg: v,
                lon_deg: v,
                alt_ellipsoid_m: v,
                h_acc_m: f,
                v_acc_m: f,
                vel_enu_mps: [f, -f, 0.1],
                speed_acc_mps: f,
                has_velocity: true,
                is_mock_or_simulated: false,
                is_accessory_gnss: true,
                ext_time_delta_s: f,
            }),
            SensorEvent::RawGnss(RawGnssSummary {
                mono_ns: 1,
                time_nanos: i64::MIN,
                full_bias_nanos: i64::MAX,
                bias_nanos: v,
                bias_unc_nanos: v,
                drift_ns_per_s: v,
                hw_clock_discontinuity_count: u32::MAX,
                band_id: u8::MAX,
                has_agc: true,
                agc_level_db: f,
                median_cn0_resid_dbhz: f,
                cn0_mad_dbhz: f,
                cross_sv_fading_corr: f,
                raim_t_stat: f,
                raim_dof: u16::MAX,
                sol_sep_d2: f,
                sol_sep_dof: u16::MAX,
                osnma_status: u8::MAX,
                sv_count: u16::MAX,
            }),
        ]
    }

    #[test]
    fn every_field_of_every_event_survives() {
        for v in [
            0.0,
            -0.0,
            0.1,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::MAX,
            f64::from_bits(1),
            f32::from_bits(1).into(),
            f32::MAX.into(),
            7.038_531e-26_f32.into(), // the `f32` that suffers from rounding twice
        ] {
            for ev in events_with(v) {
                // `Debug` prints the shortest text that identifies a float, so equal text means equal bits.
                assert_eq!(format!("{ev:?}"), format!("{:?}", round_trip(&ev)));
            }
        }
    }

    #[test]
    fn fields_that_may_be_missing_are_optional_and_null_is_nan() {
        let old = br#"{"Imu":{"mono_ns":5,"accel_mps2":[0,null,9.8],"gyro_rad_s":[0,0,0]}}"#;
        let SensorEvent::Imu(s) = from_json(old).unwrap() else {
            panic!("wrong kind")
        };
        assert!(s.die_temp_c.is_nan() && s.accel_mps2[1].is_nan());
        assert_eq!(s.accel_mps2[2], 9.8);
        let SensorEvent::Baro(b) =
            from_json(br#"{"Baro":{"mono_ns":5,"pressure_pa":101325}}"#).unwrap()
        else {
            panic!("wrong kind")
        };
        assert!(b.ambient_temp_c.is_nan() && b.relative_humidity_pct.is_nan());

        for bad in [
            r#"{"Speed":{"mono_ns":5,"speed_mps":1.0}}"#,
            r#"{"Speed":{"mono_ns":5,"speed_mps":"fast","std_mps":1.0}}"#,
            r#"{"Speed":{"mono_ns":5,"speed_mps":1.0,"std_mps":1.0}} {}"#,
        ] {
            assert!(from_json(bad.as_bytes()).is_err(), "{bad}");
        }
    }
}
