//! The mixing desk. The game sets how loud each bed is and cues sounds; the
//! sound device's own thread mixes them here, a block at a time, without
//! waiting on the game: beds and voices into buses, what is outside muffled
//! by what is between, a room's echo, and a limiter over all of it.

use std::num::NonZero;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use bevy::asset::Asset;
use bevy::audio::{Decodable, Source};
use bevy::prelude::{Resource, TypePath};

use super::bank::{Bank, Bed, Bus, Clip, Sound};
use super::synth::RATE;

/// Samples mixed at once, either ear: under three milliseconds.
pub const BLOCK: usize = 128;
/// Sounds played once that may be heard at the same time.
pub const VOICES: usize = 28;
/// Seconds within which a screen's sound is not begun again.
const TWIN: f64 = 0.05;
/// Cues kept until the mixer next looks.
const CUES: usize = 64;
/// Seconds a bed's loudness takes to follow what is asked, and what is let
/// go of to make room takes to fade.
const FOLLOWS: f32 = 0.09;
const FADES: f32 = 0.006;
/// Hertz past which nothing is muffled.
const CLEAR: f32 = 17_000.0;
/// How loud the effects are before the rest gives way to them, how far it
/// gives, and the seconds it takes to come back.
const DUCKS_FROM: f32 = 0.12;
const DUCKS_TO: f32 = 0.5;
const DUCKS_FOR: f32 = 0.45;
/// The loudest the world's own sounds may be, rain and thunder and all, as
/// the mean of 50 ms; seconds it takes to come back up.
const WORLD_MOST: f32 = 0.17;
const WORLD_BACK: f32 = 0.6;
/// The most the mix may be; seconds the limiter takes to let go.
const CEILING: f32 = 0.89;
const RELEASES: f32 = 0.18;
/// Samples the limiter hears ahead.
const AHEAD: usize = 192;
/// Too faint to hear, and enough that nothing dies away into numbers so small
/// they are slow to add up.
const STIR: f32 = 1e-15;
/// Between the ears, the most one hears a sound before the other.
const EARS: f32 = 0.00055;

struct Level(AtomicU32);

impl Level {
    fn new(x: f32) -> Self {
        Self(AtomicU32::new(x.to_bits()))
    }
    fn set(&self, x: f32) {
        self.0.store(x.to_bits(), Ordering::Relaxed);
    }
    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

/// How a bed is heard now: its loudness (one its own), how fast it runs,
/// where to the side it is (-1 left, 1 right), and hertz it is muffled past.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub loud: f32,
    pub rate: f32,
    pub side: f32,
    pub tone: f32,
}

impl Default for Heard {
    fn default() -> Self {
        Self {
            loud: 0.0,
            rate: 1.0,
            side: 0.0,
            tone: CLEAR,
        }
    }
}

struct BedLevels {
    loud: Level,
    rate: Level,
    side: Level,
    tone: Level,
}

/// A sound to play once.
#[derive(Clone, Copy, Debug)]
pub struct Cue {
    pub sound: Sound,
    /// Which of those made of it.
    pub nth: usize,
    pub loud: f32,
    pub rate: f32,
    pub side: f32,
    pub tone: f32,
    /// Seconds before it is heard.
    pub after: f32,
}

/// What the whole of it is heard through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub world: f32,
    pub ship: f32,
    pub effects: f32,
    pub ui: f32,
    pub master: f32,
    /// Hertz the world and the effects, and the ship, are muffled past.
    pub outside: f32,
    pub hull: f32,
    /// How much is thrown back, nought to one, and how close by.
    pub echo: f32,
    pub close: f32,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            world: 1.0,
            ship: 1.0,
            effects: 1.0,
            ui: 1.0,
            master: 1.0,
            outside: CLEAR,
            hull: CLEAR,
            echo: 0.0,
            close: 0.0,
        }
    }
}

impl Room {
    fn numbers(self) -> [f32; 9] {
        [
            self.world,
            self.ship,
            self.effects,
            self.ui,
            self.master,
            self.outside,
            self.hull,
            self.echo,
            self.close,
        ]
    }

