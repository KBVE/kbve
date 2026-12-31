//! Animation flows: short scripts of a figure's state, run in the museum through play's own
//! `animate` and `rise`, with the body checked each frame (`docs/plans/rentearth-animation-flows`).

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
use std::time::{Duration, Instant};

use bevy::prelude::*;

use crate::actors::figure::{FLOORED, Figure, Force, GETS_UP, MAGAZINE, RELOAD};
use crate::actors::model::{FALLS, Firearm, GETUPS, Gauged, KNOCKS, STUN};
use crate::combat::melee;

/// Metres a pelvis may move in a sixtieth of a second, height over the floor
/// a death must end under, and height a figure two seconds stood must be over.
const POP: f32 = 0.25;
const LAIN: f32 = 0.5;
const STOOD: f32 = 0.8;
const STOOD_AFTER: f32 = 1.5;
/// Seconds into a flow before a pop counts.
const SETTLES: f32 = 0.6;
/// Radians a sighted barrel may be off its aim, metres a wrist may be off
/// the forend it holds, and metres a body may end off its figure's place.
const OFF_AIM: f32 = 0.052;
const GAP: f32 = 0.06;
const STRAYS: f32 = 0.6;
/// Metres the two of a pair may be off where the sample has the one from the
/// other, and seconds a pair's flow runs: the longest move, a fall, lying
/// and getting up.
const ALIGNED: f32 = 0.2;
const PAIRED: f32 = 13.0;
/// Seconds into a pair's flow that the move is made: the other figure is
/// posed by then.
const PAIRS_AT: f32 = 1.0;
/// How long a flow may wait to begin.
const STARTS_BY: Duration = Duration::from_secs(10);

/// Seconds a figure sent down lies before it is told to get up.
pub const LIES: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// Metres a second over the ground: the gait, on the spot.
    Speed(f32),
    /// A blow from radians counter-clockwise of the facing, hard or not.
    Hit(f32, bool),
    /// Going down from a blow from there.
    Down(f32),
    Up,
    /// A blow from there that knocks it back, or floors it; and a stun of
    /// that many seconds.
    Blow(f32, Force),
    Stun(f32),
    /// The weapon in hand, or slung.
    Draw(bool),
    /// Sighting along it, or not.
    Aim(bool),
    /// The trigger pulled: a shot, or a click on none left.
    Fire,
    Reload,
    Crouch(bool),
    /// Radians the way it goes is turned from the way it faces.
    Bearing(f32),
    Melee,
    Toss,
    /// A move of `combat::melee`, made by the figure on one put in place
    /// for it.
    Pair(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub at: f32,
    pub act: Act,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Flow {
    pub name: String,
    pub steps: Vec<Step>,
    pub lasts: f32,
    /// Run with a weapon: the figure is dressed to carry one first, held so.
    pub armed: bool,
    pub held: Firearm,
    /// Sequences it is nothing without: a character baked before them
    /// waits on its bake, and the flow is not run.
    pub needs: Vec<&'static str>,
}

impl Act {
    fn needs(self) -> Vec<&'static str> {
        match self {
            Act::Up => GETUPS.into(),
            Act::Blow(_, Force::Knock) => KNOCKS.into(),
            Act::Blow(_, Force::Floor) => FALLS.into_iter().chain(GETUPS).collect(),
            Act::Stun(_) => STUN.into(),
            Act::Pair(name) => (melee::named(name).into_iter())
                .flat_map(|mv| [mv.by, mv.on])
                .chain(GETUPS)
                .collect(),
            _ => Vec::new(),
        }
    }
}

const fn at(at: f32, act: Act) -> Step {
    Step { at, act }
}

impl Flow {
    fn new(name: &str, lasts: f32, steps: &[Step]) -> Self {
        Self {
            name: name.into(),
            steps: steps.to_vec(),
            lasts,
            armed: steps.iter().any(|s| s.act == Act::Draw(true)),
            needs: (steps.iter()).flat_map(|step| step.act.needs()).fold(
                Vec::new(),
                |mut needs, need| {
                    if !needs.contains(&need) {
                        needs.push(need);
                    }
                    needs
                },
            ),
            held: Firearm::Rifle,
        }
    }

    fn held(self, held: Firearm) -> Self {
        Self { held, ..self }
    }

    fn sights(&self) -> bool {
        self.steps.iter().any(|s| s.act == Act::Aim(true))
    }

