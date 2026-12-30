# Replay a Smartphone Decimeter Challenge drive

From the repository root, with Python 3.10+ (standard library) and Rust, try the
synthetic phone directory first. The output path must be new.

```sh
python3 bench/gsdc/convert.py bench/gsdc/fixture example.mcap
cargo run --release -p gekkzero-cli -- inspect-mcap example.mcap
cargo run --release -p gekkzero-cli -- replay example.mcap
python3 -m unittest discover -s bench/gsdc
```

The example has four IMU events, three raw summaries and three fixes. The first
fix arrives 10 ms behind an IMU sample. The synthetic phone lies on the equator
3 m west of the reference. Expect three matches, horizontal RMS and maximum
of 3 m and three errors inside the reported HPL. This is a conversion check.

## Use your own data

Point the script at **one phone** in a [GSDC drive](https://www.kaggle.com/competitions/smartphone-decimeter-2023/data).
Keep the source data and traces private. They contain precise times and locations.

```sh
python3 bench/gsdc/convert.py TRAIN/DRIVE/PHONE drive.mcap
```

- In the default mode, the [GnssLogger](https://github.com/google/gps-measurement-tools/blob/master/LOGGING_FORMAT.md)
  file `supplemental/gnss_log.txt` (or `gnss_log.txt`) determines arrival order.
  Each contiguous Raw block gives a clock summary and distinct constellation/SVID
  count. A matching `device_gnss.csv` WLS position follows the summary. The join
  requires both the same boot timestamp and the same `TimeNanos`. Unmatched
  summaries stay in the trace. No satellite measurements are synthesized.
- If only `device_imu.csv` and `device_gnss.csv` are available, opt in with
  `--merge-by-time`. This interleaves the heads of the two files by boot time
  (GNSS first on ties) and keeps each file's order. The original order **between**
  files cannot be recovered. MCAP scenario metadata says `gsdc-merged` in this
  mode and `gsdc` in logger order. With just `device_gnss.csv`, the same option
  replays GNSS in file order and warns that there are no paired IMU samples.
- A Raw epoch with `ChipsetElapsedRealtimeNanos` equal to zero is skipped in
  both modes. The report counts each distinct skipped `TimeNanos` once in
  `events.skipped_zero_raw_epochs`, even across several satellite rows or both
  files. If no usable WLS fix remains, conversion fails without writing a trace.
  Missing and negative clocks and zero IMU timestamps remain errors. No UTC
  or GPS clock is substituted. Prefer the logger for exact clock fields
  if a spreadsheet rounded the CSV. The converter never sorts the trace.
- Each accelerometer sample uses the last gyro received if its timestamp is
  between 0 and 20 ms earlier, inclusive. Other accelerometer samples are counted
  as unpaired. Android axes, gravity, m/s² and rad/s are retained. Each sensor
  uses the calibrated stream when present, otherwise its uncalibrated measurements
  minus available per-axis bias or drift. A GNSS-only replay issues a warning.
- The converter uses the supplied WLS ECEF solution, transformed to WGS84.
  It supplies no velocity or accuracy estimate. The engine applies its unknown
  accuracy fallback. RF residuals, AGC, RAIM and solution separation are
  unavailable. A raw summary cannot replace a per-satellite observation file.

The Python script sends JSONL events to the `gsdc` Rust example, which writes
`gekkzero.v1.raw`, reads it back, checks event types and timestamps in file order
and calls `replay_events` at the raw tier. Refused and dropped counts go to stderr.
For repeated runs, build once with `cargo build --release -p gekkzero-replay --example gsdc`
and pass `--runner target/release/examples/gsdc`.

## Read the score

Only the scoring step reads `ground_truth.csv`. Each initialized, UTC-anchored
solution is assigned to the nearest `UnixTimeMillis` within 100 ms. Keep the last
solution on a repeated replay timestamp and the closest match per reference
epoch. There is no interpolation. Compare `matched` with `reference` before
interpreting the results. Gaps can change which parts of a drive are scored.

The horizontal RMS and maximum use local WGS84 east/north distances in metres.
`hpl_fraction` counts errors within the reported horizontal protection level
over all matches. `overbound_fraction` uses only the subset where the engine set
`hpl_is_overbound`. Both are empirical fractions. In particular, missing
receiver accuracies can make the radii very wide. Neither fraction certifies a
protection level. Empty denominators and unavailable errors are JSON `null`.
Without a reference file, the trace is still written and the metrics are unavailable.

`offset` describes the final matches: `median_abs_ms` and `max_abs_ms` are absolute
time differences from the reference epochs in milliseconds, and `unmatched_reference`
counts reference epochs without a match. Small offsets only show that the timestamps
are close. They do not measure position accuracy. Missing values are JSON `null`.
