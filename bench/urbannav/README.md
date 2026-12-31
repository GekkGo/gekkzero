# GekkZero on recorded drives

Four drives through Hong Kong from the
[UrbanNav dataset](https://github.com/IPNL-POLYU/UrbanNavDataset) (MIT license), recorded in May 2021
with a Xiaomi 8 phone, an Xsens IMU, nine GNSS logs and a NovAtel SPAN-CPT reference. The pass marks were
fixed before the data was opened: [PROTOCOL.md](PROTOCOL.md) for the first test, [RETEST.md](RETEST.md)
for the one after the fixes. The engine has changed again since: [bench/spoofing](../spoofing) has its results on these drives. The primary run of each drive is the phone's IMU with the u-blox F9P.

| Drive | Length | Use |
| --- | --- | --- |
| Tunnel-1 | 400 s, 3.2 km, of which 152 s in the Cross-Harbour Tunnel | First test, then development |
| Medium-Urban-1 | 787 s, 3.6 km | Development |
| Deep-Urban-1 | 1,539 s, 4.5 km | Held out until the fixed engine was frozen |
| Harsh-Urban-1 | 2,312 s, 3.0 km | Held out until the fixed engine was frozen |

## First test: engine `1a83c79` in the tunnel

**The engine does not pass.** The primary run fails all five marks: 1,657 m off after 152 s without GNSS,
and a false `ConfirmedSpoof` later in the open. Every run is in [results.csv](results.csv).

| Mark | As sent (18 runs) | Speed accuracy 0.5 m/s (18 runs) |
| --- | ---: | ---: |
| 1 Honest radius | 8 | 10 |
| 2 Drift within RFC-0001 budget | 11 | 11 |
| 3 Better than both baselines | 1 | 3 |
| 4 Recovers | 4 | 5 |
| 5 No false alarm | 7 | 0 |

Only one run passes all five: Xsens IMU with the Samsung Note 8, as sent.

## Retest: engine `c15e9bd`

**Without GNSS it now holds its position. False alarms are fewer, but not gone.**

In the tunnel ([retest-tunnel.csv](retest-tunnel.csv)) the primary run passes all five marks, 202 m off at
the exit. Of all 36 runs, 16 pass every mark, before 1.

| Mark | As sent (18 runs) | Speed accuracy 0.5 m/s (18 runs) |
| --- | ---: | ---: |
| 1 Honest radius | 10 | 11 |
| 2 Drift within RFC-0001 budget | 15 | 17 |
| 3 Better than both baselines | 10 | 11 |
| 4 Recovers | 9 | 8 |
| 5 No false alarm | 12 | 9 |

On the city drives ([retest-city.csv](retest-city.csv)) fixes are withheld for 60 s at a time. The primary
runs, before and after:

| Drive | Mean error after 60 s | Holding the last fix | False alarms | Marks failed |
| --- | ---: | ---: | ---: | --- |
| Medium | 532 m → 3 m | 286 m | 4 → 1 | 2, 3, 5, 5a → 5, 5a |
| Deep (held out) | 887 m → 5 m | 106 m | 2 → 0 | 2, 3, 5, 5a → none |
| Harsh (held out) | 251 m → 18 m | 85 m | 5 → 3 | 1, 2, 3, 5, 5a → 5, 5a |

The 24 runs of each drive with the F9P (two logs) and the four phones' receivers, before and after:

| Drive | Median of the mean errors after 60 s | Runs that pass every mark | Runs with an alarm against a good fix |
| --- | ---: | ---: | ---: |
| Medium | 199 m → 12 m | 5 → 14 | 19 → 10 |
| Deep (held out) | 95 m → 11 m | 0 → 8 | 24 → 16 |
| Harsh (held out) | 238 m → 19 m | 0 → 6 | 24 → 18 |

Attacks added to the primary runs ([retest-attacks.csv](retest-attacks.csv)): of 13 jumps by 300 m, 12 are
flagged in time by both engines; of 13 pulls at 2 m/s, 5 before and 11 after. Simulated attacks
(`gekkzero bench`) are flagged as early as before, and no clean scenario raises an alarm.

### What still fails

- **False alarms.** On the held-out drives, 34 of the 48 runs with the better receivers raise at least one
  against a good fix. On Deep they come from the velocity CUSUM and gate (`0x2000`, `0x1000`), often while
  a phone's receiver reports a speed that is off by 2 to 7 m/s for some seconds. On Harsh more than half
  come from the position gate (`0x800`), many right after a window: 2,101 s into the drive with five of
  the six receivers.
- **One run got much worse.** On Harsh, the Note 8 reported about 4 to 5 m/s too little for 12 s, right
  before a window. With the phone's IMU the engine raised an alarm, gave it up after 4 s and followed the wrong
  speed. Then it refused true fixes for most of the drive: 1,962 s of alarm, before 167 s, and an error
  radius that held in only 40 % of the epochs in the windows.
- **The three u-blox M8T logs.** All 36 city runs and all 12 tunnel runs with them fail, before and after.
  Their speed is off by more than 3 m/s in about half of the fixes on two of the drives, and nothing in
  the logs says so. The engine then does worse than the receiver alone, and some runs stay in alarm for
  longer than before.
- **Receivers that make up positions in the tunnel.** The second F9P log and the Huawei P40 Pro kept
  sending fixes there, up to 918 m off.

Runs of one drive share the same car, streets and truth, so they are not independent tests. Two held-out
drives in one city say little about other cities, phones or real attacks.

## Compare two city runs

From `bench/urbannav`, put each engine in its own file. For example, split the published
[city results](retest-city.csv) and compare all 108 settings with Python 3:

```sh
python3 -I - <<'PY'
import csv
with open("retest-city.csv", newline="") as source:
    header, *rows = csv.reader(source)
for engine in ("1a83c79", "c15e9bd"):
    with open(engine + ".csv", "w", newline="") as target:
        writer = csv.writer(target)
        writer.writerow(header)
        writer.writerows(row for row in rows if row[0] == engine)
PY
python3 -I compare_city.py 1a83c79.csv c15e9bd.csv
```

Each output row gives the candidate minus the baseline for the same drive, IMU, receiver and speed
accuracy. For example, on the medium drive with the phone IMU and Pixel 4, median error fell from
3.807 to 3.402 m. The exit error fell by 275.180 m and the alarm lasted 93.9 s less:

```csv
drive,imu,receiver,speed_acc_mps,baseline_engine,candidate_engine,match,delta_median_err_m,delta_exit_err_m,delta_alarm_s
medium,phone,google.pixel4,missing,1a83c79,c15e9bd,paired,-0.405,-275.180,-93.9
```

Positive error deltas flag regressions. A blank or `missing` speed accuracy pairs only with another
missing accuracy. Zero is a separate setting. A missing measurement on either side gives a `missing`
delta. Unpaired rows say `baseline_only` or `candidate_only`. Duplicate settings within one input
are an error, even if the engine names differ.

## Reproduce

Download into one folder per drive: the phone's IMU as `phone/phone_imu.csv`, the Xsens as
`xsens/xsens_imu.csv`, the ground truth as `gt/gt.txt`, and the files of the GNSS folder into `gnss/`. The
links are in the [dataset's README](https://github.com/IPNL-POLYU/UrbanNavDataset). Then, with Rust,
Python 3 and NumPy (`pip install -r bench/requirements.txt`):

```bash
bench/urbannav/run.sh TUNNEL_DIR OUT_DIR

cargo build --release -p gekkzero-replay --example score_events
python3 -I bench/urbannav/urban.py CITY_DIR target/release/examples/score_events OUT_DIR
python3 -I bench/urbannav/urban.py CITY_DIR target/release/examples/score_events OUT_DIR --attacks
```

`collect.py` turns the output into the CSV files above.
