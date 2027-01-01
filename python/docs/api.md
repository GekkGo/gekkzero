# API reference

This page is generated from the docstrings by `docs/generate_api.py`. Start with the
[README](../README.md) for units, frames and the meaning of the results.

Constants: `gekkzero.__version__` (of the package), `gekkzero.ENGINE_VERSION`, `gekkzero.ENGINE_COMMIT`
(None for a build from the source distribution) and `gekkzero.SCENARIOS` (short and long names of the
simulated drives). `gekkzero.Event` is any of the classes under Measurements.

## Start here

### `simulate(scenario: str = 'tunnel', *, seed: int = 42, capability_tier: CapabilityTier | str = <CapabilityTier.RAW_GNSS: 1>) -> SimulationResult`

```text
Generate a simulated drive and run the engine on it, as the Rust benchmark does.

The same scenario, seed and engine version give the same result. ``SCENARIOS`` lists the drives.
```

### `replay(recording: str | os.PathLike[str] | Iterable[gekkzero.ImuSample | gekkzero.GnssFix | gekkzero.RawGnssSummary | gekkzero.BaroSample | gekkzero.MagSample | gekkzero.SpeedSample | gekkzero.CoarseAnchor], *, capability_tier: CapabilityTier | str | None = None, format: Optional[Literal['mcap', 'jsonl']] = None) -> ReplayResult`

```text
Run a new engine over a recording.

The events are fed in the order of the recording, with one step per IMU sample, or per event while there
is no IMU. Nothing carries over between two calls.

:param recording: a file for `read_events`, or the events themselves in the order they arrived.
:param capability_tier: ``RAW_GNSS`` if the recording has raw GNSS events and ``PVT_ONLY`` otherwise,
    unless you choose one.
:param format: ``"mcap"`` or ``"jsonl"`` for a file whose name does not tell.
```

### `Engine`

`Engine(capability_tier: CapabilityTier | str = <CapabilityTier.PVT_ONLY: 0>, *, mount: Sequence[float] | None = None, reorder_window_ns: int | None = None) -> Self`

```text
Turns a stream of sensor measurements into positions.

Push measurements as they arrive, then call `step` at the rate at which you want positions::

    engine = Engine()
    engine.push_imu(t, accel_mps2=(0.0, 0.0, 9.8), gyro_rad_s=(0.0, 0.0, 0.0))
    engine.push_gnss(t, 25.2, 55.27, -17.2, h_acc_m=3.0, vel_enu_mps=(0, 0, 0), speed_acc_mps=0.3)
    solution = engine.step(t)

Every ``mono_ns`` is in nanoseconds of one monotonic clock that keeps running while the device sleeps,
and says when the sample was measured, not when it arrived. ``step`` holds back the last 60 ms, so that
samples may arrive out of order by that much. The ``push`` methods return False if the engine refuses a
sample because of impossible values, such as NaN or a latitude of 91 degrees.

At most 256 events wait for the next ``step``. After that the oldest is lost and counted in
``dropped``. To run the engine over a whole recording use `gekkzero.replay`.

An engine belongs to one thread at a time. Different engines are independent.
```

```text
:param capability_tier: what the receiver can tell. Choose ``RAW_GNSS`` only if you push
    `RawGnssSummary` events: the protection levels would otherwise be too small.
:param mount: rotation from the axes of the device to those of the car (forward, left, up) as a unit
    quaternion ``(w, x, y, z)``, if the device is fixed in the car. The engine finds it if left out.
:param reorder_window_ns: how long ``step`` waits for late samples, 60 ms if left out.
```

- `capability_tier`: What the engine was told about the receiver.
- `dropped`: Events never processed: stamped more than 1 s ahead of `step`, or more than 256 were waiting.
- `flush(self, /, now_mono_ns)`: Process every waiting event and return the solution at `now_mono_ns`.
- `last_solution`: The last solution, None before the first `step` or `flush`.
- `push(self, /, event)`: Hand over one sensor event. False if the engine refused it because of impossible values.
- `refused`: Events refused because of impossible values.
- `reset(self, /)`: Forget everything and start afresh with the same configuration.
- `set_transit_ambiguity(self, /, active)`: Say whether the vehicle itself is being carried by a ferry, a train or a tow truck.
- `step(self, /, now_mono_ns)`: Process the events that are old enough and return the solution at `now_mono_ns`.
- `waiting`: Events that wait for a later `step`.

