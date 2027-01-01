"""Do Python and the Rust program compute the same? Compare with the digests of `gekkzero bench`.

    python reproduce_benchmark.py
    python reproduce_benchmark.py --report report.json

The digests below are those that the Rust command line tool of engine 0.3.1 prints for seed 42 and the tier
RAW_GNSS (`cargo run --release -p gekkzero-cli -- bench`). A digest covers the positions and integrity states
of a drive bit for bit. The script prints the environment, and ends with an error if one differs.
With ``--report``, it also writes a JSON report of the expected and observed digests and the environment,
even when it ends with an error.
Needs only gekkzero.
"""

import argparse
import json
import platform
import sys
from pathlib import Path

import gekkzero

ENGINE = "0.3.1"
SEED = 42
TIER = "raw-gnss"
RUST = {
    "clean_highway": "d2f9f8dea8e6c87a",
    "dubai_marina_multipath": "164fc0afa301f1ce",
    "shindagha_tunnel_60s": "5132cb9e76f43e84",
    "spoof_teleport_5km": "30aa037d8d303fc8",
    "spoof_frog_boil_2mps": "68e693da7a5d90b0",
    "broadband_jammer": "57c82ea58c77ba54",
    "urban_stop_and_go": "85d4df4a68b76a1c",
    "urban_portrait_mount": "7ece33c26e4f8955",
    "urban_app_suspended": "c265af5e1ce90cf2",
}


def build_report(drives: list[dict[str, object]], problem: str | None) -> dict[str, object]:
    return {
        "ok": problem is None,
        "problem": problem,
        "seed": SEED,
        "tier": TIER,
        "package_version": gekkzero.__version__,
        "engine_version": gekkzero.ENGINE_VERSION,
        "reference_engine_version": ENGINE,
        "engine_commit": gekkzero.ENGINE_COMMIT,
        "platform": {
            "python": platform.python_version(),
            "system": platform.system(),
            "machine": platform.machine(),
            "platform": platform.platform(),
        },
        "drives": drives,
    }


def main(argv: list[str] | None = None) -> None:
    parser = argparse.ArgumentParser(
        description="Compare the digests of simulated drives with the Rust engine."
    )
    parser.add_argument("--report", type=Path, metavar="PATH", help="also write a JSON report to PATH")
    args = parser.parse_args(argv)

    print(f"gekkzero {gekkzero.__version__}, engine {gekkzero.ENGINE_VERSION} {gekkzero.ENGINE_COMMIT or ''}")
    print(f"Python {platform.python_version()} on {platform.system()} {platform.machine()}\n")

    drives: list[dict[str, object]] = []
    problem: str | None = None
    if gekkzero.ENGINE_VERSION != ENGINE:
        problem = f"the digests here are those of engine {ENGINE}"
    else:
        for name, expected in RUST.items():
            try:
                digest = gekkzero.simulate(name, seed=SEED, capability_tier=TIER).score.digest_hex
            except Exception as exc:  # keep the report, even when the engine fails
                problem = f"simulate failed for {name}: {exc}"
                break
            print(f"{name:<24}{digest}  {'same' if digest == expected else 'DIFFERENT from ' + expected}")
            drives.append(
                {
                    "scenario": name,
                    "expected_digest": expected,
                    "observed_digest": digest,
                    "match": digest == expected,
                }
            )
        if problem is None:
            different = [d["scenario"] for d in drives if not d["match"]]
            if different:
                problem = f"{len(different)} of {len(RUST)} drives differ from the Rust program"
            else:
                print(f"\nall {len(RUST)} drives are the same, bit for bit")

    if args.report is not None:
        report = build_report(drives, problem)
        args.report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    if problem is not None:
        sys.exit(problem)


if __name__ == "__main__":
    main()
