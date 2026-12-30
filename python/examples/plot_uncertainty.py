"""Plot a simulated tunnel drive: the path, and the error against the protection level.

pip install matplotlib numpy
python plot_uncertainty.py [IMAGE.png]
"""

import sys

import matplotlib

import gekkzero

if len(sys.argv) > 1:
    matplotlib.use("Agg")  # needs no screen

import matplotlib.pyplot as plt


def main():
    drive = gekkzero.simulate("tunnel")
    data = drive.to_numpy()
    seconds = (data["mono_ns"] - data["mono_ns"][0]) / 1e9
    start, end = drive.fault_start_s, drive.fault_end_s
    inside = (seconds >= start) & (seconds <= end)

    figure, (path, error) = plt.subplots(1, 2, figsize=(11, 4.5), layout="constrained")
    figure.suptitle(f"Simulated drive, seed {drive.seed}, GekkZero engine {gekkzero.ENGINE_VERSION}")

    truth = drive.ground_truth
    path.plot([p.lon_deg for p in truth], [p.lat_deg for p in truth], color="0.7", lw=5, label="true path")
    path.plot(data["lon_deg"], data["lat_deg"], color="#267858", label="GekkZero")
    path.plot(data["lon_deg"][inside], data["lat_deg"][inside], color="#c2410c", label="without GNSS")
    path.set(xlabel="longitude (degrees)", ylabel="latitude (degrees)")
    path.ticklabel_format(useOffset=False)
    path.tick_params(axis="x", rotation=30)
    path.legend()

    error.axvspan(start, end, color="0.92", label="no GNSS")
    error.semilogy(seconds, data["hpl_m"], color="#267858", label="protection level (estimate)")
    error.semilogy(seconds, drive.horizontal_errors_m, color="#c2410c", label="true error (simulation only)")
    error.set(xlabel="seconds", ylabel="metres")
    error.legend()

    if len(sys.argv) > 1:
        figure.savefig(sys.argv[1], dpi=150)
    else:
        plt.show()


if __name__ == "__main__":
    main()