#### `Engine.push_baro(self, /, mono_ns, pressure_pa, *, ambient_temp_c=None, relative_humidity_pct=None)`

```text
Hand over one barometer sample.

:param mono_ns: time of measurement, nanoseconds of the monotonic clock.
:param pressure_pa: station pressure in pascals.
:param ambient_temp_c: temperature of the air outside in °C, or None.
:param relative_humidity_pct: relative humidity of the air outside, or None.
:returns: False if the engine refused the sample.
```

#### `Engine.push_gnss(self, /, mono_ns, lat_deg, lon_deg, alt_ellipsoid_m, *, h_acc_m, v_acc_m=None, vel_enu_mps=None, speed_acc_mps=None, utc_ns=None, is_mock_or_simulated=False, is_accessory_gnss=False, ext_time_delta_s=None)`

```text
Hand over one position fix of the receiver.

:param mono_ns: time of measurement, nanoseconds of the monotonic clock.
:param lat_deg: WGS84 latitude in degrees.
:param lon_deg: WGS84 longitude in degrees.
:param alt_ellipsoid_m: height above the WGS84 ellipsoid in metres.
:param h_acc_m: standard deviation of the horizontal position in metres, or None.
:param v_acc_m: standard deviation of the height in metres, or None.
:param vel_enu_mps: velocity east, north, up in m/s, or None.
:param speed_acc_mps: standard deviation of the speed in m/s, or None.
:param utc_ns: Unix time of the fix in nanoseconds, or None.
:param is_mock_or_simulated: the operating system marks the position as mocked.
:param is_accessory_gnss: the position comes from an accessory such as CarPlay.
:param ext_time_delta_s: GNSS time minus an authenticated reference, in seconds, or None.
:returns: False if the engine refused the fix.
```

#### `Engine.push_imu(self, /, mono_ns, accel_mps2, gyro_rad_s, *, die_temp_c=None)`

```text
Hand over one sample of the accelerometer and gyroscope.

:param mono_ns: time of measurement, nanoseconds of the monotonic clock.
:param accel_mps2: acceleration in m/s² with gravity, three axes of the device.
:param gyro_rad_s: angular rate in rad/s, three axes of the device.
:param die_temp_c: temperature of the sensor in °C.
:returns: False if the engine refused the sample.
```

#### `Engine.push_mag(self, /, mono_ns, field_ut)`

```text
Hand over one magnetometer sample. The engine accepts it, but does not use it yet.

:param mono_ns: time of measurement, nanoseconds of the monotonic clock.
:param field_ut: magnetic field in µT, three axes of the device.
:returns: False if the engine refused the sample.
```

#### `Engine.push_speed(self, /, mono_ns, speed_mps, *, std_mps)`

```text
Hand over the speed of the vehicle, for example from its wheels.

:param mono_ns: time of measurement, nanoseconds of the monotonic clock.
:param speed_mps: speed in m/s, negative in reverse.
:param std_mps: its standard deviation in m/s, or None.
:returns: False if the engine refused the sample.
```

## Recordings

### `read_events(path: str | os.PathLike[str], *, format: Optional[Literal['mcap', 'jsonl']] = None) -> gekkzero.Events`

```text
Read the sensor events of a recording.

Reads MCAP files with the topic ``/gekkzero/raw_events`` and text files with one JSON object per line
(``.jsonl`` or ``.ndjson``), also compressed with gzip (``.jsonl.gz``).

:raises OSError: if the file cannot be opened.
:raises TraceError: if its content cannot be read, or exceeds the limits of the Rust reader.
```

