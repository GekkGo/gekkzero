"""Run with python3 -m unittest discover -s bench/urbannav -p test_compare_city.py."""

import csv
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("compare_city.py")
HEADER = "engine,drive,imu,receiver,speed_acc_mps,windows,exit_err_m,median_err_m,alarm_s\n"


class CompareCity(unittest.TestCase):
    def compare(self, baseline, candidate, header=HEADER):
        with tempfile.TemporaryDirectory() as tmp:
            paths = [Path(tmp) / name for name in ("baseline.csv", "candidate.csv")]
            for path, rows in zip(paths, (baseline, candidate)):
                path.write_text(header + "\n".join(rows) + "\n", encoding="utf-8")
            return subprocess.run([sys.executable, "-I", SCRIPT, *paths], capture_output=True, text=True)

    def test_shuffled_rows_and_regression(self):
        old = [
            "a,medium,phone,ublox.f9p,missing,2,20,8.1,1",
            "a,deep,xsens,ublox.f9p,0.5,2,42,5,12.3",
            "a,deep,phone,ublox.f9p,0.5,2,10,2,0",
        ]
        new = [
            "b,deep,phone,ublox.f9p,.50,2,8,1,0",
            "b,medium,phone,ublox.f9p,,2,8,8.3,0",
            "b,deep,xsens,ublox.f9p,0.5,2,50,7,12.4",
        ]
        result = self.compare(old, new)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.compare(old[::-1], new[::-1]).stdout, result.stdout)
        self.assertEqual(list(csv.reader(result.stdout.splitlines())), [
            ["drive", "imu", "receiver", "speed_acc_mps", "baseline_engine", "candidate_engine",
             "match", "delta_median_err_m", "delta_exit_err_m", "delta_alarm_s"],
            ["deep", "phone", "ublox.f9p", "0.5", "a", "b", "paired", "-1", "-2", "+0"],
            ["deep", "xsens", "ublox.f9p", "0.5", "a", "b", "paired", "+2", "+8", "+0.1"],
            ["medium", "phone", "ublox.f9p", "missing", "a", "b", "paired", "+0.2", "-12", "-1"],
        ])

    def test_missing_accuracy_is_distinct_from_zero_and_missing_metrics_are_not_zero(self):
        result = self.compare(
            ["a,deep,phone,gps,missing,3,1,2,3", "a,deep,phone,gps,0,3,1,,0"],
            ["b,deep,phone,gps,0.0,3,2,3,missing", "b,deep,phone,other,0,3,1,2,3"],
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.splitlines()[1:], [
            "deep,phone,gps,missing,a,missing,baseline_only,missing,missing,missing",
            "deep,phone,gps,0,a,b,paired,missing,+1,missing",
            "deep,phone,other,0,missing,b,candidate_only,missing,missing,missing",
        ])

    def test_same_receiver_on_two_drives(self):
        result = self.compare(
            ['a,deep,phone,"gps,1",0,3,1,2,3', 'a,harsh,phone,"gps,1",0,3,4,5,6'],
            ['b,deep,phone,"gps,1",0,3,6,5,4', 'b,harsh,phone,"gps,1",0,3,3,2,1'],
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.splitlines()[1:], [
            'deep,phone,"gps,1",0,a,b,paired,+3,+5,+1',
            'harsh,phone,"gps,1",0,a,b,paired,-3,-1,-5',
        ])

    def test_duplicate_key_even_across_engines(self):
        rows = ["a,deep,phone,gps,0,1,2,3,4", "b,deep,phone,gps,0.00,1,5,6,7"]
        for old, new in ((rows, []), ([], rows)):
            result = self.compare(old, new)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("duplicate", result.stderr)
            self.assertIn("gps", result.stderr)
            self.assertEqual(result.stdout, "")

    def test_missing_column_or_nonfinite_value(self):
        for header, rows, column in [
            (HEADER.replace("alarm_s", "other"), [], "alarm_s"),
            (HEADER, ["b,deep,phone,gps,NaN,1,2,3,4"], "speed_acc_mps"),
        ]:
            result = self.compare([], rows, header)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(column, result.stderr)
            self.assertEqual(result.stdout, "")
