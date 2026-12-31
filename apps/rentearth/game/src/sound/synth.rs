//! What sounds are made of: noise, filters, envelopes and struck partials,
//! a buffer of mono samples at a time.

use std::f32::consts::TAU;

/// Samples a second.
pub const RATE: u32 = 48_000;
const HZ: f32 = RATE as f32;

pub fn samples(seconds: f32) -> usize {
    (seconds * HZ) as usize
}

/// Xorshift, so a sound is the same each time it is made.
#[derive(Clone)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995 | 1)
    }

    /// Nought to one.
    pub fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }

    pub fn noise(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }

    pub fn within(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.unit()
    }
}

/// Noise losing three decibels an octave (Kellet's filter), about one in
/// height.
pub struct Pink {
    rng: Rng,
    held: [f32; 6],
}

impl Pink {
    pub fn new(seed: u32) -> Self {
        let mut pink = Self {
            rng: Rng::new(seed),
            held: [0.0; 6],
        };
        for _ in 0..4096 {
            pink.next();
        }
        pink
    }

    pub fn next(&mut self) -> f32 {
        const POLES: [(f32, f32); 6] = [
            (0.99886, 0.0555179),
            (0.99332, 0.0750759),
            (0.96900, 0.153852),
            (0.86650, 0.3104856),
            (0.55000, 0.5329522),
            (-0.7616, -0.0168980),
        ];
        let white = self.rng.noise();
        let mut sum = white * 0.5362;
        for (held, (keeps, takes)) in self.held.iter_mut().zip(POLES) {
            *held = *held * keeps + white * takes;
            sum += *held;
        }
        sum * 0.25
    }
}

/// A state-variable filter (Simper's), steady however fast it is swept.
#[derive(Default, Clone)]
pub struct Filter {
    a: f32,
    b: f32,
}

pub struct Bands {
    pub low: f32,
    pub band: f32,
    pub high: f32,
}

impl Filter {
    /// `band` is one in height at its middle, whatever `q` is.
    pub fn run(&mut self, x: f32, hertz: f32, q: f32) -> Bands {
        let g = (std::f32::consts::PI * hertz.clamp(10.0, HZ * 0.45) / HZ).tan();
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let v3 = x - self.b;
        let v1 = a1 * (self.a + g * v3);
        let v2 = self.b + g * v1;
        self.a = 2.0 * v1 - self.a;
        self.b = 2.0 * v2 - self.b;
        Bands {
            low: v2,
            band: v1 * k,
            high: x - k * v1 - v2,
        }
    }

    pub fn low(&mut self, x: f32, hertz: f32) -> f32 {
        self.run(x, hertz, 0.707).low
    }

    pub fn high(&mut self, x: f32, hertz: f32) -> f32 {
        self.run(x, hertz, 0.707).high
    }

    pub fn band(&mut self, x: f32, hertz: f32, q: f32) -> f32 {
        self.run(x, hertz, q).band
    }
}

/// Up over `attack` seconds and dying away after, to a third each `decay`.
pub fn struck(t: f32, attack: f32, decay: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    let up = (t / attack.max(1e-4)).min(1.0);
    up * up * (3.0 - 2.0 * up) * (-(t - attack).max(0.0) / decay).exp()
}

/// A rise and fall about `middle`, `wide` seconds either side.
pub fn swell(t: f32, middle: f32, wide: f32) -> f32 {
    (-((t - middle) / wide).powi(2)).exp()
}

/// A sine whose hertz may change from sample to sample.
#[derive(Default, Clone)]
pub struct Tone(f32);

impl Tone {
    pub fn at(phase: f32) -> Self {
        Self(phase)
    }

    /// Turns through a cycle so far, nought to one.
    pub fn turn(&mut self, hertz: f32) -> f32 {
        self.0 = (self.0 + hertz / HZ).fract();
        self.0
    }

    pub fn sine(&mut self, hertz: f32) -> f32 {
        (self.turn(hertz) * TAU).sin()
    }
}

/// Struck partials, each (hertz, height, decay): a bell's, a plate's.
pub struct Modes(Vec<(Tone, f32, f32, f32)>);

impl Modes {
    /// Each partial's pitch strayed by up to `stray` of itself.
    pub fn new(partials: &[(f32, f32, f32)], stray: f32, rng: &mut Rng) -> Self {
        Self(
            partials
                .iter()
                .map(|(hertz, height, decay)| {
                    let hertz = hertz * (1.0 + stray * rng.noise());
                    (Tone::at(rng.unit()), hertz, *height, *decay)
                })
                .collect(),
        )
    }

