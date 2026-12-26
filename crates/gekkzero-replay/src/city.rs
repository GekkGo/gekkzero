//! Exact kinematics of an everyday city drive: parked, pull away, turn, red light, hill, turn, stop.

use gekkzero_core::math::{Mat3, Quat, Vec3, omega_ie_enu};

/// Rear axle to phone (forward, left, up), the engine's default. It matters here: in a 90 degree
/// turn the windshield moves sideways at almost 1 m/s while the rear axle does not.
const LEVER_ARM_M: Vec3 = Vec3::new(1.8, 0.0, 0.9);

/// Speed and climb angle are reached, and the turn is completed, smoothly over the leg.
struct Leg {
    duration_s: f64,
    end_speed_mps: f64,
    left_turn_deg: f64,
    end_climb_rad: f64,
}

const fn leg(duration_s: f64, end_speed_mps: f64, left_turn_deg: f64, end_climb_rad: f64) -> Leg {
    Leg {
        duration_s,
        end_speed_mps,
        left_turn_deg,
        end_climb_rad,
    }
}

const START_YAW_RAD: f64 = 2.0;
const LEGS: [Leg; 16] = [
    leg(15.0, 0.0, 0.0, 0.0), // parked
    leg(14.0, 13.9, 0.0, 0.0),
    leg(10.0, 13.9, 0.0, 0.0),
    leg(7.0, 5.0, 0.0, 0.0),
    leg(6.0, 5.0, 90.0, 0.0),
    leg(9.0, 12.0, 0.0, 0.0),
    leg(9.0, 0.0, 0.0, 0.0),
    leg(15.0, 0.0, 0.0, 0.0), // red light
    leg(11.0, 11.0, 0.0, 0.0),
    leg(5.0, 11.0, 0.0, 0.035), // 3.5 % grade
    leg(6.0, 11.0, 0.0, 0.035),
    leg(5.0, 11.0, 0.0, 0.0),
    leg(6.0, 5.0, 0.0, 0.0),
    leg(6.0, 5.0, -90.0, 0.0),
    leg(5.0, 0.0, 0.0, 0.0),
    leg(8.0, 0.0, 0.0, 0.0), // red light
];
pub(crate) const DURATION_S: f64 = 137.0;
/// The steady stretch of the first street.
pub(crate) const CRUISE_S: (f64, f64) = (29.0, 39.0);

/// A value with its first and second time derivative.
#[derive(Clone, Copy)]
struct Smooth {
    value: f64,
    rate: f64,
    accel: f64,
}

impl Smooth {
    /// From `a` to `b` in `duration`, with zero first and second derivatives at both ends.
    fn between(a: f64, b: f64, t: f64, duration: f64) -> Self {
        let u = t / duration;
        let d = b - a;
        Self {
            value: a + d * u * u * u * (10.0 + u * (6.0 * u - 15.0)),
            rate: d * 30.0 * u * u * (1.0 - u) * (1.0 - u) / duration,
            accel: d * 60.0 * u * (1.0 - u) * (1.0 - 2.0 * u) / (duration * duration),
        }
    }
}

/// Speed along the road, yaw and climb angle at time `t`.
fn course(t: f64) -> (Smooth, Smooth, Smooth) {
    let (mut start, mut speed, mut yaw, mut climb) = (0.0, 0.0, START_YAW_RAD, 0.0);
    for (i, l) in LEGS.iter().enumerate() {
        let end_yaw = yaw + l.left_turn_deg.to_radians();
        if t < start + l.duration_s || i == LEGS.len() - 1 {
            let into = (t - start).min(l.duration_s);
            return (
                Smooth::between(speed, l.end_speed_mps, into, l.duration_s),
                Smooth::between(yaw, end_yaw, into, l.duration_s),
                Smooth::between(climb, l.end_climb_rad, into, l.duration_s),
            );
        }
        start += l.duration_s;
        (speed, yaw, climb) = (l.end_speed_mps, end_yaw, l.end_climb_rad);
    }
    unreachable!()
}

fn vehicle_to_enu(yaw: f64, climb: f64) -> Mat3 {
    Quat::from_yaw(yaw)
        .mul(Quat::exp(Vec3::new(0.0, -climb, 0.0)))
        .to_mat3()
}

fn rear_axle_velocity(t: f64) -> Vec3 {
    let (speed, yaw, climb) = course(t);
    vehicle_to_enu(yaw.value, climb.value).mul_vec(Vec3::new(speed.value, 0.0, 0.0))
}

/// Motion of the phone, and what ideal sensors aligned with the vehicle (FLU) measure.
pub(crate) struct Motion {
    pub p: Vec3,
    pub v: Vec3,
    pub yaw: f64,
    pub specific_force: Vec3,
    pub angular_rate: Vec3,
}

pub(crate) struct CityDrive {
    gravity: Vec3,
    earth_rate: Vec3,
    t: f64,
    rear_axle: Vec3,
}

