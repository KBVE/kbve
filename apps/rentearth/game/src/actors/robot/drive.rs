//! How a two-wheeled robot's wheels and body answer its going: the wheels
//! as a differential pair, the body balanced over them on a spring.

/// Metres from its middle to each wheel, and the wheels' radius.
pub const HALF_TRACK: f32 = 0.143;
pub const WHEEL: f32 = 0.35;
/// Radians of lean a metre a second gained or lost a second; the spring's
/// stiffness and its damping, a share of critical; the idle wobble's reach
/// in radians and its pace in radians a second.
const LEAN: f32 = 0.05;
const STIFF: f32 = 40.0;
const DAMPED: f32 = 0.45;
const WOBBLE: f32 = 0.012;
const WOBBLES: f32 = 1.7;
/// The most it leans either way, past the ground's own slope.
const MOST: f32 = 0.12;

/// How far each wheel rolls, left then right, for the robot going `ahead`
/// metres and turning `turned` radians (left, as yaw grows) in that time.
pub fn wheels(ahead: f32, turned: f32) -> (f32, f32) {
    (ahead - turned * HALF_TRACK, ahead + turned * HALF_TRACK)
}

/// The body's pitch about the axle, radians: below nought it leans forward.
#[derive(Debug, Default, Clone, Copy)]
pub struct Balance {
    pub pitch: f32,
    spin: f32,
    speed: f32,
    pushed: f32,
    slope: f32,
}

impl Balance {
    /// A frame of `dt` going at `speed`, over ground rising `rise` a metre
    /// ahead (none known, it keeps the last), stood still or not, `t` seconds
    /// in, `seed` its own.
    pub fn settle(
        &mut self,
        speed: f32,
        rise: Option<f32>,
        still: bool,
        t: f32,
        seed: f32,
        dt: f32,
    ) {
        if dt <= 0.0 {
            return;
        }
        let pushed = (speed - self.speed) / dt;
        self.speed = speed;
        self.pushed += (pushed - self.pushed) * (1.0 - (-8.0 * dt).exp());
        if let Some(rise) = rise {
            self.slope += (rise.atan() - self.slope) * (1.0 - (-6.0 * dt).exp());
        }
        let wobble = match still {
            true => {
                WOBBLE * ((t * WOBBLES + seed).sin() + 0.4 * (t * WOBBLES * 2.3 + seed * 1.7).sin())
            }
            false => 0.0,
        };
        let wanted = self.slope + (-LEAN * self.pushed).clamp(-MOST, MOST) + wobble;
        let damping = 2.0 * DAMPED * STIFF.sqrt();
        self.spin += (STIFF * (wanted - self.pitch) - damping * self.spin) * dt;
        self.pitch += self.spin * dt;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Straight on, both wheels roll alike; turned on the spot, they roll
    /// against each other; on a curve, the outer one rolls further.
    #[test]
    fn the_wheels_are_a_differential_pair() {
        let (l, r) = wheels(1.0, 0.0);
        assert_eq!(l, r);
        let (l, r) = wheels(0.0, 0.5);
        assert!(l < 0.0 && r > 0.0 && (l + r).abs() < 1e-6);
        let (l, r) = wheels(1.0, 0.3);
        assert!(r > l && l > 0.0, "turning left, the right is outer");
        let (l, r) = wheels(1.0, -0.3);
        assert!(l > r && r > 0.0);
    }

    /// Speeding up it leans forward, braking it rocks back, and stood it
    /// settles to a small wobble upright.
    #[test]
    fn it_leans_into_its_going() {
        let dt = 1.0 / 60.0;
        let mut b = Balance::default();
        let mut least: f32 = 0.0;
        for n in 0..30 {
            b.settle(
                n as f32 * dt * 1.2,
                Some(0.0),
                false,
                n as f32 * dt,
                0.0,
                dt,
            );
            least = least.min(b.pitch);
        }
        assert!(least < -0.02, "forward {least}");
        let mut most: f32 = 0.0;
        for n in 0..30 {
            b.settle(
                0.6 - n as f32 * dt * 1.2,
                Some(0.0),
                false,
                n as f32 * dt,
                0.0,
                dt,
            );
            most = most.max(b.pitch);
        }
        assert!(most > 0.02, "back {most}");
        for n in 0..600 {
            b.settle(0.0, Some(0.0), true, n as f32 * dt, 0.0, dt);
        }
        assert!(b.pitch.abs() < 0.03 && b.pitch.abs() > 0.0);
    }

    /// Up a slope its body tips with the ground.
    #[test]
    fn it_follows_the_ramp() {
        let dt = 1.0 / 60.0;
        let mut b = Balance::default();
        for n in 0..300 {
            b.settle(0.7, Some(0.33), false, n as f32 * dt, 0.0, dt);
        }
        assert!((b.pitch - 0.33f32.atan()).abs() < 0.02, "{}", b.pitch);
    }
}
