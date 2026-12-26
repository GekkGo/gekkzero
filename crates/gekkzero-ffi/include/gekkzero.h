/* GekkZero C ABI v1 — exact layout verified against Rust `gekkzero-ffi` (clang C11 + rustc).
 *
 * Ownership & threading
 * - gekkzero_engine_create() returns a handle that you own (NULL if the tier is unknown). Release it
 *   exactly once with gekkzero_engine_destroy(); NULL is allowed there. Using or destroying a handle
 *   after that is undefined behaviour, so set your pointer to NULL.
 * - A handle has no lock. Call it from one thread at a time.
 * - Sample and solution structs belong to you. They are copied during the call and never kept.
 *
 * Return codes
 * - Every function returning int32_t returns GEKKZERO_OK or one of the GEKKZERO_ERR_* codes below. On
 *   an error the output struct is not written.
 * - GEKKZERO_ERR_PANIC can only be returned if the library was built with `panic = "unwind"`. The
 *   default release profile aborts the process instead.
 *
 * Time
 * - Every mono_ns and now_mono_ns must come from one monotonic clock in nanoseconds that keeps running
 *   while the device sleeps: CLOCK_BOOTTIME, Android elapsedRealtimeNanos(), iOS
 *   mach_continuous_time() converted to ns.
 * - Stamp samples with the time they were measured, not the time they were delivered. They may be
 *   pushed up to 60 ms out of order. A GNSS fix may come up to 10 s late, it counts for its own time.
 * - A sample stamped more than 1 s ahead of now_mono_ns is discarded by the next step or flush. An
 *   IMU sample not newer than the last one processed is ignored.
 * - If now_mono_ns goes back by more than 1 s (a reboot, another recording), the engine starts afresh.
 *
 * Frames and units
 * - World = ENU, vehicle body = FLU (REP-103), IMU samples in the phone frame. The accelerometer
 *   reads +9.8 m/s^2 on the axis pointing up when at rest (iOS reports the opposite sign, in g).
 * - The phone may be mounted in any direction. The engine finds out which one while the car speeds up,
 *   brakes or turns, and again after somebody has moved the phone.
 * - SI units and degrees as named in the fields. Pressure is in Pa: Android and iOS report hPa and
 *   kPa, and a value outside 30000..120000 is refused.
 * - AGC follows the AOSP sign: more negative `agc_level_db` = higher RF input power.
 *
 * Missing values
 * - Zero-initialize every input struct, then set each float you have no value for to NAN, unless its
 *   comment says otherwise.
 */
#ifndef GEKKZERO_H
#define GEKKZERO_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define GEKKZERO_ABI_VERSION 1

/* Return codes */
#define GEKKZERO_OK 0
#define GEKKZERO_ERR_INVALID_ARG (-1)      /* NULL pointer, or a flag or enum value out of range */
#define GEKKZERO_ERR_POISONED (-2)         /* an earlier call panicked: destroy the handle */
#define GEKKZERO_ERR_PANIC (-3)            /* this call panicked: destroy the handle */
#define GEKKZERO_ERR_SAMPLE_REFUSED (-4)   /* impossible values; sample ignored, handle still fine */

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

/* NavMode */
#define GEKKZERO_NAV_INITIALIZING 0
#define GEKKZERO_NAV_GNSS_AIDED 1
#define GEKKZERO_NAV_DEAD_RECKONING_TUNNEL 2
#define GEKKZERO_NAV_DEAD_RECKONING_FREE 3
#define GEKKZERO_NAV_MULTI_HYPOTHESIS_FORK 4
#define GEKKZERO_NAV_STATIONARY_ZUPT 5

/* context_flags (uint16_t bitmask) */
#define GEKKZERO_CTX_TRANSIT_AMBIGUITY (1u << 0)
#define GEKKZERO_CTX_AIRBORNE_CABIN (1u << 1)
#define GEKKZERO_CTX_ELEVATOR_VERTICAL (1u << 2)
#define GEKKZERO_CTX_GARAGE_MULTI_DECK (1u << 3)
#define GEKKZERO_CTX_HANDHELD_DETACHED (1u << 4)
#define GEKKZERO_CTX_ACCESSORY_GNSS (1u << 5)
#define GEKKZERO_CTX_VALET_UNMOUNTED (1u << 6)
#define GEKKZERO_CTX_THERMAL_SHEDDING (1u << 7)