### `write_mcap(path: str | os.PathLike[str], events: Iterable[gekkzero.ImuSample | gekkzero.GnssFix | gekkzero.RawGnssSummary | gekkzero.BaroSample | gekkzero.MagSample | gekkzero.SpeedSample | gekkzero.CoarseAnchor], *, name: str = 'recording') -> int`

```text
Write events to an MCAP file, which replaces one that exists. Returns their number.

Keep the order in which the events arrived: the engine reacts to late samples, and a sorted recording
would hide that. ``name`` says what the recording shows and is stored in the file.
```

### `integrity_changes(solutions: Iterable[gekkzero.Solution]) -> list[IntegrityChange]`

```text
When and to what the integrity state changed, beginning with the first solution.
```

### `ReplayResult`

```text
What the engine made of a recording.
```

Fields: `solutions`, `refused`, `dropped`, `capability_tier`.

- `iter_records(self) -> Iterator[dict[str, typing.Any]]`: The same one at a time, for example for `csv.DictWriter`.
- `to_dataframe(self) -> pandas.DataFrame`: One row per solution. ``integrity`` and ``nav_mode`` become categories. Needs pandas.
- `to_numpy(self) -> dict[str, numpy.ndarray[Any, Any]]`: One read-only array per field. Needs NumPy.
- `to_records(self) -> list[dict[str, typing.Any]]`: One dict per solution. For long drives prefer `iter_records` or `to_numpy`.

### `IntegrityChange`

```text
The first solution in a new integrity state.
```

Fields: `seconds`, `previous`, `solution`.

### `TraceError`

```text
A recording is damaged, too large, or holds no events that GekkZero understands.
```

## Measurements

### `ImuSample`

`ImuSample(mono_ns, accel_mps2, gyro_rad_s, *, die_temp_c=None)`

```text
One sample of the accelerometer and the gyroscope, in the axes of the device.

Acceleration is in m/s² and includes gravity: the axis that points up reads +9.8 at rest, as on
Android. iOS reports g with the opposite sign. Angular rates are in rad/s.
```

- `accel_mps2`: Acceleration in m/s² in the axes of the device, with gravity.
- `die_temp_c`: Temperature of the sensor in °C, None if it does not report one.
- `gyro_rad_s`: Angular rate in rad/s in the axes of the device.
- `mono_ns`: When it was measured, in nanoseconds of the monotonic clock.

### `GnssFix`

`GnssFix(mono_ns, lat_deg, lon_deg, alt_ellipsoid_m, *, h_acc_m, v_acc_m=None, vel_enu_mps=None, speed_acc_mps=None, utc_ns=None, is_mock_or_simulated=False, is_accessory_gnss=False, ext_time_delta_s=None)`

```text
A position and, if the receiver has one, a velocity.

The height is above the WGS84 ellipsoid, not above sea level. Accuracies are standard deviations.
With `h_acc_m=None` the engine assumes 50 m. Without `vel_enu_mps` several checks cannot run.
A negative `h_acc_m` is how iOS marks an invalid position: the engine refuses the fix.
```

- `alt_ellipsoid_m`: Height above the WGS84 ellipsoid in metres.
- `ext_time_delta_s`: Time of GNSS minus that of an authenticated reference in seconds, None if unchecked.
- `h_acc_m`: Standard deviation of the horizontal position in metres, None if not reported.
- `is_accessory_gnss`: The position comes from an accessory such as CarPlay.
- `is_mock_or_simulated`: The operating system says that the position comes from a mock provider.
- `lat_deg`: WGS84 latitude in degrees.
- `lon_deg`: WGS84 longitude in degrees.
- `mono_ns`: When it was measured, in nanoseconds of the monotonic clock.
- `speed_acc_mps`: Standard deviation of the speed in m/s, None if not reported.
- `utc_ns`: Unix time of the fix in nanoseconds, None if unknown.
- `v_acc_m`: Standard deviation of the height in metres, None if not reported.
- `vel_enu_mps`: Velocity east, north and up in m/s, None if the receiver reported none.

### `BaroSample`

`BaroSample(mono_ns, pressure_pa, *, ambient_temp_c=None, relative_humidity_pct=None)`

```text
Station pressure in Pa. Android reports hPa and iOS kPa.
```

