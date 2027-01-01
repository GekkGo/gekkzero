"""Write the positions of a drive to a CSV file, what is needed to compute them again beside it, and the
measurements they were computed from.

    python export_results.py [FOLDER]

Needs only gekkzero. With pandas, `result.to_dataframe()` gives the same table in memory.
"""

import csv
import hashlib
import json
import sys
from pathlib import Path

import gekkzero


def main():
    folder = Path(sys.argv[1] if len(sys.argv) > 1 else ".")
    drive = gekkzero.simulate("city", seed=7)
    recording = folder / "recording.mcap"
    gekkzero.write_mcap(recording, drive.events, name="simulated city drive")
    result = gekkzero.replay(recording)
    # The same file gives the same numbers, also in another process.
    again = gekkzero.replay(recording)
    assert [s.hpl_m for s in again.solutions] == [s.hpl_m for s in result.solutions]

    # One solution per second is enough here: every hundredth.
    solutions = result.solutions[::100]
    with open(folder / "positions.csv", "w", newline="", encoding="utf-8") as file:
        writer = csv.DictWriter(file, fieldnames=solutions[0].to_dict())
        writer.writeheader()
        writer.writerows(s.to_dict() for s in solutions)

    origin = {
        "data": "simulated",
        "scenario": drive.scenario,
        "seed": drive.seed,
        "recording_sha256": hashlib.sha256(recording.read_bytes()).hexdigest(),
        "capability_tier": str(result.capability_tier),
        "gekkzero": gekkzero.__version__,
        "engine": gekkzero.ENGINE_VERSION,
        "engine_commit": gekkzero.ENGINE_COMMIT,
    }
    (folder / "positions.json").write_text(json.dumps(origin, indent=2) + "\n", "utf-8")
    print(f"wrote {len(solutions)} rows to {folder / 'positions.csv'}")


if __name__ == "__main__":
    main()