/* observability_mask (uint32_t bitmask) */
#define GEKKZERO_OBS_HAS_RAW_PR (1u << 0)
#define GEKKZERO_OBS_HAS_ADR (1u << 1)
#define GEKKZERO_OBS_HAS_AGC (1u << 2)
#define GEKKZERO_OBS_HAS_BASEBAND_CN0 (1u << 3)
#define GEKKZERO_OBS_HAS_OSNMA (1u << 4)
#define GEKKZERO_OBS_HAS_RAW_BARO (1u << 5)
#define GEKKZERO_OBS_HAS_CELL_ANCHOR (1u << 6)
#define GEKKZERO_OBS_HAS_WIFI_SCAN (1u << 7)
#define GEKKZERO_OBS_HAS_WHEEL_ODO (1u << 8)
#define GEKKZERO_OBS_HAS_MOCK_FLAG (1u << 9)
#define GEKKZERO_OBS_HAS_ATTESTATION (1u << 10)
#define GEKKZERO_OBS_HAS_DIE_TEMP (1u << 11)
#define GEKKZERO_OBS_HAS_MAP_GRAPH (1u << 12)

/* active_fault_reasons (uint64_t bitmask) */
#define GEKKZERO_FAULT_MOCK_LOCATION (UINT64_C(1) << 0)
#define GEKKZERO_FAULT_OSNMA_FAIL (UINT64_C(1) << 1)
#define GEKKZERO_FAULT_UTC_TIME_JUMP (UINT64_C(1) << 2)
#define GEKKZERO_FAULT_CLOCK_JUMP_UNEXPLAINED (UINT64_C(1) << 3)
#define GEKKZERO_FAULT_RF_BROADBAND_JAMMING (UINT64_C(1) << 4)
#define GEKKZERO_FAULT_RF_CW_OR_NOTCHED_JAM (UINT64_C(1) << 5)
#define GEKKZERO_FAULT_RF_OVERPOWER_SPOOF (UINT64_C(1) << 6)
#define GEKKZERO_FAULT_RF_CROSS_SV_CORR (UINT64_C(1) << 7)
#define GEKKZERO_FAULT_RAIM_CHI2_EXCEEDED (UINT64_C(1) << 8)
#define GEKKZERO_FAULT_SOL_SEP_DIVERGENCE (UINT64_C(1) << 9)
#define GEKKZERO_FAULT_RAIM_SYNTHETIC_LOW (UINT64_C(1) << 10)
#define GEKKZERO_FAULT_NIS_POS_GATE (UINT64_C(1) << 11)
#define GEKKZERO_FAULT_NIS_VEL_GATE (UINT64_C(1) << 12)
#define GEKKZERO_FAULT_SHADOW_CUSUM_RAMP (UINT64_C(1) << 13)
#define GEKKZERO_FAULT_IMU_BIAS_POISON (UINT64_C(1) << 14)
#define GEKKZERO_FAULT_SPECIFIC_FORCE_MISMATCH (UINT64_C(1) << 15)
#define GEKKZERO_FAULT_GYRO_COURSE_MISMATCH (UINT64_C(1) << 16)
#define GEKKZERO_FAULT_ZUPT_GNSS_CONFLICT (UINT64_C(1) << 17)
#define GEKKZERO_FAULT_BARO_VERT_MISMATCH (UINT64_C(1) << 18)
#define GEKKZERO_FAULT_TELEPORT_VELOCITY (UINT64_C(1) << 19)
#define GEKKZERO_FAULT_CELL_WIFI_CONFLICT (UINT64_C(1) << 20)
#define GEKKZERO_FAULT_GRAPH_IMPLAUSIBLE (UINT64_C(1) << 21)

typedef struct GekkZeroHandle GekkZeroHandle;

typedef struct {
    uint64_t mono_ns;
    double accel_mps2[3];         /* specific force including gravity */
    double gyro_rad_s[3];
    float die_temp_c;             /* IMU die temperature, never the CPU's; NAN if unknown */
} GekkZeroImuSample;

typedef struct {
    uint64_t mono_ns;
    double pressure_pa;           /* station pressure, not reduced to sea level */
    float ambient_temp_c;         /* outside air, e.g. from a weather service; NAN if unknown */
    float relative_humidity_pct;  /* 0..100, NAN if unknown */
} GekkZeroBaroSample;

