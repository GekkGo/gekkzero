"""Do Python and the Rust program compute the same? Compare with the digests of `gekkzero bench`.

    python reproduce_benchmark.py

The digests below are those that the Rust command line tool of engine 0.3.1 prints for seed 42 and the tier
RAW_GNSS (`cargo run --release -p gekkzero-cli -- bench`). A digest covers the positions and integrity states
of a drive bit for bit. The script prints the environment, and ends with an error if one differs.
Needs only gekkzero.
"""

import platform
import sys

import gekkzero

ENGINE = "0.3.1"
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


def main():
    print(f"gekkzero {gekkzero.__version__}, engine {gekkzero.ENGINE_VERSION} {gekkzero.ENGINE_COMMIT or ''}")
    print(f"Python {platform.python_version()} on {platform.system()} {platform.machine()}\n")
    if gekkzero.ENGINE_VERSION != ENGINE:
        sys.exit(f"the digests here are those of engine {ENGINE}")

    different = []
    for name, expected in RUST.items():
        digest = gekkzero.simulate(name, seed=42).score.digest_hex
        print(f"{name:<24}{digest}  {'same' if digest == expected else 'DIFFERENT from ' + expected}")
        if digest != expected:
            different.append(name)
    if different:
        sys.exit(f"{len(different)} of {len(RUST)} drives differ from the Rust program")
    print(f"\nall {len(RUST)} drives are the same, bit for bit")


if __name__ == "__main__":
    main()
