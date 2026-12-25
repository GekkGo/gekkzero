/* GekkZero C ABI v1 — exact layout verified against Rust `gekkzero-ffi` (clang C11 + rustc).
 *
 * Ownership & Threading:
 * - Single-owner handle (`!Send + !Sync`); call from one owning thread per handle.
 * - Zero-initialize input structs (`memset(&s, 0, sizeof(s))`) so padding bytes are clean.
 * - Return codes: `0` = OK, `-1` = invalid arg/NULL, `-2` = poisoned handle, `-3` = caught panic.
 *   Note: Release workspace builds default to `panic = "abort"`; build `gekkzero-ffi` with
 *   `panic = "unwind"` if host unwind containment is required.
 * - Frames: World = ENU, Vehicle body = FLU (REP-103), Time = CLOCK_BOOTTIME ns.
 * - AOSP AGC sign: more negative `agc_level_db` = higher RF input power.
 */
#ifndef GEKKZERO_H
#define GEKKZERO_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define GEKKZERO_ABI_VERSION 1

/* CapabilityTier */
#define GEKKZERO_TIER_PVT_ONLY 0
#define GEKKZERO_TIER_RAW_GNSS 1
#define GEKKZERO_TIER_MULTI_ANT_OSNMA 2

/* ThermalState */
#define GEKKZERO_THERMAL_NOMINAL 0
#define GEKKZERO_THERMAL_FAIR 1
#define GEKKZERO_THERMAL_SERIOUS 2
#define GEKKZERO_THERMAL_CRITICAL 3

/* IntegrityState */
#define GEKKZERO_INTEGRITY_UNINIT 0
#define GEKKZERO_INTEGRITY_NOMINAL 1
#define GEKKZERO_INTEGRITY_DEGRADED_MULTIPATH 2
#define GEKKZERO_INTEGRITY_JAMMED_DENIED 3
#define GEKKZERO_INTEGRITY_SUSPECT_SPOOF 4
#define GEKKZERO_INTEGRITY_CONFIRMED_SPOOF 5
#define GEKKZERO_INTEGRITY_RECOVERY_ACQUISITION 6

typedef struct GekkZeroHandle GekkZeroHandle;

typedef struct {
    uint64_t mono_ns;
    double accel_mps2[3];
    double gyro_rad_s[3];
    float die_temp_c;
} GekkZeroImuSample;

typedef struct {
    uint64_t mono_ns;
    double pressure_pa;
    float ambient_temp_c;
    float relative_humidity_pct;
} GekkZeroBaroSample;

typedef struct {
    uint64_t mono_ns;
    uint64_t utc_ns;
    double lat_deg;
    double lon_deg;
    double alt_ellipsoid_m;
    float h_acc_m;
    float v_acc_m;
    float vel_enu_mps[3];
    float speed_acc_mps;
    uint8_t has_velocity;         /* 0 or 1 */
    uint8_t is_mock_or_simulated; /* 0 or 1 */
    uint8_t is_accessory_gnss;    /* 0 or 1 */
    float ext_time_delta_s;       /* NaN if unchecked */
} GekkZeroGnssFix;

typedef struct {
    uint64_t mono_ns;
    int64_t time_nanos;
    int64_t full_bias_nanos;
    double bias_nanos;
    double bias_unc_nanos;
    double drift_ns_per_s;
    uint32_t hw_clock_discontinuity_count;
    uint8_t band_id;       /* 0..3 */
    uint8_t has_agc;       /* 0 or 1 */
    float agc_level_db;    /* NaN if absent */
    float median_cn0_resid_dbhz;
    float cn0_mad_dbhz;
    float cross_sv_fading_corr; /* NaN if stationary */
    float raim_t_stat;          /* NaN if dof < 2 */
    uint16_t raim_dof;
    float sol_sep_d2;           /* NaN if unavailable */
    uint16_t sol_sep_dof;
    uint8_t osnma_status;       /* 0=unavail, 1=pass, 2=fail */
    uint16_t sv_count;
} GekkZeroRawGnssSummary;

typedef struct {
    uint64_t mono_ns;
    uint64_t utc_ns;
    double lat_deg;
    double lon_deg;
    double alt_ellipsoid_m;
    double alt_msl_m;
    double cov_enu_m2[9];
    float vel_enu_mps[3];
    float yaw_enu_rad;
    float bearing_true_deg;
    float yaw_std_rad;
    float hpl_m;
    float vpl_m;
    uint8_t hpl_is_overbound; /* 0 or 1 */
    float integrity_confidence;
    float spoof_score;
    uint32_t matched_tile_id;
    uint32_t matched_edge_id;
    float edge_progress_m;
    int8_t deck_layer;
    uint8_t integrity;
    uint8_t nav_mode;
    uint8_t capability_tier;
    uint8_t continuity_break; /* 0 or 1 */
    uint16_t context_flags;
    uint32_t observability_mask;
    uint64_t active_fault_reasons;
} GekkZeroPositionSolution;

#if defined(__STDC_VERSION__) && __STDC_VERSION__ >= 201112L
_Static_assert(sizeof(GekkZeroImuSample) == 64, "ImuSample size mismatch");
_Static_assert(sizeof(GekkZeroBaroSample) == 24, "BaroSample size mismatch");
_Static_assert(sizeof(GekkZeroGnssFix) == 72, "GnssFix size mismatch");
_Static_assert(sizeof(GekkZeroRawGnssSummary) == 96, "RawGnssSummary size mismatch");
_Static_assert(sizeof(GekkZeroPositionSolution) == 200, "PositionSolution size mismatch");
#endif

uint32_t gekkzero_abi_version(void);
GekkZeroHandle *gekkzero_engine_create(uint8_t capability_tier);
void gekkzero_engine_destroy(GekkZeroHandle *handle);
int32_t gekkzero_engine_push_imu(GekkZeroHandle *handle, const GekkZeroImuSample *sample);
int32_t gekkzero_engine_push_baro(GekkZeroHandle *handle, const GekkZeroBaroSample *sample);
int32_t gekkzero_engine_push_gnss(GekkZeroHandle *handle, const GekkZeroGnssFix *fix);
int32_t gekkzero_engine_push_raw_gnss(GekkZeroHandle *handle, const GekkZeroRawGnssSummary *summary);
int32_t gekkzero_engine_set_thermal(GekkZeroHandle *handle, uint8_t thermal_state);
int32_t gekkzero_engine_set_transit_ambiguity(GekkZeroHandle *handle, uint8_t active);
int32_t gekkzero_engine_step(GekkZeroHandle *handle, uint64_t now_mono_ns, GekkZeroPositionSolution *out_sol);
int32_t gekkzero_engine_flush(GekkZeroHandle *handle, uint64_t now_mono_ns, GekkZeroPositionSolution *out_sol);

#ifdef __cplusplus
}
#endif

#endif /* GEKKZERO_H */
