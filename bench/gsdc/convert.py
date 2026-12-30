"""Convert one Smartphone Decimeter Challenge phone directory and score its MCAP."""

import argparse
import bisect
import csv
import itertools
import json
import math
import statistics
import subprocess
import sys
import tempfile
from collections import Counter, deque
from decimal import Decimal, InvalidOperation
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
IMU = {"UncalAccel", "UncalGyro", "Accel", "Gyro"}
MAX_GYRO_AGE_NS = 20_000_000
MATCH_NS = 100_000_000
WGS84_A = 6378137.0
WGS84_E2 = 6.6943799901413165e-3


def integer(value):
    """Accept integral scientific notation without rounding nanoseconds via f64."""
    try:
        number = Decimal(value)
    except (InvalidOperation, TypeError) as e:
        raise ValueError(f"expected an integer, got {value!r}") from e
    if not number.is_finite() or abs(number) >= 2**64 or number != number.to_integral_value():
        raise ValueError(f"expected an integer, got {value!r}")
    return int(number)


def optional(value):
    return None if not value or value.strip().lower() in {"nan", "null"} else float(value)


def stamp(row, *, allow_zero=False):
    key = "ChipsetElapsedRealtimeNanos" if row["MessageType"] == "Raw" else "elapsedRealtimeNanos"
    value = row.get(key)
    t = integer(value) if value else None
    if t is None or t < 0 or (t == 0 and not allow_zero):
        raise ValueError(f"missing positive {key}, cannot reconstruct the phone's boot clock")
    return t


def rows(path):
    """Read either a single table or GnssLogger's interleaved, header-per-type file."""
    with path.open(encoding="utf-8-sig", newline="") as f:
        if path.suffix == ".csv":
            yield from csv.DictReader(f)
            return
        fields = {}
        for values in csv.reader(f):
            if not values:
                continue
            kind = values[0].lstrip("# ")
            if kind not in IMU and kind != "Raw":
                continue
            if values[0].startswith("#"):
                fields[kind] = ["MessageType", *map(str.strip, values[1:])]
            elif kind in fields:
                yield dict(zip(fields[kind], values))
            else:
                raise ValueError(f"missing {kind} header in {path}")


def epochs(records, skipped_zero=None):
    """Only fold consecutive satellite rows. A late fix must stay late."""

    def key(row):
        if row["MessageType"] == "Raw":
            return stamp(row, allow_zero=True), integer(row["TimeNanos"])
        return None

    seen = set()
    for epoch, group in itertools.groupby(records, key):
        if epoch is None:
            for row in group:
                if row["MessageType"] in IMU:
                    yield stamp(row), [row]
        elif epoch[0] == 0:
            # A startup epoch can span many rows and occur in both input files.
            # TimeNanos identifies that epoch but cannot replace the boot clock.
            if skipped_zero is not None:
                skipped_zero.add(epoch[1])
        else:
            if epoch in seen:
                raise ValueError(f"non-contiguous raw epoch {epoch}")
            seen.add(epoch)
            yield epoch[0], list(group)


def wls(group):
    positions = set()
    utc = integer(group[0]["utcTimeMillis"])
    if utc <= 0 or any(integer(row["utcTimeMillis"]) != utc for row in group):
        raise ValueError("missing or inconsistent UTC time in a WLS epoch")
    for row in group:
        xyz = tuple(optional(row[f"WlsPosition{a}EcefMeters"]) for a in "XYZ")
        if None not in xyz:
            positions.add(xyz)
    if len(positions) > 1:
        raise ValueError("inconsistent WLS positions in one epoch")
    if not positions:
        return None
    x, y, z = positions.pop()
    if not 6.2e6 < math.hypot(x, y, z) < 6.5e6:
        raise ValueError("invalid WLS ECEF position")
    # WGS84, as in gekkzero_core::math::ecef_to_lla.
    a, e2 = WGS84_A, WGS84_E2
    p = math.hypot(x, y)
    lat = math.atan2(z, p * (1 - e2))
    for _ in range(5):
        n = a / math.sqrt(1 - e2 * math.sin(lat) ** 2)
        lat = math.atan2(z + e2 * n * math.sin(lat), p)
    alt = p * math.cos(lat) + z * math.sin(lat) - a * math.sqrt(1 - e2 * math.sin(lat) ** 2)
    return dict(
        mono_ns=stamp(group[0]),
        utc_ns=utc * 1_000_000,
        lat_deg=math.degrees(lat),
        lon_deg=math.degrees(math.atan2(y, x)),
        alt_ellipsoid_m=alt,
        h_acc_m=None,
        v_acc_m=None,
        vel_enu_mps=[0, 0, 0],
        speed_acc_mps=None,
        has_velocity=False,
        is_mock_or_simulated=False,
        is_accessory_gnss=False,
    )