    pub fn ring(&mut self, t: f32, attack: f32) -> f32 {
        self.0
            .iter_mut()
            .map(|(tone, hertz, height, decay)| {
                tone.sine(*hertz) * *height * struck(t, attack, *decay)
            })
            .sum()
    }
}

/// A slow sway, nought in the mean, that comes round `turns` times in
/// `round` seconds, so a loop of that length has no seam in it.
pub fn sway(t: f32, round: f32, turns: f32, from: f32) -> f32 {
    (TAU * (turns * t / round + from)).sin()
}

/// Three sways that do not keep step, nought to one: a gust's rise and fall.
pub fn gusts(t: f32, round: f32, turns: [f32; 3], from: f32) -> f32 {
    let sum = 0.5 * sway(t, round, turns[0], from)
        + 0.3 * sway(t, round, turns[1], from * 2.3 + 0.2)
        + 0.2 * sway(t, round, turns[2], from * 3.7 + 0.6);
    0.5 + 0.5 * sum
}

/// Rounds off what is past its range, harder the more it is `driven`.
pub fn driven(x: f32, drive: f32) -> f32 {
    (x * drive).tanh()
}

/// `seconds` of sound, `at` called with each sample's time.
pub fn made(seconds: f32, mut at: impl FnMut(f32) -> f32) -> Vec<f32> {
    (0..samples(seconds)).map(|n| at(n as f32 / HZ)).collect()
}

/// `seconds` of sound that goes round with no seam: made `over` seconds
/// long, the rest faded into the start, at even power as noise adds.
pub fn looped(seconds: f32, over: f32, mut at: impl FnMut(f32) -> f32) -> Vec<f32> {
    let (n, fade) = (samples(seconds), samples(over));
    let long: Vec<f32> = (0..n + fade).map(|i| at(i as f32 / HZ)).collect();
    let mut made = long[..n].to_vec();
    for i in 0..fade {
        let x = i as f32 / fade as f32 * std::f32::consts::FRAC_PI_2;
        made[i] = long[i] * x.sin() + long[n + i] * x.cos();
    }
    made
}

/// `grain` laid into `bed` from sample `from`, past its end and round.
pub fn laid(bed: &mut [f32], from: usize, grain: impl Iterator<Item = f32>) {
    let n = bed.len();
    for (i, x) in grain.enumerate() {
        bed[(from + i) % n] += x;
    }
}

fn centred(made: &mut [f32]) {
    let mean = made.iter().sum::<f32>() / made.len().max(1) as f32;
    for x in made {
        *x -= mean;
    }
}

pub fn rms(made: &[f32]) -> f32 {
    (made.iter().map(|x| x * x).sum::<f32>() / made.len().max(1) as f32).sqrt()
}

pub fn peak(made: &[f32]) -> f32 {
    made.iter().fold(0.0, |most, x| most.max(x.abs()))
}

/// How loud a loop is left, and the most any sound's peak may be.
pub const BED: f32 = 0.12;
pub const PEAK: f32 = 0.9;

/// Hertz under which the ear hears nothing and a speaker wastes itself.
const RUMBLE: f32 = 36.0;

/// A loop left as loud as every other, its peaks rounded off.
pub fn bed(mut made: Vec<f32>) -> Vec<f32> {
    centred(&mut made);
    // Twice round, the first only to settle, so its seam stays whole.
    let mut rumble = Filter::default();
    for x in &made {
        rumble.high(*x, RUMBLE);
    }
    for x in &mut made {
        *x = rumble.high(*x, RUMBLE);
    }
    let by = BED / rms(&made).max(1e-6);
    for x in &mut made {
        let y = *x * by;
        let over = y.abs() - 0.5;
        *x = match over > 0.0 {
            true => y.signum() * (0.5 + 0.4 * (over / 0.4).tanh()),
            false => y,
        };
    }
    made
}

/// A sound played once: off nought at either end, its peak brought to
/// [`PEAK`].
pub fn once(mut made: Vec<f32>) -> Vec<f32> {
    let mut rumble = Filter::default();
    for x in &mut made {
        *x = rumble.high(*x, RUMBLE);
    }
    let n = made.len();
    let (begins, ends) = (samples(0.0005), samples(0.02).min(n / 4));
    for (i, x) in made.iter_mut().enumerate().take(begins) {
        *x *= i as f32 / begins as f32;
    }
    for i in 0..ends {
        let x = i as f32 / ends as f32;
        made[n - 1 - i] *= x * x * (3.0 - 2.0 * x);
    }
    let by = PEAK / peak(&made).max(1e-6);
    for x in &mut made {
        *x *= by;
    }
    made
}
