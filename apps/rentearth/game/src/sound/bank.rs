//! Every sound the game makes: what it is made of, how loud and on which
//! bus it plays, and how far it carries. All of it is made as the game
//! starts, off the frame, from the pieces in `synth`.

use std::sync::Arc;

use super::synth::*;

pub type Clip = Arc<[f32]>;

/// What a sound's loudness is set with, and what hushes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bus {
    World,
    Ship,
    Effects,
    Ui,
}

/// What goes on and on, its loudness following the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bed {
    WindLow,
    WindBody,
    WindHigh,
    Surf,
    OpenSea,
    Rain,
    Downpour,
    City,
    EngineRumble,
    EngineRoar,
    EngineWhine,
    Hover,
    Entry,
    Rotor,
    OwnRotor,
    Sizzle,
}

impl Bed {
    pub const ALL: [Bed; 16] = [
        Bed::WindLow,
        Bed::WindBody,
        Bed::WindHigh,
        Bed::Surf,
        Bed::OpenSea,
        Bed::Rain,
        Bed::Downpour,
        Bed::City,
        Bed::EngineRumble,
        Bed::EngineRoar,
        Bed::EngineWhine,
        Bed::Hover,
        Bed::Entry,
        Bed::Rotor,
        Bed::OwnRotor,
        Bed::Sizzle,
    ];

    pub fn bus(self) -> Bus {
        match self {
            Bed::EngineRumble | Bed::EngineRoar | Bed::EngineWhine | Bed::Hover | Bed::Entry => {
                Bus::Ship
            }
            Bed::Rotor | Bed::OwnRotor | Bed::Sizzle => Bus::Effects,
            _ => Bus::World,
        }
    }

    /// Whether it is all round the ear, each ear hearing another part of it,
    /// rather than off to one side.
    pub fn wide(self) -> bool {
        !matches!(
            self,
            Bed::Rotor | Bed::OwnRotor | Bed::EngineWhine | Bed::Sizzle
        )
    }

    fn make(self) -> Vec<f32> {
        bed(match self {
            Bed::WindLow => wind_low(),
            Bed::WindBody => wind_body(),
            Bed::WindHigh => wind_high(),
            Bed::Surf => surf(),
            Bed::OpenSea => open_sea(),
            Bed::Rain => rain(),
            Bed::Downpour => downpour(),
            Bed::City => city(),
            Bed::EngineRumble => engine_rumble(),
            Bed::EngineRoar => engine_roar(),
            Bed::EngineWhine => engine_whine(),
            Bed::Hover => hover(),
            Bed::Entry => entry(),
            Bed::Rotor => rotor(94.0),
            Bed::OwnRotor => flutter_rotor(141.0),
            Bed::Sizzle => sizzle(),
        })
    }
}

/// What a foot comes down on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    Grass,
    Sand,
    Stone,
    Metal,
    Snow,
    Leaves,
    Water,
}

impl Surface {
    pub const ALL: [Surface; 7] = [
        Surface::Grass,
        Surface::Sand,
        Surface::Stone,
        Surface::Metal,
        Surface::Snow,
        Surface::Leaves,
        Surface::Water,
    ];
}

/// What is played once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    Step(Surface),
    Land,
    Splash,
    Whoosh,
    Rifle,
    DryFire,
    Reload,
    Laser,
    ShipGun,
    HitMetal,
    HitBody,
    ShieldHit,
    ShieldDown,
    Explosion,
    Falling,
    Thunder,
    Crack,
    UiHover,
    UiClick,
    UiOpen,
    UiShut,
    PickStrike,
    OreBreaks,
    Taken,
    BossRises,
    BossWinds,
    BossBlast,
    BossWave,
    BossBlink,
    BossFalls,
    HullHit,
    ShotHome,
    PanDown,
    Ding,
    Burns,
    QuestTaken,
    QuestStep,
    QuestDone,
}

/// How a sound is played: how many of it are made, its bus, its loudness,
/// metres off it is heard whole and metres it is gone by, and the share of
/// it thrown back by what stands about.
pub struct Plays {
    pub made: usize,
    pub bus: Bus,
    pub loud: f32,
    pub near: f32,
    pub far: f32,
    pub echo: f32,
}

impl Sound {
    pub fn all() -> impl Iterator<Item = Sound> {
        use Sound::*;
        Surface::ALL.into_iter().map(Step).chain([
            Land, Splash, Whoosh, Rifle, DryFire, Reload, Laser, ShipGun, HitMetal, HitBody,
            ShieldHit, ShieldDown, Explosion, Falling, Thunder, UiHover, UiClick, UiOpen, UiShut,
            PickStrike, OreBreaks, Taken, BossRises, BossWinds, BossBlast, BossWave, BossBlink,
            BossFalls, HullHit, ShotHome, PanDown, Ding, Burns, QuestTaken, QuestStep, QuestDone,
            Crack,
        ])
    }

    #[cfg(test)]
    pub const COUNT: usize = Surface::ALL.len() + 37;

    pub fn index(self) -> usize {
        match self {
            Sound::Step(on) => on as usize,
            Sound::Land => 7,
            Sound::Splash => 8,
            Sound::Whoosh => 9,
            Sound::Rifle => 10,
            Sound::DryFire => 11,
            Sound::Reload => 12,
            Sound::Laser => 13,
            Sound::ShipGun => 14,
            Sound::HitMetal => 15,
            Sound::HitBody => 16,
            Sound::ShieldHit => 17,
            Sound::ShieldDown => 18,
            Sound::Explosion => 19,
            Sound::Falling => 20,
            Sound::Thunder => 21,
            Sound::UiHover => 22,
            Sound::UiClick => 23,
            Sound::UiOpen => 24,
            Sound::UiShut => 25,
            Sound::PickStrike => 26,
            Sound::OreBreaks => 27,
            Sound::Taken => 28,
            Sound::BossRises => 29,
            Sound::BossWinds => 30,
            Sound::BossBlast => 31,
            Sound::BossWave => 32,
            Sound::BossBlink => 33,
            Sound::BossFalls => 34,
            Sound::HullHit => 35,
            Sound::ShotHome => 36,
            Sound::PanDown => 37,
            Sound::Ding => 38,
            Sound::Burns => 39,
            Sound::QuestTaken => 40,
            Sound::QuestStep => 41,
            Sound::QuestDone => 42,
            Sound::Crack => 43,
        }
    }

    pub fn plays(self) -> Plays {
        let plays = |made, bus, loud, near, far, echo| Plays {
            made,
            bus,
            loud,
            near,
            far,
            echo,
        };
        use Bus::*;
        match self {
            Sound::Step(Surface::Metal) => plays(5, Effects, 0.13, 3.0, 45.0, 0.3),
            Sound::Step(Surface::Water) => plays(5, Effects, 0.18, 3.0, 45.0, 0.1),
            Sound::Step(_) => plays(5, Effects, 0.12, 3.0, 40.0, 0.1),
            Sound::Land => plays(3, Effects, 0.26, 4.0, 50.0, 0.2),
            Sound::Splash => plays(3, Effects, 0.34, 5.0, 90.0, 0.1),
            Sound::Whoosh => plays(3, Effects, 0.2, 4.0, 40.0, 0.05),
            Sound::Rifle => plays(4, Effects, 0.8, 8.0, 1_200.0, 0.55),
            Sound::DryFire => plays(1, Effects, 0.2, 3.0, 25.0, 0.1),
            Sound::Reload => plays(1, Effects, 0.26, 3.0, 30.0, 0.1),
            Sound::Laser => plays(4, Effects, 0.3, 5.0, 220.0, 0.25),
            Sound::ShipGun => plays(3, Effects, 0.55, 20.0, 900.0, 0.2),
            Sound::HitMetal => plays(4, Effects, 0.34, 5.0, 150.0, 0.25),
            Sound::HitBody => plays(3, Effects, 0.36, 5.0, 90.0, 0.1),
            Sound::ShieldHit => plays(4, Effects, 0.4, 5.0, 180.0, 0.35),
            Sound::ShieldDown => plays(1, Effects, 0.5, 6.0, 180.0, 0.35),
            Sound::Explosion => plays(3, Effects, 0.85, 20.0, 2_500.0, 0.5),
            Sound::Falling => plays(2, Effects, 0.35, 10.0, 200.0, 0.2),
            Sound::Thunder => plays(4, World, 0.5, 500.0, 12_000.0, 0.3),
            Sound::Crack => plays(2, World, 0.45, 500.0, 12_000.0, 0.3),
            Sound::UiHover => plays(1, Ui, 0.07, 1.0, 2.0, 0.0),
            Sound::UiClick => plays(2, Ui, 0.2, 1.0, 2.0, 0.0),
            Sound::UiOpen | Sound::UiShut => plays(1, Ui, 0.16, 1.0, 2.0, 0.0),
            Sound::PickStrike => plays(3, Effects, 0.34, 4.0, 80.0, 0.2),
            Sound::OreBreaks => plays(2, Effects, 0.42, 4.0, 80.0, 0.2),
            Sound::Taken => plays(1, Ui, 0.12, 1.0, 2.0, 0.0),
            Sound::BossRises => plays(1, Effects, 0.5, 25.0, 300.0, 0.4),
            Sound::BossWinds => plays(1, Effects, 0.4, 12.0, 160.0, 0.2),
            Sound::BossBlast => plays(3, Effects, 0.5, 10.0, 250.0, 0.4),
            Sound::BossWave => plays(1, Effects, 0.6, 14.0, 250.0, 0.4),
            Sound::BossBlink => plays(2, Effects, 0.4, 8.0, 160.0, 0.3),
            Sound::BossFalls => plays(1, Effects, 0.6, 25.0, 300.0, 0.4),
            Sound::HullHit => plays(3, Ship, 0.6, 1.0, 2.0, 0.0),
            Sound::ShotHome => plays(3, Effects, 0.4, 15.0, 700.0, 0.2),
            Sound::PanDown => plays(1, Effects, 0.3, 3.0, 25.0, 0.2),
            Sound::Ding => plays(1, Effects, 0.22, 3.0, 25.0, 0.2),
            Sound::Burns => plays(1, Effects, 0.3, 3.0, 25.0, 0.1),
            Sound::QuestTaken => plays(1, Ui, 0.2, 1.0, 2.0, 0.0),
            Sound::QuestStep => plays(1, Ui, 0.17, 1.0, 2.0, 0.0),
            Sound::QuestDone => plays(1, Ui, 0.26, 1.0, 2.0, 0.0),
        }
    }