    /// Those of its needs a character with the sequences `known` has not.
    pub fn lacks(&self, known: impl Fn(&str) -> bool) -> Vec<&'static str> {
        (self.needs.iter().copied())
            .filter(|need| !known(need))
            .collect()
    }

    /// One blow, as the museum's trial buttons give.
    pub fn hit(from: f32, hard: bool) -> Self {
        Self::new("hit", 1.5, &[at(0.0, Act::Hit(from, hard))])
    }

    /// A move made on another figure, and both up again.
    pub fn paired(name: &'static str) -> Self {
        Self::new(
            &format!("paired.{name}"),
            PAIRED,
            &[at(PAIRS_AT, Act::Pair(name))],
        )
    }

    /// The move this flow makes, if it makes one.
    pub fn pair(&self) -> Option<&'static str> {
        self.steps.iter().find_map(|step| match step.act {
            Act::Pair(name) => Some(name),
            _ => None,
        })
    }

    /// Standing, then a walk, a jog and a sprint, and standing again.
    pub fn paces() -> Self {
        Self::new(
            "gait.paces",
            12.0,
            &[
                at(0.0, Act::Speed(0.0)),
                at(2.0, Act::Speed(1.7)),
                at(5.0, Act::Speed(5.0)),
                at(8.0, Act::Speed(7.5)),
                at(10.0, Act::Speed(0.0)),
            ],
        )
    }

    /// Down, lying, and up again.
    pub fn down(from: f32) -> Self {
        Self::new(
            "down",
            LIES + GETS_UP + STOOD_AFTER + 0.5,
            &[at(0.0, Act::Down(from)), at(LIES, Act::Up)],
        )
    }

    /// Knocked back by a blow.
    pub fn knock(from: f32) -> Self {
        Self::new("knock", 2.0, &[at(0.0, Act::Blow(from, Force::Knock))])
    }

    /// Thrown down by a blow, and up again by itself.
    pub fn floor(from: f32) -> Self {
        Self::new("floor", FLOORS, &[at(0.0, Act::Blow(from, Force::Floor))])
    }

    pub fn stun(seconds: f32) -> Self {
        Self::new(
            "stun",
            seconds + STOOD_AFTER,
            &[at(0.0, Act::Stun(seconds))],
        )
    }
}

/// Every flow the museum offers, by name.
pub fn all() -> Vec<Flow> {
    let mut all = played();
    all.extend(
        crate::combat::melee::MOVES
            .iter()
            .map(|mv| Flow::paired(mv.name)),
    );
    all
}

fn played() -> Vec<Flow> {
    let up = LIES + GETS_UP + STOOD_AFTER + 0.5;
    vec![
        Flow::paces(),
        Flow::new(
            "hit.sides",
            7.5,
            &[
                at(0.0, Act::Hit(0.0, false)),
                at(1.5, Act::Hit(PI, false)),
                at(3.0, Act::Hit(FRAC_PI_2, false)),
                at(4.5, Act::Hit(-FRAC_PI_2, false)),
                at(6.0, Act::Hit(0.0, true)),
            ],
        ),
        Flow::new(
            "hit.moving",
            4.5,
            &[
                at(0.0, Act::Speed(1.7)),
                at(1.5, Act::Hit(FRAC_PI_2, false)),
                at(3.5, Act::Speed(0.0)),
            ],
        ),
        Flow::new(
            "down.front",
            up,
            &[at(0.0, Act::Down(0.0)), at(LIES, Act::Up)],
        ),
        Flow::new(
            "down.back",
            up,
            &[at(0.0, Act::Down(PI)), at(LIES, Act::Up)],
        ),
        Flow::new(
            "down.while_getting_up",
            LIES + 0.5 + up,
            &[
                at(0.0, Act::Down(0.0)),
                at(LIES, Act::Up),
                at(LIES + 0.5, Act::Down(PI)),
                at(2.0 * LIES + 0.5, Act::Up),
            ],
        ),
        Flow::new(
            "down.moving",
            1.0 + up,
            &[
                at(0.0, Act::Speed(5.0)),
                at(1.0, Act::Down(0.0)),
                at(1.0 + LIES, Act::Up),
            ],
        ),
        Flow::new(
            "knock.sides",
            8.0,
            &[
                at(0.0, Act::Blow(0.0, Force::Knock)),
                at(2.0, Act::Blow(PI, Force::Knock)),
                at(4.0, Act::Blow(FRAC_PI_2, Force::Knock)),
                at(6.0, Act::Blow(-FRAC_PI_2, Force::Knock)),
            ],
        ),
        Flow::new(
            "knock.moving",
            4.0,
            &[
                at(0.0, Act::Speed(5.0)),
                at(1.0, Act::Blow(0.0, Force::Knock)),
                at(3.0, Act::Speed(0.0)),
            ],
        ),
        Flow::new(
            "floor.front",
            FLOORS,
            &[at(0.0, Act::Blow(0.0, Force::Floor))],
        ),
        Flow::new(
            "floor.back",
            FLOORS,
            &[at(0.0, Act::Blow(PI, Force::Floor))],
        ),
        Flow::new(
            "floor.side",
            FLOORS,
            &[at(0.0, Act::Blow(FRAC_PI_2, Force::Floor))],
        ),
        Flow::new("stun", 5.0 + STOOD_AFTER, &[at(0.0, Act::Stun(5.0))]),
        Flow::new(
            "stun.knocked",
            6.0,
            &[
                at(0.0, Act::Stun(5.0)),
                at(2.5, Act::Blow(0.0, Force::Knock)),
            ],
        ),
        Flow::new(
            "stun.floored",
            2.5 + FLOORS,
            &[
                at(0.0, Act::Stun(5.0)),
                at(2.5, Act::Blow(PI, Force::Floor)),
            ],
        ),
    ]
    .into_iter()
    .chain(armed("rifle", Firearm::Rifle))
    .chain(armed("pistol", Firearm::Pistol))
    .collect()
}

