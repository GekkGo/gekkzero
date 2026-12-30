"""A simulated drive through a tunnel: GNSS disappears for a minute and comes back.

Everything here is computed, nothing was measured on a road. Needs only gekkzero.
"""

import gekkzero


def main():
    drive = gekkzero.simulate("tunnel", seed=42)
    print(f"Synthetic drive of {drive.duration_s:.0f} s, seed {drive.seed}")
    print(f"No GNSS from {drive.fault_start_s:.0f} s to {drive.fault_end_s:.0f} s\n")

    print("   s  integrity             mode                    radius    true error")
    for solution, error_m in zip(drive.solutions, drive.horizontal_errors_m, strict=True):
        t = round(drive.seconds(solution.mono_ns))
        if t % 10 == 5:
            state = f"{solution.integrity:<21} {solution.nav_mode:<22}"
            print(f"{t:>4}  {state} {solution.hpl_m:>6.1f} m {error_m:>9.1f} m")

    # The true error is only known because the drive is simulated.
    print(
        f"\nHorizontal error: {drive.score.ate_2d_rmse_m:.1f} m RMS, {drive.score.ate_2d_max_m:.1f} m at most"
    )


if __name__ == "__main__":
    main()
