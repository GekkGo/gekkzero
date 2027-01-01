# GekkZero for Python

GekkZero turns satellite fixes and motion sensors into positions, and checks how far the satellites can be trusted. In a tunnel it continues on the motion sensors. When a fix looks false it refuses it. Every position comes with a radius for how far off it may be.

This package runs the [GekkZero](https://github.com/GekkGo/gekkzero) engine, which is written in Rust, inside Python. Nothing is computed a second time in Python, and the tests check that both give the same numbers. It has no required dependencies.

Use it to

- replay a recorded drive and see where the engine stopped trusting GNSS,
- try out tunnels, jammers and spoofing on simulated drives with a known true position,
- feed your own sensors to the engine, one measurement at a time.

> **Status: alpha, for research and evaluation.** The interface may still change between minor versions. GekkZero is not certified for navigation or for safety, and it cannot detect every false signal.
>
> Two known problems of engine 0.3.1 matter for any result you report:
>
> - **After a GNSS outage, a false position can be trusted.** A signal that returns in the wrong place can be reported as `NOMINAL`, with a radius that does not reach the true position.
> - **A spoofing alarm can last for minutes while GNSS keeps giving fixes.** In one recording from one phone in a car the engine stayed in `CONFIRMED_SPOOF` for 264 seconds and `hpl_m` grew past 1 km. That recording has no reference track. Vibration that biases the gyroscope calibration is the suspected cause ([issue 107](https://github.com/GekkGo/gekkzero/issues/107)).
>
> See [Limits](#limits).

## Install

```sh
python -m pip install gekkzero
```

This needs Python 3.11 or later. There are ready-made wheels for the [platforms](#platforms) below, so no Rust or C compiler is needed there. NumPy, pandas and Matplotlib are optional: `python -m pip install "gekkzero[pandas]"`, or `[numpy]` or `[plot]`.

On other platforms `pip` builds from source, which needs [Rust](https://rustup.rs) 1.85 or later and a C compiler. To work on the package itself, follow [Python bindings](https://github.com/GekkGo/gekkzero/blob/main/CONTRIBUTING.md#python-bindings) in the contributor guide.

## First steps

This drives through a simulated tunnel. It needs no data and no other package.

```python
import gekkzero

drive = gekkzero.simulate("tunnel", seed=42)
print(drive)

for solution in drive.solutions[::10]:
    seconds = drive.seconds(solution.mono_ns)
    print(f"{seconds:4.0f} s  {solution.integrity:<21} {solution.nav_mode:<22} {solution.hpl_m:6.1f} m")
```

GNSS is missing between `drive.fault_start_s` and `drive.fault_end_s`. The radius grows in that time, and the integrity state goes from `NOMINAL` through `JAMMED_DENIED` and `RECOVERY_ACQUISITION` back to `NOMINAL`.

Simulated drives have a ground truth, so the error is known:

```python
print(max(drive.horizontal_errors_m))
print(drive.score.ate_2d_rmse_m)
```

`gekkzero.SCENARIOS` lists the drives. They are the ones of the Rust benchmark. Everything about them is synthetic, and the scores say nothing about accuracy on a road.

## Replay a recording

```python
result = gekkzero.replay("drive.mcap")

print(result.refused, result.dropped, len(result.solutions))

for change in gekkzero.integrity_changes(result.solutions):
    print(f"{change.seconds:.1f} s", change.solution.integrity, change.solution.fault_reasons)
```

| File | Content |
| --- | --- |
| `.mcap` | GekkZero events on the topic `/gekkzero/raw_events`, as the Rust tools write them |
| `.jsonl`, `.ndjson` | one GekkZero event per line, as JSON |
| `.jsonl.gz` | the same, compressed |

Other MCAP files, for example from ROS, have to be converted. Build the events yourself, pass them to `replay` as a list, or save them with `write_mcap`.

Keep events in the order in which they **arrived**, not sorted by time. The engine sorts late samples itself.

`replay` does not know how the device is mounted in the car, so the engine has to find out. With `Engine(mount=...)` you can tell it. This also means that `replay(drive.events)` of a simulated drive does not repeat the numbers of `simulate`, which configures the mount for the highway, tunnel, spoofing and jammer drives. The difference is large after an outage.

`replay` always starts with a new engine. It picks the tier `RAW_GNSS` if the recording has raw GNSS events and `PVT_ONLY` otherwise, like the command line tool. A file that cannot be read raises `TraceError`. An event with impossible values does not: the engine leaves it out and counts it in `refused`.

`gekkzero.recordings` reads the exports of the GekkGo test app. It is provisional.

## Live measurements

```python
from gekkzero import Engine

engine = Engine()
t = 1_000_000_000

engine.push_imu(t, accel_mps2=(0.0, 0.0, 9.81), gyro_rad_s=(0.0, 0.0, 0.0))
engine.push_gnss(
    t,
    lat_deg=25.2048,
    lon_deg=55.2708,
    alt_ellipsoid_m=-17.0,
    h_acc_m=5.0,
    vel_enu_mps=(0.0, 0.0, 0.0),
    speed_acc_mps=0.3,
)
solution = engine.step(t + 100_000_000)
if solution.has_position:
    print(solution.lat_deg, solution.lon_deg, solution.hpl_m)
```

- Push every IMU sample, ideally at 100 Hz, and call `step` after each. At most 256 events wait for the next `step`.
- `step(now)` holds back the last 60 ms so that late samples can be put in order. `flush(now)` processes them all, for the end of a drive.
- `now` should never go back. If it goes back by more than 1 s, the engine takes this for another recording and starts afresh.
- There is no position before the first usable fix. `has_position` is False then, and latitude and longitude are NaN.
- Pass `None` for an accuracy that the receiver does not report. Do not make one up, and do not pass infinity. Leave out measurements that you do not have.
- `push` methods return False if the engine refuses a sample because of impossible values. A wrong type or length raises an exception.
- `reset()` starts again as a new engine.
- There are also `push_baro`, `push_mag` and `push_speed`, and `push` for event objects such as `ImuSample`.

An engine belongs to one thread at a time. Use one engine per thread. `replay`, `simulate` and the file readers let other Python threads run while they work.

## Units and frames

| | |
| --- | --- |
| `mono_ns` | nanoseconds of one monotonic clock that keeps running while the device sleeps, at the time of measurement |
| `utc_ns` | nanoseconds since 1970, or None. Never used for ordering |
| Latitude, longitude | degrees, WGS 84. Latitudes outside ±90 are refused, longitudes only outside ±360, so check the range yourself |
| `alt_ellipsoid_m` | metres above the WGS 84 ellipsoid, not above the sea |
| `alt_msl_m` | metres above mean sea level, from a coarse model of the geoid |
| `vel_enu_mps`, `cov_enu_m2` | east, north, up |
| `yaw_enu_rad` | radians, counterclockwise from east |
| `bearing_true_deg` | degrees, clockwise from true north |
| `accel_mps2` | m/s², in the axes of the device, **with** gravity: a phone lying flat shows about +9.81 on z |
| `gyro_rad_s` | rad/s, in the axes of the device |
| `pressure_pa` | pascals, not hPa |
| `field_ut` | microtesla |

## Reading a solution

`integrity` says how far GNSS is trusted:

| State | Meaning |
| --- | --- |
| `UNINIT` | nothing judged yet |
| `NOMINAL` | no check objects |
| `DEGRADED_MULTIPATH` | reflections are likely, GNSS counts less |
| `JAMMED_DENIED` | no usable GNSS: a tunnel, a garage or a jammer |
| `SUSPECT_SPOOF` | a check speaks for a false signal, GNSS is not used |
| `CONFIRMED_SPOOF` | several checks do, or a decisive one for longer |
| `RECOVERY_ACQUISITION` | the signal is back and has to prove itself |

These are findings of the engine, not facts. `NOMINAL` does not prove that a signal is genuine, and there are false alarms. `fault_reasons` names the checks that object, and `nav_mode` says how the position was produced.

Three figures are easily confused:

- `cov_enu_m2` is the **uncertainty** that the filter computes for itself.
- `hpl_m`, the horizontal protection level, is a wider radius, meant to contain the true position. It is an estimate based on assumptions about the sensors. It is not a guarantee. `hpl_is_overbound` is False when even the engine does not claim that it holds.
- The **error** is the distance from the true position. Only a reference can tell it, such as the ground truth of a simulation or a survey receiver. The GNSS of a phone is not one.

## Data analysis

```python
records = result.to_records()  # a list of dicts, no other package needed
```

With NumPy, `result.to_numpy()` gives one array per field. With pandas, `result.to_dataframe()` gives a table. Both need the [optional extras](#install).

For results that others can compute again, note `gekkzero.__version__`, `gekkzero.ENGINE_VERSION`, `gekkzero.ENGINE_COMMIT`, the tier and the seed. The version of the package and that of the engine are independent. In a wheel from PyPI, `ENGINE_COMMIT` is the commit of the engine's release, from which the engine in it was compiled. It is None for a build from the source distribution.

## Research examples

All of them run without downloads, on simulated drives with fixed seeds.

| Question | Example |
| --- | --- |
| What happens without GNSS, and how does it recover? | [tunnel.ipynb](https://github.com/GekkGo/gekkzero/blob/main/python/examples/tunnel.ipynb), [simulated_outage.py](https://github.com/GekkGo/gekkzero/blob/main/python/examples/simulated_outage.py), [plot_uncertainty.py](https://github.com/GekkGo/gekkzero/blob/main/python/examples/plot_uncertainty.py) |
| What did the engine make of a recording, and can others get the same numbers? | [replay_recording.py](https://github.com/GekkGo/gekkzero/blob/main/python/examples/replay_recording.py), [export_results.py](https://github.com/GekkGo/gekkzero/blob/main/python/examples/export_results.py) |
| How often does the report agree with the truth, with and without anomalies? | [evaluate_integrity.py](https://github.com/GekkGo/gekkzero/blob/main/python/examples/evaluate_integrity.py) |
| Does Python compute the same as the Rust program? | [reproduce_benchmark.py](https://github.com/GekkGo/gekkzero/blob/main/python/examples/reproduce_benchmark.py) |
| How do I feed my own sensors? | [live_measurements.py](https://github.com/GekkGo/gekkzero/blob/main/python/examples/live_measurements.py) |

Every function and class is described in the [API reference](https://github.com/GekkGo/gekkzero/blob/main/python/docs/api.md).

## How it relates to other packages

GekkZero is a loosely coupled estimator with integrity checks: it takes the receiver's fixes and the motion sensors, one measurement at a time, and says what it trusts. It does not compute positions from pseudoranges, convert map projections or offer general filters. Other packages do, and combine with it:

| Package | Use it for |
| --- | --- |
| [gnss_lib_py](https://github.com/Stanford-NavLab/gnss_lib_py) | Raw GNSS data: parsing many formats, satellite states, positioning from pseudoranges, fault detection |
| [pyrtklib](https://github.com/IPNL-POLYU/pyrtklib) | RTKLIB from Python, for precise positioning from raw observations |
| [PyMap3D](https://github.com/geospace-code/pymap3d), [pyproj](https://github.com/pyproj4/pyproj) | Coordinate conversions and map projections |
| [FilterPy](https://github.com/rlabbe/filterpy) | Building your own Kalman and particle filters |
| [NavPy](https://github.com/NavPy/NavPy), [AHRS](https://github.com/Mayitzin/ahrs), [scikit-kinematics](https://github.com/thomas-haslwanter/scikit-kinematics) | Attitude, rotations and navigation math in Python |

## Methods and references

The engine's [design document](https://github.com/GekkGo/gekkzero/blob/main/docs/RFC-0001.md) describes what it does. It builds on established methods:

- the error-state Kalman filter: J. Sola, [Quaternion kinematics for the error-state Kalman filter](https://arxiv.org/abs/1711.02508), 2017,
- first-estimates Jacobians: G. Huang, A. Mourikis and S. Roumeliotis, [Observability-based rules for designing consistent EKF SLAM estimators](https://doi.org/10.1177/0278364909353640), IJRR, 2010,
- receiver autonomous integrity monitoring: R. G. Brown, [A baseline GPS RAIM scheme](https://doi.org/10.1002/j.2161-4296.1992.tb02278.x), Navigation, 1992. The host computes these statistics, the engine judges them,
- cumulative sum tests: E. S. Page, [Continuous inspection schemes](https://doi.org/10.1093/biomet/41.1-2.100), Biometrika, 1954.

How GekkZero combines its checks, the thresholds and the rules for trusting a signal again are its own engineering. **They have not been peer reviewed**, and the protection level is not a certified bound.

## Cite

Cite the version you used, with the [CITATION.cff](https://github.com/GekkGo/gekkzero/blob/main/CITATION.cff) of the repository or the DOI [10.5281/zenodo.25706159](https://doi.org/10.5281/zenodo.25706159), and note `gekkzero.__version__` and `gekkzero.ENGINE_VERSION`.

## Platforms

CPython 3.11 and later on Linux (x86-64, ARM64), macOS (Apple Silicon, Intel) and Windows (x86-64). The free-threaded builds of Python are not supported yet.

## Limits

- GekkZero is spoof resistant, not spoof proof. A slow enough deception can look like ordinary sensor error, and on a phone with one antenna detection cannot be guaranteed.
- After an outage, do not rely on `NOMINAL` or `hpl_m` alone. Compare with a source other than GNSS.
- Do not take `CONFIRMED_SPOOF` on its own as proof of deliberate interference. Wrong receiver speeds, a signal returning after an outage and vibration can all raise alarms.
- Without GNSS the position comes from the motion sensors and drifts. The results depend on the quality of the sensors and of their time stamps.
- See the [open issues](https://github.com/GekkGo/gekkzero/issues) and [Status and limits](https://github.com/GekkGo/gekkzero#status-and-limits).
- The simulated drives do not replace tests with real sensors. There is no independent ground truth for the recorded drives of the app.
- Satellite observations cannot be passed in one by one, only as a `RawGnssSummary`. Choose the tier `RAW_GNSS` only if you have those: it makes the radius smaller.
- Map matching and most settings of the filter are not available from Python.

## Troubleshooting

| Problem | Cause |
| --- | --- |
| `has_position` stays False | no fix was accepted. Check `engine.refused`, and that all sensors use the same clock |
| `refused` grows | units: pressure in hPa, angular rates in degrees, or NaN |
| `dropped` grows | more than 256 events between two calls of `step`, or a time stamp more than 1 s ahead |
| `TraceError: contains no GekkZero sensor events` | an MCAP file with other topics |
| A radius that seems too small | the tier claims more than the receiver delivers |
| `pip` starts to compile | there is no wheel for this platform. Install Rust and a C compiler |

## Links

[Repository](https://github.com/GekkGo/gekkzero) · [API reference](https://github.com/GekkGo/gekkzero/blob/main/python/docs/api.md) · [Development](https://github.com/GekkGo/gekkzero/blob/main/CONTRIBUTING.md#python-bindings) · [Website](https://zero.gekkgo.com) · [Design](https://github.com/GekkGo/gekkzero/blob/main/docs/RFC-0001.md) · [Rust documentation](https://docs.rs/gekkzero/) · [Changelog](https://github.com/GekkGo/gekkzero/blob/main/python/CHANGELOG.md) · [Report a problem](https://github.com/GekkGo/gekkzero/issues) · [Report a vulnerability](https://github.com/GekkGo/gekkzero/security/policy)

Licensed under [Apache-2.0](https://github.com/GekkGo/gekkzero/blob/main/LICENSE-APACHE) or [MIT](https://github.com/GekkGo/gekkzero/blob/main/LICENSE-MIT), at your option. The wheels contain code of other projects, listed with their licenses in [THIRD-PARTY-LICENSES.txt](https://github.com/GekkGo/gekkzero/blob/main/python/THIRD-PARTY-LICENSES.txt).