    /// The most of it heard at once.
    pub fn most(self) -> usize {
        match self {
            Sound::Step(_) | Sound::Laser | Sound::HitMetal | Sound::HitBody => 4,
            Sound::UiHover | Sound::UiClick => 2,
            _ if self.plays().bus == Bus::Ui => 1,
            Sound::BossRises | Sound::BossWinds | Sound::BossFalls | Sound::Burns => 1,
            _ => 3,
        }
    }

    fn make(self, nth: usize) -> Vec<f32> {
        let seed = (self.index() * 101 + nth * 7 + 3) as u32;
        once(match self {
            Sound::Step(on) => step(on, seed),
            Sound::Land => land(seed),
            Sound::Splash => splash(seed),
            Sound::Whoosh => whoosh(seed),
            Sound::Rifle => rifle(seed),
            Sound::DryFire => dry_fire(seed),
            Sound::Reload => reload(seed),
            Sound::Laser => laser(seed),
            Sound::ShipGun => ship_gun(seed),
            Sound::HitMetal => hit_metal(seed),
            Sound::HitBody => hit_body(seed),
            Sound::ShieldHit => shield_hit(seed),
            Sound::ShieldDown => shield_down(seed),
            Sound::Explosion => explosion(seed),
            Sound::Falling => falling(seed),
            Sound::Thunder => thunder(seed),
            Sound::Crack => crack(seed),
            Sound::UiHover => ui_hover(),
            Sound::UiClick => ui_click(seed),
            Sound::UiOpen => ui_sweep(700.0, 1_500.0),
            Sound::UiShut => ui_sweep(1_300.0, 600.0),
            Sound::PickStrike => pick_strike(seed),
            Sound::OreBreaks => ore_breaks(seed),
            Sound::Taken => taken(seed),
            Sound::BossRises => boss_rises(seed),
            Sound::BossWinds => boss_winds(seed),
            Sound::BossBlast => boss_blast(seed),
            Sound::BossWave => boss_wave(seed),
            Sound::BossBlink => boss_blink(seed),
            Sound::BossFalls => boss_falls(seed),
            Sound::HullHit => hull_hit(seed),
            Sound::ShotHome => shot_home(seed),
            Sound::PanDown => pan_down(seed),
            Sound::Ding => ding(seed),
            Sound::Burns => burns(seed),
            Sound::QuestTaken => chimes(&[(0.0, 587.3), (0.13, 880.0)], 0.3),
            Sound::QuestStep => chimes(&[(0.0, 880.0), (0.09, 1_318.5)], 0.18),
            Sound::QuestDone => chimes(
                &[(0.0, 587.3), (0.12, 740.0), (0.24, 880.0), (0.36, 1_174.7)],
                0.4,
            ),
        })
    }
}

/// Every sound, made.
pub struct Bank {
    pub beds: Vec<Clip>,
    pub sounds: Vec<Vec<Clip>>,
}

impl Bank {
    pub fn make() -> Self {
        Self {
            beds: Bed::ALL.iter().map(|bed| bed.make().into()).collect(),
            sounds: Sound::all()
                .map(|sound| {
                    (0..sound.plays().made)
                        .map(|nth| sound.make(nth).into())
                        .collect()
                })
                .collect(),
        }
    }
}

fn wind_low() -> Vec<f32> {
    let (mut pink, mut low, mut sub) = (Pink::new(11), Filter::default(), Filter::default());
    const ROUND: f32 = 23.0;
    looped(ROUND, 3.0, |t| {
        let gust = gusts(t, ROUND, [1.0, 2.0, 3.0], 0.1);
        let x = low.run(pink.next(), 120.0 + 110.0 * gust, 0.7).low;
        sub.high(x, 45.0) * (0.5 + 0.6 * gust)
    })
}

fn wind_body() -> Vec<f32> {
    let mut pink = Pink::new(12);
    let mut bands: [Filter; 3] = Default::default();
    const ROUND: f32 = 29.0;
    looped(ROUND, 3.0, |t| {
        let x = pink.next();
        let (one, two) = (
            gusts(t, ROUND, [2.0, 3.0, 5.0], 0.4),
            gusts(t, ROUND, [1.0, 3.0, 4.0], 0.75),
        );
        let body = bands[0].band(x, 320.0 + 160.0 * one, 0.8) * (0.45 + 0.6 * one)
            + bands[1].band(x, 560.0 + 260.0 * two, 0.9) * (0.15 + 0.5 * two);
        bands[2].low(body, 1_300.0)
    })
}

/// The wind through what stands in it: a breath that rises and falls in
/// broad bands, never narrow enough to whistle.
fn wind_high() -> Vec<f32> {
    let mut pink = Pink::new(13);
    let (mut bands, mut air, mut under) = (
        <[Filter; 3]>::default(),
        Filter::default(),
        Filter::default(),
    );
    const ROUND: f32 = 19.0;
    looped(ROUND, 3.0, |t| {
        let x = under.high(pink.next(), 420.0);
        let mut sum = air.low(bands[2].high(x, 1_500.0), 3_400.0) * 0.2;
        for (n, (hertz, q, height)) in [(850.0, 1.1, 1.0), (1_500.0, 1.3, 0.6)]
            .into_iter()
            .enumerate()
        {
            let at = n as f32 * 0.37;
            let wander = sway(t, ROUND, [2.0, 3.0][n], at) + 0.5 * sway(t, ROUND, 5.0, at);
            let gust = gusts(t, ROUND, [1.0, 2.0, 3.0], at).powi(2);
            sum += bands[n].band(x, hertz * 2f32.powf(0.2 * wander), q) * height * gust;
        }
        sum
    })
}

/// Four waves coming in on a beach: each swells, breaks and drains away
/// hissing down the sand, none like the last.
fn surf() -> Vec<f32> {
    const ROUND: f32 = 24.0;
    /// When each breaks, and how big it is.
    const WAVES: [(f32, f32); 4] = [(2.4, 0.8), (8.7, 1.0), (14.2, 0.62), (20.3, 0.92)];
    let mut pink = Pink::new(21);
    let mut white = Rng::new(22);
    let mut filters: [Filter; 5] = Default::default();
    looped(ROUND, 2.0, |t| {
        let (mut swells, mut breaks, mut drains, mut falls) = (0.0, 0.0, 0.0, 0.0);
        for (at, big) in WAVES {
            let since = (t - at + ROUND * 1.5).rem_euclid(ROUND) - ROUND * 0.5;
            swells += big * swell(since, -0.3, 1.3);
            let broke: f32 = big * struck(since + 0.35, 0.7, 1.15);
            breaks += broke;
            falls += broke * broke;
            drains += big * struck(since - 0.5, 1.3, 1.7);
        }
        let x = pink.next();
        let deep = filters[0].low(x, 190.0) * 0.8 * (0.2 + swells);
        let crash = filters[1].run(x, 420.0 + 1_100.0 * falls.min(1.0), 0.7).low * breaks * 2.4;
        let spray = filters[2].high(x, 2_000.0) * (breaks * 1.2 + 0.06);
        let hiss = filters[3].band(white.noise(), 4_800.0 - 1_800.0 * drains.min(1.0), 0.8);
        let sand = hiss * drains * (0.18 + 0.08 * white.unit());
        let lap = filters[4].band(x, 500.0, 0.8) * 0.12;
        deep + crash + spray + sand + lap
    })
}

