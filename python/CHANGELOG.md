# Changelog of the Python package

The Python package has its own version. Each entry names the engine that it contains. The changes of the engine are in
the [changelog of GekkZero](https://github.com/GekkGo/gekkzero/blob/main/CHANGELOG.md).

## [0.1.0] - 2027-01-01

The first version. It contains the engine 0.3.1.

### Added
- `replay`, `read_events` and `write_mcap` for recordings in MCAP and JSON Lines, also compressed with gzip.
- `Engine` for live measurements: IMU, GNSS, barometer, magnetometer, speed and raw GNSS summaries.
- `simulate` with the nine drives of the Rust benchmark, their ground truth and scores.
- Solutions with typed states and fault flags. Latitude and longitude are NaN while there is no position.
- Export to dicts, NumPy and pandas. The last two are optional.
- `gekkzero.recordings` for exports of the GekkGo test app (provisional).

### Known limitations
- After a GNSS outage, a signal that returns at a wrong position can be reported as `NOMINAL` with a radius that does not reach the true position.
- A spoofing alarm can last for minutes while GNSS keeps giving fixes ([#107](https://github.com/GekkGo/gekkzero/issues/107)).
- The other limits of engine 0.3.1 are in the [changelog of GekkZero](https://github.com/GekkGo/gekkzero/blob/main/CHANGELOG.md#031---2026-12-31).