- `ambient_temp_c`: Temperature of the air outside in °C, None if unknown. Never that of the device.
- `mono_ns`: When it was measured, in nanoseconds of the monotonic clock.
- `pressure_pa`: Station pressure in pascals.
- `relative_humidity_pct`: Relative humidity of the air outside in percent, None if unknown.

### `MagSample`

`MagSample(mono_ns, field_ut)`

```text
Magnetic field in µT, in the axes of the device. The engine accepts it, but does not use it yet.
```

- `field_ut`: Magnetic field in µT in the axes of the device.
- `mono_ns`: When it was measured, in nanoseconds of the monotonic clock.

### `SpeedSample`

`SpeedSample(mono_ns, speed_mps, *, std_mps)`

```text
Speed of the vehicle in m/s, negative in reverse. Leave it out if the sign is unknown.

With `std_mps=None` the engine assumes 2 m/s.
```

- `mono_ns`: When it was measured, in nanoseconds of the monotonic clock.
- `speed_mps`: Speed of the vehicle in m/s, negative in reverse.
- `std_mps`: Its standard deviation in m/s, None if unknown.

### `CoarseAnchor`

`CoarseAnchor(mono_ns, lat_deg, lon_deg, radius_m)`

```text
A coarse position from cells or Wi-Fi. It only checks GNSS and is never used as a position.
```

- `lat_deg`: WGS84 latitude in degrees.
- `lon_deg`: WGS84 longitude in degrees.
- `mono_ns`: When it was measured, in nanoseconds of the monotonic clock.
- `radius_m`: Radius in metres around the coarse position.

### `RawGnssSummary`

`RawGnssSummary(mono_ns, *, median_cn0_resid_dbhz, cn0_mad_dbhz, sv_count, time_nanos=None, full_bias_nanos=0, bias_nanos=0.0, bias_unc_nanos=0.0, drift_ns_per_s=0.0, hw_clock_discontinuity_count=0, band_id=0, agc_level_db=None, cross_sv_fading_corr=None, raim_t_stat=None, raim_dof=0, sol_sep_d2=None, sol_sep_dof=0, osnma_status=0)`

```text
Summary of the raw GNSS measurements of one band and epoch, pushed before the fix of that epoch.

The host computes the statistics. `time_nanos` has to advance with `mono_ns`: anything else is
reported as a clock jump. Without clock data leave it out, it is then set to `mono_ns`.
```

- `agc_level_db`: Level of the automatic gain control in dB, None if the receiver does not report it.
- `band_id`: Which frequency band the summary describes.
- `bias_nanos`: Sub-nanosecond part of the clock bias.
- `bias_unc_nanos`: Uncertainty of the clock bias in nanoseconds.
- `cn0_mad_dbhz`: Median absolute deviation of these residuals in dB-Hz.
- `cross_sv_fading_corr`: Mean correlation of the fading of two satellites, -1 to 1.
- `drift_ns_per_s`: Clock drift in nanoseconds per second.
- `full_bias_nanos`: Receiver clock bias in nanoseconds, as Android's FullBiasNanos.
- `hw_clock_discontinuity_count`: Counter of jumps of the receiver's hardware clock.
- `median_cn0_resid_dbhz`: Median of the C/N0 residuals in dB-Hz, with the usual value at each elevation taken off.
- `mono_ns`: When it was measured, in nanoseconds of the monotonic clock.
- `osnma_status`: Galileo OSNMA: 0 unavailable, 1 pass, 2 fail.
- `raim_dof`: Its degrees of freedom.
- `raim_t_stat`: Test statistic of the host's RAIM, None if not computed.
- `sol_sep_d2`: Squared distance of the host's solution separation test, None if not computed.
- `sol_sep_dof`: Its degrees of freedom.
- `sv_count`: Number of satellites in the summary.
- `time_nanos`: Receiver clock time in nanoseconds.

### `Events`

`Events(events=None, /)`

```text
Sensor events in the order in which they arrived. Behaves like a tuple, but creates the Python objects
on demand. `Events(iterable)` collects your own.
```