/* Accuracies are 1-sigma. 0 and NAN mean "not reported": the engine then assumes 50 m or 2 m/s. */
typedef struct {
    uint64_t mono_ns;
    uint64_t utc_ns;              /* Unix time of the fix, 0 if unknown */
    double lat_deg;
    double lon_deg;
    double alt_ellipsoid_m;       /* WGS84 ellipsoid, not mean sea level */
    float h_acc_m;                /* negative (iOS: invalid coordinate) refuses the fix */
    float v_acc_m;                /* negative counts as not reported */
    float vel_enu_mps[3];
    float speed_acc_mps;          /* negative (iOS: invalid speed) ignores the velocity */
    uint8_t has_velocity;         /* 0 or 1 */
    uint8_t is_mock_or_simulated; /* 0 or 1 */
    uint8_t is_accessory_gnss;    /* 0 or 1 */
    float ext_time_delta_s;       /* GNSS minus trusted network UTC; NAN if unchecked, not 0 */
} GekkZeroGnssFix;

/*
 * The clock fields follow Android GnssClock. time_nanos has to advance with mono_ns, anything else is
 * reported as a clock jump: without clock data set it to mono_ns and leave the other clock fields 0.
 */
typedef struct {
    uint64_t mono_ns;
    int64_t time_nanos;
    int64_t full_bias_nanos;
    double bias_nanos;
    double bias_unc_nanos;
    double drift_ns_per_s;
    uint32_t hw_clock_discontinuity_count;
    uint8_t band_id;              /* 0..3 */
    uint8_t has_agc;              /* 0 or 1 */
    float agc_level_db;           /* NAN if absent */
    float median_cn0_resid_dbhz;  /* 0 if unknown */
    float cn0_mad_dbhz;           /* 4 if unknown */
    float cross_sv_fading_corr;   /* NAN if stationary */
    float raim_t_stat;            /* NAN if dof < 2 */
    uint16_t raim_dof;
    float sol_sep_d2;             /* NAN if unavailable */
    uint16_t sol_sep_dof;
    uint8_t osnma_status;         /* 0 = unavailable, 1 = pass, 2 = fail */
    uint16_t sv_count;
} GekkZeroRawGnssSummary;

/* Vehicle speed, e.g. from OBD-II, Android Auto or wheel encoders. */
typedef struct {
    uint64_t mono_ns;
    double speed_mps;             /* negative in reverse; skip the sample if the sign is unknown */
    double std_mps;               /* 1-sigma. 0 and NAN mean "not reported": 2 m/s is assumed */
} GekkZeroSpeedSample;

/* Coarse network position (cell or Wi-Fi). Only used to cross-check GNSS, never as a position. */
typedef struct {
    uint64_t mono_ns;
    double lat_deg;
    double lon_deg;
    float radius_m;               /* reported accuracy; the anchor is ignored if negative or NAN */
} GekkZeroCoarseAnchor;

/*
 * Until nav_mode leaves GEKKZERO_NAV_INITIALIZING there is no position: latitude and longitude are 0
 * and hpl_m and vpl_m are 1000. Check nav_mode, not integrity: a mock first fix already reports
 * GEKKZERO_INTEGRITY_CONFIRMED_SPOOF.
 */
typedef struct {
    uint64_t mono_ns;             /* the now_mono_ns passed in */
    uint64_t utc_ns;              /* counted from the last trusted fix, 0 if unknown; not a secure clock */
    double lat_deg;
    double lon_deg;
    double alt_ellipsoid_m;
    double alt_msl_m;
    double cov_enu_m2[9];         /* position covariance, row-major */
    float vel_enu_mps[3];
    float yaw_enu_rad;            /* heading of the car, counter-clockwise from east */
    float bearing_true_deg;       /* the same, clockwise from true north, 0..360 */
    float yaw_std_rad;            /* 1-sigma, up to pi while the heading is unknown */
    float hpl_m;                  /* horizontal and vertical protection levels */
    float vpl_m;
    uint8_t hpl_is_overbound;     /* 1 only while NOMINAL, and never on GEKKZERO_TIER_PVT_ONLY */
    float integrity_confidence;   /* 0..1 */
    float spoof_score;            /* 0..1 */
    uint32_t matched_tile_id;     /* this and the next three are 0: map matching is not connected yet */
    uint32_t matched_edge_id;
    float edge_progress_m;
    int8_t deck_layer;
    uint8_t integrity;            /* GEKKZERO_INTEGRITY_* */
    uint8_t nav_mode;             /* GEKKZERO_NAV_* */
    uint8_t capability_tier;      /* GEKKZERO_TIER_* */
    uint8_t continuity_break;     /* 1 if the position jumped by more than 200 m or the engine started afresh */
    uint16_t context_flags;       /* GEKKZERO_CTX_* bits */
    uint32_t observability_mask;  /* GEKKZERO_OBS_* bits */
    uint64_t active_fault_reasons; /* GEKKZERO_FAULT_* bits */
} GekkZeroPositionSolution;