def raw_summary(group):
    first = group[0]
    satellites = {(integer(r["ConstellationType"]), integer(r["Svid"])) for r in group}
    return dict(
        mono_ns=stamp(first),
        time_nanos=integer(first["TimeNanos"]),
        full_bias_nanos=integer(first["FullBiasNanos"]),
        bias_nanos=optional(first.get("BiasNanos")),
        bias_unc_nanos=optional(first.get("BiasUncertaintyNanos")),
        drift_ns_per_s=optional(first.get("DriftNanosPerSecond")),
        hw_clock_discontinuity_count=integer(first["HardwareClockDiscontinuityCount"]),
        band_id=0,
        sv_count=len(satellites),
        has_agc=False,
        median_cn0_resid_dbhz=None,
        cn0_mad_dbhz=None,
        raim_dof=0,
        sol_sep_dof=0,
        osnma_status=0,
    )


def vector(row):
    kind = row["MessageType"]
    if "MeasurementX" in row:
        value, correction = "Measurement{}", "Bias{}"
    elif kind.endswith("Accel"):
        value, correction = kind + "{}Mps2", "Bias{}Mps2"
    else:
        value, correction = kind + "{}RadPerSec", "Drift{}RadPerSec"
    result = []
    for axis in "XYZ":
        bias = optional(row.get(correction.format(axis))) if kind.startswith("Uncal") else None
        result.append(float(row[value.format(axis)]) - (bias or 0.0))
    return result


def merge(gnss, imu):
    """Interleave file heads by time, retaining even out-of-order rows within each file."""
    heads = [next(gnss, None), next(imu, None)]
    while any(heads):
        i = min((i for i in (0, 1) if heads[i]), key=lambda i: heads[i][0])
        yield heads[i]
        heads[i] = next((gnss, imu)[i], None)


def events(drive, merge_by_time, counts):
    device = drive / "device_gnss.csv"
    skipped_zero = set()
    gnss = epochs(rows(device), skipped_zero)
    if merge_by_time:
        log = drive / "device_imu.csv"
        stream = merge(gnss, epochs(rows(log))) if log.exists() else gnss
    else:
        log = drive / "supplemental" / "gnss_log.txt"
        if not log.exists():
            log = drive / "gnss_log.txt"
        if not log.exists():
            raise ValueError("need gnss_log.txt for arrival order, or opt in to --merge-by-time")
        fixes = {(t, integer(g[0]["TimeNanos"])): wls(g) for t, g in gnss}
        stream = epochs(rows(log), skipped_zero)

    # Some logs contain both calibrated and uncalibrated samples of the same sensor.
    kinds = set()
    if log.exists():
        with log.open(encoding="utf-8-sig") as f:
            kinds = {line.partition(",")[0] for line in f if not line.startswith("#")}
    accel = "Accel" if "Accel" in kinds else "UncalAccel"
    gyro = "Gyro" if "Gyro" in kinds else "UncalGyro"
    last_gyro = None
    for t, group in stream:
        row = group[0]
        kind = row["MessageType"]
        if kind == "Raw":
            raw = raw_summary(group)
            yield {"RawGnss": raw}
            fix = wls(group) if merge_by_time else fixes.get((t, raw["time_nanos"]))
            if fix is not None:
                yield {"Gnss": fix}
            else:
                counts["no_wls"] += 1
        elif kind == gyro:
            last_gyro = t, vector(row)
        elif kind == accel:
            if last_gyro is None or not 0 <= t - last_gyro[0] <= MAX_GYRO_AGE_NS:
                counts["unpaired_accel"] += 1
                continue
            yield {"Imu": dict(mono_ns=t, accel_mps2=vector(row), gyro_rad_s=last_gyro[1])}
    if skipped_zero:
        counts["skipped_zero_raw_epochs"] = len(skipped_zero)


def horizontal_m(lat, lon, ref_lat, ref_lon):
    """Local east/north distance on WGS84 for nearby positions, ignoring height."""
    phi = math.radians(ref_lat)
    w = math.sqrt(1 - WGS84_E2 * math.sin(phi) ** 2)
    east = math.radians(math.remainder(lon - ref_lon, 360)) * math.cos(phi) * WGS84_A / w
    north = math.radians(lat - ref_lat) * WGS84_A * (1 - WGS84_E2) / w**3
    return math.hypot(east, north)


