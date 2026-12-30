"""What the Python layer costs, compared with the Rust engine alone.

    PYO3_BUILD_EXTENSION_MODULE=1 cargo build --locked --release --example reference
    python benchmarks/overhead.py [RECORDING.mcap]

Without a recording it uses simulated city drives, one after the other: about 13 minutes of
100 Hz IMU data. Prints the median and the range of several runs. Close other
programs first, and only compare numbers from the same machine.
"""

import argparse
import platform
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import gekkzero

REFERENCE = Path(__file__).resolve().parents[1] / "target/release/examples/reference"


def long_drive(minutes=13):
    """The same city drive again and again, with a clock that keeps running."""
    drive = gekkzero.simulate("city").events
    length = drive[-1].mono_ns - drive[0].mono_ns + 10**7
    events = []
    lap = 0
    while lap * length < minutes * 60 * 10**9:
        for e in drive:
            if isinstance(e, gekkzero.ImuSample):
                e = gekkzero.ImuSample(e.mono_ns + lap * length, e.accel_mps2, e.gyro_rad_s)
            elif isinstance(e, gekkzero.GnssFix):
                fix = {"h_acc_m": e.h_acc_m, "v_acc_m": e.v_acc_m, "speed_acc_mps": e.speed_acc_mps}
                place = (e.lat_deg, e.lon_deg, e.alt_ellipsoid_m)
                t = e.mono_ns + lap * length
                e = gekkzero.GnssFix(t, *place, vel_enu_mps=e.vel_enu_mps, utc_ns=t, **fix)
            elif isinstance(e, gekkzero.BaroSample):
                e = gekkzero.BaroSample(e.mono_ns + lap * length, e.pressure_pa, ambient_temp_c=45.0)
            else:
                continue
            events.append(e)
        lap += 1
    return gekkzero.Events(events)


def step_by_step(events):
    """What a program does that gets one measurement at a time."""
    engine = gekkzero.Engine()
    push, step = engine.push, engine.step
    for event in events:
        push(event)
        if type(event) is gekkzero.ImuSample:
            step(event.mono_ns)


def read_fields(solutions):
    for s in solutions:
        s.lat_deg, s.lon_deg, s.hpl_m, s.integrity  # noqa: B018


def measure(name, action, count, repeat):
    times = []
    for _ in range(repeat):
        start = time.perf_counter()
        action()
        times.append(time.perf_counter() - start)
    report(name, times, count)


def report(name, times, count):
    median = statistics.median(times)
    spread = f"{min(times) * 1e3:.0f} to {max(times) * 1e3:.0f}"
    print(f"{name:<44} {median * 1e3:>8.1f} {spread:>14} {median / count * 1e6:>9.2f}")


def main():
    parser = argparse.ArgumentParser(description="What the Python layer costs.")
    parser.add_argument("recording", nargs="?")
    parser.add_argument("--repeat", type=int, default=7)
    args = parser.parse_args()
    rustc = subprocess.run(["rustc", "--version"], capture_output=True, text=True).stdout.strip()
    print(f"{platform.platform()}, Python {platform.python_version()}, {rustc}")
    print(f"gekkzero {gekkzero.__version__}, engine {gekkzero.ENGINE_VERSION} {gekkzero.ENGINE_COMMIT or ''}")
    with tempfile.TemporaryDirectory() as folder:
        path = args.recording or str(Path(folder) / "drive.mcap")
        if args.recording is None:
            gekkzero.write_mcap(path, long_drive())
        events = gekkzero.read_events(path)
        result = gekkzero.replay(events, capability_tier="pvt-only")
        n, solutions = len(events), result.solutions
        print(f"{n} events, {len(solutions)} solutions, {args.repeat} runs each\n")
        print(f"{'':<44} {'median ms':>8} {'range ms':>14} {'us each':>9}")
        if REFERENCE.exists():
            command = [str(REFERENCE), "time", path, "0", str(args.repeat)]
            lines = subprocess.check_output(command, text=True).splitlines()
            rows = [[float(v) for v in line.split()] for line in lines]
            report("Rust: read the file", [r[0] for r in rows], n)
            report("Rust: replay", [r[1] for r in rows], n)
        else:
            print("(no Rust reference, see the top of this file)", file=sys.stderr)
        runs = args.repeat
        measure("Python: read_events", lambda: gekkzero.read_events(path), n, runs)
        measure("Python: replay", lambda: gekkzero.replay(events, capability_tier="pvt-only"), n, runs)
        in_python = list(events)
        measure("Python: push and step, event by event", lambda: step_by_step(in_python), n, runs)
        measure("create a Python object per event", lambda: list(events), n, runs)
        count = len(solutions)
        measure("read 4 fields of every solution", lambda: read_fields(solutions), count, runs)
        measure("to_records", result.to_records, count, min(runs, 3))
        for method in ("to_numpy", "to_dataframe"):
            try:
                measure(method, getattr(result, method), count, runs)
            except ImportError as e:
                print(f"{method}: {e}")


if __name__ == "__main__":
    main()