- `counts(self, /)`: How many events there are of each class.

## Results

### `Solution`

```text
What the engine knows at one instant. Immutable.
```

- `alt_ellipsoid_m`: Height above the WGS84 ellipsoid in metres, NaN without a position.
- `alt_msl_m`: Height above mean sea level in metres, from an approximate geoid. NaN without a position.
- `bearing_true_deg`: The same as a compass bearing: degrees clockwise from true north, 0 to 360.
- `capability_tier`: The tier that the engine was configured with.
- `context_flags`: Circumstances that the host reported or the engine noticed.
- `continuity_break`: The position jumped by more than 200 m, or the engine started afresh.
- `cov_enu_m2`: Covariance of the position in m², three rows for east, north and up.
- `fault_reasons`: The checks that object to GNSS. Bits that this version does not know are kept.
- `has_position`: False until the engine has a position. The coordinates are NaN until then.
- `hpl_is_overbound`: Whether the engine means `hpl_m` as a bound. Never true for `CapabilityTier.PVT_ONLY`.
- `hpl_m`: Horizontal protection level: a radius in metres that should hold the true position. It rests on the accuracy that the receiver states. Not a measured error and not a certified bound.
- `integrity`: How far GNSS is trusted.
- `integrity_confidence`: 0 to 1, a rating of the trust state. Not a probability.
- `lat_deg`: WGS84 latitude in degrees, NaN without a position.
- `lon_deg`: WGS84 longitude in degrees, NaN without a position.
- `mono_ns`: The time passed to `step` or `flush`, in nanoseconds of the monotonic clock.
- `nav_mode`: How the position is produced.
- `observability_mask`: Which kinds of measurement the engine was configured for, as the bits of the Rust module `gekkzero_core::types::observability`.
- `spoof_score`: 0 to 1, the evidence for a false signal. Not a probability.
- `to_dict(self, /)`: The solution as a dict of plain Python values, with the names of the columns.
- `utc_ns`: Unix time in nanoseconds, counted from the last trusted fix. None if unknown. Not a secure clock.
- `vel_enu_mps`: Velocity east, north and up in m/s.
- `vpl_m`: The same for the height.
- `yaw_enu_rad`: Yaw of the vehicle in radians, counterclockwise from east. Its course while the mounting is unknown.
- `yaw_std_rad`: Standard deviation of the yaw in radians, up to pi while the heading is unknown.

### `Solutions`

```text
Solutions in the order of time. Behaves like a tuple of `Solution`, but creates them on demand.
```

### `SimulationResult`

```text
A simulated drive and what the engine made of it. Nothing in here was measured on a road.
```

Fields: `scenario`, `seed`, `capability_tier`, `duration_s`, `fault_start_s`, `fault_end_s`, `score`, `solutions`, `horizontal_errors_m`, `ground_truth`, `events`.

- `iter_records(self) -> Iterator[dict[str, typing.Any]]`: The same one at a time, for example for `csv.DictWriter`.
- `seconds(self, mono_ns: int) -> float`: A time of the solutions or events as seconds after the first event.
- `to_dataframe(self) -> pandas.DataFrame`: One row per solution. ``integrity`` and ``nav_mode`` become categories. Needs pandas.
- `to_numpy(self) -> dict[str, numpy.ndarray[Any, Any]]`: One read-only array per field. Needs NumPy.
- `to_records(self) -> list[dict[str, typing.Any]]`: One dict per solution. For long drives prefer `iter_records` or `to_numpy`.

### `ScenarioScore`

```text
Figures of the engine's own benchmark. They describe a simulation, not the road.
```

Fields: `samples`, `ate_2d_rmse_m`, `ate_2d_max_m`, `tunnel_exit_err_m`, `spoof_ttd_s`, `false_confirmed_spoofs`, `saw_jammed_denied`, `saw_multipath_degraded`, `overbound_samples`, `hpl_violations`, `vpl_violations`, `digest_hex`.

### `GroundTruthPoint`

```text
Where the simulated car really was.
```

