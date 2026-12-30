"""Run with python3 -m unittest discover -s bench/gsdc from the repository root."""

import math
import os
import shutil
import tempfile
import unittest
from collections import Counter
from pathlib import Path

import convert

FIXTURE = Path(__file__).parent / "fixture"


class Conversion(unittest.TestCase):
    def test_raw_row_before_header_names_missing_type(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "gnss_log.txt"
            path.write_text("Raw,42,7\n# Raw,TimeNanos,Svid\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "missing Raw header"):
                list(convert.rows(path))

    def test_repeated_raw_headers_replace_column_order(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "gnss_log.txt"
            path.write_text(
                "# Raw,TimeNanos,Svid\n"
                "Raw,42,7\n"
                "# Other,Ignored\nOther,ignored\n"
                "# Raw,Svid,TimeNanos\n"
                "Raw,8,43\n",
                encoding="utf-8",
            )
            self.assertEqual(list(convert.rows(path)), [
                {"MessageType": "Raw", "TimeNanos": "42", "Svid": "7"},
                {"MessageType": "Raw", "TimeNanos": "43", "Svid": "8"},
            ])

    def test_logger_order_and_units(self):
        events = list(convert.events(FIXTURE, False, Counter()))
        self.assertEqual(len(events), 10)
        imu, raw, fix = events[0]["Imu"], events[1]["RawGnss"], events[2]["Gnss"]
        self.assertEqual(imu["mono_ns"], 9007199264740993)
        self.assertEqual(imu["accel_mps2"], [0, 0, 9.81])
        self.assertEqual(imu["gyro_rad_s"], [0, 0, 0])
        self.assertEqual(raw["mono_ns"], 2**53 + 1)
        self.assertLess(raw["mono_ns"], imu["mono_ns"])
        self.assertEqual(raw["full_bias_nanos"], -1384035138000000001)
        self.assertEqual(raw["sv_count"], 2)
        self.assertIsNone(raw["median_cn0_resid_dbhz"])
        self.assertEqual(fix["mono_ns"], raw["mono_ns"])
        self.assertEqual(fix["utc_ns"], 1700000000000000000)
        self.assertFalse(fix["has_velocity"])
        self.assertIsNone(fix["h_acc_m"])
        self.assertEqual((fix["lat_deg"], fix["lon_deg"], fix["alt_ellipsoid_m"]), (0, 0, 0))

    def test_raw_summary_counts_satellites_across_bands_and_constellations(self):
        row = next(convert.rows(FIXTURE / "device_gnss.csv"))
        gps_l1 = dict(row, ConstellationType="1", Svid="4", CarrierFrequencyHz="1575420000")
        gps_l5 = dict(gps_l1, CarrierFrequencyHz="1176450000")
        galileo_e1 = dict(gps_l1, ConstellationType="6")
        other_gps = dict(gps_l1, Svid="5")

        for rows, expected in (
            ([gps_l1, gps_l5], 1),
            ([gps_l1, gps_l5, galileo_e1], 2),
            ([gps_l1, other_gps], 2),
        ):
            self.assertEqual(convert.raw_summary(rows)["sv_count"], expected)
            self.assertEqual(convert.raw_summary(rows[::-1])["sv_count"], expected)

    def test_split_tables_are_explicit(self):
        with tempfile.TemporaryDirectory() as work:
            drive = Path(work) / "phone"
            shutil.copytree(FIXTURE, drive, ignore=shutil.ignore_patterns("supplemental"))
            with self.assertRaisesRegex(ValueError, "merge-by-time"):
                list(convert.events(drive, False, Counter()))
            split = list(convert.events(drive, True, Counter()))
        combined = list(convert.events(FIXTURE, False, Counter()))
        self.assertNotEqual(split, combined)
        for kind in ("Imu", "Gnss", "RawGnss"):
            self.assertEqual([x for x in split if kind in x], [x for x in combined if kind in x])

    def test_integer_clocks_only(self):
        self.assertEqual(convert.integer("-1.37814834837619E+018"), -1378148348376190000)
        for value in ("2.5", "nan", "inf", ""):
            with self.assertRaises(ValueError):
                convert.integer(value)
        for value in ("0", "", "-1"):
            with self.assertRaisesRegex(ValueError, "boot clock"):
                convert.stamp(dict(MessageType="Raw", ChipsetElapsedRealtimeNanos=value))

    def test_zero_raw_epoch_is_counted_once_and_does_not_reorder_the_rest(self):
        with tempfile.TemporaryDirectory() as work:
            drive = Path(work) / "phone"
            shutil.copytree(FIXTURE, drive)
            for path in (drive / "device_gnss.csv", drive / "supplemental" / "gnss_log.txt"):
                lines = path.read_text().splitlines(keepends=True)
                first = next(i for i, line in enumerate(lines) if line.startswith("Raw,"))
                # A startup epoch with multiple satellite rows in both files.
                startup = [
                    line.replace("9007199254740993", "0").replace("80000000000", "79000000000")
                    for line in lines[first : first + 3]
                ]
                lines[first:first] = startup
                path.write_text("".join(lines))
            for split in (False, True):
                counts = Counter()
                expected = list(convert.events(FIXTURE, split, Counter()))
                self.assertEqual(list(convert.events(drive, split, counts)), expected)
                self.assertEqual(counts["skipped_zero_raw_epochs"], 1)

            # A GNSS-only CSV excerpt still has a usable boot clock after startup.
            (drive / "device_imu.csv").unlink()
            runner = os.environ.get("GSDC_RUNNER")
            report = convert.convert(
                drive,
                Path(work) / "gnss.mcap",
                merge_by_time=True,
                runner=Path(runner) if runner else None,
            )
            self.assertEqual(
                report["events"], {"RawGnss": 3, "Gnss": 3, "skipped_zero_raw_epochs": 1}
            )

    def test_all_zero_raw_epochs_leave_no_trace(self):
        with tempfile.TemporaryDirectory() as work:
            drive = Path(work) / "phone"
            shutil.copytree(FIXTURE, drive)
            for path in (drive / "device_gnss.csv", drive / "supplemental" / "gnss_log.txt"):
                lines = path.read_text().splitlines()
                for i, line in enumerate(lines):
                    if line.startswith("Raw,"):
                        fields = line.split(",")
                        fields[10] = "0"
                        lines[i] = ",".join(fields)
                path.write_text("\n".join(lines))
            output = Path(work) / "empty.mcap"
            for split in (False, True):
                with self.assertRaisesRegex(ValueError, "no WLS fixes.*skipped 3 Raw epochs"):
                    convert.convert(drive, output, merge_by_time=split)
                self.assertFalse(output.exists())

    def test_zero_imu_and_invalid_raw_clocks_are_still_errors(self):
        for row in (
            dict(MessageType="Accel", elapsedRealtimeNanos="0"),
            dict(MessageType="Raw", TimeNanos="42", ChipsetElapsedRealtimeNanos="-1"),
            dict(MessageType="Raw", TimeNanos="42"),
        ):
            with self.assertRaisesRegex(ValueError, "boot clock"):
                list(convert.epochs([row]))

    def test_stale_and_future_gyros(self):
        with tempfile.TemporaryDirectory() as work:
            drive = Path(work)
            shutil.copy(FIXTURE / "device_gnss.csv", drive)
            (drive / "device_imu.csv").write_text(
                "MessageType,elapsedRealtimeNanos,MeasurementX,MeasurementY,MeasurementZ\n"
                "UncalAccel,1,0,0,9.8\nUncalGyro,5,0,0,0\nUncalAccel,4,0,0,9.8\n"
                "UncalAccel,20000005,0,0,9.8\nUncalAccel,20000006,0,0,9.8\n"
            )
            counts = Counter()
            imu = [x["Imu"] for x in convert.events(drive, True, counts) if "Imu" in x]
        self.assertEqual([s["mono_ns"] for s in imu], [20000005])
        self.assertEqual(counts["unpaired_accel"], 3)

    def test_no_silent_epoch_merge(self):
        rows = list(convert.rows(FIXTURE / "device_gnss.csv"))
        with self.assertRaisesRegex(ValueError, "non-contiguous"):
            list(convert.epochs(rows + rows[:1]))
        rows[1]["WlsPositionYEcefMeters"] = "10"
        with self.assertRaisesRegex(ValueError, "inconsistent"):
            convert.wls(rows[:2])

    def test_wls_requires_consistent_positive_utc_and_valid_ecef(self):
        rows = list(convert.rows(FIXTURE / "device_gnss.csv"))[:2]
        self.assertEqual(convert.wls(rows)["utc_ns"], 1700000000000000000)

        with self.assertRaisesRegex(ValueError, "UTC"):
            convert.wls([rows[0], dict(rows[1], utcTimeMillis="1700000000001")])
        with self.assertRaisesRegex(ValueError, "UTC"):
            convert.wls([dict(row, utcTimeMillis="0") for row in rows])

        origin = {f"WlsPosition{axis}EcefMeters": "0" for axis in "XYZ"}
        with self.assertRaisesRegex(ValueError, "ECEF"):
            convert.wls([dict(row, **origin) for row in rows])

    def test_calibrated_data_and_missing_fix(self):
        with tempfile.TemporaryDirectory() as work:
            drive = Path(work)
            shutil.copy(FIXTURE / "device_gnss.csv", drive)
            (drive / "gnss_log.txt").write_text(
                "# Gyro,elapsedRealtimeNanos,GyroXRadPerSec,GyroYRadPerSec,GyroZRadPerSec\n"
                "# Accel,elapsedRealtimeNanos,AccelXMps2,AccelYMps2,AccelZMps2\n"
                "# Raw,TimeNanos,FullBiasNanos,HardwareClockDiscontinuityCount,"
                "ConstellationType,Svid,ChipsetElapsedRealtimeNanos\n"
                "Gyro,100,1,0,0\nAccel,102,0,0,9.81\nRaw,20,-50,0,1,2,103\n"
            )
            counts = Counter()
            events = list(convert.events(drive, False, counts))
        self.assertEqual(events[0]["Imu"]["gyro_rad_s"], [1, 0, 0])
        self.assertIsNone(events[1]["RawGnss"]["bias_nanos"])
        self.assertEqual(counts["no_wls"], 1)
        self.assertEqual(len(events), 2)

    def test_equator_and_pole(self):
        row = next(convert.rows(FIXTURE / "device_gnss.csv"))
        row.update(WlsPositionXEcefMeters="0", WlsPositionYEcefMeters="6378147")
        position = convert.wls([row])
        self.assertAlmostEqual(position["lon_deg"], 90)
        self.assertAlmostEqual(position["alt_ellipsoid_m"], 10)
        row.update(WlsPositionYEcefMeters="0", WlsPositionZEcefMeters="6356752.314245")
        position = convert.wls([row])
        self.assertAlmostEqual(position["lat_deg"], 90)
        self.assertAlmostEqual(position["alt_ellipsoid_m"], 0, places=5)
        self.assertAlmostEqual(convert.horizontal_m(0, 180, 0, -180), 0)

    def test_truth_is_for_scoring_only(self):
        runner = os.environ.get("GSDC_RUNNER")
        runner = Path(runner) if runner else None
        with tempfile.TemporaryDirectory() as work:
            drive = Path(work) / "phone"
            shutil.copytree(FIXTURE, drive)
            output = Path(work) / "example.mcap"
            report = convert.convert(drive, output, runner=runner)
            self.assertEqual(report["matched"], 3)
            self.assertAlmostEqual(report["rms_m"], 3, places=5)
            self.assertAlmostEqual(report["max_m"], 3, places=5)
            self.assertEqual(report["hpl_covered"], 3)
            trace = output.read_bytes()
            self.assertTrue(trace.startswith(b"\x89MCAP0\r\n"))
            with self.assertRaisesRegex(ValueError, "already exists"):
                convert.convert(drive, output, runner=runner)
            truth = drive / "ground_truth.csv"
            truth.write_text(truth.read_text().replace("0.00002694945852", "0"))
            other = Path(work) / "other.mcap"
            self.assertAlmostEqual(convert.convert(drive, other, runner=runner)["rms_m"], 0)
            self.assertEqual(trace, other.read_bytes())
            truth.unlink()
            split = Path(work) / "split.mcap"
            report = convert.convert(drive, split, merge_by_time=True, runner=runner)
            self.assertEqual(report["order"], "merged by time")
            self.assertIsNone(report["hpl_fraction"])
            self.assertIn(b"gsdc-merged", split.read_bytes())


class Metrics(unittest.TestCase):
    def test_matching_and_coverage_denominators(self):
        truth = [
            dict(UnixTimeMillis=str(t), LatitudeDegrees=0, LongitudeDegrees=0)
            for t in (1000, 2000, 3000)
        ]

        def solution(t, east, flagged="false"):
            return dict(
                mono_ns=t,
                utc_ns=t * 1_000_000,
                lat_deg=0,
                lon_deg=math.degrees(east / 6378137),
                hpl_m=3.5,
                overbound=flagged,
            )

        report = convert.score(
            truth,
            [
                solution(950, 7),
                solution(1000, 3),
                solution(2100, 8),
                solution(2100, 4, "true"),
                solution(3101, 0),
            ],
        )
        self.assertEqual((report["matched"], report["reference"]), (2, 3))
        self.assertAlmostEqual(report["rms_m"], math.sqrt(12.5))
        self.assertAlmostEqual(report["max_m"], 4)
        self.assertEqual(report["hpl_fraction"], 0.5)
        self.assertEqual(report["overbound"], 1)
        self.assertEqual(report["overbound_fraction"], 0)
        self.assertIsNone(convert.score(truth, [solution(1000, 1)])["overbound_fraction"])
        empty = convert.score(truth, [])
        for key in ("rms_m", "max_m", "hpl_fraction", "overbound_fraction"):
            self.assertIsNone(empty[key])

    def test_offset_summary_uses_final_matches(self):
        truth = [
            dict(UnixTimeMillis=str(t), LatitudeDegrees=0, LongitudeDegrees=0)
            for t in (1000, 2000, 3000, 4000, 5000, 6000)
        ]

        def solution(mono, utc_ns):
            return dict(mono_ns=mono, utc_ns=utc_ns, lat_deg=0, lon_deg=0, hpl_m=3.5, overbound="false")

        ms = 1_000_000
        report = convert.score(
            truth,
            [
                solution(1, 1000 * ms),  # exact match, 0 ms
                solution(2, 2050 * ms),  # first candidate for 2000 ms, 50 ms
                solution(3, 2000 * ms - 10 * ms),  # closer replacement, 10 ms
                solution(4, 3005 * ms),  # same flush timestamp: earlier row dropped
                solution(4, 3030 * ms),  # last row at the flush timestamp wins, 30 ms
                solution(5, 4000 * ms - 99_999_999),  # just inside MATCH_NS
                solution(6, 5000 * ms + 100 * ms),  # exactly at MATCH_NS
                solution(7, 6000 * ms + 100 * ms + 1),  # just outside MATCH_NS
            ],
        )
        self.assertEqual(report["matched"], 5)
        self.assertAlmostEqual(report["offset"]["median_abs_ms"], 30)
        self.assertAlmostEqual(report["offset"]["max_abs_ms"], 100)
        self.assertEqual(report["offset"]["unmatched_reference"], 1)

    def test_offset_summary_is_null_without_matches(self):
        truth = [dict(UnixTimeMillis="1000", LatitudeDegrees=0, LongitudeDegrees=0)]
        report = convert.score(truth, [])
        self.assertEqual(
            report["offset"],
            dict(median_abs_ms=None, max_abs_ms=None, unmatched_reference=1),
        )