fn open_sea() -> Vec<f32> {
    let mut pink = Pink::new(23);
    let mut filters: [Filter; 3] = Default::default();
    const ROUND: f32 = 15.0;
    looped(ROUND, 2.0, |t| {
        let x = pink.next();
        let (big, small) = (
            gusts(t, ROUND, [2.0, 3.0, 5.0], 0.2),
            gusts(t, ROUND, [5.0, 8.0, 13.0], 0.9),
        );
        filters[0].low(x, 190.0) * 0.45 * (0.5 + big)
            + filters[1].band(x, 380.0 + 240.0 * small, 1.0) * small * small * 1.6
            + filters[2].high(x, 3_000.0) * 0.3 * big
    })
}

/// `drops` a second, each a short chirp somewhere between two pitches.
fn drops(bed: &mut [f32], rng: &mut Rng, drops: f32, hertz: (f32, f32), height: f32, long: f32) {
    let count = (drops * bed.len() as f32 / RATE as f32) as usize;
    for _ in 0..count {
        let from = (rng.unit() * bed.len() as f32) as usize;
        // Few loud, many faint.
        let loud = height * rng.unit().powi(4).max(0.02);
        let (pitch, decay) = (
            hertz.0 * (hertz.1 / hertz.0).powf(rng.unit()),
            long * rng.within(0.4, 1.4),
        );
        let mut tone = Tone::at(rng.unit());
        let mut grit = rng.clone();
        let grain = (0..samples(decay * 6.0)).map(move |i| {
            let t = i as f32 / RATE as f32;
            let body = 0.6 * tone.sine(pitch * (1.0 + 4.0 * t)) + 0.4 * grit.noise();
            loud * body * struck(t, 0.0004, decay)
        });
        laid(bed, from, grain);
    }
}

/// `each` a second of tiny impacts: a click rung through a band of its
/// own, few loud and many faint, lower ones fuller so the whole falls off
/// as pink noise does, thicker in some stretches of the loop than others.
fn impacts(
    bed: &mut [f32],
    rng: &mut Rng,
    each: f32,
    hertz: (f32, f32),
    height: f32,
    long: (f32, f32),
) {
    let round = bed.len() as f32 / RATE as f32;
    let mut count = (each * round) as usize;
    while count > 0 {
        let at = rng.unit() * round;
        let busy = 0.6 + 0.25 * sway(at, round, 3.0, 0.1) + 0.15 * sway(at, round, 7.0, 0.6);
        if rng.unit() > busy {
            continue;
        }
        count -= 1;
        let centre = hertz.0 * (hertz.1 / hertz.0).powf(rng.unit());
        let loud = height * rng.unit().powi(4).max(0.01) * (1_000.0 / centre).powf(0.85);
        let (q, decay) = (rng.within(0.6, 1.6), rng.within(long.0, long.1));
        let (mut noise, mut ring) = (rng.clone(), Filter::default());
        rng.unit();
        let grain = (0..samples(decay * 6.0)).map(move |i| {
            let t = i as f32 / RATE as f32;
            ring.band(noise.noise() * struck(t, 0.00005, decay), centre, q) * loud
        });
        laid(bed, samples(at), grain);
    }
}

/// Drops landing close by: a soft, round tap, low and dull.
fn taps(bed: &mut [f32], rng: &mut Rng, each: f32, height: f32) {
    let round = bed.len() as f32 / RATE as f32;
    for _ in 0..(each * round) as usize {
        let from = samples(rng.unit() * round);
        let loud = height * rng.within(0.25, 1.0).powi(2);
        let (dull, decay) = (rng.within(500.0, 1_600.0), rng.within(0.004, 0.011));
        let (mut noise, mut soft) = (rng.clone(), Filter::default());
        rng.unit();
        let grain = (0..samples(decay * 6.0)).map(move |i| {
            let t = i as f32 / RATE as f32;
            loud * soft.low(noise.noise() * struck(t, 0.0012, decay), dull)
        });
        laid(bed, from, grain);
    }
}

/// Rain on the deck and the hull about the ear: a dark wash that swells and
/// eases over some seconds, the patter in it, and the odd drop close by.
fn rainfall(round: f32, seed: u32, heavy: f32) -> Vec<f32> {
    let mut pink = Pink::new(seed);
    let mut filters: [Filter; 4] = Default::default();
    let mut made = looped(round, 2.0, |_| {
        let x = filters[3].high(pink.next(), 150.0);
        let hull = filters[0].band(x, 320.0 + 80.0 * heavy, 0.9);
        let wash = filters[1].low(x, 900.0) * 0.6;
        let air = filters[2].band(x, 1_400.0, 0.7) * 0.25;
        hull + wash + air
    });
    let mut rng = Rng::new(seed + 1);
    impacts(
        &mut made,
        &mut rng,
        700.0 + 1_300.0 * heavy,
        (250.0, 2_500.0),
        0.8,
        (0.0004, 0.002),
    );
    taps(&mut made, &mut rng, 5.0 + 7.0 * heavy, 0.35);
    let (mut one, mut two) = (Filter::default(), Filter::default());
    // Twice round, the first only to settle, so its seam stays whole.
    for x in &made {
        two.low(one.low(*x, 2_700.0), 2_700.0);
    }
    for x in &mut made {
        *x = two.low(one.low(*x, 2_700.0), 2_700.0);
    }
    let from = rng.unit();
    for (i, x) in made.iter_mut().enumerate() {
        let t = i as f32 / RATE as f32;
        let swell = 0.5 * sway(t, round, (round / 7.0).round(), from)
            + 0.3 * sway(t, round, (round / 4.5).round(), from * 2.3)
            + 0.2 * sway(t, round, (round / 3.2).round(), from * 3.7);
        *x *= 10f32.powf(0.25 * swell);
    }
    made
}

fn rain() -> Vec<f32> {
    rainfall(19.0, 31, 0.0)
}

fn downpour() -> Vec<f32> {
    rainfall(23.0, 33, 1.0)
}

fn sizzle() -> Vec<f32> {
    const ROUND: f32 = 6.0;
    let mut pink = Pink::new(35);
    let mut filters: [Filter; 2] = Default::default();
    let mut made = looped(ROUND, 1.0, |t| {
        let fat = 0.75 + 0.25 * sway(t, ROUND, 3.0, 0.4);
        let hiss = filters[0].high(pink.next(), 2_600.0);
        filters[1].low(hiss, 9_500.0) * 0.5 * fat
    });
    let mut rng = Rng::new(36);
    drops(&mut made, &mut rng, 500.0, (2_500.0, 9_000.0), 0.5, 0.0018);
    drops(&mut made, &mut rng, 16.0, (500.0, 1_500.0), 0.45, 0.006);
    made
}

/// A city heard from its streets: the hum of it, its traffic going by far
/// off, and now and then something set down.
fn city() -> Vec<f32> {
    const ROUND: f32 = 24.0;
    let mut pink = Pink::new(41);
    let mut filters: [Filter; 4] = Default::default();
    let mut made = looped(ROUND, 2.0, |t| {
        let x = pink.next();
        let busy = gusts(t, ROUND, [1.0, 2.0, 3.0], 0.3);
        let vents = filters[0].band(x, 200.0, 0.7) * 0.3;
        let wash = filters[1].band(x, 420.0, 0.6) * (0.22 + 0.08 * busy);
        let air = filters[2].high(x, 2_200.0) * 0.02;
        filters[3].low(vents + wash, 1_200.0) + air
    });
    let mut rng = Rng::new(42);
    // Craft going over: two motors a hair apart and the air they push, the
    // pitch falling as each passes.
    for n in 0..8 {
        let from = samples((n as f32 + rng.unit() * 0.8) * ROUND / 8.0);
        let (hertz, long, loud) = (
            rng.within(75.0, 170.0),
            rng.within(1.4, 2.6),
            rng.within(0.08, 0.2),
        );
        let (mut one, mut two, mut air) = (Tone::default(), Tone::at(0.3), Pink::new(43 + n));
        let (mut soft, mut push) = (Filter::default(), Filter::default());
        let grain = (0..samples(long * 4.0)).map(move |i| {
            let t = i as f32 / RATE as f32 - long * 2.0;
            let passing = swell(t, 0.0, long * 0.62);
            let pitch = hertz * (1.0 - 0.13 * (t / (long * 0.35)).tanh());
            let saws = one.turn(pitch) + two.turn(pitch * 1.011) - 1.0;
            let motors = soft.low(saws, 250.0 + 500.0 * passing);
            let edge = 1.0 - (t / (long * 2.0)).powi(8);
            let pushed = push.band(air.next(), pitch * 5.0, 0.9) * 1.6;
            loud * passing * edge * (motors * 0.7 + pushed)
        });
        laid(&mut made, from, grain);
    }
    for _ in 0..7 {
        let from = (rng.unit() * made.len() as f32) as usize;
        let mut modes = Modes::new(
            &[(210.0, 1.0, 0.14), (397.0, 0.5, 0.1), (733.0, 0.25, 0.06)],
            0.3,
            &mut rng,
        );
        let loud = rng.within(0.02, 0.05);
        let grain =
            (0..samples(0.9)).map(move |i| loud * modes.ring(i as f32 / RATE as f32, 0.006));
        laid(&mut made, from, grain);
    }
    made
}

