"""Compare two UrbanNav city CSVs. Deltas are candidate minus baseline."""

import argparse
import csv
from decimal import Decimal, InvalidOperation
import sys

KEY = ("drive", "imu", "receiver", "speed_acc_mps")
METRICS = ("median_err_m", "exit_err_m", "alarm_s")


def number(row, field):
    value = row[field].strip()
    if value in ("", "missing"):
        return None
    try:
        result = Decimal(value)
        if result.is_finite():
            return result
    except InvalidOperation:
        pass
    raise ValueError(f"invalid {field}: {value!r}")


def read_city(path):
    runs = {}
    with open(path, encoding="utf-8-sig", newline="") as source:
        reader = csv.DictReader(source, strict=True)
        for field in ("engine", *KEY, *METRICS):
            if (reader.fieldnames or []).count(field) != 1:
                raise ValueError(f"{path}: expected exactly one {field} column")
        for row in reader:
            try:
                if None in row or None in row.values():
                    raise ValueError("wrong number of columns")
                engine = row["engine"].strip()
                labels = tuple(row[field].strip() for field in KEY[:3])
                if not engine or not all(labels):
                    raise ValueError("expected engine, drive, imu and receiver")
                key = (*labels, number(row, "speed_acc_mps"))
                if key in runs:
                    raise ValueError(f"duplicate city key {key}")
                runs[key] = engine, [number(row, field) for field in METRICS]
            except ValueError as error:
                raise ValueError(f"{path}:{reader.line_num}: {error}") from error
    return runs


def delta(old, new):
    if old is None or new is None:
        return "missing"
    return format(new - old, "+")


def compare(baseline, candidate, output):
    writer = csv.writer(output, lineterminator="\n")
    writer.writerow([*KEY, "baseline_engine", "candidate_engine", "match",
                     *(f"delta_{field}" for field in METRICS)])
    absent = ("missing", [None] * len(METRICS))
    keys = baseline.keys() | candidate.keys()
    for key in sorted(keys, key=lambda k: (k[:3], k[3] is not None, k[3])):
        before, old = baseline.get(key, absent)
        after, new = candidate.get(key, absent)
        match = "paired"
        if key not in baseline:
            match = "candidate_only"
        elif key not in candidate:
            match = "baseline_only"
        speed = "missing" if key[3] is None else format(key[3].normalize(), "f")
        writer.writerow([*key[:3], speed, before, after, match, *map(delta, old, new)])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline")
    parser.add_argument("candidate")
    args = parser.parse_args()
    try:
        compare(read_city(args.baseline), read_city(args.candidate), sys.stdout)
    except (OSError, ValueError, csv.Error) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