/// The flows of a weapon held one way, each named `<name>.<flow>`.
fn armed(name: &str, held: Firearm) -> Vec<Flow> {
    let flow = |of: &str, lasts: f32, steps: &[Step]| {
        Flow::new(&format!("{name}.{of}"), lasts, steps).held(held)
    };
    vec![
        flow(
            "walk_fire_reload",
            9.0,
            &[
                at(0.0, Act::Draw(true)),
                at(0.5, Act::Speed(1.7)),
                at(2.0, Act::Speed(0.0)),
                at(2.0, Act::Aim(true)),
                at(3.0, Act::Fire),
                at(3.5, Act::Fire),
                at(4.0, Act::Aim(false)),
                at(4.2, Act::Reload),
                at(7.0, Act::Speed(1.7)),
            ],
        ),
        flow(
            "fire_dry",
            7.5,
            &[
                at(0.0, Act::Draw(true)),
                at(0.5, Act::Aim(true)),
                at(1.0, Act::Fire),
                at(1.5, Act::Fire),
                at(2.0, Act::Fire),
                at(2.5, Act::Fire),
                at(3.0, Act::Fire),
                at(3.5, Act::Fire),
                at(4.0, Act::Aim(false)),
                at(4.5, Act::Reload),
            ],
        ),
        flow(
            "reload_cancelled",
            4.0,
            &[
                at(0.0, Act::Draw(true)),
                at(0.5, Act::Reload),
                at(1.5, Act::Speed(6.5)),
                at(3.0, Act::Speed(0.0)),
            ],
        ),
        strafing(&format!("{name}.strafe_aim"), 1.7, false, 4.8).held(held),
        strafing(&format!("{name}.strafe_jog"), 5.0, false, 2.6).held(held),
        strafing(&format!("{name}.strafe_crouch"), 1.2, true, 7.0).held(held),
        flow(
            "crouch_cycle",
            6.5,
            &[
                at(0.0, Act::Draw(true)),
                at(0.5, Act::Crouch(true)),
                at(1.5, Act::Speed(1.2)),
                at(3.0, Act::Speed(0.0)),
                at(3.2, Act::Aim(true)),
                at(4.0, Act::Fire),
                at(4.6, Act::Aim(false)),
                at(5.0, Act::Crouch(false)),
            ],
        ),
        flow(
            "melee",
            4.5,
            &[
                at(0.0, Act::Draw(true)),
                at(1.0, Act::Melee),
                at(2.5, Act::Speed(1.7)),
                at(2.8, Act::Melee),
                at(4.0, Act::Speed(0.0)),
            ],
        ),
        flow("toss", 3.5, &[at(0.0, Act::Draw(true)), at(1.0, Act::Toss)]),
        flow(
            "hit_during_reload",
            4.0,
            &[
                at(0.0, Act::Draw(true)),
                at(0.5, Act::Reload),
                at(1.3, Act::Hit(FRAC_PI_2, false)),
            ],
        ),
    ]
}

/// Seconds a flow that floors its figure runs: the longest fall, the lie,
/// the getting up, and stood after.
const FLOORS: f32 = 3.0 + FLOORED + GETS_UP + STOOD_AFTER + 0.5;

/// Sighting while going each of the eight ways in turn at `speed`, round by
/// the right from ahead, stood or on the haunches, `each` seconds a way: a
/// whole stride of its gait, whose hips swing the weapon most at one point
/// in it.
fn strafing(name: &str, speed: f32, low: bool, each: f32) -> Flow {
    let mut steps = vec![
        at(0.0, Act::Draw(true)),
        at(0.2, Act::Crouch(low)),
        at(0.5, Act::Aim(true)),
        at(0.5, Act::Speed(speed)),
    ];
    steps.extend((0..8).map(|way| {
        let way = way as f32;
        at(1.0 + each * way, Act::Bearing(-way * FRAC_PI_4))
    }));
    steps.push(at(1.0 + each * 8.0, Act::Speed(0.0)));
    Flow::new(name, 2.0 + each * 8.0, &steps)
}

