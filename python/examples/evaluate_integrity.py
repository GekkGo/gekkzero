"""How often does the engine's report agree with the truth? Synthetic drives with a known true position.

    python evaluate_integrity.py [FOLDER]

Runs drives without interference and drives with synthetic anomalies over several seeds, and counts, for
each drive: how often the engine raised a spoofing alarm, and how often the true horizontal error was larger
than the protection level. The count is made here, from the solutions and the true positions, and not taken
from the engine's own score. With a FOLDER, the rows are also written to `integrity.csv`.

The anomalies are computed. They are not recordings of real attacks, and a few seeds of a simulation say
nothing about how often this happens on a road. Needs only gekkzero.
"""

import csv
import sys
from pathlib import Path

import gekkzero

BENIGN = ("highway", "multipath", "city")
ANOMALIES = ("jammer", "teleport_spoof", "slow_spoof")
SEEDS = range(1, 6)
ALARMS = (gekkzero.IntegrityState.SUSPECT_SPOOF, gekkzero.IntegrityState.CONFIRMED_SPOOF)


def evaluate(scenario, seed):
    drive = gekkzero.simulate(scenario, seed=seed)
    pairs = list(zip(drive.solutions, drive.horizontal_errors_m, strict=True))
    outside = [(s, error) for s, error in pairs if error > s.hpl_m]
    return {
        "drive": scenario,
        "seed": seed,
        "anomaly": scenario in ANOMALIES,
        "provenance": "synthetic",
        "engine_version": gekkzero.ENGINE_VERSION,
        "samples": len(pairs),
        "alarms": sum(s.integrity in ALARMS for s, _ in pairs),
        "outside_radius": len(outside),
        "nominal_outside_radius": sum(s.integrity == gekkzero.IntegrityState.NOMINAL for s, _ in outside),
        "max_error_m": round(max(error for _, error in pairs), 2),
    }


def main():
    destination = None
    if len(sys.argv) > 1:
        destination = Path(sys.argv[1]) / "integrity.csv"
        if destination.exists():
            sys.exit(f"{destination} already exists; remove it or pick another folder")

    rows = [evaluate(scenario, seed) for scenario in (*BENIGN, *ANOMALIES) for seed in SEEDS]

    print(f"engine {gekkzero.ENGINE_VERSION}, seeds {SEEDS.start} to {SEEDS.stop - 1}, synthetic data")
    print(
        f"{'drive':<16}{'anomaly':<9}{'samples':>8}{'alarms':>8}{'outside':>9}{'NOMINAL':>9}{'max error':>11}"
    )
    for scenario in (*BENIGN, *ANOMALIES):
        group = [row for row in rows if row["drive"] == scenario]
        total = {
            key: sum(row[key] for row in group)
            for key in ("samples", "alarms", "outside_radius", "nominal_outside_radius")
        }
        print(
            f"{scenario:<16}{'yes' if scenario in ANOMALIES else 'no':<9}{total['samples']:>8}"
            f"{total['alarms']:>8}{total['outside_radius']:>9}{total['nominal_outside_radius']:>9}"
            f"{max(row['max_error_m'] for row in group):>9.1f} m"
        )
    print("\noutside: samples whose true error exceeded hpl_m. NOMINAL: those of them reported as NOMINAL.")

    if destination is not None:
        # "x" refuses to overwrite a file that appeared during the run.
        with open(destination, "x", newline="", encoding="utf-8") as file:
            writer = csv.DictWriter(file, fieldnames=rows[0])
            writer.writeheader()
            writer.writerows(rows)


if __name__ == "__main__":
    main()