/// Noise that jumps about at about `hertz`, for a flame to flutter by.
struct Flutter {
    rng: Rng,
    soft: Filter,
    hertz: f32,
}

impl Flutter {
    fn new(seed: u32, hertz: f32) -> Self {
        Self {
            rng: Rng::new(seed),
            soft: Filter::default(),
            hertz,
        }
    }

    /// About one, seldom past a half either side.
    fn next(&mut self) -> f32 {
        let scale = (RATE as f32 / self.hertz).sqrt() * 0.45;
        let x = self.soft.low(self.rng.noise(), self.hertz) * scale;
        1.0 + 0.5 * x.tanh()
    }
}

fn engine_rumble() -> Vec<f32> {
    let (mut pink, mut flutter) = (Pink::new(51), Flutter::new(52, 22.0));
    let mut filters: [Filter; 3] = Default::default();
    looped(6.0, 1.0, |_| {
        let x = pink.next();
        let deep = filters[0].run(x, 95.0, 1.1).low * 1.6 + filters[1].low(x, 420.0) * 1.3;
        filters[2].low(driven(deep * flutter.next(), 2.6), 800.0)
    })
}

/// A hard flame: a broad roar that crackles, as a jet's does, in short
/// sharp knocks.
fn engine_roar() -> Vec<f32> {
    let (mut pink, mut flutter) = (Pink::new(53), Flutter::new(54, 34.0));
    let mut filters: [Filter; 4] = Default::default();
    let mut made = looped(7.0, 1.0, |_| {
        let x = pink.next() * flutter.next();
        let body = filters[0].band(x, 340.0, 0.6) + filters[1].band(x, 900.0, 0.7) * 0.55;
        let edge = filters[2].high(x, 2_400.0) * 0.16;
        filters[3].low(driven(body, 2.0) * 0.6 + edge, 7_000.0)
    });
    let mut rng = Rng::new(55);
    for _ in 0..420 {
        let from = (rng.unit() * made.len() as f32) as usize;
        let (loud, long) = (0.5 * rng.unit().powi(3), rng.within(0.0015, 0.005));
        let mut soft = Filter::default();
        let grain = (0..samples(long * 5.0)).map(move |i| {
            let t = i as f32 / RATE as f32;
            soft.low(
                struck(t, 0.0002, long) - 0.5 * struck(t - long, 0.001, long),
                4_000.0,
            ) * loud
        });
        laid(&mut made, from, grain);
    }
    made
}

/// Its turbines, whole turns of every partial to the loop; the mixer sets
/// how fast they spin.
fn engine_whine() -> Vec<f32> {
    const ROUND: f32 = 5.0;
    const PARTIALS: [(f32, f32); 8] = [
        (220.0, 0.5),
        (222.2, 0.4),
        (441.4, 0.35),
        (662.0, 0.18),
        (878.8, 0.14),
        (1_324.6, 0.08),
        (1_763.2, 0.05),
        (2_649.4, 0.025),
    ];
    let mut tones = vec![Tone::default(); PARTIALS.len()];
    let (mut pink, mut air) = (Pink::new(56), Filter::default());
    let mut steady = made(ROUND, |t| {
        PARTIALS
            .iter()
            .zip(&mut tones)
            .enumerate()
            .map(|(n, ((hertz, height), tone))| {
                let beat = 1.0 + 0.2 * sway(t, ROUND, 1.0 + n as f32, n as f32 * 0.31);
                tone.sine(*hertz) * height * beat
            })
            .sum::<f32>()
    });
    let breath = looped(ROUND, 0.6, |_| air.band(pink.next(), 1_900.0, 2.5) * 0.5);
    for (x, y) in steady.iter_mut().zip(breath) {
        *x += y;
    }
    steady
}

fn hover() -> Vec<f32> {
    let (mut pink, mut flutter) = (Pink::new(57), Flutter::new(58, 13.0));
    let mut filters: [Filter; 3] = Default::default();
    looped(5.0, 1.0, |_| {
        let x = pink.next() * flutter.next();
        let jet = filters[0].band(x, 1_300.0, 0.6);
        let body = filters[1].band(x, 230.0, 0.8) * 0.9;
        filters[2].low(jet * 0.6 + body, 5_500.0)
    })
}

/// Coming in from space: air torn past the hull, buffeting it.
fn entry() -> Vec<f32> {
    const ROUND: f32 = 9.0;
    let mut pink = Pink::new(61);
    let (mut buffet, mut flutter) = (Flutter::new(62, 6.0), Flutter::new(63, 28.0));
    let mut filters: [Filter; 4] = Default::default();
    let mut made = looped(ROUND, 1.5, |t| {
        let x = pink.next();
        let knocks = buffet.next();
        let deep = filters[0].run(x, 75.0, 1.3).low * 1.4 * knocks * knocks;
        let tear = filters[1].band(x, 420.0 + 180.0 * sway(t, ROUND, 4.0, 0.1), 0.8);
        let hot = filters[2].band(x, 1_500.0, 0.6) * 0.35;
        filters[3].low(
            driven(deep + (tear * 1.8 + hot * 1.6) * flutter.next(), 1.5),
            5_000.0,
        )
    });
    let mut rng = Rng::new(64);
    drops(&mut made, &mut rng, 22.0, (180.0, 900.0), 0.5, 0.012);
    made
}

/// Four rotors a little out of step, whole turns of each to the loop.
/// A small rotor heard as air: its blades' beat pushed about from one pass
/// to the next, so it flutters rather than holds a note.
fn flutter_rotor(hertz: f32) -> Vec<f32> {
    const ROUND: f32 = 7.0;
    let (mut pink, mut rng) = (Pink::new(73), Rng::new(74));
    let (mut air, mut soft) = (Filter::default(), Filter::default());
    let (mut phase, mut every, mut push) = (0.0f32, 1.0 / hertz, 1.0);
    looped(ROUND, 1.0, |_| {
        phase += 1.0 / RATE as f32;
        if phase >= every {
            phase -= every;
            every = rng.within(0.82, 1.18) / hertz;
            push = rng.within(0.6, 1.0);
        }
        let pass = phase / every;
        let beat = 0.65 + 0.35 * push * (1.0 - (pass * 2.0 - 1.0).abs()).powi(2);
        soft.low(air.band(pink.next(), 900.0, 0.5) * beat, 2_400.0)
    })
}

fn rotor(hertz: f32) -> Vec<f32> {
    const ROUND: f32 = 3.0;
    let whole = |hz: f32| (hz * ROUND).round() / ROUND;
    let spins = [
        whole(hertz),
        whole(hertz * 1.012),
        whole(hertz * 0.985),
        whole(hertz * 1.031),
    ];
    let mut turns = [
        Tone::at(0.0),
        Tone::at(0.27),
        Tone::at(0.58),
        Tone::at(0.81),
    ];
    let (mut pink, mut air, mut soft) = (Pink::new(71), Filter::default(), Filter::default());
    let mut blades = [0.0; 4];
    looped_tonal(ROUND, 0.4, |noise| {
        let mut buzz = 0.0;
        for ((turn, spin), blade) in turns.iter_mut().zip(spins).zip(&mut blades) {
            let at = turn.turn(spin);
            // A blade's slap: a pulse a turn, rounded.
            *blade = (1.0 - (at * 2.0 - 1.0).abs()).powi(5);
            buzz += *blade;
        }
        match noise {
            true => air.band(pink.next(), 2_400.0, 0.7) * (0.25 + 0.5 * buzz) * 0.35,
            false => soft.low(buzz - 0.67, 3_200.0),
        }
    })
}

/// A loop of what comes round by itself (`at(false)`) under noise that does
/// not (`at(true)`), only the noise faded over its seam.
fn looped_tonal(seconds: f32, over: f32, mut at: impl FnMut(bool) -> f32) -> Vec<f32> {
    // Round once unheard, for its filters to settle.
    let mut tonal = made(seconds * 2.0, |_| at(false)).split_off(samples(seconds));
    let noise = looped(seconds, over, |_| at(true));
    for (x, y) in tonal.iter_mut().zip(noise) {
        *x += y;
    }
    tonal
}