/// Seconds two sequences of a chain are crossed over.
pub const JOIN: f32 = 0.25;

/// Chains of sequences played back to back, each crossed into the next: where
/// two meet badly the body jumps. Named for what they show.
pub fn chains() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        (
            "footwork.start_stop",
            vec!["idle", "walk_start", "walk", "walk_stop", "idle"],
        ),
        (
            "footwork.relaxed",
            vec![
                "relaxed_idle",
                "relaxed_walk_start",
                "relaxed_walk",
                "relaxed_walk_stop",
                "relaxed_idle",
            ],
        ),
        (
            "footwork.turns",
            vec!["idle", "turn_090_l", "idle", "turn_180_r", "idle"],
        ),
        (
            "footwork.sprint",
            vec!["jog", "run_to_sprint", "sprint", "sprint_stop", "idle"],
        ),
        (
            "bench.sit",
            vec!["walk", "bench_into_f", "sit", "sit_up_walk", "walk"],
        ),
        (
            "chair.sit",
            vec![
                "idle",
                "chair_down",
                "chair_sit",
                "chair_talk",
                "chair_up",
                "idle",
            ],
        ),
        (
            "social.talk",
            vec![
                "relaxed_idle",
                "talk",
                "nod_yes",
                "shake_no",
                "relaxed_idle",
            ],
        ),
        (
            "social.counter",
            vec![
                "idle",
                "counter_idle",
                "counter_give",
                "counter_show",
                "idle",
            ],
        ),
        (
            "ground.sit",
            vec!["idle", "ground_down", "ground_sit", "ground_up", "idle"],
        ),
        ("ground.lie", vec!["idle", "lie_down", "lie_up", "idle"]),
        (
            "ground.crawl",
            vec!["idle", "crawl_down", "crawl", "crawl_up", "idle"],
        ),
        ("traversal.vault", vec!["jog", "vault_run", "jog"]),
        (
            "jump.run",
            vec!["jog", "jump_run", "fall", "land_run_light", "jog"],
        ),
        (
            "slide.out_run",
            vec![
                "sprint",
                "slide_footout_into",
                "slide_footout_loop",
                "slide_footout_out_run",
                "jog",
            ],
        ),
        ("emote.wave", vec!["relaxed_idle", "wave", "relaxed_idle"]),
        (
            "melee.fists",
            vec!["idle", "fists_1", "fists_2", "fists_3", "fists_4", "idle"],
        ),
        ("down.getup_walk", vec!["idle", "getup_walk_f", "walk"]),
        (
            "crowd.stop_turn_go",
            vec![
                "walk",
                "walk_stop",
                "idle",
                "turn_135_r",
                "idle",
                "walk_start",
                "walk",
            ],
        ),
        (
            "crowd.relaxed_turns",
            vec![
                "relaxed_idle",
                "relaxed_turn_045_l",
                "relaxed_turn_135_r",
                "relaxed_turn_180_l",
                "relaxed_idle_break_8",
                "relaxed_idle",
            ],
        ),
        (
            "crowd.bench",
            vec![
                "relaxed_walk",
                "relaxed_walk_stop",
                "relaxed_turn_180_r",
                "chair_down",
                "chair_sit",
                "chair_nod",
                "chair_talk",
                "chair_up",
                "relaxed_idle",
            ],
        ),
        (
            "crowd.avoid",
            vec!["idle", "avoid_06_ll", "idle", "avoid_06_rr", "idle"],
        ),
        (
            "crowd.talk_pair",
            vec!["idle", "talk", "nod_yes", "talk", "shake_no", "idle"],
        ),
        (
            "crowd.doings",
            vec![
                "relaxed_idle",
                "phone",
                "arms_folded",
                "look_around",
                "tired",
                "drink",
                "relaxed_idle",
            ],
        ),
        (
            "pistol.start_stop",
            vec![
                "lyra_pistol_idle_hipfire",
                "lyra_pistol_walk_f_start",
                "lyra_pistol_walk_f",
                "lyra_pistol_walk_f_stop",
                "lyra_pistol_idle_hipfire",
            ],
        ),
        (
            "pistol.draw_fire_reload",
            vec![
                "lyra_pistol_idle_hipfire",
                "lyra_pistol_equip",
                "lyra_pistol_idle_ads",
                "lyra_pistol_fire",
                "lyra_pistol_reload",
                "lyra_pistol_idle_hipfire",
            ],
        ),
        (
            "pistol.crouch",
            vec![
                "lyra_pistol_idle_hipfire",
                "lyra_pistol_crouch_entry",
                "lyra_pistol_crouch_idle",
                "lyra_pistol_crouch_walk_f",
                "lyra_pistol_crouch_exit",
                "lyra_pistol_idle_hipfire",
            ],
        ),
        (
            "pistol.jump",
            vec![
                "lyra_pistol_jog_f",
                "gasp_pistol_jump_start_run",
                "fall",
                "gasp_pistol_jump_land_run_light",
                "lyra_pistol_jog_f",
            ],
        ),
    ]
}