/* 32-bit x86 aligns 64-bit fields to 4 bytes, so the sizes differ there (in the library as well). */
#if !defined(__i386__)
#if defined(__cplusplus) && __cplusplus >= 201103L
#define GEKKZERO_ASSERT_SIZE(type, size) static_assert(sizeof(type) == (size), #type " size mismatch")
#elif defined(__STDC_VERSION__) && __STDC_VERSION__ >= 201112L
#define GEKKZERO_ASSERT_SIZE(type, size) _Static_assert(sizeof(type) == (size), #type " size mismatch")
#endif
#endif
#ifdef GEKKZERO_ASSERT_SIZE
GEKKZERO_ASSERT_SIZE(GekkZeroImuSample, 64);
GEKKZERO_ASSERT_SIZE(GekkZeroBaroSample, 24);
GEKKZERO_ASSERT_SIZE(GekkZeroGnssFix, 72);
GEKKZERO_ASSERT_SIZE(GekkZeroRawGnssSummary, 96);
GEKKZERO_ASSERT_SIZE(GekkZeroSpeedSample, 24);
GEKKZERO_ASSERT_SIZE(GekkZeroCoarseAnchor, 32);
GEKKZERO_ASSERT_SIZE(GekkZeroPositionSolution, 200);
#undef GEKKZERO_ASSERT_SIZE
#endif

uint32_t gekkzero_abi_version(void);
GekkZeroHandle *gekkzero_engine_create(uint8_t capability_tier);
void gekkzero_engine_destroy(GekkZeroHandle *handle);

int32_t gekkzero_engine_push_imu(GekkZeroHandle *handle, const GekkZeroImuSample *sample);
int32_t gekkzero_engine_push_baro(GekkZeroHandle *handle, const GekkZeroBaroSample *sample);
int32_t gekkzero_engine_push_gnss(GekkZeroHandle *handle, const GekkZeroGnssFix *fix);
int32_t gekkzero_engine_push_raw_gnss(GekkZeroHandle *handle, const GekkZeroRawGnssSummary *summary);
int32_t gekkzero_engine_push_speed(GekkZeroHandle *handle, const GekkZeroSpeedSample *sample);
int32_t gekkzero_engine_push_coarse_anchor(GekkZeroHandle *handle, const GekkZeroCoarseAnchor *anchor);

/*
 * Samples lost since the handle was created. `refused` counts GEKKZERO_ERR_SAMPLE_REFUSED. `dropped`
 * counts samples that were accepted but never processed, because they were stamped more than 1 s ahead
 * of now_mono_ns or because more than 256 were waiting. A growing `dropped` usually means that one
 * sensor uses a different clock, or that step is called too rarely.
 */
int32_t gekkzero_engine_get_lost_samples(GekkZeroHandle *handle, uint64_t *out_refused, uint64_t *out_dropped);

int32_t gekkzero_engine_set_thermal(GekkZeroHandle *handle, uint8_t thermal_state);
/* 1 while the vehicle itself is being carried (ferry, car train, tow truck). */
int32_t gekkzero_engine_set_transit_ambiguity(GekkZeroHandle *handle, uint8_t active);

/*
 * Process the samples that are at least 60 ms old and write the current solution. Call it at your
 * output rate. Having no new samples is not an error: the last position is returned, and integrity
 * becomes GEKKZERO_INTEGRITY_JAMMED_DENIED once GNSS has been missing for 2 s.
 */
int32_t gekkzero_engine_step(GekkZeroHandle *handle, uint64_t now_mono_ns, GekkZeroPositionSolution *out_sol);
/* Like step, but processes every buffered sample. For the end of a drive or a replay. */
int32_t gekkzero_engine_flush(GekkZeroHandle *handle, uint64_t now_mono_ns, GekkZeroPositionSolution *out_sol);

#ifdef __cplusplus
}
#endif

#endif /* GEKKZERO_H */