    fn of(n: [f32; 9]) -> Self {
        let [world, ship, effects, ui, master, outside, hull, echo, close] = n;
        Self {
            world,
            ship,
            effects,
            ui,
            master,
            outside,
            hull,
            echo,
            close,
        }
    }

    fn bus(&self, bus: Bus) -> f32 {
        match bus {
            Bus::World => self.world,
            Bus::Ship => self.ship,
            Bus::Effects => self.effects,
            Bus::Ui => self.ui,
        }
    }
}

struct Shared {
    bank: OnceLock<Arc<Bank>>,
    cues: Mutex<Vec<Cue>>,
    beds: [BedLevels; Bed::ALL.len()],
    room: [Level; 9],
}

/// The game's side of the mixer, and what Bevy plays.
#[derive(Resource, Asset, TypePath, Clone)]
pub struct Desk(Arc<Shared>);

impl Default for Desk {
    fn default() -> Self {
        let quiet = Heard::default();
        Self(Arc::new(Shared {
            bank: OnceLock::new(),
            cues: Mutex::new(Vec::with_capacity(CUES)),
            beds: std::array::from_fn(|_| BedLevels {
                loud: Level::new(quiet.loud),
                rate: Level::new(quiet.rate),
                side: Level::new(quiet.side),
                tone: Level::new(quiet.tone),
            }),
            room: Room::default().numbers().map(Level::new),
        }))
    }
}

impl Desk {
    pub fn load(&self, bank: Bank) {
        let _ = self.0.bank.set(Arc::new(bank));
    }

    pub fn loaded(&self) -> bool {
        self.0.bank.get().is_some()
    }

    pub fn bed(&self, bed: Bed, heard: Heard) {
        let levels = &self.0.beds[bed as usize];
        levels.loud.set(heard.loud);
        levels.rate.set(heard.rate);
        levels.side.set(heard.side);
        levels.tone.set(heard.tone);
    }

    pub fn cue(&self, cue: Cue) {
        if !self.loaded() {
            return;
        }
        if let Ok(mut cues) = self.0.cues.lock()
            && cues.len() < CUES
        {
            cues.push(cue);
        }
    }

    pub fn room(&self, room: Room) {
        for (level, x) in self.0.room.iter().zip(room.numbers()) {
            level.set(x);
        }
    }
}

impl Decodable for Desk {
    type Decoder = Mixer;

    fn decoder(&self) -> Mixer {
        Mixer::new(self.clone())
    }
}

/// The share of the way a smoothed number goes in `dt` to get there in
/// about `over`.
fn eased(dt: f32, over: f32) -> f32 {
    1.0 - (-dt / over).exp()
}

/// Two one-pole low passes, one after the other.
#[derive(Clone, Copy, Default)]
struct Muffle {
    a: f32,
    b: f32,
}

impl Muffle {
    /// How much of the way to each sample it goes, for `hertz`.
    fn share(hertz: f32) -> f32 {
        match hertz >= CLEAR {
            true => 1.0,
            false => 1.0 - (-std::f32::consts::TAU * hertz.max(20.0) / RATE as f32).exp(),
        }
    }

    fn run(&mut self, x: f32, share: f32) -> f32 {
        self.a += (x - self.a) * share;
        self.b += (self.a - self.b) * share;
        self.b
    }
}