Fields: `mono_ns`, `lat_deg`, `lon_deg`, `alt_ellipsoid_m`, `vel_enu_mps`, `yaw_enu_rad`.

## States

### `IntegrityState`

```text
How far GNSS is trusted.

The states say what the checks found, not what is true: ``NOMINAL`` does not prove that the signal is
genuine, and ``CONFIRMED_SPOOF`` can be a false alarm.
```

| Member | Value |
| --- | --- |
| `UNINIT` | 0 |
| `NOMINAL` | 1 |
| `DEGRADED_MULTIPATH` | 2 |
| `JAMMED_DENIED` | 3 |
| `SUSPECT_SPOOF` | 4 |
| `CONFIRMED_SPOOF` | 5 |
| `RECOVERY_ACQUISITION` | 6 |

### `NavMode`

```text
How the position is produced.
```

| Member | Value |
| --- | --- |
| `INITIALIZING` | 0 |
| `GNSS_AIDED` | 1 |
| `DEAD_RECKONING_TUNNEL` | 2 |
| `DEAD_RECKONING_FREE` | 3 |
| `MULTI_HYPOTHESIS_FORK` | 4 |
| `STATIONARY_ZUPT` | 5 |

### `CapabilityTier`

```text
What the GNSS receiver can tell. The engine takes your word for it.

It sets how wide the protection levels are. A tier above what you really push makes them too small.
```

| Member | Value |
| --- | --- |
| `PVT_ONLY` | 0 |
| `RAW_GNSS` | 1 |
| `MULTI_ANT_OR_OSNMA` | 2 |

### `FaultReason`

```text
The checks that object to GNSS. Bits without a name are kept.
```

| Member | Value |
| --- | --- |
| `MOCK_LOCATION` | 1 |
| `OSNMA_FAIL` | 2 |
| `UTC_TIME_JUMP` | 4 |
| `CLOCK_JUMP_UNEXPLAINED` | 8 |
| `RF_BROADBAND_JAMMING` | 16 |
| `RF_CW_OR_NOTCHED_JAM` | 32 |
| `RF_OVERPOWER_SPOOF` | 64 |
| `RF_CROSS_SV_CORR` | 128 |
| `RAIM_CHI2_EXCEEDED` | 256 |
| `SOL_SEP_DIVERGENCE` | 512 |
| `RAIM_SYNTHETIC_LOW` | 1024 |
| `NIS_POS_GATE` | 2048 |
| `NIS_VEL_GATE` | 4096 |
| `SHADOW_CUSUM_RAMP` | 8192 |
| `IMU_BIAS_POISON` | 16384 |
| `SPECIFIC_FORCE_MISMATCH` | 32768 |
| `GYRO_COURSE_MISMATCH` | 65536 |
| `ZUPT_GNSS_CONFLICT` | 131072 |
| `BARO_VERT_MISMATCH` | 262144 |
| `TELEPORT_VELOCITY` | 524288 |
| `CELL_WIFI_CONFLICT` | 1048576 |
| `GRAPH_IMPLAUSIBLE` | 2097152 |

### `ContextFlag`

```text
Circumstances that the host reported or the engine noticed. Bits without a name are kept.
```

| Member | Value |
| --- | --- |
| `TRANSIT_AMBIGUITY` | 1 |
| `AIRBORNE_CABIN` | 2 |
| `ELEVATOR_VERTICAL` | 4 |
| `GARAGE_MULTI_DECK` | 8 |
| `HANDHELD_DETACHED` | 16 |
| `ACCESSORY_GNSS` | 32 |
| `VALET_UNMOUNTED` | 64 |
| `THERMAL_SHEDDING` | 128 |

## gekkzero.recordings (provisional)

### `read_app_recording(path: str | os.PathLike[str]) -> gekkzero.recordings.AppRecording`

```text
Read an export of the app: the zip file or the unpacked folder.
```

### `AppRecording`

```text
Sensor events of one drive.
```

Fields: `events`, `capability_tier`, `engine_commit`, `parts`.

- `replay(self) -> ReplayResult`: Run the engine of this package over the drive, with the tier of the app.
