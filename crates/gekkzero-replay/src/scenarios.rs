//! Physics-accurate synthetic Dubai scenarios with ground truth and deterministic fault injection.
//!
//! Scenarios anchor around Dubai (`25.20°N, 55.27°E`, `g = 9.7897 m/s²`,
//! summer ambient `45°C / 60% RH`, `N_geoid = -33.7 m`).

use gekkzero_core::math::{EnuOrigin, Quat, Vec3, baro_scale_height_m, somigliana_gravity};
use gekkzero_core::rng::ChaCha8Rng;
use gekkzero_core::types::{BaroSample, GnssFix, ImuSample, RawGnssSummary, SensorEvent};
use serde::{Deserialize, Serialize};

use crate::city::{self, CityDrive, vehicle_to_portrait_phone};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScenarioKind {
    /// Clean Sheikh Zayed Rd cruise + gentle curve (baseline ATE).
    CleanHighway,
    /// Dubai Marina skyscraper canyon NLOS multipath (must NOT false-alarm as ConfirmedSpoof!).
    MarinaMultipathCanyon,
    /// 60 s Shindagha-style tunnel blackout + clean exit (tests C3 deadlock fix!).
    TunnelBlackout60s,
    /// 5 km coastal teleport spoof (Layer 0/3 instant hard catch).
    SpoofTeleport5km,
    /// Slow 3.5 m/s "frog-boil" carry-off velocity ramp (Layer 4 shadow CUSUM catch!).
    /// (Variant/scenario ID keeps legacy `2mps` slug for trace compatibility.)
    SpoofFrogBoil2mps,
    /// Broadband RF jammer (AGC drop + CN0 collapse -> JammedDenied, NOT ConfirmedSpoof).
    BroadbandJammer,
    /// City drive from a parked start: turns, red lights and a hill, clean GNSS throughout.
    UrbanStopAndGo,
    /// The same drive, measured by an Android phone in a tilted portrait windshield mount.
    UrbanPortraitMount,
    /// The same drive, with the app suspended for 10 s: no events at all.
    UrbanAppSuspended,
}