pub fn named(name: &str) -> Option<Flow> {
    all().into_iter().find(|flow| flow.name == name)
}

/// A flow under way: seconds in, steps taken, and what has been seen.
#[derive(Clone, Debug)]
pub struct Running {
    pub flow: Flow,
    pub t: f32,
    taken: usize,
    /// Since when it has waited to begin, and seconds of frames it has.
    waits: Option<(Instant, f32)>,
    pub checks: Checks,
    /// A move due to be made, and what has been seen of the other figure.
    pub paired: Option<&'static str>,
    pub partner: Checks,
}

impl Running {
    pub fn new(flow: Flow) -> Self {
        Self {
            flow,
            t: 0.0,
            taken: 0,
            waits: None,
            checks: Checks::default(),
            paired: None,
            partner: Checks::default(),
        }
    }

    pub fn done(&self) -> bool {
        self.t >= self.flow.lasts
    }

    /// Whether it has failed, waiting to begin: by the wall's clock and the
    /// frames' both, so that one long hitch is not a wait.
    pub fn late(&mut self, now: Instant, dt: f32) -> bool {
        let (since, stepped) = self.waits.get_or_insert((now, 0.0));
        *stepped += dt;
        let limit = STARTS_BY.as_secs_f32();
        let late = now.duration_since(*since) > STARTS_BY && *stepped > limit;
        if late {
            let fault = format!("did not begin in {limit:.0} s: not ready for it");
            self.checks.fail(self.t, fault);
        }
        late
    }

    /// As it ends, the body `off` metres from its figure's place. A flow
    /// that never measured what it is for has not passed.
    pub fn end(&mut self, off: f32) {
        let (t, checks) = (self.t, &mut self.checks);
        // A fault still held is told.
        checks.weapon(t, Gauged::default());
        if off > STRAYS {
            checks.fail(t, format!("the body ends {off:.2} m off its place"));
        }
        if checks.moved == 0.0 {
            checks.fail(t, "the body never moved: it was not posed".into());
        }
        // The bake measures the left hand in the rifle's sequences alone.
        if self.flow.armed && self.flow.held == Firearm::Rifle && checks.held == 0 {
            checks.fail(t, "the weapon was never in both hands".into());
        }
        if self.flow.pair().is_some() && self.partner.moved == 0.0 {
            checks.fail(t, "the other of the pair never moved".into());
        }
        if self.flow.sights() && checks.sighted == 0 {
            checks.fail(t, "the weapon was never sighted".into());
        }
    }

    /// `dt` seconds on: the figure's clocks run as play runs them, and the
    /// steps now due are taken. `high` is the pelvis over the floor.
    pub fn advance(&mut self, figure: &mut Figure, drawn: Option<&mut bool>, dt: f32, high: f32) {
        if self.t == 0.0 && self.taken == 0 {
            *figure = Figure::default();
        } else {
            tick(figure, dt);
        }
        let mut drawn = drawn;
        while let Some(step) = self.flow.steps.get(self.taken).filter(|s| s.at <= self.t) {
            match step.act {
                Act::Speed(speed) => figure.speed = speed,
                Act::Hit(from, hard) => figure.struck_by(
                    from,
                    match hard {
                        true => Force::Hard,
                        false => Force::Light,
                    },
                ),
                Act::Blow(from, force) => {
                    figure.speed = 0.0;
                    figure.struck_by(from, force);
                }
                Act::Stun(seconds) => figure.stun(seconds),
                Act::Down(from) => {
                    figure.struck_from = from;
                    figure.speed = 0.0;
                    figure.fallen = Some(0.0);
                }
                Act::Up => {
                    if high > LAIN {
                        self.checks
                            .fail(self.t, format!("did not lie down: pelvis {high:.2} m up"));
                    }
                    figure.fallen = None;
                }
                Act::Draw(up) => {
                    if let Some(drawn) = drawn.as_deref_mut() {
                        *drawn = up;
                    }
                }
                Act::Aim(up) => figure.aiming = up,
                Act::Fire if figure.rounds == 0 => figure.clicked = 0.0,
                Act::Fire => {
                    figure.rounds -= 1;
                    figure.fired = 0.0;
                }
                Act::Reload => figure.reloading = Some(0.0),
                Act::Crouch(low) => figure.crouched = low,
                Act::Bearing(way) => figure.bearing = way,
                Act::Melee => figure.bashed = 0.0,
                Act::Toss => figure.tossed = 0.0,
                Act::Pair(name) => self.paired = Some(name),
            }
            self.taken += 1;
        }
        self.t += dt;
    }
}

