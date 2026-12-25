/*
 * Smallest complete integration: push samples as they arrive, step at the output rate.
 * The "sensors" are a car driving east at 20 m/s that enters a tunnel after 10 s.
 *
 *   cargo build --release -p gekkzero-ffi
 *   cc -std=c11 -Icrates/gekkzero-ffi/include crates/gekkzero-ffi/examples/basic.c \
 *      target/release/libgekkzero_ffi.a -lm -lpthread -ldl -o basic && ./basic
 */
#include <math.h>
#include <stdio.h>
#include <string.h>

#include "gekkzero.h"

#define MS UINT64_C(1000000)

static GekkZeroImuSample read_imu(uint64_t now) {
    GekkZeroImuSample s;
    memset(&s, 0, sizeof(s));
    s.mono_ns = now;
    s.accel_mps2[2] = 9.79;
    s.die_temp_c = NAN;
    return s;
}

static GekkZeroGnssFix read_gnss(uint64_t now, double seconds) {
    GekkZeroGnssFix f;
    memset(&f, 0, sizeof(f));
    f.mono_ns = now;
    f.lat_deg = 25.2;
    f.lon_deg = 55.27 + 20.0 * seconds / 100800.0;
    f.alt_ellipsoid_m = -17.2;
    f.h_acc_m = 3.0f;
    f.v_acc_m = 5.0f;
    f.vel_enu_mps[0] = 20.0f;
    f.speed_acc_mps = 0.4f;
    f.has_velocity = 1;
    f.ext_time_delta_s = NAN;
    return f;
}

/* Returns 0 if the engine can go on. A refused sample is worth a log line, not an abort. */
static int check(int32_t rc, const char *what) {
    if (rc == GEKKZERO_ERR_SAMPLE_REFUSED) {
        fprintf(stderr, "%s: sample refused\n", what);
        return 0;
    }
    if (rc != GEKKZERO_OK) {
        fprintf(stderr, "%s: error %d\n", what, (int)rc);
    }
    return rc != GEKKZERO_OK;
}

int main(void) {
    const uint64_t start = 1000 * MS;
    GekkZeroPositionSolution sol;
    uint64_t refused = 0, dropped = 0;
    int failed = 0;
    int tick;

    if (gekkzero_abi_version() != GEKKZERO_ABI_VERSION) {
        fprintf(stderr, "gekkzero.h does not belong to this library\n");
        return 1;
    }
    /* On iOS use GEKKZERO_TIER_PVT_ONLY: there is no raw GNSS data. */
    GekkZeroHandle *engine = gekkzero_engine_create(GEKKZERO_TIER_RAW_GNSS);
    if (!engine) {
        return 1;
    }
    memset(&sol, 0, sizeof(sol));

    for (tick = 0; tick <= 1500 && !failed; tick++) {
        uint64_t now = start + (uint64_t)tick * 10 * MS;
        GekkZeroImuSample imu = read_imu(now);
        failed |= check(gekkzero_engine_push_imu(engine, &imu), "imu");
        if (tick % 100 == 0 && tick < 1000) {
            GekkZeroGnssFix fix = read_gnss(now, tick * 0.01);
            failed |= check(gekkzero_engine_push_gnss(engine, &fix), "gnss");
        }
        failed |= check(gekkzero_engine_step(engine, now, &sol), "step");

        if (tick % 100 == 0 && sol.nav_mode != GEKKZERO_NAV_INITIALIZING) {
            printf("%4.1f s  %.6f %.6f  +-%.1f m  integrity %u%s\n", tick * 0.01, sol.lat_deg,
                   sol.lon_deg, sol.hpl_m, (unsigned)sol.integrity,
                   sol.integrity == GEKKZERO_INTEGRITY_JAMMED_DENIED ? " (no GNSS)" : "");
        }
    }

    failed |= check(gekkzero_engine_get_lost_samples(engine, &refused, &dropped), "lost samples");
    printf("%u samples refused, %u dropped\n", (unsigned)refused, (unsigned)dropped);
    gekkzero_engine_destroy(engine);
    engine = NULL;

    /* 5 s into the tunnel the position is still good, and the engine says that GNSS is gone. */
    return failed || refused + dropped != 0 || fabs(sol.lon_deg - 55.27 - 300.0 / 100800.0) > 1e-4 ||
           sol.integrity != GEKKZERO_INTEGRITY_JAMMED_DENIED;
}