def score(truth, solutions):
    reference = {}
    for row in truth:
        utc = integer(row["UnixTimeMillis"]) * 1_000_000
        lat, lon = float(row["LatitudeDegrees"]), float(row["LongitudeDegrees"])
        if utc in reference or not (-90 <= lat <= 90 and -180 <= lon <= 180):
            raise ValueError(f"duplicate or invalid reference epoch {utc}")
        reference[utc] = lat, lon
    times = sorted(reference)
    matched = {}
    # Replay may flush another solution at the final timestamp. Keep the last one.
    for _, group in itertools.groupby(solutions, lambda row: row["mono_ns"]):
        solution = deque(group, maxlen=1).pop()
        utc = int(solution["utc_ns"])
        i = bisect.bisect_left(times, utc)
        neighbours = times[max(0, i - 1) : i + 1]
        if not neighbours:
            continue
        nearest = min(neighbours, key=lambda t: abs(t - utc))
        delta = abs(nearest - utc)
        if delta <= MATCH_NS and (nearest not in matched or delta < matched[nearest][0]):
            matched[nearest] = delta, solution
    errors = []
    covered = flagged = flagged_covered = 0
    for t, (_, s) in matched.items():
        error = horizontal_m(float(s["lat_deg"]), float(s["lon_deg"]), *reference[t])
        hpl = float(s["hpl_m"])
        if not math.isfinite(error) or not math.isfinite(hpl) or hpl < 0:
            raise ValueError(f"invalid solution at {t}")
        errors.append(error)
        covered += error <= hpl
        if s["overbound"] == "true":
            flagged += 1
            flagged_covered += error <= hpl
    n = len(errors)
    # Offsets are the absolute time differences of the final matches, in milliseconds.
    # They show timing closeness only; they cannot measure position accuracy.
    offsets = [delta / 1_000_000 for delta, _ in matched.values()]
    return dict(
        matched=n,
        reference=len(times),
        rms_m=math.sqrt(math.fsum(e * e for e in errors) / n) if n else None,
        max_m=max(errors, default=None),
        hpl_covered=covered,
        hpl_fraction=covered / n if n else None,
        overbound=flagged,
        overbound_covered=flagged_covered,
        overbound_fraction=flagged_covered / flagged if flagged else None,
        offset=dict(
            median_abs_ms=statistics.median(offsets) if offsets else None,
            max_abs_ms=max(offsets, default=None),
            unmatched_reference=len(times) - n,
        ),
    )


def convert(drive, output, merge_by_time=False, runner=None):
    if output.exists():
        raise ValueError(f"output already exists: {output}")
    counts = Counter()
    order = "merged by time" if merge_by_time else "logger arrival"
    with tempfile.TemporaryDirectory(dir=output.resolve().parent) as work:
        tmp = Path(work)
        log, trace = tmp / "events.jsonl", tmp / "drive.mcap"
        with log.open("w", encoding="utf-8") as f:
            for event in events(drive, merge_by_time, counts):
                counts.update(event.keys())
                print(json.dumps(event, allow_nan=False, separators=(",", ":")), file=f)
        if not counts["Gnss"]:
            reason = "no WLS fixes matched raw epochs on the boot clock"
            if skipped := counts["skipped_zero_raw_epochs"]:
                unit = "epoch" if skipped == 1 else "epochs"
                reason += f" (skipped {skipped} Raw {unit} with a zero timestamp)"
            raise ValueError(reason)
        if not counts["Imu"]:
            print("Warning: no paired IMU samples, GNSS-only replay", file=sys.stderr)
        cmd = (
            [str(runner.resolve())]
            if runner
            else [
                "cargo",
                "run",
                "--release",
                "--locked",
                "-p",
                "gekkzero-replay",
                "--example",
                "gsdc",
                "--",
            ]
        )
        with (tmp / "solutions.csv").open("w+", newline="") as sol:
            mode = "gsdc-merged" if merge_by_time else "gsdc"
            subprocess.run([*cmd, log, trace, mode], cwd=ROOT, stdout=sol, check=True)
            sol.seek(0)
            truth = drive / "ground_truth.csv"
            metrics = score(rows(truth) if truth.exists() else (), csv.DictReader(sol))
            if not metrics["matched"]:
                print("Warning: no matched ground truth, metrics unavailable", file=sys.stderr)
        trace.replace(output)
    return {"order": order, "events": dict(counts), **metrics}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("drive", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument(
        "--merge-by-time", action="store_true", help="approximate order from split CSVs"
    )
    parser.add_argument("--runner", type=Path, help="prebuilt gsdc Rust example")
    args = parser.parse_args()
    try:
        report = convert(args.drive, args.output, args.merge_by_time, args.runner)
    except (ValueError, OSError, KeyError, subprocess.CalledProcessError) as exc:
        parser.error(str(exc))
    print(json.dumps(report, indent=2, allow_nan=False))