impl CityDrive {
    pub fn new(lat_deg: f64, gravity: Vec3) -> Self {
        Self {
            gravity,
            earth_rate: omega_ie_enu(lat_deg),
            t: 0.0,
            rear_axle: Vec3::ZERO,
        }
    }

    /// Motion at time `t`, which must not go back.
    pub fn advance(&mut self, t: f64) -> Motion {
        // Simpson's rule: position has no closed form while the car turns.
        let dt = t - self.t;
        let sum = rear_axle_velocity(self.t)
            + rear_axle_velocity(self.t + 0.5 * dt).scale(4.0)
            + rear_axle_velocity(t);
        self.rear_axle = self.rear_axle + sum.scale(dt / 6.0);
        self.t = t;

        let (speed, yaw, climb) = course(t);
        let r = vehicle_to_enu(yaw.value, climb.value);
        let forward = r.mul_vec(Vec3::new(1.0, 0.0, 0.0));
        let left = r.mul_vec(Vec3::new(0.0, 1.0, 0.0));
        let up = Vec3::new(0.0, 0.0, 1.0);
        let arm = r.mul_vec(LEVER_ARM_M);

        let w = up.scale(yaw.rate) - left.scale(climb.rate);
        let w_dot = up.scale(yaw.accel)
            - left.scale(climb.accel)
            - up.cross(left).scale(yaw.rate * climb.rate);
        let v_axle = forward.scale(speed.value);
        let v = v_axle + w.cross(arm);
        let a =
            forward.scale(speed.rate) + w.cross(v_axle) + w_dot.cross(arm) + w.cross(w.cross(arm));
        let coriolis = self.earth_rate.cross(v).scale(2.0);
        let to_vehicle = r.transpose();
        Motion {
            p: self.rear_axle + arm,
            v,
            yaw: yaw.value,
            specific_force: to_vehicle.mul_vec(a + coriolis - self.gravity),
            angular_rate: to_vehicle.mul_vec(w + self.earth_rate),
        }
    }
}

/// Vehicle axes to the axes of an Android phone (right, up, out of the screen) in a portrait
/// windshield mount, facing the driver and tilted back by 20 degrees.
pub(crate) fn vehicle_to_portrait_phone() -> Mat3 {
    let (s, c) = (
        libm::sin(20_f64.to_radians()),
        libm::cos(20_f64.to_radians()),
    );
    Mat3([[0.0, -1.0, 0.0], [s, 0.0, c], [-c, 0.0, s]])
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: Vec3 = Vec3::new(0.0, 0.0, -9.79);
    const DT: f64 = 0.01;

    /// Integrates the ideal sensors as an inertial navigation system would, knowing nothing else.
    #[test]
    fn sensors_reproduce_the_ground_truth() {
        let mut drive = CityDrive::new(25.2, G);
        let start = drive.advance(0.0);
        let (mut p, mut v) = (start.p, start.v);
        let mut q = Quat::from_yaw(start.yaw);
        let mut last = start;
        let (mut max_speed, mut max_accel) = (0.0_f64, 0.0_f64);
        for step in 1..=(DURATION_S / DT) as usize {
            let now = drive.advance(step as f64 * DT);
            let (f0, f1) = (last.specific_force, now.specific_force);
            let rate = (last.angular_rate + now.angular_rate).scale(0.5)
                - q.to_mat3().transpose().mul_vec(drive.earth_rate);
            let half = q.mul(Quat::exp(rate.scale(0.5 * DT))).normalize();
            let a = half.to_mat3().mul_vec((f0 + f1).scale(0.5)) + G
                - drive.earth_rate.cross(v).scale(2.0);
            p = p + v.scale(DT) + a.scale(0.5 * DT * DT);
            v = v + a.scale(DT);
            q = q.mul(Quat::exp(rate.scale(DT))).normalize();
            assert!((v - now.v).norm() < 2e-3, "velocity at step {step}");
            assert!((p - now.p).norm() < 0.05, "position at step {step}");
            max_speed = max_speed.max(now.v.norm());
            max_accel = max_accel.max((a.x * a.x + a.y * a.y).sqrt());
            last = now;
        }
        assert!((13.8..14.1).contains(&max_speed), "{max_speed}");
        assert!((2.0..3.0).contains(&max_accel), "{max_accel}");
    }

    #[test]
    fn legs_add_up() {
        assert_eq!(LEGS.iter().map(|l| l.duration_s).sum::<f64>(), DURATION_S);
        for t in [CRUISE_S.0, CRUISE_S.1 - DT] {
            let (speed, yaw, _) = course(t);
            assert_eq!((speed.value, speed.rate, yaw.rate), (13.9, 0.0, 0.0));
        }
    }

    #[test]
    fn a_parked_portrait_phone_feels_gravity_along_its_long_side() {
        let force = CityDrive::new(25.2, G).advance(0.0).specific_force;
        let f = vehicle_to_portrait_phone().mul_vec(force);
        assert!(f.x.abs() < 1e-9 && (f.y - 9.2).abs() < 0.01 && (f.z - 3.35).abs() < 0.01);
    }
}
