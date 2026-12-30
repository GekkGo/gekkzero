"""Run the engine over a recording and show when its trust in GNSS changed.

    python replay_recording.py drive.mcap      # or drive.jsonl, drive.jsonl.gz

Without a file it records a simulated spoofing attack first. Needs only gekkzero.
"""

import sys
import tempfile
from pathlib import Path

import gekkzero


def show(path):
    events = gekkzero.read_events(path)
    print(", ".join(f"{n} {name}" for name, n in events.counts().items()))

    result = gekkzero.replay(events)
    print(f"{len(result.solutions)} solutions, tier {result.capability_tier}")
    print(f"{result.refused} events refused, {result.dropped} dropped\n")

    for change in gekkzero.integrity_changes(result.solutions):
        s = change.solution
        print(f"{change.seconds:>7.1f} s  {s.integrity:<21} {s.hpl_m:>7.1f} m  {s.fault_reasons}")


def main():
    if len(sys.argv) > 1:
        show(sys.argv[1])
        return
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "simulated.mcap"
        gekkzero.write_mcap(path, gekkzero.simulate("teleport_spoof").events, name="simulated attack")
        show(path)


if __name__ == "__main__":
    main()