/// Grit under a sole: noise broken up into grains, `thick` of them a
/// second.
struct Grit {
    rng: Rng,
    height: f32,
    thick: f32,
}

impl Grit {
    fn new(seed: u32, thick: f32) -> Self {
        Self {
            rng: Rng::new(seed),
            height: 0.0,
            thick,
        }
    }

    fn next(&mut self) -> f32 {
        if self.rng.unit() < self.thick / RATE as f32 {
            self.height = self.rng.unit().powi(2);
        }
        self.height *= 0.9955;
        self.rng.noise() * self.height
    }
}

fn step(on: Surface, seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let (firm, quick) = (rng.within(0.8, 1.1), rng.within(0.85, 1.15));
    // The toe comes down after the heel.
    let toe = rng.within(0.055, 0.085);
    let mut heel = Tone::default();
    let mut filters: [Filter; 3] = Default::default();
    let mut grit = Grit::new(seed ^ 0xabcd, 900.0);
    let mut thump = |t: f32, hertz: f32, long: f32| {
        heel.sine(hertz * (1.0 + 0.8 * (-t / 0.015).exp())) * struck(t, 0.004, long)
    };
    match on {
        Surface::Grass => made(0.32, |t| {
            let brush = struck(t, 0.012, 0.05 * quick) + 0.7 * struck(t - toe, 0.02, 0.06);
            let blades = filters[0].band(grit.next() + 0.25 * rng.noise(), 2_600.0, 0.6);
            thump(t, 78.0 * firm, 0.035) * 0.5 + blades * brush * 0.9
        }),
        Surface::Sand => made(0.36, |t| {
            let gives = struck(t, 0.025, 0.07 * quick) + 0.5 * struck(t - toe, 0.03, 0.07);
            let sand = filters[0].low(grit.next() * 1.4 + 0.3 * rng.noise(), 2_300.0);
            thump(t, 62.0 * firm, 0.04) * 0.45 + filters[1].high(sand, 250.0) * gives
        }),
        Surface::Snow => made(0.4, |t| {
            let packs = struck(t, 0.03, 0.09 * quick) + 0.6 * struck(t - toe, 0.03, 0.08);
            let crunch = filters[0].band(grit.next() * 2.0, 1_700.0 + 900.0 * t / 0.4, 1.0);
            thump(t, 58.0 * firm, 0.05) * 0.4 + crunch * packs * 1.5
        }),
        Surface::Leaves => {
            let mut crackle = Grit::new(seed ^ 0x77, 160.0);
            made(0.36, |t| {
                let brush = struck(t, 0.01, 0.07 * quick) + 0.8 * struck(t - toe, 0.015, 0.08);
                let leaves = filters[0].high(crackle.next() * 2.0, 1_500.0);
                let floor = filters[1].band(grit.next(), 1_100.0, 0.7);
                thump(t, 70.0 * firm, 0.04) * 0.5 + (leaves + floor * 0.6) * brush
            })
        }
        Surface::Stone => {
            let mut modes = Modes::new(
                &[
                    (640.0, 0.3, 0.016),
                    (1_280.0, 0.22, 0.011),
                    (2_350.0, 0.13, 0.007),
                ],
                0.12,
                &mut rng,
            );
            made(0.26, |t| {
                let knock = filters[0].band(rng.noise(), 2_900.0, 0.6);
                let scuff =
                    filters[1].band(grit.next(), 1_800.0, 0.6) * struck(t - toe, 0.01, 0.04);
                thump(t, 105.0 * firm, 0.022) * 0.4
                    + modes.ring(t, 0.001)
                    + knock * (struck(t, 0.001, 0.006) + 0.5 * struck(t - toe, 0.002, 0.008)) * 1.1
                    + scuff * 1.0
            })
        }
        Surface::Metal => {
            let mut modes = Modes::new(
                &[
                    (182.0, 0.24, 0.05),
                    (413.0, 0.28, 0.06),
                    (761.0, 0.16, 0.045),
                    (1_190.0, 0.1, 0.035),
                    (1_870.0, 0.05, 0.025),
                    (2_930.0, 0.03, 0.016),
                ],
                0.06,
                &mut rng,
            );
            made(0.42, |t| {
                let tap = filters[0].band(rng.noise(), 3_400.0, 0.7);
                let scuff =
                    filters[1].band(grit.next(), 2_400.0, 0.7) * struck(t - toe, 0.01, 0.03);
                thump(t, 92.0 * firm, 0.026) * 0.4
                    + modes.ring(t, 0.002) * 0.7
                    + tap * (struck(t, 0.001, 0.005) + 0.6 * struck(t - toe, 0.001, 0.006)) * 1.0
                    + scuff * 0.7
            })
        }
        Surface::Water => {
            let mut made = made(0.5, |t| {
                let wash = struck(t, 0.02, 0.08 * quick) + 0.6 * struck(t - toe * 1.6, 0.04, 0.11);
                let water = filters[0].band(rng.noise(), 900.0 + 900.0 * (-t / 0.1).exp(), 0.6);
                thump(t, 70.0 * firm, 0.05) * 0.4 + water * wash
            });
            bubbles(&mut made, &mut rng, 14, 0.25);
            made
        }
    }
}

/// `count` bubbles closing, each a chirp rising as it does.
fn bubbles(made: &mut [f32], rng: &mut Rng, count: usize, height: f32) {
    let long = made.len() as f32 / RATE as f32;
    for _ in 0..count {
        let from = long * (0.05 + 0.6 * rng.unit());
        let (hertz, loud) = (rng.within(380.0, 1_300.0), height * rng.unit().powi(2));
        let mut tone = Tone::default();
        for (n, x) in made.iter_mut().enumerate().skip(samples(from)) {
            let t = (n - samples(from)) as f32 / RATE as f32;
            if t > 0.12 {
                break;
            }
            let edge = 1.0 - t / 0.12;
            *x += loud * edge * tone.sine(hertz * (1.0 + 6.0 * t)) * struck(t, 0.003, 0.025);
        }
    }
}

fn land(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let (mut body, mut filters) = (Tone::default(), <[Filter; 2]>::default());
    let hertz = rng.within(46.0, 56.0);
    made(0.5, |t| {
        let thud = body.sine(hertz * (1.0 + 1.2 * (-t / 0.03).exp())) * struck(t, 0.003, 0.08);
        let slap = filters[0].low(rng.noise(), 1_700.0) * struck(t, 0.002, 0.04);
        let cloth = filters[1].band(rng.noise(), 1_500.0, 0.6) * struck(t - 0.05, 0.03, 0.07);
        thud * 0.6 + slap * 2.6 + cloth * 0.6
    })
}

fn splash(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut filters: [Filter; 3] = Default::default();
    let mut made = made(1.1, |t| {
        let x = rng.noise();
        let hit = filters[0].low(x, 500.0 + 1_500.0 * (-t / 0.08).exp()) * struck(t, 0.006, 0.12);
        let sheet = filters[1].band(x, 1_300.0, 0.5) * struck(t - 0.03, 0.06, 0.2);
        let fall = filters[2].high(x, 2_800.0) * struck(t - 0.15, 0.15, 0.2);
        hit * 1.3 + sheet * 0.7 + fall * 0.14
    });
    bubbles(&mut made, &mut rng, 40, 0.3);
    made
}

fn whoosh(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut pink = Pink::new(seed);
    let mut filters: [Filter; 2] = Default::default();
    let high = rng.within(900.0, 1_300.0);
    made(0.45, |t| {
        let passing = swell(t, 0.18, 0.075);
        filters[0].band(pink.next(), 250.0 + high * passing, 1.3) * passing
            + filters[1].high(rng.noise(), 4_000.0) * 0.03 * passing
    })
}

/// A hard clack of metal on metal at `at`.
fn clack(t: f32, at: f32, modes: &mut Modes, grit: f32) -> f32 {
    match t < at {
        true => 0.0,
        false => modes.ring(t - at, 0.0006) + grit * struck(t - at, 0.0005, 0.004),
    }
}

const CLACK: [(f32, f32, f32); 5] = [
    (920.0, 0.4, 0.02),
    (1_740.0, 0.4, 0.016),
    (2_810.0, 0.3, 0.012),
    (4_300.0, 0.2, 0.008),
    (6_100.0, 0.1, 0.005),
];

