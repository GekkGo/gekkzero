# Changelog of the Python package

The Python package has its own version. Each entry names the engine that it contains. The changes of the engine are in
the [changelog of GekkZero](https://github.com/GekkGo/gekkzero/blob/main/CHANGELOG.md).

## [0.1.0] - Unreleased

The first version. It contains the engine 0.3.0 with the later changes on `main`.

### Added
- `replay`, `read_events` and `write_mcap` for recordings in MCAP and JSON Lines, also compressed with gzip.
- `Engine` for live measurements: IMU, GNSS, barometer, magnetometer, speed and raw GNSS summaries.
- `simulate` with the nine drives of the Rust benchmark, their ground truth and scores.
- Solutions with typed states and fault flags. Latitude and longitude are NaN while there is no position.
- Export to dicts, NumPy and pandas. The last two are optional.
- `gekkzero.recordings` for exports of the GekkGo test app (provisional).