/// A figure's clocks run `dt` seconds on, as play runs them.
pub fn tick(figure: &mut Figure, dt: f32) {
    figure.struck += dt;
    figure.reel(dt);
    figure.fallen = figure.fallen.map(|t| t + dt);
    figure.getting_up = figure.getting_up.map(|t| t + dt);
    figure.fired += dt;
    figure.clicked += dt;
    figure.tossed += dt;
    figure.bashed += dt;
    figure.reloading = match figure.reloading.map(|t| t + dt) {
        Some(t) if t >= RELOAD => {
            figure.rounds = MAGAZINE;
            None
        }
        reloading => reloading,
    };
}

/// A fault that holds over frames: when it began, and the worst of it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lapse {
    since: f32,
    worst: f32,
}

impl Lapse {
    /// This frame's measure past its limit, if it is: the lapse that has
    /// just ended is given back.
    fn over(held: &mut Option<Lapse>, t: f32, past: Option<f32>) -> Option<Lapse> {
        match (past, held.as_mut()) {
            (Some(past), Some(lapse)) => lapse.worst = lapse.worst.max(past),
            (Some(worst), None) => *held = Some(Lapse { since: t, worst }),
            (None, _) => return held.take(),
        }
        None
    }
}

/// What a run has seen of the body, and what failed.
#[derive(Clone, Debug, Default)]
pub struct Checks {
    last: Option<Vec3>,
    rising: bool,
    stood_by: Option<f32>,
    off_aim: Option<Lapse>,
    gap: Option<Lapse>,
    /// Frames the muzzle and the left hand were measured in, and metres the
    /// pelvis has gone.
    sighted: usize,
    held: usize,
    moved: f32,
    apart: bool,
    down: bool,
    pub failed: Vec<String>,
}

impl Checks {
    fn fail(&mut self, t: f32, what: String) {
        if self.failed.len() < 20 {
            self.failed.push(format!("{t:.2} s: {what}"));
        }
    }

    /// The weapon as posed this frame; each fault is told once, as it ends,
    /// by when it began, its worst and how long it held.
    pub fn weapon(&mut self, t: f32, gauged: Gauged) {
        self.sighted += usize::from(gauged.off_aim.is_some());
        self.held += usize::from(gauged.gap.is_some());
        let off = gauged.off_aim.filter(|off| *off > OFF_AIM);
        if let Some(Lapse { since, worst }) = Lapse::over(&mut self.off_aim, t, off) {
            self.fail(
                since,
                format!(
                    "muzzle up to {:.1} deg off the aim, for {:.2} s",
                    worst.to_degrees(),
                    t - since
                ),
            );
        }
        let gap = gauged.gap.filter(|gap| *gap > GAP);
        if let Some(Lapse { since, worst }) = Lapse::over(&mut self.gap, t, gap) {
            self.fail(
                since,
                format!(
                    "left hand up to {:.0} cm off the weapon, for {:.2} s",
                    worst * 100.0,
                    t - since
                ),
            );
        }
    }

    /// A sequence played alone to its end, by what its name says it is: a
    /// death lies down, a getting up stands.
    pub fn ended(&mut self, t: f32, name: &str, high: f32) {
        if name.contains("death") && high > LAIN {
            self.fail(
                t,
                format!("a death that ends standing: pelvis {high:.2} m up"),
            );
        }
        if name.starts_with("getup") && !name.contains("crouch") && high < STOOD {
            self.fail(
                t,
                format!("a getting up that ends down: pelvis {high:.2} m up"),
            );
        }
    }

    /// One of a pair, metres off where the sample has it from the other.
    pub fn apart(&mut self, t: f32, off: Option<f32>) {
        let off = off.filter(|off| *off > ALIGNED);
        if let (Some(off), false) = (off, self.apart) {
            self.fail(t, format!("the pair are {:.0} cm out of line", off * 100.0));
        }
        self.apart = off.is_some();
    }

    /// A body let up by play: down, it has lain down.
    pub fn lain(&mut self, t: f32, high: f32, figure: &Figure) {
        let down = figure.fallen.is_some();
        if self.down && !down && high > LAIN {
            self.fail(t, format!("did not lie down: pelvis {high:.2} m up"));
        }
        self.down = down;
    }