/// A bolt rifle out of doors: the crack of the round, the blast behind it,
/// its slap back off whatever is about, and the bolt worked after.
fn rifle(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut pink = Pink::new(seed);
    let mut filters: [Filter; 6] = Default::default();
    let mut thump = Tone::default();
    let heft = rng.within(0.92, 1.08);
    let mut opens = Modes::new(&CLACK, 0.06, &mut rng);
    let mut shuts = Modes::new(&CLACK, 0.06, &mut rng);
    let echoes: Vec<(f32, f32)> = [(0.085, 0.3), (0.16, 0.22), (0.27, 0.15), (0.41, 0.08)]
        .into_iter()
        .map(|(at, loud)| (at * rng.within(0.9, 1.15), loud))
        .collect();
    made(1.5, |t| {
        let (white, soft) = (rng.noise(), pink.next());
        let crack = filters[0].high(white, 1_800.0) * struck(t, 0.0004, 0.007);
        let blast = filters[1].low(white + soft, 650.0 + 4_600.0 * (-t / 0.045).exp())
            * struck(t, 0.001, 0.06 * heft);
        let kick =
            thump.sine(46.0 * heft + 130.0 * (-t / 0.028).exp()) * struck(t, 0.002, 0.085 * heft);
        let gun = driven(crack * 1.8 + blast * 2.4 + kick * 0.6, 1.7);
        let off: f32 = echoes
            .iter()
            .map(|(at, loud)| loud * struck(t - at, 0.004, 0.05))
            .sum();
        let slap = filters[2].band(soft, 750.0, 0.6) * off * 2.6;
        let tail = filters[3].low(soft, 180.0 + 900.0 * (-t / 0.25).exp())
            * struck(t - 0.02, 0.06, 0.3)
            * 0.4;
        let metal = filters[4].high(white, 2_500.0) * 0.5;
        let bolt =
            clack(t, 0.19, &mut opens, metal) * 0.05 + clack(t, 0.31, &mut shuts, metal) * 0.07;
        gun + filters[5].low(slap + tail, 3_500.0) + bolt
    })
}

fn dry_fire(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut modes = Modes::new(&CLACK, 0.05, &mut rng);
    made(0.12, |t| {
        let grit = rng.noise() * 0.4;
        clack(t, 0.002, &mut modes, grit)
    })
}

/// As long as `figure::RELOAD`: the magazine out, another in, the bolt.
fn reload(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut modes: Vec<Modes> = (0..5).map(|_| Modes::new(&CLACK, 0.12, &mut rng)).collect();
    let mut slide = Filter::default();
    const CLACKS: [(f32, f32); 5] = [
        (0.3, 0.4),
        (1.12, 0.35),
        (1.24, 0.9),
        (1.72, 0.7),
        (1.9, 1.0),
    ];
    made(crate::actors::figure::RELOAD, |t| {
        let grit = rng.noise() * 0.5;
        let rubs = swell(t, 0.42, 0.07) + 0.8 * swell(t, 1.16, 0.04) + 0.7 * swell(t, 1.8, 0.05);
        let sliding = slide.band(rng.noise(), 2_600.0, 0.9) * rubs * 0.09;
        CLACKS
            .iter()
            .zip(&mut modes)
            .map(|((at, loud), modes)| loud * clack(t, *at, modes, grit))
            .sum::<f32>()
            * 0.5
            + sliding
    })
}

/// The drone's laser: a bright pulse falling fast, with a fizz.
fn laser(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let (mut carrier, mut bends, mut low) = (Tone::default(), Tone::default(), Tone::default());
    let mut filters: [Filter; 2] = Default::default();
    let top = rng.within(1_700.0, 2_100.0);
    made(0.3, |t| {
        let falls = (-t / 0.045).exp();
        let hertz = 240.0 + top * falls;
        let bent = bends.sine(hertz * 1.41) * hertz * 1.2 * falls;
        let pulse = carrier.sine(hertz + bent) * struck(t, 0.0015, 0.055);
        let fizz =
            filters[0].band(rng.noise(), 3_000.0 + 3_000.0 * falls, 0.8) * struck(t, 0.0008, 0.03);
        let punch = low.sine(80.0 + 180.0 * falls) * struck(t, 0.002, 0.04);
        filters[1].low(pulse * 0.7 + fizz * 0.5 + punch * 0.8, 7_500.0)
    })
}

/// A ship's gun: the same made large, a body of two beating saws under it.
fn ship_gun(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut pink = Pink::new(seed);
    let (mut one, mut two, mut low) = (Tone::default(), Tone::at(0.4), Tone::default());
    let mut filters: [Filter; 3] = Default::default();
    let top = rng.within(760.0, 900.0);
    made(0.85, |t| {
        let falls = (-t / 0.07).exp();
        let hertz = 62.0 + top * falls;
        let saws = one.turn(hertz) + two.turn(hertz * 1.017) - 1.0;
        let bolt = filters[0].run(saws, 700.0 + 5_000.0 * falls, 1.4).low * struck(t, 0.002, 0.13);
        let snap = filters[1].high(rng.noise(), 1_500.0) * struck(t, 0.0006, 0.018);
        let punch = low.sine(42.0 + 120.0 * falls) * struck(t, 0.003, 0.14);
        let air = filters[2].low(pink.next(), 250.0 + 1_800.0 * (-t / 0.15).exp())
            * struck(t - 0.01, 0.03, 0.2);
        driven(bolt * 1.0 + snap * 1.1 + punch * 0.7 + air * 1.4, 1.4)
    })
}

fn hit_metal(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut modes = Modes::new(
        &[
            (340.0, 0.5, 0.09),
            (811.0, 0.4, 0.07),
            (1_423.0, 0.35, 0.06),
            (2_290.0, 0.25, 0.045),
            (3_610.0, 0.16, 0.03),
            (5_200.0, 0.08, 0.02),
        ],
        0.13,
        &mut rng,
    );
    let mut filters: [Filter; 2] = Default::default();
    let mut sparks = Grit::new(seed ^ 0x55, 220.0);
    made(0.6, |t| {
        let bang = filters[0].low(rng.noise(), 2_600.0) * struck(t, 0.0006, 0.016);
        let spits = filters[1].high(sparks.next(), 4_000.0) * struck(t, 0.01, 0.12);
        modes.ring(t, 0.0008) * 0.6 + bang * 1.3 + spits * 0.35
    })
}

fn hit_body(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let (mut low, mut filters) = (Tone::default(), <[Filter; 2]>::default());
    let hertz = rng.within(60.0, 85.0);
    made(0.32, |t| {
        let thud = low.sine(hertz * (1.0 + 1.4 * (-t / 0.02).exp())) * struck(t, 0.002, 0.06);
        let smack = filters[0].low(rng.noise(), 1_300.0) * struck(t, 0.001, 0.022);
        let wet = filters[1].band(rng.noise(), 700.0, 0.9) * struck(t - 0.02, 0.01, 0.04);
        thud * 0.6 + smack * 2.6 + wet * 1.2
    })
}

/// A shield rung by a blow: glass-like, shivering, with the blow's own
/// discharge across it.
fn shield_hit(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut modes = Modes::new(
        &[
            (287.0, 0.5, 0.2),
            (523.0, 0.5, 0.26),
            (834.0, 0.4, 0.22),
            (1_347.0, 0.3, 0.17),
            (2_012.0, 0.2, 0.12),
            (3_153.0, 0.11, 0.08),
        ],
        0.07,
        &mut rng,
    );
    let (mut shiver, mut low) = (Tone::default(), Tone::default());
    let mut filters: [Filter; 2] = Default::default();
    made(1.1, |t| {
        let falls = (-t / 0.09).exp();
        let rings = modes.ring(t, 0.004) * (0.72 + 0.28 * shiver.sine(17.0 + 12.0 * falls));
        let zap =
            filters[0].band(rng.noise(), 900.0 + 4_200.0 * falls, 1.8) * struck(t, 0.001, 0.07);
        let punch = low.sine(70.0 + 110.0 * falls) * struck(t, 0.002, 0.06);
        filters[1].low(rings * 0.55 + zap * 0.8 + punch * 0.7, 9_000.0)
    })
}

fn shield_down(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let (mut one, mut two, mut shiver) = (Tone::default(), Tone::at(0.3), Tone::default());
    let mut filters: [Filter; 2] = Default::default();
    made(1.5, |t| {
        let falls = (-t / 0.4).exp();
        let hertz = 48.0 + 560.0 * falls;
        let saws = one.turn(hertz) + two.turn(hertz * 1.013) - 1.0;
        let drone = filters[0].run(saws, 200.0 + 2_600.0 * falls, 2.0).low
            * struck(t, 0.004, 0.42)
            * (0.7 + 0.3 * shiver.sine(9.0 + 20.0 * falls));
        let bursts =
            filters[1].band(rng.noise(), 700.0 + 3_500.0 * falls, 0.9) * struck(t, 0.002, 0.16);
        drone * 0.7 + bursts * 0.8
    })
}

