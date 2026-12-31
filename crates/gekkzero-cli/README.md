# gekkzero-cli

Part of [GekkZero](https://github.com/GekkGo/gekkzero), a positioning engine that checks GNSS against motion
sensors. This crate installs the command `gekkzero`, which scores the engine on simulated drives and
records, inspects and replays sensor traces.

```sh
cargo install --locked gekkzero-cli
```

```sh
gekkzero bench --verify-determinism           # nine simulated drives, everything twice
gekkzero record-mcap --out tunnel.mcap        # write a simulated trace
gekkzero record-mcap --events drive.jsonl     # or one of your own, one JSON object per line
gekkzero inspect-mcap tunnel.mcap             # events and rate per sensor
gekkzero inspect-mcap tunnel.mcap --timing    # timestamp gaps and out-of-order samples
gekkzero replay tunnel.mcap                   # when and why the trust state changed
gekkzero --help
```

`--timing` adds a second table. Each sample is compared with the previous arrival of the same sensor kind.
`Equal` counts repeated timestamps and `Backwards` counts decreases. `Max_gap_ns` is the largest positive
step in nanoseconds, or `-` if there was none. For example, timestamps of 100, 100, 90 and 130 ns give
one repeat, one backwards step and a 40 ns gap.

How to log a drive as JSON lines is in
[CONTRIBUTING.md](https://github.com/GekkGo/gekkzero/blob/main/CONTRIBUTING.md#recording-a-trace). A trace holds exact positions and times, so check it before
you share it.

To use the engine in a program, use the library [`gekkzero`](https://crates.io/crates/gekkzero). This crate has no
library and no features.

## Limits

`bench` runs simulations, whose sensors are cleaner than those of a phone. Its times depend on your machine, its
errors and digests do not. Results on recorded drives are in the
[repository](https://github.com/GekkGo/gekkzero#on-recorded-drives).

## License

[Apache-2.0](https://github.com/GekkGo/gekkzero/blob/main/LICENSE-APACHE) or [MIT](https://github.com/GekkGo/gekkzero/blob/main/LICENSE-MIT), at your option.