    /// A frame of `dt` seconds `t` into the flow: the pelvis where it is in
    /// the world and its height over the floor.
    pub fn frame(&mut self, t: f32, dt: f32, pelvis: Vec3, high: f32, figure: &Figure) {
        if !pelvis.is_finite() {
            self.fail(t, "the pelvis is not a number".into());
            return;
        }
        // The figure is set on its mark as a flow begins.
        if let Some(last) = self.last.filter(|_| t > SETTLES) {
            let moved = pelvis.distance(last);
            self.moved += moved;
            if moved > POP * (dt * 60.0).max(1.0) {
                self.fail(t, format!("pop: the pelvis moved {moved:.2} m in a frame"));
            }
        }
        self.last = Some(pelvis);
        let rising = figure.getting_up.is_some();
        if self.rising && !rising {
            self.stood_by = Some(t + STOOD_AFTER);
        }
        self.rising = rising;
        if let Some(by) = self.stood_by.filter(|by| t >= *by) {
            self.stood_by = None;
            if high < STOOD && figure.fallen.is_none() {
                self.fail(by, format!("did not stand: pelvis {high:.2} m up"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_flow_has_a_name_of_its_own_and_its_steps_in_order() {
        let flows = all();
        for flow in &flows {
            assert_eq!(flows.iter().filter(|f| f.name == flow.name).count(), 1);
            assert!(
                flow.steps.windows(2).all(|w| w[0].at <= w[1].at),
                "{}",
                flow.name
            );
            assert!(
                flow.steps.last().is_some_and(|s| s.at < flow.lasts),
                "{}",
                flow.name
            );
        }
    }

    #[test]
    fn a_flow_that_gets_up_waits_on_a_bake_with_no_getting_up() {
        let down = named("down.front").unwrap();
        assert_eq!(down.lacks(|name| name == "getup_from_b"), ["getup_from_f"]);
        assert!(down.lacks(|_| true).is_empty());
        assert!(named("rifle.toss").unwrap().lacks(|_| false).is_empty());
    }

    #[test]
    fn a_flow_of_the_hits_pack_waits_on_it() {
        let own = |name: &str| GETUPS.contains(&name);
        for name in [
            "knock.sides",
            "knock.moving",
            "floor.front",
            "floor.back",
            "floor.side",
            "stun",
            "stun.knocked",
            "stun.floored",
        ] {
            assert!(!named(name).unwrap().lacks(own).is_empty(), "{name}");
        }
        assert_eq!(named("stun").unwrap().lacks(own), STUN);
        let both = named("stun.floored").unwrap();
        assert_eq!(both.needs.len(), STUN.len() + FALLS.len() + GETUPS.len());
        assert!(named("hit.sides").unwrap().lacks(|_| false).is_empty());
        let shove = named("paired.shove_f").unwrap();
        assert_eq!(shove.lacks(own), ["shove_f_a", "shove_f_v"]);
        let mut alone = Running::new(shove);
        alone.checks.moved = 1.0;
        alone.end(0.0);
        assert_eq!(alone.checks.failed.len(), 1, "{:?}", alone.checks.failed);
    }

    #[test]
    fn a_strafe_goes_each_of_the_eight_ways_for_as_long() {
        let flow = strafing("strafe", 1.7, false, 3.0);
        let turns: Vec<f32> = (flow.steps.iter())
            .filter(|step| matches!(step.act, Act::Bearing(_)))
            .map(|step| step.at)
            .collect();
        assert_eq!(turns.len(), 8);
        assert!(turns.windows(2).all(|w| (w[1] - w[0] - 3.0).abs() < 1e-4));
        assert!(flow.armed && flow.sights() && flow.lasts > turns[7] + 3.0);
    }

    fn held(off_aim: Option<f32>, gap: Option<f32>) -> Gauged {
        Gauged { off_aim, gap }
    }

    #[test]
    fn a_fault_that_holds_is_told_once_by_its_worst() {
        let mut checks = Checks::default();
        for (frame, off) in [0.01, 0.1, 0.3, 0.2, 0.01].into_iter().enumerate() {
            checks.weapon(1.0 + frame as f32 * 0.1, held(Some(off), Some(0.01)));
        }
        assert_eq!(
            checks.failed,
            ["1.10 s: muzzle up to 17.2 deg off the aim, for 0.30 s"]
        );
    }

    #[test]
    fn a_fault_still_held_as_the_flow_ends_is_told() {
        let mut run = Running::new(named("rifle.toss").unwrap());
        run.t = 2.0;
        run.checks.moved = 1.0;
        run.checks.weapon(1.5, held(None, Some(0.2)));
        run.end(0.0);
        assert_eq!(run.checks.failed.len(), 1, "{:?}", run.checks.failed);
        assert!(run.checks.failed[0].starts_with("1.50 s: left hand up to 20 cm"));
    }

    #[test]
    fn a_flow_that_never_measured_what_it_is_for_has_not_passed() {
        let mut run = Running::new(named("rifle.strafe_aim").unwrap());
        run.end(0.0);
        assert_eq!(run.checks.failed.len(), 3, "{:?}", run.checks.failed);
        let mut run = Running::new(named("rifle.strafe_aim").unwrap());
        let figure = Figure::default();
        run.checks.frame(1.0, 1.0 / 60.0, Vec3::ZERO, 0.9, &figure);
        run.checks
            .frame(1.02, 1.0 / 60.0, Vec3::X * 0.01, 0.9, &figure);
        run.checks.weapon(1.02, held(Some(0.0), Some(0.0)));
        run.end(0.0);
        assert!(run.checks.failed.is_empty(), "{:?}", run.checks.failed);
    }

    #[test]
    fn a_pistol_flow_is_not_failed_for_a_left_hand_never_measured() {
        let mut run = Running::new(named("pistol.toss").unwrap());
        assert_eq!(run.flow.held, Firearm::Pistol);
        run.checks.moved = 1.0;
        run.end(0.0);
        assert!(run.checks.failed.is_empty(), "{:?}", run.checks.failed);
    }

    #[test]
    fn a_flow_that_cannot_begin_fails_and_a_hitch_is_not_that() {
        let mut run = Running::new(Flow::hit(0.0, false));
        let start = Instant::now();
        assert!(!run.late(start, 0.1));
        let long = start + STARTS_BY + Duration::from_secs(1);
        assert!(!run.late(long, 0.1), "one long frame");
        assert!(run.late(long, 10.0));
        assert_eq!(run.checks.failed.len(), 1);
    }

    #[test]
    fn steps_are_taken_when_due_and_the_clocks_run() {
        let mut run = Running::new(Flow::down(0.0));
        let mut figure = Figure::default();
        run.advance(&mut figure, None, 0.1, 0.9);
        assert_eq!(figure.fallen, Some(0.0));
        for _ in 0..40 {
            run.advance(&mut figure, None, 0.1, 0.1);
        }
        assert!(figure.fallen.is_none(), "told to get up after {LIES} s");
        assert!(run.checks.failed.is_empty(), "{:?}", run.checks.failed);
    }

    #[test]
    fn a_blow_and_a_stun_are_handed_to_the_figure_for_its_model_to_answer() {
        let mut run = Running::new(Flow::knock(PI));
        let mut figure = Figure::default();
        run.advance(&mut figure, None, 0.1, 0.9);
        assert_eq!(
            (figure.struck_force, figure.struck_from),
            (Force::Knock, PI)
        );
        assert!(figure.knocked.is_none(), "the model has not answered yet");
        let mut run = Running::new(Flow::stun(2.0));
        run.advance(&mut figure, None, 0.1, 0.9);
        assert_eq!(figure.stunned, Some((0.0, 2.0)));
        for _ in 0..25 {
            run.advance(&mut figure, None, 0.1, 0.9);
        }
        assert_eq!(figure.stunned, None, "its clock runs out");
    }

    #[test]
    fn a_body_still_standing_when_told_up_has_not_lain_down() {
        let mut run = Running::new(Flow::down(0.0));
        let mut figure = Figure::default();
        for _ in 0..40 {
            run.advance(&mut figure, None, 0.1, 0.9);
        }
        assert_eq!(run.checks.failed.len(), 1);
    }

    #[test]
    fn a_pop_and_a_body_that_never_stands_are_called_out() {
        let mut checks = Checks::default();
        let figure = Figure::default();
        checks.frame(0.8, 1.0 / 60.0, Vec3::ZERO, 0.9, &figure);
        checks.frame(0.82, 1.0 / 60.0, Vec3::X, 0.9, &figure);
        assert_eq!(checks.failed.len(), 1);
        let mut getting_up = Figure {
            getting_up: Some(0.5),
            ..default()
        };
        checks.frame(1.0, 1.0 / 60.0, Vec3::X, 0.3, &getting_up);
        getting_up.getting_up = None;
        checks.frame(1.1, 1.0 / 60.0, Vec3::X, 0.3, &getting_up);
        checks.frame(1.1 + STOOD_AFTER, 1.0 / 60.0, Vec3::X, 0.3, &getting_up);
        assert_eq!(checks.failed.len(), 2, "{:?}", checks.failed);
    }
}
