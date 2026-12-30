"""Feed the engine one measurement at a time, as a program with real sensors does.

The sensors here are invented: a car that stands for 5 s, speeds up to 15 m/s towards the east, and
then drives on without GNSS. Needs only gekkzero.
"""

import math

import gekkzero

SECOND = 1_000_000_000
START = 100 * SECOND  # any monotonic clock, in nanoseconds
G = 9.81
METRES_PER_DEGREE = 111_320 * math.cos(math.radians(25.2))


def drive(t):
    """Acceleration, speed and distance after t seconds."""
    moving = min(max(t - 5, 0), 10)
    coasting = max(t - 15, 0)
    return (1.5 if 5 <= t < 15 else 0.0), 1.5 * moving, 0.75 * moving**2 + 15 * coasting


def main():
    # This phone lies flat with its x axis forward, so its axes are those of the car.
    engine = gekkzero.Engine("pvt-only", mount=(1, 0, 0, 0))

    for i in range(40 * 100):
        t = i / 100
        now = START + i * SECOND // 100
        acceleration, speed, distance = drive(t)

        if not engine.push_imu(now, accel_mps2=(acceleration, 0, G), gyro_rad_s=(0, 0, 0)):
            print("the engine refused an IMU sample")

        if i % 100 == 0 and t < 30:
            engine.push_gnss(
                now,
                lat_deg=25.2,
                lon_deg=55.27 + distance / METRES_PER_DEGREE,
                alt_ellipsoid_m=-17.0,
                h_acc_m=3.0,
                v_acc_m=None,  # this receiver does not say
                vel_enu_mps=(speed, 0, 0),
                speed_acc_mps=0.3,
            )

        solution = engine.step(now)
        if i % 500 == 499:
            if solution.has_position:
                east, north, _ = solution.vel_enu_mps
                place = f"{solution.lat_deg:.5f}, {solution.lon_deg:.5f}, {math.hypot(east, north):4.1f} m/s"
                print(f"{t:5.1f} s  {place}  radius {solution.hpl_m:5.1f} m  {solution.integrity}")
            else:
                print(f"{t:5.1f} s  no position yet")

    print(f"refused {engine.refused}, dropped {engine.dropped}")


if __name__ == "__main__":
    main()