impl ScenarioKind {
    pub const ALL: [Self; 9] = [
        Self::CleanHighway,
        Self::MarinaMultipathCanyon,
        Self::TunnelBlackout60s,
        Self::SpoofTeleport5km,
        Self::SpoofFrogBoil2mps,
        Self::BroadbandJammer,
        Self::UrbanStopAndGo,
        Self::UrbanPortraitMount,
        Self::UrbanAppSuspended,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::CleanHighway => "clean_highway",
            Self::MarinaMultipathCanyon => "dubai_marina_multipath",
            Self::TunnelBlackout60s => "shindagha_tunnel_60s",
            Self::SpoofTeleport5km => "spoof_teleport_5km",
            Self::SpoofFrogBoil2mps => "spoof_frog_boil_2mps",
            Self::BroadbandJammer => "broadband_jammer",
            Self::UrbanStopAndGo => "urban_stop_and_go",
            Self::UrbanPortraitMount => "urban_portrait_mount",
            Self::UrbanAppSuspended => "urban_app_suspended",
        }
    }

    /// How the phone lies in the car, for hosts that configure it. The highway drives fail after
    /// 15-25 s of gentle driving, too early to find out. In the city the engine must.
    pub fn configured_mount(self) -> Option<Quat> {
        match self {
            Self::UrbanStopAndGo | Self::UrbanPortraitMount | Self::UrbanAppSuspended => None,
            _ => Some(Quat::IDENTITY),
        }
    }

    pub fn is_spoof_scenario(self) -> bool {
        matches!(self, Self::SpoofTeleport5km | Self::SpoofFrogBoil2mps)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct GroundTruthPoint {
    pub mono_ns: u64,
    pub enu_m: [f64; 3],
    pub vel_enu_mps: [f64; 3],
    pub yaw_rad: f64,
}

pub struct Scenario {
    pub kind: ScenarioKind,
    pub origin_lat: f64,
    pub origin_lon: f64,
    pub origin_alt_ell: f64,
    pub duration_s: f64,
    pub fault_start_s: Option<f64>,
    pub fault_end_s: Option<f64>,
    pub events: Vec<SensorEvent>,
    pub ground_truth: Vec<GroundTruthPoint>,
}

/// Generate a deterministic 100 Hz IMU / 10 Hz baro / 1 Hz GNSS(+Raw) Dubai trace.
pub fn generate_scenario(kind: ScenarioKind, seed: u64) -> Scenario {
    match kind {
        ScenarioKind::UrbanPortraitMount => {
            let mut sc = generate_scenario(ScenarioKind::UrbanStopAndGo, seed);
            sc.kind = kind;
            let to_phone = vehicle_to_portrait_phone();
            let rotate = |v| to_phone.mul_vec(Vec3::from_array(v)).to_array();
            for ev in &mut sc.events {
                if let SensorEvent::Imu(s) = ev {
                    s.accel_mps2 = rotate(s.accel_mps2);
                    s.gyro_rad_s = rotate(s.gyro_rad_s);
                }
            }
            return sc;
        }
        ScenarioKind::UrbanAppSuspended => {
            let mut sc = generate_scenario(ScenarioKind::UrbanStopAndGo, seed);
            sc.kind = kind;
            let (start, end) = city::CRUISE_S;
            (sc.fault_start_s, sc.fault_end_s) = (Some(start), Some(end));
            sc.events.retain(|ev| {
                let t = ev.mono_ns() as f64 * 1e-9 - 1.0;
                !(start..end).contains(&t)
            });
            return sc;
        }
        _ => {}
    }
    let origin_lat = 25.20;
    let origin_lon = 55.27;
    let origin_alt_ell = -17.2; // 16.5 m above sea level: the geoid is at -33.7 m
    let origin = EnuOrigin::new(origin_lat, origin_lon, origin_alt_ell);
    let g_val = somigliana_gravity(origin_lat, 10.0);
    let g_n = Vec3::new(0.0, 0.0, -g_val);
    let p_ref = 101_050.0_f64;
    let ambient_temp_c = 45.0_f32;
    let rh_pct = 60.0_f32;
    let h_scale = baro_scale_height_m(ambient_temp_c as f64, rh_pct as f64, g_val);

    let duration_s = match kind {
        ScenarioKind::TunnelBlackout60s => 110.0,
        ScenarioKind::UrbanStopAndGo => city::DURATION_S,
        _ => 75.0,
    };
    let (fault_start_s, fault_end_s) = match kind {
        ScenarioKind::MarinaMultipathCanyon => (Some(15.0), Some(55.0)),
        ScenarioKind::TunnelBlackout60s => (Some(20.0), Some(80.0)),
        ScenarioKind::SpoofTeleport5km => (Some(25.0), Some(55.0)),
        ScenarioKind::SpoofFrogBoil2mps => (Some(20.0), Some(55.0)),
        ScenarioKind::BroadbandJammer => (Some(20.0), Some(50.0)),
        _ => (None, None),
    };

    let mut rng = ChaCha8Rng::from_seed_u64(seed ^ ((kind as u64 + 1) * 0x9e37_79b9));
    let dt = 0.01_f64; // 100 Hz
    let steps = (duration_s / dt) as usize;
    let mut events = Vec::with_capacity(steps + (duration_s as usize) * 12);
    let mut ground_truth = Vec::with_capacity(duration_s as usize + 1);

    let mut p = Vec3::ZERO;
    let speed0 = 20.0_f64; // 72 km/h
    let mut yaw = 0.25_f64; // ENU CCW+ from East
    let mut v = Vec3::new(speed0 * libm::cos(yaw), speed0 * libm::sin(yaw), 0.0);
    let mut prev_v = v;
    let mut prev_yaw = yaw;
    let mut prev_pitch = 0.0_f64;

    // Slight realistic MEMS biases
    let true_ba = Vec3::new(0.03, -0.02, 0.01);
    let true_bg = Vec3::new(0.001, -0.001, 0.0008);

    let mut city = (kind == ScenarioKind::UrbanStopAndGo).then(|| CityDrive::new(origin_lat, g_n));

    // Accumulated frog-boil spoof offset
    let mut spoof_offset = Vec3::ZERO;

    for step in 0..=steps {
        let t = (step as f64) * dt;
        let mono_ns = ((t * 1e9) + 1_000_000_000.0) as u64;

        let (f_true, g_true) = if let Some(city) = &mut city {
            let m = city.advance(t);
            (p, v, yaw) = (m.p, m.v, m.yaw);
            (m.specific_force, m.angular_rate)
        } else {
            // Smooth curved highway kinematics + gentle tunnel dip
            let yaw_rate = match kind {
                ScenarioKind::TunnelBlackout60s if t > 25.0 && t < 70.0 => {
                    0.02 * libm::sin(t * 0.2)
                }
                _ => 0.035 * libm::sin(t * 0.12),
            };
            let speed = speed0 + 2.5 * libm::sin(t * 0.09);
            let z_target = match kind {
                ScenarioKind::TunnelBlackout60s if (20.0..=80.0).contains(&t) => {
                    // Smooth raised-cosine tunnel profile (C¹ slope & zero portal acceleration impulse!)
                    let u = (t - 20.0) / 60.0;
                    -9.0 * (1.0 - libm::cos(2.0 * core::f64::consts::PI * u))
                }
                _ => 0.0,
            };
            let vz = (z_target - p.z) / dt;
            yaw += yaw_rate * dt;
            v = Vec3::new(
                speed * libm::cos(yaw),
                speed * libm::sin(yaw),
                vz.clamp(-3.0, 3.0),
            );
            let a_world = (v - prev_v).scale(1.0 / dt);
            let d_yaw = (yaw - prev_yaw) / dt;
            p = p + v.scale(dt);
            prev_v = v;
            prev_yaw = yaw;

            // Rigid windshield phone aligned with vehicle FLU frame, so it pitches with the road.
            let pitch = libm::atan2(v.z, speed);
            let d_pitch = (pitch - prev_pitch) / dt;
            prev_pitch = pitch;
            let tilt = Quat::exp(Vec3::new(0.0, -pitch, 0.0));
            let r_np = Quat::from_yaw(yaw).mul(tilt).to_mat3();
            // f^P = R_NPᵀ * (a_world - g_n)
            let f_true = r_np.transpose().mul_vec(a_world - g_n);
            let turn = tilt.conj().to_mat3().mul_vec(Vec3::new(0.0, 0.0, d_yaw));
            let g_true = turn - Vec3::new(0.0, d_pitch, 0.0);
            (f_true, g_true)
        };

        let die_temp_c = 45.0 - (25.0 * (t / duration_s).clamp(0.0, 1.0)) as f32; // 45°C -> 20°C AC ramp
        events.push(SensorEvent::Imu(ImuSample {
            mono_ns,
            accel_mps2: [
                f_true.x + true_ba.x + 0.04 * rng.next_normal(),
                f_true.y + true_ba.y + 0.04 * rng.next_normal(),
                f_true.z + true_ba.z + 0.04 * rng.next_normal(),
            ],
            gyro_rad_s: [
                g_true.x + true_bg.x + 0.002 * rng.next_normal(),
                g_true.y + true_bg.y + 0.002 * rng.next_normal(),
                g_true.z + true_bg.z + 0.002 * rng.next_normal(),
            ],
            die_temp_c,
        }));

        // 10 Hz Barometer (with Dubai 45°C / 60% RH scale height!)
        if step % 10 == 0 {
            let pressure_pa = p_ref * libm::exp(-p.z / h_scale) + 2.0 * rng.next_normal();
            events.push(SensorEvent::Baro(BaroSample {
                mono_ns,
                pressure_pa,
                ambient_temp_c,
                relative_humidity_pct: rh_pct,
            }));
        }

        // 1 Hz GNSS + RawGnssSummary + Ground Truth
        if step % 100 == 0 {
            ground_truth.push(GroundTruthPoint {
                mono_ns,
                enu_m: p.to_array(),
                vel_enu_mps: v.to_array(),
                yaw_rad: yaw,
            });

            let in_fault = match (fault_start_s, fault_end_s) {
                (Some(s), Some(e)) => t >= s && t <= e,
                _ => false,
            };

            // Emit tunnel blackout or jammer empty-meas AGC
            if kind == ScenarioKind::TunnelBlackout60s && in_fault {
                continue; // total RF silence inside tunnel
            }

            if kind == ScenarioKind::BroadbandJammer && in_fault {
                events.push(SensorEvent::RawGnss(RawGnssSummary {
                    mono_ns,
                    // Jamming takes the satellites away, not the receiver's oscillator.
                    time_nanos: mono_ns as i64,
                    bias_unc_nanos: 15.0,
                    drift_ns_per_s: 120.0,
                    hw_clock_discontinuity_count: 1,
                    band_id: 0,
                    has_agc: true,
                    agc_level_db: 22.0, // -12 dB drop vs 34 dB nominal
                    median_cn0_resid_dbhz: -13.0,
                    cn0_mad_dbhz: 1.5,
                    sv_count: 0,
                    ..RawGnssSummary::default()
                }));
                continue;
            }

            // Nominal raw baseline
            let mut raw = RawGnssSummary {
                mono_ns,
                time_nanos: mono_ns as i64,
                full_bias_nanos: 0,
                bias_nanos: 0.0,
                bias_unc_nanos: 15.0,
                drift_ns_per_s: 120.0,
                hw_clock_discontinuity_count: 1,
                band_id: 0,
                has_agc: true,
                agc_level_db: 34.0 + 0.3 * rng.next_normal() as f32,
                median_cn0_resid_dbhz: 0.2 * rng.next_normal() as f32,
                cn0_mad_dbhz: 4.5,
                cross_sv_fading_corr: 0.15,
                raim_t_stat: 4.5 + rng.next_normal().abs() as f32,
                raim_dof: 6,
                sol_sep_d2: 1.2 + rng.next_normal().abs() as f32,
                sol_sep_dof: 2,
                osnma_status: 0,
                sv_count: 11,
            };
            if v.norm() < 0.5 {
                raw.cross_sv_fading_corr = f32::NAN;
            }

            let mut gnss_p = p + Vec3::new(
                1.5 * rng.next_normal(),
                1.5 * rng.next_normal(),
                2.5 * rng.next_normal(),
            );
            let mut gnss_v = v + Vec3::new(
                0.2 * rng.next_normal(),
                0.2 * rng.next_normal(),
                0.3 * rng.next_normal(),
            );
            let mut h_acc_m = 3.0_f32;
            let mut ext_time_delta_s = f32::NAN;

            if kind == ScenarioKind::MarinaMultipathCanyon && in_fault {
                // Realistic urban canyon NLOS cross-track bias + high CN0 dispersion, NO AGC drop!
                raw.agc_level_db = 34.8;
                raw.median_cn0_resid_dbhz = -6.5;
                raw.cn0_mad_dbhz = 6.2;
                raw.raim_t_stat = 32.0;
                gnss_p = p + Vec3::new(
                    18.0 * rng.next_normal(),
                    18.0 * rng.next_normal(),
                    6.0 * rng.next_normal(),
                );
                h_acc_m = 12.0;
            } else if kind == ScenarioKind::SpoofTeleport5km && in_fault {
                gnss_p = p + Vec3::new(5_000.0, 2_000.0, 30.0);
                raw.agc_level_db = 31.2; // -2.8 dB drop while CN0 climbs!
                raw.median_cn0_resid_dbhz = 4.0;
                raw.cn0_mad_dbhz = 1.0;
                raw.cross_sv_fading_corr = 0.94;
                raw.full_bias_nanos = -8_000_000_000; // 8 s jump
                ext_time_delta_s = 8.0;
            } else if kind == ScenarioKind::SpoofFrogBoil2mps && in_fault {
                // Slow carry-off ramp: 3.5 m/s east velocity drift + subtle overpower RF shift
                let ramp = Vec3::new(3.5, 0.0, 0.0);
                spoof_offset = spoof_offset + ramp.scale(1.0);
                gnss_p = p + spoof_offset;
                gnss_v = v + ramp;
                raw.agc_level_db = 32.0; // -2.0 dB overpower while CN0 stays +2.5 dB-Hz!
                raw.median_cn0_resid_dbhz = 2.5;
                raw.cn0_mad_dbhz = 1.4;
                raw.cross_sv_fading_corr = 0.91;
                raw.sol_sep_d2 = 34.0;
            }

            let (lat_deg, lon_deg, alt_ellipsoid_m) = origin.enu_to_lla(gnss_p);
            events.push(SensorEvent::RawGnss(raw));
            events.push(SensorEvent::Gnss(GnssFix {
                mono_ns,
                utc_ns: mono_ns + 1_766_650_000_000_000_000,
                lat_deg,
                lon_deg,
                alt_ellipsoid_m,
                h_acc_m,
                v_acc_m: 5.0,
                vel_enu_mps: [gnss_v.x as f32, gnss_v.y as f32, gnss_v.z as f32],
                speed_acc_mps: 0.4,
                has_velocity: true,
                is_mock_or_simulated: false,
                is_accessory_gnss: false,
                ext_time_delta_s,
            }));
        }
    }

    Scenario {
        kind,
        origin_lat,
        origin_lon,
        origin_alt_ell,
        duration_s,
        fault_start_s,
        fault_end_s,
        events,
        ground_truth,
    }
}