fn sides(side: f32) -> [f32; 2] {
    let turn = (side.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    // One either ear straight ahead.
    [
        turn.cos() * std::f32::consts::SQRT_2,
        turn.sin() * std::f32::consts::SQRT_2,
    ]
}

/// The sample at `at`, between the two either side of it; nought past the
/// ends.
fn between(clip: &[f32], at: f32, whole: usize) -> f32 {
    let one = clip.get(whole).copied().unwrap_or(0.0);
    let two = clip.get(whole + 1).copied().unwrap_or(0.0);
    one + (two - one) * at
}

#[derive(Clone, Copy, Default)]
struct BedVoice {
    at: f64,
    gains: [f32; 2],
    rate: f32,
    tone: f32,
    muffle: [Muffle; 2],
}

struct Voice {
    sound: Sound,
    clip: Clip,
    /// Samples into it, below nought before it is heard.
    at: f64,
    rate: f64,
    gains: [f32; 2],
    /// Samples each ear hears it after the other.
    late: [f64; 2],
    share: f32,
    muffle: [Muffle; 2],
    bus: Bus,
    echo: f32,
    /// Let go of: how much of it is left, going down.
    left: f32,
    leaving: bool,
}

type Ears = [[f32; BLOCK]; 2];

/// A network of eight delays fed back on each other: the echo of whatever
/// stands about.
struct Echo {
    lines: [Vec<f32>; 8],
    at: [usize; 8],
    damp: [f32; 8],
}

impl Echo {
    /// Samples each line is: none a multiple of another.
    const LONG: [usize; 8] = [1_487, 1_777, 2_143, 2_503, 2_953, 3_511, 4_127, 4_799];

    fn new() -> Self {
        Self {
            lines: Self::LONG.map(|n| vec![0.0; n]),
            at: [0; 8],
            damp: [0.0; 8],
        }
    }

    /// `keeps` of it each time round, the high of it lost by `soft`.
    fn run(&mut self, x: f32, keeps: f32, soft: f32) -> [f32; 2] {
        for ((damp, line), at) in self.damp.iter_mut().zip(&self.lines).zip(self.at) {
            *damp += (line[at] - *damp) * soft;
        }
        let out = self.damp;
        // A Householder reflection: each line into all, none gained.
        let shared = out.iter().sum::<f32>() * 0.25;
        for n in 0..8 {
            let i = self.at[n];
            let sign = if n % 2 == 0 { 1.0 } else { -1.0 };
            self.lines[n][i] = x * sign + (out[n] - shared) * keeps;
            self.at[n] = (i + 1) % Self::LONG[n];
        }
        [
            (out[0] - out[2] + out[4] - out[6]) * 0.5,
            (out[1] - out[3] + out[5] - out[7]) * 0.5,
        ]
    }
}

/// Holds the mix under [`CEILING`], hearing a little ahead so it is down by
/// the time a peak comes.
struct Limiter {
    held: [[f32; 2]; AHEAD],
    at: usize,
    gain: f32,
    /// Samples the last peak still has to go before it is out.
    hold: usize,
    wanted: f32,
}

impl Limiter {
    fn new() -> Self {
        Self {
            held: [[0.0; 2]; AHEAD],
            at: 0,
            gain: 1.0,
            hold: 0,
            wanted: 1.0,
        }
    }

    fn run(&mut self, x: [f32; 2]) -> [f32; 2] {
        let x = x.map(|x| if x.is_finite() { x } else { 0.0 });
        let most = x[0].abs().max(x[1].abs());
        let needs = (CEILING / most.max(1e-9)).min(1.0);
        if needs <= self.wanted {
            (self.wanted, self.hold) = (needs, AHEAD);
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.wanted += (1.0 - self.wanted) / (RELEASES * RATE as f32);
        }
        // Down within what it hears ahead, up as the peak lets go.
        self.gain += (self.wanted - self.gain) * 5.0 / AHEAD as f32;
        let out = std::mem::replace(&mut self.held[self.at], x);
        self.at = (self.at + 1) % AHEAD;
        out.map(|x| {
            let y = x * self.gain;
            let over = y.abs() - CEILING;
            match over > 0.0 {
                true => y.signum() * (CEILING + 0.1 * (over / 0.1).tanh()),
                false => y,
            }
        })
    }
}

pub struct Mixer {
    desk: Desk,
    bank: Option<Arc<Bank>>,
    cues: Vec<Cue>,
    beds: [BedVoice; Bed::ALL.len()],
    voices: Vec<Voice>,
    buses: Box<[Ears; 4]>,
    sent: Box<[f32; BLOCK]>,
    /// The room as it is, following the room as it is asked to be.
    room: Room,
    came: bool,
    muffles: [[Muffle; 2]; 4],
    echo: Echo,
    far: Muffle,
    /// How loud the effects are, and so how far the rest gives way.
    loudest: f32,
    ducked: f32,
    limiter: Limiter,
    world: Leveller,
    out: [f32; BLOCK * 2],
    next: usize,
}

impl Mixer {
    pub fn new(desk: Desk) -> Self {
        let beds = std::array::from_fn(|n| BedVoice {
            // Each set off from a place of its own.
            at: n as f64 * 9_973.0,
            rate: 1.0,
            tone: CLEAR,
            ..Default::default()
        });
        Self {
            desk,
            bank: None,
            cues: Vec::with_capacity(CUES),
            beds,
            voices: Vec::with_capacity(VOICES * 2),
            buses: Box::new([[[0.0; BLOCK]; 2]; 4]),
            sent: Box::new([0.0; BLOCK]),
            room: Room::default(),
            came: false,
            muffles: Default::default(),
            echo: Echo::new(),
            far: Muffle::default(),
            loudest: 0.0,
            ducked: 1.0,
            limiter: Limiter::new(),
            world: Leveller::default(),
            out: [0.0; BLOCK * 2],
            next: BLOCK * 2,
        }
    }

    fn mix(&mut self) {
        const DT: f32 = BLOCK as f32 / RATE as f32;
        for ears in self.buses.iter_mut().flatten() {
            ears.fill(0.0);
        }
        self.sent.fill(0.0);
        if self.bank.is_none() {
            self.bank = self.desk.0.bank.get().cloned();
        }
        let asked = Room::of(std::array::from_fn(|n| self.desk.0.room[n].get()));
        let was = self.room;
        if !std::mem::replace(&mut self.came, true) {
            self.room = asked;
        }
        let (by, mut now) = (eased(DT, 0.12), self.room.numbers());
        for (x, to) in now.iter_mut().zip(asked.numbers()) {
            *x += (to - *x) * by;
        }
        self.room = Room::of(now);
        self.cue();
        self.run_beds(DT);
        self.run_voices(DT);
        self.out(was, DT);
    }

    fn cue(&mut self) {
        // Cues the game is this moment writing wait for the next block.
        if let Ok(mut cues) = self.desk.0.cues.try_lock() {
            std::mem::swap(&mut *cues, &mut self.cues);
        }
        let Some(bank) = &self.bank else {
            self.cues.clear();
            return;
        };
        for cue in self.cues.drain(..) {
            let made = &bank.sounds[cue.sound.index()];
            let plays = cue.sound.plays();
            let clip = made[cue.nth % made.len()].clone();
            let loud = plays.loud * cue.loud;
            let twin = |v: &Voice| v.sound == cue.sound && v.at < TWIN * f64::from(RATE);
            if plays.bus == Bus::Ui && self.voices.iter().any(twin) {
                continue;
            }
            let same = |v: &&mut Voice| !v.leaving && v.sound == cue.sound;
            if self.voices.iter_mut().filter(same).count() >= cue.sound.most() {
                let faintest = self.voices.iter_mut().filter(same);
                match faintest.min_by(|a, b| a.rest().total_cmp(&b.rest())) {
                    Some(voice) if voice.rest() < loud => voice.leaving = true,
                    _ => continue,
                }
            }
            let heard = self.voices.iter().filter(|v| !v.leaving).count();
            if heard >= VOICES {
                let faintest = self
                    .voices
                    .iter_mut()
                    .filter(|v| !v.leaving && v.bus != Bus::Ui)
                    .min_by(|a, b| a.rest().total_cmp(&b.rest()));
                match faintest {
                    Some(voice) if voice.rest() < loud => voice.leaving = true,
                    _ => continue,
                }
            }
            if self.voices.len() >= VOICES * 2 {
                continue;
            }
            let late = f64::from(cue.side * EARS * RATE as f32);
            self.voices.push(Voice {
                sound: cue.sound,
                clip,
                at: -f64::from(cue.after.max(0.0) * RATE as f32 * cue.rate),
                rate: f64::from(cue.rate),
                gains: sides(cue.side).map(|gain| gain * loud),
                late: [late.max(0.0), (-late).max(0.0)],
                share: Muffle::share(cue.tone),
                muffle: Default::default(),
                bus: plays.bus,
                echo: plays.echo,
                left: 1.0,
                leaving: false,
            });
        }
    }

    fn run_beds(&mut self, dt: f32) {
        let Some(bank) = &self.bank else {
            return;
        };
        let by = eased(dt, FOLLOWS);
        for ((bed, voice), clip) in Bed::ALL.iter().zip(&mut self.beds).zip(&bank.beds) {
            let levels = &self.desk.0.beds[*bed as usize];
            let n = clip.len() as f64;
            let wide = bed.wide();
            let loud = levels.loud.get();
            let wanted = match wide {
                true => [loud; 2],
                false => sides(levels.side.get()).map(|side| side * loud),
            };
            let from = voice.gains;
            for (gain, to) in voice.gains.iter_mut().zip(wanted) {
                *gain += (to - *gain) * by;
            }
            voice.rate += (levels.rate.get() - voice.rate) * by;
            voice.tone += (levels.tone.get() - voice.tone) * by;
            let step = f64::from(voice.rate.clamp(0.1, 4.0));
            if from.iter().chain(&voice.gains).all(|gain| *gain < 1e-4) {
                voice.gains = [0.0; 2];
                voice.at = (voice.at + step * BLOCK as f64) % n;
                continue;
            }
            let share = Muffle::share(voice.tone);
            let apart = if wide { n * 0.5 } else { 0.0 };
            let ears = &mut self.buses[bed.bus() as usize];
            for i in 0..BLOCK {
                let along = i as f32 / BLOCK as f32;
                for (ear, out) in ears.iter_mut().enumerate() {
                    let at = (voice.at + apart * ear as f64) % n;
                    let whole = at as usize;
                    let two = if whole + 1 == clip.len() {
                        0
                    } else {
                        whole + 1
                    };
                    let x = clip[whole] + (clip[two] - clip[whole]) * (at - whole as f64) as f32;
                    let x = voice.muffle[ear].run(x, share);
                    out[i] += x * (from[ear] + (voice.gains[ear] - from[ear]) * along);
                }
                voice.at = (voice.at + step) % n;
            }
        }
    }

    fn run_voices(&mut self, dt: f32) {
        let fade = dt / FADES;
        for voice in &mut self.voices {
            let was = voice.left;
            if voice.leaving {
                voice.left = (voice.left - fade).max(0.0);
            }
            let ears = &mut self.buses[voice.bus as usize];
            for i in 0..BLOCK {
                let left = was + (voice.left - was) * (i as f32 / BLOCK as f32);
                for (ear, out) in ears.iter_mut().enumerate() {
                    let at = voice.at - voice.late[ear];
                    if at < 0.0 {
                        continue;
                    }
                    let whole = at as usize;
                    let x = between(&voice.clip, (at - whole as f64) as f32, whole);
                    let x = voice.muffle[ear].run(x, voice.share) * voice.gains[ear] * left;
                    out[i] += x;
                    self.sent[i] += x * voice.echo * 0.5;
                }
                voice.at += voice.rate;
            }
        }
        self.voices
            .retain(|v| v.at < v.clip.len() as f64 + 64.0 && !(v.leaving && v.left <= 0.0));
    }

    /// The buses into the two ears.
    fn out(&mut self, was: Room, dt: f32) {
        let room = self.room;
        let shares = [
            Muffle::share(room.outside),
            Muffle::share(room.hull),
            Muffle::share(room.outside),
            1.0,
        ];
        let keeps = 0.62 + 0.2 * room.close;
        let soft = 0.25 + 0.25 * room.close;
        let effects = &self.buses[Bus::Effects as usize];
        let loudest = effects
            .iter()
            .flatten()
            .fold(0.0f32, |most, x| most.max(x.abs()))
            * room.effects;
        self.loudest = loudest.max(self.loudest * (-dt / DUCKS_FOR).exp());
        let over = (self.loudest - DUCKS_FROM).max(0.0);
        let ducks = (1.0 - over * 0.9).max(DUCKS_TO);
        let ducked = self.ducked;
        self.ducked += (ducks - ducked) * eased(dt, 0.012);
        const BUSES: [Bus; 4] = [Bus::World, Bus::Ship, Bus::Effects, Bus::Ui];
        for i in 0..BLOCK {
            let along = i as f32 / BLOCK as f32;
            let mix = |from: f32, to: f32| from + (to - from) * along;
            let gives = mix(ducked, self.ducked);
            let mut sum = [0.0; 2];
            for bus in BUSES {
                let gain = mix(was.bus(bus), room.bus(bus))
                    * match bus {
                        Bus::World | Bus::Ship => gives,
                        _ => 1.0,
                    };
                let held = match bus {
                    Bus::World => {
                        let ears = &self.buses[Bus::World as usize];
                        self.world.run([ears[0][i], ears[1][i]])
                    }
                    _ => 1.0,
                };
                for (ear, out) in sum.iter_mut().enumerate() {
                    let x = self.buses[bus as usize][ear][i] * held;
                    let muffle = &mut self.muffles[bus as usize][ear];
                    *out += muffle.run(x + STIR, shares[bus as usize]) * gain;
                }
            }
            let sent = self.far.run(self.sent[i] + STIR, shares[0].min(0.6));
            let thrown = self.echo.run(sent, keeps, soft);
            let echo = mix(was.echo, room.echo) * mix(was.effects, room.effects);
            let master = mix(was.master, room.master);
            for (out, thrown) in sum.iter_mut().zip(thrown) {
                *out = (*out + thrown * echo) * master;
            }
            let [left, right] = self.limiter.run(sum);
            self.out[i * 2] = left;
            self.out[i * 2 + 1] = right;
        }
    }

    #[cfg(test)]
    pub fn playing(&self) -> usize {
        self.voices.iter().filter(|v| !v.leaving).count()
    }

    #[cfg(test)]
    pub fn of(&self, sound: Sound) -> usize {
        let same = |v: &&Voice| !v.leaving && v.sound == sound;
        self.voices.iter().filter(same).count()
    }

    /// How far the limiter holds it down.
    #[cfg(test)]
    pub fn held(&self) -> f32 {
        self.limiter.gain
    }

    #[cfg(test)]
    pub fn world_held(&self) -> f32 {
        self.world.gain
    }
}

/// Keeps a bus under [`WORLD_MOST`], by its loudness rather than its peaks.
struct Leveller {
    power: f32,
    gain: f32,
}

impl Default for Leveller {
    fn default() -> Self {
        Self {
            power: 0.0,
            gain: 1.0,
        }
    }
}

impl Leveller {
    fn run(&mut self, x: [f32; 2]) -> f32 {
        let hz = RATE as f32;
        let now = (x[0] * x[0] + x[1] * x[1]) * 0.5;
        if now.is_finite() {
            self.power += (now - self.power) * (1.0 - (-1.0 / (0.05 * hz)).exp());
        }
        let wanted = (WORLD_MOST / self.power.sqrt().max(1e-9)).min(1.0);
        let over = match wanted < self.gain {
            true => 0.01,
            false => WORLD_BACK,
        };
        self.gain += (wanted - self.gain) * (1.0 - (-1.0 / (over * hz)).exp());
        self.gain
    }
}

impl Voice {
    /// How loud what is left of it is.
    fn rest(&self) -> f32 {
        let left = 1.0 - (self.at.max(0.0) / self.clip.len() as f64) as f32;
        self.gains[0].max(self.gains[1]) * left
    }
}

impl Iterator for Mixer {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.next >= self.out.len() {
            self.mix();
            self.next = 0;
        }
        let x = self.out[self.next];
        self.next += 1;
        Some(x)
    }
}

impl Source for Mixer {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> NonZero<u16> {
        const { NonZero::new(2).unwrap() }
    }

    fn sample_rate(&self) -> NonZero<u32> {
        const { NonZero::new(RATE).unwrap() }
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