fn explosion(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut pink = Pink::new(seed);
    let mut filters: [Filter; 4] = Default::default();
    let mut low = Tone::default();
    let mut debris = Grit::new(seed ^ 0x99, 45.0);
    let (heft, rolls) = (rng.within(0.9, 1.1), rng.within(0.16, 0.24));
    made(2.8, |t| {
        let (white, soft) = (rng.noise(), pink.next());
        let snap = filters[0].high(white, 1_200.0) * struck(t, 0.0006, 0.02);
        let fire = filters[1].low(
            soft * 1.6 + white * 0.4,
            280.0 + 3_800.0 * (-t / 0.16).exp(),
        ) * (struck(t, 0.003, 0.28 * heft) + 0.4 * struck(t - rolls, 0.06, 0.4));
        let sub = low.sine(27.0 + 60.0 * (-t / 0.16).exp()) * struck(t, 0.005, 0.32 * heft);
        let far = filters[2].low(soft, 220.0) * struck(t - 0.1, 0.2, 0.75) * 0.7;
        let bits = filters[3].band(debris.next(), 2_100.0, 0.7) * struck(t - 0.2, 0.2, 0.5) * 0.6;
        driven(snap * 1.2 + fire * 2.0 + sub * 0.7, 1.6) + far + bits
    })
}

/// A drone shot out of the air, its rotors running down as it drops.
fn falling(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let (mut one, mut two) = (Tone::default(), Tone::at(0.5));
    let mut filters: [Filter; 2] = Default::default();
    let mut spits = Grit::new(seed, 26.0);
    let long = rng.within(1.0, 1.2);
    made(1.7, |t| {
        let hertz = 46.0 + 130.0 * (-t / 0.5).exp() + 5.0 * (t * 31.0).sin();
        let saws = one.turn(hertz) + two.turn(hertz * 1.06) - 1.0;
        let runs = filters[0]
            .run(saws, 300.0 + 1_600.0 * (-t / 0.6).exp(), 1.5)
            .low;
        let arcs = filters[1].high(spits.next(), 2_500.0);
        (runs * 0.7 + arcs * 0.5) * struck(t, 0.03, long * 0.5)
    })
}

/// Far off: a roll of it, in no hurry, swelling and falling away.
fn thunder(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut pink = Pink::new(seed);
    let mut filters: [Filter; 3] = Default::default();
    let claps: Vec<(f32, f32, f32)> = (0..8)
        .map(|n| {
            let at = 0.15 + n as f32 * 0.5 + rng.unit() * 0.5;
            (
                at,
                rng.within(0.4, 1.0) / (1.0 + at * 0.3),
                rng.within(0.35, 0.8),
            )
        })
        .collect();
    made(7.5, |t| {
        let soft = pink.next();
        let rolls: f32 = claps
            .iter()
            .map(|(at, loud, long)| loud * struck(t - at, 0.18, *long))
            .sum();
        let deep = filters[0].low(soft, 90.0) * 1.2;
        let body = filters[1].low(soft, 240.0 + 260.0 * (-t / 1.6).exp());
        let wide = filters[2].low(soft, 70.0) * struck(t, 0.9, 2.4) * 0.8;
        (deep + body) * rolls + wide
    })
}

/// Close by: the air torn open, then the blast of it rolling off.
fn crack(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut pink = Pink::new(seed);
    let mut filters: [Filter; 4] = Default::default();
    let mut tears = Grit::new(seed ^ 0x5f, 260.0);
    let mut low = Tone::default();
    made(6.5, |t| {
        let (white, soft) = (rng.noise(), pink.next());
        let rip = filters[0].band(tears.next() * 1.6 + white * 0.3, 2_400.0, 0.5)
            * struck(t, 0.002, 0.06);
        let snap = filters[1].low(white, 4_500.0) * struck(t, 0.0008, 0.012);
        let boom = low.sine(32.0 + 45.0 * (-t / 0.12).exp()) * struck(t - 0.03, 0.01, 0.5);
        let blast = filters[2].low(soft, 160.0 + 1_400.0 * (-t / 0.25).exp())
            * (struck(t - 0.03, 0.02, 0.4) + 0.5 * struck(t - 0.9, 0.3, 1.2));
        let after = filters[3].low(soft, 110.0) * struck(t - 0.5, 0.8, 1.6);
        rip * 0.9 + snap * 0.5 + boom * 0.6 + blast * 1.6 + after * 1.1
    })
}

fn ui_hover() -> Vec<f32> {
    let (mut one, mut two) = (Tone::default(), Tone::default());
    made(0.06, |t| {
        (one.sine(1_480.0) + 0.4 * two.sine(2_220.0)) * struck(t, 0.003, 0.009)
    })
}

fn ui_click(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut tones: [Tone; 3] = Default::default();
    let mut soft = Filter::default();
    made(0.12, |t| {
        let tick = soft.band(rng.noise(), 3_800.0, 0.8) * struck(t, 0.0006, 0.004);
        let body = tones[0].sine(310.0) * struck(t, 0.002, 0.018);
        let ring = tones[1].sine(1_180.0) * struck(t, 0.002, 0.016)
            + 0.5 * tones[2].sine(1_770.0) * struck(t - 0.012, 0.002, 0.022);
        tick * 0.5 + body * 0.6 + ring * 0.4
    })
}

fn ui_sweep(from: f32, to: f32) -> Vec<f32> {
    let mut pink = Pink::new(91);
    let (mut filters, mut tone) = (<[Filter; 2]>::default(), Tone::default());
    made(0.28, |t| {
        let way = (t / 0.16).min(1.0);
        let hertz = from + (to - from) * way * (2.0 - way);
        let breath = filters[0].band(pink.next(), hertz * 1.5, 1.4) * swell(t, 0.08, 0.06);
        let note = tone.sine(hertz * 0.5) * struck(t, 0.02, 0.05) * 0.18;
        filters[1].low(breath + note, 6_000.0)
    })
}

/// A pick's point into rock: the steel ringing, the stone giving, and chips.
fn pick_strike(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut modes = Modes::new(
        &[
            (1_130.0, 0.4, 0.04),
            (2_470.0, 0.4, 0.06),
            (3_910.0, 0.25, 0.04),
            (5_650.0, 0.12, 0.025),
        ],
        0.05,
        &mut rng,
    );
    let (mut low, mut filters) = (Tone::default(), <[Filter; 2]>::default());
    let mut chips = Grit::new(seed ^ 0x31, 90.0);
    made(0.55, |t| {
        let thump = low.sine(95.0 + 90.0 * (-t / 0.015).exp()) * struck(t, 0.001, 0.04);
        let knock = filters[0].band(rng.noise(), 1_600.0, 0.6) * struck(t, 0.0006, 0.014);
        let falls = filters[1].high(chips.next(), 1_800.0) * struck(t - 0.05, 0.03, 0.09);
        modes.ring(t, 0.0008) * 0.5 + thump * 0.5 + knock * 1.8 + falls * 0.5
    })
}

/// A piece of the vein coming away and down.
fn ore_breaks(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut filters: [Filter; 3] = Default::default();
    let mut rubble = Grit::new(seed ^ 0x17, 70.0);
    let mut dust = Grit::new(seed ^ 0x29, 500.0);
    let drops: Vec<(f32, f32)> = (0..5)
        .map(|n| (0.1 * n as f32 + 0.06 * rng.unit(), 1.0 - 0.17 * n as f32))
        .collect();
    made(1.3, |t| {
        let crack = filters[0].low(rng.noise(), 900.0) * struck(t, 0.001, 0.05);
        let knocks: f32 = drops
            .iter()
            .map(|(at, loud)| loud * struck(t - at, 0.002, 0.035))
            .sum();
        let stones = filters[1].band(rubble.next() + 0.5 * rng.noise() * knocks, 750.0, 0.8);
        let sand = filters[2].high(dust.next(), 2_200.0) * struck(t - 0.1, 0.1, 0.2);
        crack * 1.6 + stones * (0.5 + knocks) * struck(t, 0.004, 0.22) * 1.6 + sand * 0.35
    })
}

/// Something into the bag.
fn taken(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let (mut pop, mut cloth) = (Tone::default(), Filter::default());
    made(0.22, |t| {
        let note = pop.sine(430.0 + 420.0 * (t / 0.06).min(1.0)) * struck(t, 0.004, 0.032);
        let brush = cloth.band(rng.noise(), 1_700.0, 0.8) * swell(t, 0.06, 0.03);
        note * 0.6 + brush * 0.5
    })
}

/// A boss's wall of glyphs going up round the fight.
fn boss_rises(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut saws = [Tone::at(0.0), Tone::at(0.3), Tone::at(0.7)];
    let mut filters: [Filter; 3] = Default::default();
    let mut glyphs = Grit::new(seed ^ 0x41, 38.0);
    let mut low = Tone::default();
    made(2.6, |t| {
        let up = swell(t, 0.5, 0.45);
        let [a, b, c] = &mut saws;
        let chord = a.turn(55.0) + b.turn(55.6) + c.turn(82.5) - 1.5;
        let drone = filters[0].run(chord, 160.0 + 2_200.0 * up, 1.8).low * struck(t, 0.25, 0.5);
        let hit = low.sine(40.0 + 70.0 * (-t / 0.06).exp()) * struck(t, 0.004, 0.25);
        let rush = filters[1].band(rng.noise(), 500.0 + 2_500.0 * up, 1.0) * up;
        let ticks = filters[2].band(glyphs.next(), 3_400.0, 3.0) * struck(t - 0.2, 0.2, 0.4);
        driven(drone * 0.8 + hit * 0.8 + rush * 0.35 + ticks * 0.8, 1.3)
    })
}

/// A second of charge building, let go of at its end.
fn boss_winds(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let (mut one, mut two, mut beat) = (Tone::default(), Tone::at(0.4), Tone::default());
    let mut filters: [Filter; 2] = Default::default();
    made(1.0, |t| {
        let hertz = 95.0 * 2f32.powf(2.6 * t);
        let saws = one.turn(hertz) + two.turn(hertz * 1.012) - 1.0;
        let sung = filters[0].run(saws, 400.0 + 3_000.0 * t * t, 2.0).low;
        let hiss = filters[1].band(rng.noise(), 1_500.0 + 4_000.0 * t, 1.5) * t * t;
        let shiver = 0.75 + 0.25 * beat.sine(8.0 + 22.0 * t);
        let shape = t.powf(1.2) * ((1.0 - t) / 0.06).min(1.0);
        (sung * 0.8 + hiss * 0.5) * shiver * shape
    })
}

/// A mark on the floor going up: a blast with numbers in it.
fn boss_blast(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let (mut low, mut bits, mut filters) =
        (Tone::default(), Tone::default(), <[Filter; 2]>::default());
    let top = rng.within(420.0, 560.0);
    made(1.1, |t| {
        let sub = low.sine(38.0 + 90.0 * (-t / 0.06).exp()) * struck(t, 0.003, 0.18);
        let fire = filters[0].low(rng.noise(), 220.0 + 3_600.0 * (-t / 0.08).exp())
            * struck(t, 0.002, 0.13);
        let square = (bits.turn(60.0 + top * (-t / 0.1).exp()) - 0.5).signum();
        let torn = filters[1].band(square, 900.0, 0.7) * struck(t, 0.002, 0.11);
        driven(sub * 0.8 + fire * 2.2 + torn * 0.5, 1.4)
    })
}

/// A ring thrown out over the floor.
fn boss_wave(seed: u32) -> Vec<f32> {
    let mut pink = Pink::new(seed);
    let (mut low, mut filters) = (Tone::default(), <[Filter; 2]>::default());
    made(1.7, |t| {
        let thump = low.sine(36.0 + 110.0 * (-t / 0.05).exp()) * struck(t, 0.002, 0.24);
        let x = pink.next();
        let slap = filters[0].low(x, 1_400.0) * struck(t, 0.001, 0.05);
        let runs = filters[1].band(x, 260.0 + 900.0 * t, 1.0) * struck(t, 0.12, 0.35);
        driven(thump + slap * 2.0 + runs * 1.2, 1.5)
    })
}

/// Gone from one place and stood at another.
fn boss_blink(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let (mut tone, mut gate, mut air) = (Tone::default(), Tone::default(), Filter::default());
    let from = rng.within(260.0, 340.0);
    made(0.5, |t| {
        let way = (t / 0.16).min(1.0);
        let on = (gate.turn(46.0) - 0.4).max(0.0);
        let zip = tone.sine(from * 2f32.powf(3.2 * way)) * on * struck(t, 0.003, 0.09);
        let rush = air.band(rng.noise(), 800.0 + 3_500.0 * way, 1.4) * swell(t, 0.12, 0.06);
        zip * 1.2 + rush * 0.8
    })
}

/// A boss felled: all of it running down, sparking, to nothing.
fn boss_falls(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let (mut one, mut two, mut low) = (Tone::default(), Tone::at(0.3), Tone::default());
    let mut filters: [Filter; 3] = Default::default();
    let mut arcs = Grit::new(seed ^ 0x63, 30.0);
    made(4.0, |t| {
        let falls = (-t / 0.8).exp();
        let hertz = 40.0 + 420.0 * falls;
        let saws = one.turn(hertz) + two.turn(hertz * 1.015) - 1.0;
        let runs = filters[0].run(saws, 140.0 + 2_800.0 * falls, 2.0).low * struck(t, 0.01, 0.75);
        let burst =
            filters[1].low(rng.noise(), 300.0 + 3_000.0 * falls * falls) * struck(t, 0.002, 0.22);
        let sub = low.sine(34.0 + 60.0 * (-t / 0.1).exp()) * struck(t, 0.004, 0.4);
        let spits = filters[2].high(arcs.next(), 2_600.0) * struck(t - 0.3, 0.2, 0.6);
        driven(runs * 0.8 + burst * 1.4 + sub * 0.6 + spits * 0.5, 1.3)
    })
}

/// The ship struck, as it is heard within: its frame booming.
fn hull_hit(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut modes = Modes::new(
        &[
            (71.0, 0.6, 0.16),
            (127.0, 0.5, 0.14),
            (243.0, 0.4, 0.1),
            (541.0, 0.25, 0.07),
            (1_240.0, 0.12, 0.035),
        ],
        0.08,
        &mut rng,
    );
    let mut soft = Filter::default();
    made(0.95, |t| {
        let bang = soft.low(rng.noise(), 250.0 + 1_800.0 * (-t / 0.02).exp());
        modes.ring(t, 0.002) * 0.7 + bang * struck(t, 0.001, 0.045) * 1.8
    })
}

/// A bolt going home, some way off.
fn shot_home(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let (mut low, mut filters) = (Tone::default(), <[Filter; 2]>::default());
    let heft = rng.within(0.85, 1.2);
    made(0.7, |t| {
        let x = rng.noise();
        let burst = filters[0].low(x, 350.0 + 3_800.0 * (-t / 0.04).exp());
        let punch = low.sine(heft * (55.0 + 140.0 * (-t / 0.03).exp())) * struck(t, 0.001, 0.08);
        let fizz = filters[1].high(x, 3_500.0) * struck(t - 0.02, 0.02, 0.07);
        burst * struck(t, 0.001, 0.07 * heft) * 2.0 + punch * 0.7 + fizz * 0.25
    })
}

/// A pan set on the hob, and what is in it catching the heat.
fn pan_down(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut modes = Modes::new(
        &[
            (590.0, 0.4, 0.07),
            (1_370.0, 0.3, 0.09),
            (2_240.0, 0.2, 0.06),
            (3_480.0, 0.1, 0.04),
        ],
        0.05,
        &mut rng,
    );
    let mut filters: [Filter; 2] = Default::default();
    made(1.2, |t| {
        let knock = filters[0].low(rng.noise(), 1_800.0) * struck(t, 0.0008, 0.012);
        let hiss = filters[1].high(rng.noise(), 3_200.0) * struck(t - 0.1, 0.06, 0.2);
        modes.ring(t, 0.001) * 0.6 + knock * 1.2 + hiss * 0.4
    })
}

fn ding(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut modes = Modes::new(
        &[
            (1_568.0, 0.5, 0.24),
            (3_143.0, 0.2, 0.14),
            (4_716.0, 0.08, 0.07),
        ],
        0.0,
        &mut rng,
    );
    made(1.3, |t| modes.ring(t, 0.002))
}

/// A dish gone to charcoal.
fn burns(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let (mut filters, mut spits) = (<[Filter; 2]>::default(), Grit::new(seed ^ 0x13, 45.0));
    made(1.7, |t| {
        let steam =
            filters[0].band(rng.noise(), 4_200.0 - 1_200.0 * t, 0.7) * struck(t, 0.05, 0.28);
        let pops = filters[1].band(spits.next(), 1_500.0, 0.8) * struck(t, 0.02, 0.32);
        steam + pops * 1.4
    })
}

/// Soft notes one after another, each (seconds in, hertz).
fn chimes(notes: &[(f32, f32)], decay: f32) -> Vec<f32> {
    let mut tones = vec![<[Tone; 3]>::default(); notes.len()];
    let last = notes.last().map_or(0.0, |(at, _)| *at);
    made(last + decay * 5.5, |t| {
        notes
            .iter()
            .zip(&mut tones)
            .map(|((at, hertz), [one, two, three])| {
                let t = t - at;
                (one.sine(*hertz) + 0.15 * two.sine(hertz * 3.0) * struck(t, 0.002, decay * 0.3))
                    * struck(t, 0.006, decay)
                    + 0.25 * three.sine(hertz * 2.0) * struck(t, 0.004, decay * 0.6)
            })
            .sum()
    })
}
