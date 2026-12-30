//! The airship's routes between its docks, and where it is on one.
//!
//! Placed rather than generated, like [`crate::gates`], and here for the same
//! reason: a body aboard is carried by the ship, so where the ship is decides
//! where the body is, and the server rules on that. It is not sent. It is a
//! function of the world's clock, which both ends already hold, so the ship
//! one player sees tied up is the ship every player sees tied up.

use bevy_math::Vec2;

use crate::clock::WorldTime;
use crate::noise::smoothstep;

/// A tower a ship ties up at: a `dock-tower-*` lot of a settlement row.
#[derive(Clone, Debug)]
pub struct Dock {
    /// Where the tower stands: the tile in the middle of its core.
    pub stands: Vec2,
    /// Half its core across and deep, in tiles: its row's footprint.
    pub half: Vec2,
    /// The settlement row it stands in, which a route names it by.
    pub row: &'static str,
    /// What the place is called, for the notice on arrival.
    pub named: &'static str,
    /// Whether the place is a city, which the royal round calls at.
    pub city: bool,
}

/// Every dock in the world: the rows' first, then the world's.
pub fn docks() -> &'static [Dock] {
    static ALL: once_cell::race::OnceBox<Vec<Dock>> = once_cell::race::OnceBox::new();
    ALL.get_or_init(|| {
        Box::new(
            baked_docks()
                .iter()
                .chain(generated_docks())
                .cloned()
                .collect(),
        )
    })
}

/// Whether dock `dock` is a city's: a city row's, or one the world places by
/// a city.
pub fn is_city(dock: usize) -> bool {
    docks().get(dock).is_some_and(|it| it.city)
}

/// The docks the world places beside its towns and cities. Never in the
/// settlement rows: the ground, the sites and the roads are all read from
/// those, and placing a dock reads them.
pub fn generated_docks() -> &'static [Dock] {
    if super::stations::placing() {
        return &[];
    }
    static PLACED: once_cell::race::OnceBox<Vec<Dock>> = once_cell::race::OnceBox::new();
    PLACED.get_or_init(|| {
        Box::new(
            super::stations::placed()
                .iter()
                .map(|dock| Dock {
                    stands: dock.stands,
                    half: dock.half,
                    // Once, for the length of the process, as a row's are.
                    row: dock.slug.as_str(),
                    named: dock.named.as_str(),
                    city: dock.city,
                })
                .collect(),
        )
    })
}

/// Every dock the rows build, in their order: each `dock-tower-*` lot of a
/// settlement row, standing as its row lays it. What the start-up survey
/// files, since the world's docks are placed from what it answers.
pub fn baked_docks() -> &'static [Dock] {
    static TOWERS: once_cell::race::OnceBox<Vec<Dock>> = once_cell::race::OnceBox::new();
    TOWERS.get_or_init(|| {
        let towers = crate::settlement::settlements()
            .iter()
            .flat_map(|row| towers_of(row, crate::squad::kind_of(row) == Some("city")));
        Box::new(towers.collect())
    })
}

/// The docks `row`'s `dock-tower-*` lots build.
fn towers_of(
    row: &'static crate::settlement::SettlementRow,
    city: bool,
) -> impl Iterator<Item = Dock> {
    let tile = crate::chunk::TILE_SIZE as f32;
    row.lots.iter().filter_map(move |lot| {
        let building = crate::settlement::building(lot.building);
        if !building.slug.starts_with(DOCK_TOWER) {
            return None;
        }
        let half = building.size.as_vec2() / 2.0;
        let even = |half: f32| if half.fract() == 0.0 { 0.5 } else { 0.0 };
        let middle = lot.corner.as_vec2() + half - Vec2::new(even(half.x), even(half.y));
        Some(Dock {
            stands: middle * tile,
            half,
            row: row.slug.as_str(),
            named: row.name.as_str(),
            city,
        })
    })
}

/// What a dock tower's building rows are called, before their size.
pub const DOCK_TOWER: &str = "dock-tower-";

/// The dock standing in the settlement row `row`.
///
/// Panics on a row no dock stands in: routes are written against the rows,
/// and a miss is a typo in one.
pub fn dock(row: &str) -> usize {
    docks()
        .iter()
        .position(|dock| dock.row == row)
        .unwrap_or_else(|| panic!("no dock stands in {row}"))
}

/// A loop of docks a ship calls at in turn and comes round again, never
/// flown backward: so it never turns about at a mast, and ties up the same
/// side to each tower every time it calls.
#[derive(Clone, Debug)]
pub struct Route {
    /// What it is called, for the notice aboard.
    pub named: String,
    /// The docks called at, in order, by their rows.
    pub stops: Vec<&'static str>,
    /// How many ships fly it, spread evenly round it, so two never call at
    /// one stop together.
    pub ships: u8,
}

/// Every route flown, laid over the world's towers: one royal round through
/// every city, and from each city a round through the towns nearest it.
pub fn routes() -> &'static [Route] {
    static ROUTES: once_cell::race::OnceBox<Vec<Route>> = once_cell::race::OnceBox::new();
    ROUTES.get_or_init(|| Box::new(laid_over(docks(), baked_docks().len())))
}

/// [`routes`] over `docks`, the first `rows` of them the rows'.
fn laid_over(docks: &[Dock], rows: usize) -> Vec<Route> {
    let found = |row: &str| docks.iter().find(|dock| dock.row == row);
    let at = |row: &str| found(row).map_or(Vec2::ZERO, |dock| dock.stands);
    let rows_of = |city: bool| -> Vec<&'static str> {
        docks
            .iter()
            .filter(|dock| dock.city == city)
            .map(|dock| dock.row)
            .collect()
    };
    let (cities, towns) = (rows_of(true), rows_of(false));
    let mut routes = vec![Route {
        named: "the Royal round".to_string(),
        stops: round(cities.clone(), at),
        ships: (cities.len() / 3).max(2) as u8,
    }];
    // A city row's second berth is its warship's, so the royal round is the
    // only one that calls there, and its towns go to the next city.
    let hubs: Vec<&'static str> = docks[rows..]
        .iter()
        .filter(|dock| dock.city)
        .map(|dock| dock.row)
        .collect();
    for city in &hubs {
        let near: Vec<&'static str> = towns
            .iter()
            .copied()
            .filter(|town| {
                let nearest = hubs
                    .iter()
                    .min_by(|one, other| {
                        at(one)
                            .distance(at(town))
                            .total_cmp(&at(other).distance(at(town)))
                    })
                    .copied();
                nearest == Some(*city)
            })
            .collect();
        if near.is_empty() {
            continue;
        }
        let stops = round(std::iter::once(*city).chain(near).collect(), at);
        let named = found(city).map_or("", |dock| dock.named);
        routes.push(Route {
            named: format!("the {} round", named.trim_end_matches(" Station")),
            ships: if stops.len() >= 4 { 2 } else { 1 },
            stops,
        });
    }
    routes
}

/// `rows` in order round their middle, so a loop through them never crosses
/// itself: west, then south, east and north, as the bearings run.
fn round(mut rows: Vec<&'static str>, at: impl Fn(&str) -> Vec2) -> Vec<&'static str> {
    crate::beat::round_by(&mut rows, |row| at(row), |one, other| one.cmp(other));
    rows
}

/// The towers a route calls at, in order, as indices into [`docks`].
fn stops(route: &Route) -> Vec<usize> {
    route.stops.iter().map(|row| dock(row)).collect()
}

/// Which way the keel lies setting off from `from` for `to`: at the nearest
/// of the ways the ship is drawn facing, so its deck lies where its picture
/// does.
fn keel(from: Vec2, to: Vec2) -> Vec2 {
    Vec2::from_angle(drawn((to - from).to_angle()))
}

/// The axis of the ground nearest `keel`: a tower stands square to the world,
/// so a ship tied up beside one lies square to it too, and is drawn on one of
/// the facings whose straight lines fall on the pixel grid.
fn square(keel: Vec2) -> Vec2 {
    match keel.x.abs() >= keel.y.abs() {
        true => Vec2::new(keel.x.signum(), 0.0),
        false => Vec2::new(0.0, keel.y.signum()),
    }
}

/// Square to `keel`, from a tower toward a ship tied up beside it: behind the
/// tower from the camera, so the tower stands in front of the hull.
fn alongside_of(keel: Vec2) -> Vec2 {
    let side = keel.perp();
    match side.dot(Vec2::new(-1.0, 1.0)) < 0.0 {
        true => -side,
        false => side,
    }
}

/// How much bigger the ship stands in the world than the model its
/// measurements below were taken off. Its art is drawn at twice the world's
/// density rather than twice the size; this is the knob for a bigger ship.
pub const SCALE: f32 = 1.0;

/// Each gate in the rail, in the ship's frame as [`DECK`] is: its middle along
/// the keel and its breadth, and where it stands to port and to starboard.
pub const GATE_ALONG: f32 = 35.2 * SCALE;
/// See [`GATE_ALONG`].
pub const GATE_HALF: f32 = 12.4 * SCALE;
/// See [`GATE_ALONG`].
pub const GATE_PORT: f32 = 72.4 * SCALE;
/// See [`GATE_ALONG`].
pub const GATE_STARBOARD: f32 = -36.4 * SCALE;

/// From the edge of a tower's deck to the gate of the ship tied up there, in
/// world units: the gangway's open span. The hull's side stands a little past
/// its rail, and the tower's corner past the gangway's foot; this clears both.
pub const GANGWAY_GAP: f32 = 24.0 * SCALE;

/// How the ship lies while it is tied up at a dock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Berth {
    /// Over this point of the ground.
    pub at: Vec2,
    /// Which way its bow points, in radians from east: the way it came in,
    /// square to the tower, so it ties up without coming about.
    pub heading: f32,
    /// Which of the tower's [`crate::structures::BERTHS`] it lies at: the
    /// way out of the tower toward it.
    pub face: Vec2,
}

/// Where a ship lies at the tower standing at `here`, come in from the one at
/// `before`: square to the tower along the way nearest the one it came in by,
/// at the berth on that side, and the gate on its tower side at the end of
/// that berth's gangway.
fn berth_at(before: Vec2, here: Vec2) -> Berth {
    berth_along(here, square(keel(before, here)))
}

/// [`berth_at`] at the tower's other berth, for a ship whose route comes in
/// the way another's already does: it lies along the other axis, turned the
/// way nearest how it came, and its leg lines it up.
fn berth_across(before: Vec2, here: Vec2) -> Berth {
    let came = keel(before, here);
    let across = square(came).perp();
    let along = match across.dot(came) < 0.0 {
        true => -across,
        false => across,
    };
    berth_along(here, along)
}

fn berth_along(here: Vec2, along: Vec2) -> Berth {
    let toward = alongside_of(along);
    // The tower is behind whichever side faces back along `toward`.
    let side = match along.perp().dot(toward) < 0.0 {
        true => GATE_PORT,
        false => GATE_STARBOARD,
    };
    let tower = crate::structures::tower_standing_at(here);
    let at_gate = tower.gangway_foot(toward) + toward * tower.gangway_gap(toward);
    Berth {
        at: at_gate - (along * GATE_ALONG + along.perp() * side),
        heading: along.to_angle(),
        face: toward,
    }
}

/// Where a ship on route `route` lies at dock `dock`.
pub fn berth(route: usize, dock: usize) -> Berth {
    let plan = &plans()[route];
    let stop = plan.stops.iter().position(|&at| at == dock).unwrap_or(0);
    plan.berths[stop]
}

/// Seconds tied up at a mast.
pub const HOLD: f64 = 60.0;

/// How far a ship gathers way leaving a berth and loses it coming in to one,
/// at most, in world units.
const LINE_UP: f32 = 640.0;

/// How far out along a berth's axis a leg's curve runs before it turns, at
/// most, in world units: a third of the leg, so a long leg between towns a
/// province apart comes round in a wide turn well out from the tower, not a
/// sharp one beside it.
const SWEEP: f32 = 2_400.0;

/// Steps each of a leg's curves is measured in.
const STEPS: usize = 32;

/// How near a leg comes to a tower it does not call at, in world units: half
/// the widest tower across its corners and the hull from its middle to its
/// bow, so a ship flying by never crosses the tower's picture.
const CLEAR: f32 = 340.0;

/// How much wider than [`CLEAR`] a leg is bent through beside a tower: a
/// curve through a point just clear dips back under it either side, and bent
/// again there, and again, it came round in a wiggle the bow snapped through.
const WIDE: f32 = 1.2;

/// Towers a leg bends round, at most.
const BENDS: usize = 4;

/// A leg from one berth to the next: a curve out along the first's axis, bow
/// first, and in along the second's, through a point wide of each tower it
/// would otherwise cross. Its bow follows the curve, so the ship turns as it
/// flies and never on the spot.
#[derive(Clone, Debug)]
struct Leg {
    /// Cubic curves end to end, each sharing its last point with the next's
    /// first and the line through it, so the bow never turns at once.
    points: Vec<Vec2>,
    /// How far along it each even step of each curve is.
    run: Vec<f32>,
}

impl Leg {
    /// From `from` to `to`, wide of every tower at `around`.
    fn between(from: Berth, to: Berth, around: &[Vec2]) -> Leg {
        let out = Vec2::from_angle(from.heading);
        let into = Vec2::from_angle(to.heading);
        let mut through: Vec<(Vec2, Vec2)> = Vec::new();
        let mut leg = Leg::through(from.at, out, &through, to.at, into);
        for _ in 0..BENDS {
            let (low, high) = leg.bounds();
            let Some((t, tower)) = around
                .iter()
                .filter(|tower| tower.clamp(low, high).distance(**tower) < CLEAR)
                .filter_map(|&tower| {
                    let (t, away) = leg.nearest(tower);
                    (away < CLEAR).then_some((t, tower))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
            else {
                break;
            };
            let near = leg.at(t);
            let along = leg.toward(t).normalize_or(out);
            let wide = match (near - tower).try_normalize() {
                Some(away) => away,
                None => along.perp(),
            };
            let point = tower + wide * CLEAR * WIDE;
            let k = through
                .iter()
                .position(|&(was, _)| leg.nearest(was).0 > t)
                .unwrap_or(through.len());
            through.insert(k, (point, along));
            leg = Leg::through(from.at, out, &through, to.at, into);
        }
        leg
    }

    /// Curves from `start` leaving along `out`, through each of `through` on
    /// the line given with it, to `end` arriving along `into`.
    fn through(start: Vec2, out: Vec2, through: &[(Vec2, Vec2)], end: Vec2, into: Vec2) -> Leg {
        let mut stops = vec![(start, out)];
        stops.extend_from_slice(through);
        stops.push((end, into));
        let mut points = vec![start];
        for pair in stops.windows(2) {
            let ((a, leave), (d, arrive)) = (pair[0], pair[1]);
            let reach = (a.distance(d) / 3.0).min(SWEEP);
            points.extend([a + leave * reach, d - arrive * reach, d]);
        }
        let mut leg = Leg {
            points,
            run: Vec::new(),
        };
        leg.run = leg.measured();
        leg
    }

    /// A box it lies inside: its curves lie inside their points.
    fn bounds(&self) -> (Vec2, Vec2) {
        self.points.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(low, high), point| (low.min(*point), high.max(*point)),
        )
    }

    fn curves(&self) -> usize {
        (self.points.len() - 1) / 3
    }

    /// Which curve `t` of the way falls on, and how far along that one.
    fn on(&self, t: f32) -> (usize, f32) {
        let n = self.curves();
        let along = t.clamp(0.0, 1.0) * n as f32;
        let k = (along.floor() as usize).min(n - 1);
        (k, along - k as f32)
    }

    /// Where it is `t` of the way, nought to one.
    fn at(&self, t: f32) -> Vec2 {
        let (k, t) = self.on(t);
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| self.points[3 * k + i]);
        let u = 1.0 - t;
        a * (u * u * u) + b * (3.0 * u * u * t) + c * (3.0 * u * t * t) + d * (t * t * t)
    }

    /// Which way it runs `t` of the way.
    fn toward(&self, t: f32) -> Vec2 {
        let (k, t) = self.on(t);
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| self.points[3 * k + i]);
        let u = 1.0 - t;
        (b - a) * (3.0 * u * u) + (c - b) * (6.0 * u * t) + (d - c) * (3.0 * t * t)
    }

    /// The `t` of it nearest `point`, and how near.
    fn nearest(&self, point: Vec2) -> (f32, f32) {
        let steps = STEPS * self.curves() * 2;
        (0..=steps)
            .map(|k| {
                let t = k as f32 / steps as f32;
                (t, self.at(t).distance(point))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0.0, f32::MAX))
    }

    /// How far it runs, in world units.
    fn length(&self) -> f32 {
        *self.run.last().unwrap_or(&0.0)
    }

    fn measured(&self) -> Vec<f32> {
        let steps = STEPS * self.curves();
        let mut run = vec![0.0; steps + 1];
        for k in 0..steps {
            let (t0, t1) = (k as f32 / steps as f32, (k + 1) as f32 / steps as f32);
            run[k + 1] = run[k] + self.at(t0).distance(self.at(t1));
        }
        run
    }

    /// The `t` that is `share` of the way along it by distance: a curve's
    /// `t` runs faster where it bends less, and a ship flown by it surged.
    fn by_distance(&self, share: f32) -> f32 {
        let steps = self.run.len() - 1;
        let wanted = share.clamp(0.0, 1.0) * self.run[steps];
        let k = self.run.partition_point(|&d| d < wanted).clamp(1, steps);
        let (low, high) = (self.run[k - 1], self.run[k]);
        let within = match high > low {
            true => (wanted - low) / (high - low),
            false => 0.0,
        };
        (k as f32 - 1.0 + within) / steps as f32
    }
}

/// World units a second at full speed: three times a run. Towns stand a
/// province apart, and a ship no faster than a walk was no reason to board.
pub const SPEED: f64 = 270.0;

/// Seconds to climb off a mast to full height, and to settle onto one.
pub const CLIMB: f64 = 10.0;

/// How a leg is flown: gathering way out along the berth it leaves, at
/// [`SPEED`] in the open, and losing way as it lines up on the next berth, so
/// it comes in to a tower slowing smoothly rather than easing the whole leg
/// long. Closed form off the clock, as everything about a ship is.
#[derive(Clone, Copy, Debug)]
struct Pace {
    length: f64,
    /// World units it gathers way over, and loses it over.
    ramp: f64,
    /// Seconds over each ramp, and at full speed between, as [`SPEED`] has it.
    ramping: f64,
    cruising: f64,
    /// Seconds the leg takes, never under [`LEAST_FLIGHT`]: a short hop flies
    /// the same shape slower.
    flight: f64,
}

impl Pace {
    fn of(length: f32) -> Pace {
        let length = f64::from(length);
        let ramp = f64::from(LINE_UP).min(length / 2.0);
        let ramping = 2.0 * ramp / SPEED;
        let cruising = (length - 2.0 * ramp) / SPEED;
        Pace {
            length,
            ramp,
            ramping,
            cruising,
            flight: (2.0 * ramping + cruising).max(LEAST_FLIGHT),
        }
    }

    /// The share of the leg flown `flown` seconds after leaving.
    fn share(&self, flown: f64) -> f32 {
        if self.length <= 0.0 {
            return 1.0;
        }
        let at_speed = 2.0 * self.ramping + self.cruising;
        let t = (flown * at_speed / self.flight).clamp(0.0, at_speed);
        let gathered = |t: f64| self.ramp * (t / self.ramping).powi(2);
        let along = if t < self.ramping {
            gathered(t)
        } else if t < self.ramping + self.cruising {
            self.ramp + (t - self.ramping) * SPEED
        } else {
            self.length - gathered(at_speed - t)
        };
        (along / self.length) as f32
    }
}

/// The fewest seconds a leg is flown in, however short: time to climb to
/// full height and come down again, and to swing round onto the next berth
/// at a pace a deck can stand on. Only a hop between near towers is held to
/// it; a leg between towns is flown at [`SPEED`].
const LEAST_FLIGHT: f64 = 3.0 * CLIMB;

/// Where the ship is and what it is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Course {
    /// Over this point of the ground.
    pub at: Vec2,
    /// Which way the bow points, in radians from east.
    pub heading: f32,
    /// How far its deck is above where it ties up, in tiles: nought at a
    /// mast, [`CRUISE`] at full height.
    pub up: f32,
    /// The ground its height is reckoned from, in tiles: its tower's, eased
    /// from one tower's to the next along a leg rather than the ground under
    /// it, which steps a level at a time.
    pub floor: f32,
    /// Which dock it is tied up at, while it is.
    pub docked: Option<usize>,
}

/// The ground a tower stands on, in tiles: what a ship tied up to it, and
/// whoever is aboard, stand on the deck above.
pub fn floor_at(tower: Vec2) -> f32 {
    (crate::height::height(crate::world_to_tile(tower)) * crate::height::LEVEL_RISE) as f32
}

/// Seconds from one mast to the other on the first route's first leg.
pub fn flight() -> f64 {
    plans()[0].flights[0]
}

/// Seconds from casting off one mast to casting off the next, likewise.
pub fn leg() -> f64 {
    HOLD + flight()
}

/// Seconds every lap is a whole number of, and so a hold too: a route calls
/// at each of its towers on the same second of every beat, lap after lap,
/// and two routes calling at one tower are given seconds apart.
const BEAT: f64 = HOLD;

/// How much higher each lane flies than the one below, in tiles: routes
/// whose legs cross fly in different lanes and pass over and under.
const LANE: f32 = 2.0;

/// How near two routes' legs come before they fly in different lanes.
const CROSSING: f32 = 300.0;

/// A route laid out once: where it ties up at each stop, the leg on to the
/// next, and how long each takes. Asked for at every stride of every body
/// near a ship, so worked out once rather than every time.
struct Plan {
    /// Indices into [`docks`], in the order called at.
    stops: Vec<usize>,
    berths: Vec<Berth>,
    legs: Vec<Leg>,
    paces: Vec<Pace>,
    flights: Vec<f64>,
    /// [`floor_at`] each stop's tower.
    floors: Vec<f32>,
    /// Seconds round it once: a whole number of [`BEAT`]s.
    lap: f64,
    ships: u8,
    /// How high it flies, in tiles above where it ties up.
    cruise: f32,
    /// Seconds into its loop at the world's epoch.
    phase: f64,
}

impl Plan {
    /// Round the towers at `towers`, each come in to from the one before.
    #[cfg(test)]
    fn through(towers: &[Vec2]) -> Plan {
        Plan::sharing(towers, &[], &mut Vec::new())
    }

    /// [`Plan::through`], at whichever berth of each tower another route in
    /// `taken` has not already: a tower two routes call at is tied up to at
    /// both its berths, never twice at one. Its legs bend wide of whichever
    /// towers at `around` they do not call at.
    fn sharing(towers: &[Vec2], around: &[Vec2], taken: &mut Vec<(Vec2, Vec2)>) -> Plan {
        let n = towers.len();
        let berths: Vec<Berth> = (0..n)
            .map(|i| {
                let (before, here) = (towers[(i + n - 1) % n], towers[i]);
                let natural = berth_at(before, here);
                let berth = match taken.contains(&(here, natural.face)) {
                    true => berth_across(before, here),
                    false => natural,
                };
                taken.push((here, berth.face));
                berth
            })
            .collect();
        let legs: Vec<Leg> = (0..n)
            .map(|i| {
                let ends = [towers[i], towers[(i + 1) % n]];
                let others: Vec<Vec2> = around
                    .iter()
                    .copied()
                    .filter(|tower| !ends.contains(tower))
                    .collect();
                Leg::between(berths[i], berths[(i + 1) % n], &others)
            })
            .collect();
        let mut paces: Vec<Pace> = legs.iter().map(|leg| Pace::of(leg.length())).collect();
        // The lap comes up to a whole beat on its longest leg, flown that
        // much slower, where it is least felt.
        let at_pace: f64 = paces.iter().map(|pace| HOLD + pace.flight).sum();
        let short = (BEAT - at_pace.rem_euclid(BEAT)).rem_euclid(BEAT);
        if let Some(longest) = (0..n).max_by(|&a, &b| paces[a].flight.total_cmp(&paces[b].flight)) {
            paces[longest].flight += short;
        }
        let flights: Vec<f64> = paces.iter().map(|pace| pace.flight).collect();
        let lap = (flights.iter().map(|flight| HOLD + flight).sum::<f64>() / BEAT).round() * BEAT;
        Plan {
            stops: (0..n).collect(),
            berths,
            legs,
            paces,
            flights,
            floors: towers.iter().copied().map(floor_at).collect(),
            lap,
            ships: 1,
            cruise: CRUISE,
            phase: 0.0,
        }
    }

    /// Seconds into a lap it comes in to each stop: the first at its start.
    fn arrivals(&self) -> Vec<f64> {
        let mut at = 0.0;
        self.flights
            .iter()
            .map(|flight| {
                let arrives = at;
                at += HOLD + flight;
                arrives
            })
            .collect()
    }

    /// The second of every beat it comes in to and casts off from stop `k`,
    /// one ship as every other: they fly a whole number of beats apart.
    fn beat_at(&self, k: usize) -> f64 {
        (self.arrivals()[k] - self.phase).rem_euclid(BEAT)
    }

    /// Whether any leg of this comes within [`CROSSING`] of any of `other`'s.
    fn crosses(&self, other: &Plan) -> bool {
        let samples = |leg: &Leg| -> Vec<Vec2> {
            let steps = (leg.length() / (CROSSING / 2.0)).ceil().max(1.0) as usize;
            (0..=steps)
                .map(|k| leg.at(k as f32 / steps as f32))
                .collect()
        };
        self.legs.iter().any(|mine| {
            let (low, high) = mine.bounds();
            let (low, high) = (low - Vec2::splat(CROSSING), high + Vec2::splat(CROSSING));
            other.legs.iter().any(|theirs| {
                let (their_low, their_high) = theirs.bounds();
                if their_low.cmpgt(high).any() || their_high.cmplt(low).any() {
                    return false;
                }
                let theirs = samples(theirs);
                samples(mine)
                    .iter()
                    .any(|a| theirs.iter().any(|b| a.distance(*b) < CROSSING))
            })
        })
    }

    /// `elapsed` seconds into its loop: tied up at each stop for [`HOLD`],
    /// then off to the next. `docked` is the stop's index into [`Self::stops`].
    fn at(&self, elapsed: f64) -> Course {
        let mut into = elapsed.rem_euclid(self.lap);
        for (i, flight) in self.flights.iter().copied().enumerate() {
            let here = self.berths[i];
            if into < HOLD {
                return Course {
                    at: here.at,
                    heading: here.heading,
                    up: 0.0,
                    floor: self.floors[i],
                    docked: Some(i),
                };
            }
            let flown = into - HOLD;
            if flown < flight {
                let climbing = (flown / CLIMB).min((flight - flown) / CLIMB) as f32;
                let leg = &self.legs[i];
                let share = self.paces[i].share(flown);
                let t = leg.by_distance(share);
                let next = self.floors[(i + 1) % self.floors.len()];
                let eased = self.floors[i] + (next - self.floors[i]) * smoothstep(0.0, 1.0, share);
                // Lifted to the one floor every ship flies from, in the first
                // half of the climb, while it is still slow and by its own
                // tower: eased from one tower's to the other's alone it flew
                // low over a plateau higher than both, through the houses on
                // it, and lifted over the whole climb it rose through the
                // lane of a ship passing that tower. A half since the
                // mountains raised that floor: in a third it lurched.
                let over =
                    (ALOFT - eased).max(0.0) * smoothstep(0.0, 1.0, (2.0 * climbing).min(1.0));
                let toward = leg.toward(t);
                return Course {
                    at: leg.at(t),
                    heading: match toward.length_squared() > 1e-6 {
                        true => toward.to_angle(),
                        false => here.heading,
                    },
                    up: smoothstep(0.0, 1.0, climbing) * self.cruise,
                    floor: eased + over,
                    docked: None,
                };
            }
            into = flown - flight;
        }
        // Only rounding leaves time past the last leg: the lap has just come
        // round.
        Course {
            at: self.berths[0].at,
            heading: self.berths[0].heading,
            up: 0.0,
            floor: self.floors[0],
            docked: Some(0),
        }
    }
}

/// The floor every ship flies from at full height, in tiles: over the highest
/// plateau there is, with a roof's height to spare. One for every ship, so
/// the lanes routes fly in apart stay apart wherever two cross.
pub const ALOFT: f32 = ((crate::height::LEVELS - 1) * crate::height::LEVEL_RISE) as f32 + ROOFS;

/// Tiles over the highest plateau: a house's roof, which the keel at full
/// height clears only by a little on the ground it stands on.
const ROOFS: f32 = crate::height::LEVEL_RISE as f32;

/// Every route, laid out: in lanes apart where their legs cross, and at
/// seconds apart at every tower two of them call at.
fn plans() -> &'static [Plan] {
    static PLANS: once_cell::race::OnceBox<Vec<Plan>> = once_cell::race::OnceBox::new();
    PLANS.get_or_init(|| {
        let around: Vec<Vec2> = docks().iter().map(|dock| dock.stands).collect();
        let mut taken = Vec::new();
        let mut plans: Vec<Plan> = routes()
            .iter()
            .map(|route| {
                let stops = stops(route);
                let towers: Vec<Vec2> = stops.iter().map(|&dock| docks()[dock].stands).collect();
                Plan {
                    stops,
                    ships: route.ships.max(1),
                    ..Plan::sharing(&towers, &around, &mut taken)
                }
            })
            .collect();
        lanes(&mut plans);
        phases(&mut plans);
        Box::new(plans)
    })
}

/// Each route the lowest lane none it crosses flies, the routes crossing
/// fewest taken first: a round through every city crosses each city's own,
/// and flies over them all.
fn lanes(plans: &mut [Plan]) {
    let n = plans.len();
    let crossing: Vec<Vec<usize>> = (0..n)
        .map(|r| {
            (0..n)
                .filter(|&q| q != r && plans[r].crosses(&plans[q]))
                .collect()
        })
        .collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&r| (crossing[r].len(), r));
    let mut lane: Vec<Option<u8>> = vec![None; n];
    for r in order {
        let used: Vec<u8> = crossing[r].iter().filter_map(|&q| lane[q]).collect();
        let free = (0..).find(|k| !used.contains(k)).unwrap_or(0);
        lane[r] = Some(free);
        plans[r].cruise = CRUISE + LANE * f32::from(free);
    }
}

/// Each route the phase that keeps its calls furthest, in seconds of the
/// beat, from every other's at the towers they share; the first route's is
/// nought.
fn phases(plans: &mut [Plan]) {
    for r in 1..plans.len() {
        let shared: Vec<(usize, f64)> = (0..r)
            .flat_map(|q| {
                let plan = &plans[q];
                (0..plan.stops.len()).map(move |k| (plan.stops[k], plan.beat_at(k)))
            })
            .collect();
        let apart = |phase: f64| -> f64 {
            let plan = &plans[r];
            let arrivals = plan.arrivals();
            (0..plan.stops.len())
                .flat_map(|k| {
                    let mine = (arrivals[k] - phase).rem_euclid(BEAT);
                    shared
                        .iter()
                        .filter(move |(tower, _)| *tower == plan.stops[k])
                        .map(move |(_, theirs)| {
                            let gap = (mine - theirs).rem_euclid(BEAT);
                            gap.min(BEAT - gap)
                        })
                })
                .fold(BEAT, f64::min)
        };
        let best = (0..BEAT as u32)
            .map(f64::from)
            .max_by(|a, b| apart(*a).total_cmp(&apart(*b)).then(b.total_cmp(a)))
            .unwrap_or(0.0);
        plans[r].phase = best;
    }
}

/// One ship: the route it flies, and which of that route's ships it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ship {
    /// Index into [`routes`].
    pub route: u8,
    /// Which of its route's [`Route::ships`].
    pub nth: u8,
}

/// Every ship flying.
pub fn ships() -> impl Iterator<Item = Ship> {
    plans().iter().enumerate().flat_map(|(route, plan)| {
        (0..plan.ships).map(move |nth| Ship {
            route: route as u8,
            nth,
        })
    })
}

/// `ship` at `time`: its route's loop, begun its share of a lap ahead of the
/// route's first ship.
///
/// Closed form, for [`crate::clock`]'s reason: anything that integrated would
/// be state, and state would have to be sent.
pub fn course(ship: Ship, time: WorldTime) -> Course {
    let plan = &plans()[usize::from(ship.route)];
    // A whole number of beats apart, so every ship of a route calls at the
    // seconds its route was given.
    let ahead = (f64::from(ship.nth) * plan.lap / f64::from(plan.ships) / BEAT).round() * BEAT;
    let mut course = plan.at(time.elapsed + ahead + plan.phase);
    course.docked = course.docked.map(|stop| plan.stops[stop]);
    course
}

/// Whether ships of route `route` call at dock `dock`.
pub fn calls_at(route: u8, dock: usize) -> bool {
    plans()
        .get(usize::from(route))
        .is_some_and(|plan| plan.stops.contains(&dock))
}

/// One stay of a ship at a tower: when it ties up and when it casts off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Call {
    /// When it comes in.
    pub ties: WorldTime,
    /// When it goes, [`HOLD`] later.
    pub casts_off: WorldTime,
}

/// `ship`'s stay at dock `dock` going on at `time`, or else its next: read
/// off the timetable as [`course`] is, so a traveller knows when to be at the
/// gangway without watching for the ship. `None` where it never calls.
pub fn call(ship: Ship, dock: usize, time: WorldTime) -> Option<Call> {
    let plan = &plans()[usize::from(ship.route)];
    let ahead = (f64::from(ship.nth) * plan.lap / f64::from(plan.ships) / BEAT).round() * BEAT;
    let into = (time.elapsed + ahead + plan.phase).rem_euclid(plan.lap);
    plan.arrivals()
        .into_iter()
        .zip(&plan.stops)
        .filter(|(_, stop)| **stop == dock)
        .map(
            |(arrives, _)| match (arrives..arrives + HOLD).contains(&into) {
                true => time.elapsed - (into - arrives),
                false => time.elapsed + (arrives - into).rem_euclid(plan.lap),
            },
        )
        .min_by(f64::total_cmp)
        .map(|ties| Call {
            ties: WorldTime { elapsed: ties },
            casts_off: WorldTime {
                elapsed: ties + HOLD,
            },
        })
}

/// The ship whose deck `at` is on at `time`, if any.
pub fn aboard(at: Vec2, time: WorldTime) -> Option<Ship> {
    ships().find(|ship| deck(*ship, time).holds(at))
}

/// [`aboard`], or else the ship whose deck is nearest within [`NEAR_DECK`]:
/// a body aboard that is a step off its deck -- its storey a frame ahead of
/// its place, or its place a hair behind the ship -- is still on that ship.
/// Answered with the first ship flying, it stood on another ship's height and
/// over another ship's ground, anywhere in the world.
pub fn nearest(at: Vec2, time: WorldTime) -> Option<Ship> {
    aboard(at, time).or_else(|| {
        ships()
            .map(|ship| (ship, deck(ship, time).middle.distance_squared(at)))
            .filter(|(_, away)| *away < NEAR_DECK * NEAR_DECK)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(ship, _)| ship)
    })
}

/// Further from a deck's middle than any of the deck, bow to stern.
const NEAR_DECK: f32 = 240.0 * SCALE;

/// Each ship tied up at dock `dock` at `time`, and the berth it lies at.
pub fn tied(dock: usize, time: WorldTime) -> impl Iterator<Item = (Ship, Berth)> {
    ships()
        .filter(move |ship| course(*ship, time).docked == Some(dock))
        .map(move |ship| (ship, berth(usize::from(ship.route), dock)))
}

/// A ship going round the towers at `towers`, `elapsed` seconds into its
/// loop. `docked` is an index into `towers`.
#[cfg(test)]
fn course_through(towers: &[Vec2], elapsed: f64) -> Course {
    Plan::through(towers).at(elapsed)
}

/// What a body aboard walks on, in world units from the point the ship is
/// placed at, `x` toward the bow and `y` to port: the planks' own edge, which
/// the guardrail stands just outside, as measured off `airship_decked.blend`. The keel runs to port of that point,
/// so the deck does too.
pub const DECK: &[Vec2] = &[
    Vec2::new(-81.2 * SCALE, -28.4 * SCALE),
    Vec2::new(-62.9 * SCALE, -31.4 * SCALE),
    Vec2::new(-29.6 * SCALE, -30.9 * SCALE),
    Vec2::new(4.5 * SCALE, -31.7 * SCALE),
    Vec2::new(38.3 * SCALE, -33.8 * SCALE),
    Vec2::new(72.3 * SCALE, -34.1 * SCALE),
    Vec2::new(110.4 * SCALE, -30.9 * SCALE),
    Vec2::new(130.0 * SCALE, -18.7 * SCALE),
    Vec2::new(142.1 * SCALE, -6.5 * SCALE),
    Vec2::new(149.3 * SCALE, 5.8 * SCALE),
    Vec2::new(153.8 * SCALE, 18.0 * SCALE),
    Vec2::new(149.3 * SCALE, 30.2 * SCALE),
    Vec2::new(142.1 * SCALE, 42.5 * SCALE),
    Vec2::new(130.0 * SCALE, 54.7 * SCALE),
    Vec2::new(110.4 * SCALE, 66.9 * SCALE),
    Vec2::new(72.3 * SCALE, 70.1 * SCALE),
    Vec2::new(38.3 * SCALE, 69.9 * SCALE),
    Vec2::new(4.5 * SCALE, 67.7 * SCALE),
    Vec2::new(-29.6 * SCALE, 66.9 * SCALE),
    Vec2::new(-62.9 * SCALE, 67.5 * SCALE),
    Vec2::new(-81.2 * SCALE, 64.4 * SCALE),
];

/// [`DECK`] as the vehicle's deck: the shape both ends walk a body aboard by.
pub const DECK_SHAPE: super::vehicle::Deck = super::vehicle::Deck {
    outline: DECK,
    blocked: &[HATCH],
    facings: FACINGS,
};

/// The hatch down to the hold and the rail round three sides of it, low and
/// high corners in [`DECK`]'s frame: not walked on until the hold is.
pub const HATCH: (Vec2, Vec2) = (
    Vec2::new(15.0 * SCALE, 2.7 * SCALE),
    Vec2::new(55.8 * SCALE, 33.4 * SCALE),
);

/// How much higher the deck is at full height than tied up, in tiles. The
/// one height a ship is flown at and drawn at: the client raises its picture
/// by this, as the view tilts a tile of height up the screen.
pub const CRUISE: f32 = 4.44;

/// How far above where it ties up a ship is still level with a tower's
/// gangway, in tiles: under it a point on both is on the plank, as it is
/// while tied up, and the two heights differ by less than a pixel.
pub const LEVEL_WITH_A_GANGWAY: f32 = 0.05;

/// The ship's deck: where it is and which way its keel runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deck {
    /// Over this point of the ground.
    pub middle: Vec2,
    /// Toward the bow, one long.
    pub along: Vec2,
}

impl Deck {
    pub(crate) fn local(&self, at: Vec2) -> Vec2 {
        let d = at - self.middle;
        Vec2::new(d.dot(self.along), d.dot(self.along.perp()))
    }

    fn world(&self, local: Vec2) -> Vec2 {
        self.middle + self.along * local.x + self.along.perp() * local.y
    }

    /// Whether `at` is on it.
    pub fn holds(&self, at: Vec2) -> bool {
        DECK_SHAPE.holds(self.local(at))
    }

    /// Where a body on it at `from` heads for `to`: round the hatch's rail
    /// rather than into it.
    pub fn way(&self, from: Vec2, to: Vec2) -> Vec2 {
        self.world(DECK_SHAPE.way(self.local(from), self.local(to), 8.0))
    }

    /// Held on it, `feet` from every side.
    pub fn keep(&self, at: Vec2, feet: f32) -> Vec2 {
        self.world(DECK_SHAPE.keep(self.local(at), feet))
    }
}

/// How many ways the ship is drawn facing, a turn apart in even steps.
pub const FACINGS: u32 = 32;

/// `heading` to the nearest way the ship is drawn facing: the deck a body
/// stands on turns as the picture of it does, a step at a time, or a body
/// carried round smoothly slides across a deck that has not turned yet.
pub fn drawn(heading: f32) -> f32 {
    let step = std::f32::consts::TAU / FACINGS as f32;
    (heading / step).round() * step
}

/// `ship`'s deck at `time`.
pub fn deck(ship: Ship, time: WorldTime) -> Deck {
    let ship = course(ship, time);
    Deck {
        middle: ship.at,
        along: Vec2::from_angle(drawn(ship.heading)),
    }
}

/// Where a point on the deck at `then` is at `now`, carried with the ship.
pub fn carried(ship: Ship, at: Vec2, then: WorldTime, now: WorldTime) -> Vec2 {
    let (was, is) = (deck(ship, then), deck(ship, now));
    is.world(was.local(at))
}

/// How far up the deck is at `time`, in tiles: level with a tower's tied up.
pub fn deck_up(ship: Ship, time: WorldTime) -> f32 {
    crate::structures::deck_height() + course(ship, time).up
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structures::Storey;

    /// The first route's first ship.
    const FIRST: Ship = Ship { route: 0, nth: 0 };

    fn at(seconds: f64) -> Course {
        course(FIRST, WorldTime { elapsed: seconds })
    }

    /// The same bearing, whatever turns of the circle the two are apart.
    /// The dock its round calls at `k`th.
    fn stop(k: usize) -> usize {
        stops(&routes()[0])[k]
    }

    fn same_way(a: f32, b: f32) -> bool {
        let gap = (a - b).rem_euclid(std::f32::consts::TAU);
        gap < 1e-3 || gap > std::f32::consts::TAU - 1e-3
    }

    const ROYAL: &str = "rareford";
    const PORT: &str = "rare-port";

    /// Rare Port as its row is planned: a city on the coast with its tower
    /// a lot of the row, wherever the lot is put.
    fn rare_port() -> &'static crate::settlement::SettlementRow {
        use kbve_proto::kbve::map::v1::{SettlementLayout, SettlementLot, SettlementPlacement};
        Box::leak(Box::new(crate::settlement::SettlementRow::from_layout(
            crate::settlement::RowId::of(PORT),
            PORT.to_string(),
            "Rare Port".to_string(),
            &SettlementLayout {
                placement: Some(SettlementPlacement {
                    x: 390,
                    y: 594,
                    ..Default::default()
                }),
                width: 230,
                depth: 260,
                lots: vec![SettlementLot {
                    id: "station".to_string(),
                    building_ref: "dock-tower-15x14".to_string(),
                    x: 112,
                    y: 120,
                    ..Default::default()
                }],
                ..Default::default()
            },
        )))
    }

    /// The world's docks with Rare Port's among the rows', and how many are
    /// the rows'.
    fn with_rare_port() -> (Vec<Dock>, usize) {
        let mut all: Vec<Dock> = baked_docks()
            .iter()
            .filter(|dock| dock.row != PORT)
            .cloned()
            .collect();
        all.extend(towers_of(rare_port(), true));
        let rows = all.len();
        all.extend(generated_docks().iter().cloned());
        (all, rows)
    }

    #[test]
    fn rare_port_is_on_the_royal_round_and_no_other() {
        let (docks, rows) = with_rare_port();
        let routes = laid_over(&docks, rows);
        let royal = &routes[0];
        assert!(royal.stops.contains(&ROYAL), "{:?}", royal.stops);
        assert!(royal.stops.contains(&PORT), "{:?}", royal.stops);
        for route in &routes[1..] {
            assert!(!route.stops.contains(&PORT), "{} calls there", route.named);
        }
        let cities = docks.iter().filter(|dock| dock.city).count();
        assert_eq!(usize::from(royal.ships), (cities / 3).max(2));
        assert!(royal.ships >= self::routes()[0].ships);
    }

    #[test]
    fn a_ship_leaving_rareford_comes_in_to_rare_ports_tower() {
        let (docks, rows) = with_rare_port();
        let royal = &laid_over(&docks, rows)[0];
        let index = |row: &str| docks.iter().position(|dock| dock.row == row).unwrap();
        let towers: Vec<Vec2> = royal
            .stops
            .iter()
            .map(|row| docks[index(row)].stands)
            .collect();
        let around: Vec<Vec2> = docks.iter().map(|dock| dock.stands).collect();
        let plan = Plan::sharing(&towers, &around, &mut Vec::new());
        let stop = |row: &str| royal.stops.iter().position(|at| *at == row).unwrap();
        let (from, to) = (stop(ROYAL), stop(PORT));
        let arrivals = plan.arrivals();
        let leaves = arrivals[from] + HOLD;
        assert_eq!(plan.at(leaves - 1.0).docked, Some(from));
        assert_eq!(plan.at(leaves + 1.0).docked, None);
        let comes_in = leaves + (arrivals[to] - leaves).rem_euclid(plan.lap);
        let there = plan.at(comes_in + 1.0);
        assert_eq!(there.docked, Some(to));
        assert_eq!(there.at, plan.berths[to].at);
        let alongside = plans()
            .iter()
            .flat_map(|plan| {
                plan.stops
                    .iter()
                    .zip(&plan.berths)
                    .map(|(&dock, berth)| berth.at.distance(self::docks()[dock].stands))
            })
            .fold(0.0, f32::max);
        let tower = docks[index(PORT)].stands;
        assert!(
            there.at.distance(tower) <= alongside,
            "tied up {} from Rare Port's tower",
            there.at.distance(tower)
        );
    }

    #[test]
    fn every_dock_stands_on_open_level_ground() {
        for (dock, tower) in docks().iter().zip(crate::structures::all()) {
            let level = crate::height::height(crate::world_to_tile(dock.stands));
            assert!(crate::structures::SHAPES.contains(&tower.half));
            // The tower's footprint: its core, and its lift's shaft east of it.
            let (low, high) = tower.bounds();
            let (low, high) = (
                crate::world_to_tile(low),
                crate::world_to_tile(high - Vec2::splat(0.01)),
            );
            for y in low.y..=high.y {
                for x in low.x..=high.x {
                    let tile = bevy_math::IVec2::new(x, y);
                    assert!(crate::height::walkable(tile), "{} at {tile}", dock.named);
                    assert!(!crate::is_water(tile), "{} at {tile}", dock.named);
                    assert_eq!(
                        crate::height::height(tile),
                        level,
                        "{} at {tile}",
                        dock.named
                    );
                }
            }
        }
    }

    #[test]
    fn it_is_tied_up_low_for_the_hold() {
        for seconds in [0.0, HOLD / 2.0, HOLD - 0.01] {
            let ship = at(seconds);
            assert_eq!(ship.docked, Some(stop(0)));
            assert_eq!(ship.at, berth(0, stop(0)).at);
            assert_eq!(ship.up, 0.0);
        }
        let ship = at(leg() + 1.0);
        assert_eq!(ship.docked, Some(stop(1)));
        assert_eq!(ship.at, berth(0, stop(1)).at);
    }

    /// A step past the bow is still on this ship's height, not the first
    /// ship's.
    #[test]
    fn a_step_off_the_deck_is_still_its_own_ship() {
        let time = WorldTime {
            elapsed: HOLD + flight() / 2.0,
        };
        let mut asked = 0;
        for ship in ships() {
            let deck = deck(ship, time);
            let past = deck.middle
                + deck.along * (DECK_SHAPE.outline.iter().map(|p| p.x).fold(0.0, f32::max) + 4.0);
            // Off the bow of one ship tied up beside another, it is on that one.
            if aboard(past, time).is_some() {
                continue;
            }
            assert_eq!(nearest(past, time), Some(ship));
            asked += 1;
        }
        assert!(asked > 0, "every bow was over another deck");
    }

    /// At full height every ship is over the ground under it, a roof's
    /// height to spare, wherever its leg crosses something higher than the
    /// towers at either end.
    #[test]
    fn at_full_height_it_clears_the_ground_it_crosses() {
        for ship in ships() {
            let mut seconds = 0.0;
            while seconds < 2.0 * leg() {
                let time = WorldTime { elapsed: seconds };
                let course = course(ship, time);
                if course.docked.is_none() && course.up >= CRUISE - 1e-3 {
                    let tile = crate::world_to_tile(course.at);
                    let ground = (crate::height::height(tile) * crate::height::LEVEL_RISE) as f32;
                    assert!(
                        course.floor + ROOFS >= ground,
                        "{ship:?} at {seconds}s: floor {} over ground {ground}",
                        course.floor
                    );
                }
                seconds += 0.5;
            }
        }
    }

    #[test]
    fn it_flies_high_between() {
        let ship = at(HOLD + flight() / 2.0);
        assert_eq!(ship.docked, None);
        assert_eq!(ship.up, plans()[0].cruise);
        let middle = &plans()[0].legs[0];
        let middle = middle.at(middle.by_distance(0.5));
        assert!(ship.at.distance(middle) < 1.0, "{:?}", ship.at);
    }

    /// No leg crosses a tower it does not call at.
    #[test]
    fn every_leg_bends_wide_of_the_towers_it_passes() {
        for (r, plan) in plans().iter().enumerate() {
            let n = plan.stops.len();
            for (i, leg) in plan.legs.iter().enumerate() {
                let ends = [plan.stops[i], plan.stops[(i + 1) % n]];
                for (dock, tower) in docks().iter().enumerate() {
                    if ends.contains(&dock) {
                        continue;
                    }
                    let (_, away) = leg.nearest(tower.stands);
                    assert!(
                        away >= CLEAR,
                        "route {r} leg {i} passes {} at {away}",
                        tower.row
                    );
                }
            }
        }
    }

    /// A bent leg still casts off and comes in bow first along its berths.
    #[test]
    fn a_leg_leaves_and_arrives_along_its_berths() {
        for plan in plans() {
            let n = plan.stops.len();
            for (i, leg) in plan.legs.iter().enumerate() {
                let (from, to) = (plan.berths[i], plan.berths[(i + 1) % n]);
                let out = leg.toward(0.0).normalize();
                let into = leg.toward(1.0).normalize();
                assert!(out.dot(Vec2::from_angle(from.heading)) > 0.999);
                assert!(into.dot(Vec2::from_angle(to.heading)) > 0.999);
            }
        }
    }

    /// Two routes calling at one tower come and go half a beat apart.
    #[test]
    fn routes_sharing_a_tower_call_at_it_apart() {
        let plans = plans();
        for plan in plans {
            assert!((plan.lap / BEAT - (plan.lap / BEAT).round()).abs() < 1e-9);
        }
        for (r, one) in plans.iter().enumerate() {
            for other in &plans[r + 1..] {
                for (k, stop) in one.stops.iter().enumerate() {
                    let Some(j) = other.stops.iter().position(|at| at == stop) else {
                        continue;
                    };
                    let gap = (one.beat_at(k) - other.beat_at(j)).rem_euclid(BEAT);
                    assert!(
                        gap.min(BEAT - gap) >= BEAT / 3.0,
                        "{} called at {gap}s apart",
                        docks()[*stop].row
                    );
                }
            }
        }
    }

    /// Over two hours of the world, no two ships flying are ever where the
    /// other is: crossing routes pass a lane apart, and routes sharing a
    /// tower come and go at it at different seconds.
    #[test]
    fn no_two_ships_meet_in_the_air() {
        const APART: f32 = 260.0;
        let ships: Vec<Ship> = ships().collect();
        let mut seconds = 0.0;
        while seconds < 2.0 * 3600.0 {
            let now = WorldTime { elapsed: seconds };
            let flying: Vec<(Ship, Course)> = ships
                .iter()
                .map(|ship| (*ship, course(*ship, now)))
                .filter(|(_, course)| course.docked.is_none())
                .collect();
            for (k, (one, a)) in flying.iter().enumerate() {
                for (other, b) in &flying[k + 1..] {
                    let level = ((a.floor + a.up) - (b.floor + b.up)).abs();
                    assert!(
                        a.at.distance(b.at) >= APART || level >= LANE * 0.75,
                        "{one:?} and {other:?} meet at {seconds}s by {:?}",
                        a.at
                    );
                }
            }
            seconds += 1.0;
        }
    }

    /// However the routes come round, two ships never lie at one berth of
    /// one tower together: a tower two routes call at is come in to from
    /// two ways, and so at its two berths.
    #[test]
    fn no_two_ships_lie_at_one_berth_together() {
        let longest = plans().iter().map(|plan| plan.lap).fold(0.0, f64::max);
        let mut seconds = 0.0;
        while seconds < longest * 3.0 {
            let now = WorldTime { elapsed: seconds };
            for dock in 0..docks().len() {
                let faces: Vec<Vec2> = tied(dock, now).map(|(_, at)| at.face).collect();
                for (k, face) in faces.iter().enumerate() {
                    assert!(
                        !faces[k + 1..].contains(face),
                        "two ships at one berth of {} at {seconds}",
                        docks()[dock].row
                    );
                }
            }
            seconds += 5.0;
        }
    }

    /// How near two decks' edges come, in world units: below nought where
    /// they overlap.
    fn decks_apart(a: Deck, b: Deck) -> f32 {
        let outline = |d: Deck| -> Vec<Vec2> { DECK.iter().map(|p| d.world(*p)).collect() };
        let (one, other) = (outline(a), outline(b));
        let edges = |poly: &[Vec2]| -> Vec<(Vec2, Vec2)> {
            (0..poly.len())
                .map(|k| (poly[k], poly[(k + 1) % poly.len()]))
                .collect()
        };
        let inside = |p: Vec2, poly: &[Vec2]| {
            edges(poly)
                .iter()
                .filter(|(s, e)| {
                    (s.y > p.y) != (e.y > p.y)
                        && p.x < s.x + (p.y - s.y) / (e.y - s.y) * (e.x - s.x)
                })
                .count()
                % 2
                == 1
        };
        let side = |a: Vec2, b: Vec2, p: Vec2| (b - a).perp_dot(p - a);
        let cross = |(a, b): (Vec2, Vec2), (c, d): (Vec2, Vec2)| {
            side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
        };
        let overlap = one.iter().any(|p| inside(*p, &other))
            || other.iter().any(|p| inside(*p, &one))
            || edges(&one)
                .iter()
                .any(|e| edges(&other).iter().any(|f| cross(*e, *f)));
        let to_edge = |p: Vec2, (s, e): (Vec2, Vec2)| {
            let t = ((p - s).dot(e - s) / (e - s).length_squared()).clamp(0.0, 1.0);
            p.distance(s + (e - s) * t)
        };
        let near = |points: &[Vec2], poly: &[Vec2]| {
            points
                .iter()
                .flat_map(|p| edges(poly).into_iter().map(move |e| to_edge(*p, e)))
                .fold(f32::MAX, f32::min)
        };
        let apart = near(&one, &other).min(near(&other, &one));
        if overlap { -apart } else { apart }
    }

    /// Over two laps of the longest route, a quarter second at a time, no two
    /// hulls ever touch, tied up or flying: not at a tower's two berths, not
    /// coming in or going out past a ship tied up at the other, and not in
    /// the air unless a lane apart. A hull stands a little past its deck all
    /// round, and [`crate::structures::BERTH_CLEARANCE`] is kept clear between
    /// two.
    #[test]
    fn no_two_hulls_ever_touch() {
        const HULL: f32 = 10.0 * SCALE;
        const CLEARANCE: f32 = crate::structures::BERTH_CLEARANCE * crate::chunk::TILE_SIZE as f32;
        let reach = DECK.iter().map(|p| p.length()).fold(0.0, f32::max) + HULL;
        let ships: Vec<Ship> = ships().collect();
        let longest = plans().iter().map(|plan| plan.lap).fold(0.0, f64::max);
        let mut seconds = 0.0;
        while seconds < 2.0 * longest {
            let now = WorldTime { elapsed: seconds };
            let all: Vec<(Ship, Course, Deck)> = ships
                .iter()
                .map(|ship| (*ship, course(*ship, now), deck(*ship, now)))
                .collect();
            for (k, (one, a, deck_a)) in all.iter().enumerate() {
                for (other, b, deck_b) in &all[k + 1..] {
                    if a.at.distance(b.at) > 2.0 * reach + CLEARANCE {
                        continue;
                    }
                    if ((a.floor + a.up) - (b.floor + b.up)).abs() >= LANE * 0.75 {
                        continue;
                    }
                    let apart = decks_apart(*deck_a, *deck_b) - 2.0 * HULL;
                    assert!(
                        apart >= CLEARANCE,
                        "{one:?} ({:?}) and {other:?} ({:?}) hulls {apart:.1} apart at {seconds}s by {:?}",
                        a.docked.map(|d| docks()[d].row),
                        b.docked.map(|d| docks()[d].row),
                        a.at
                    );
                }
            }
            seconds += 0.25;
        }
    }

    /// At every tower, whichever way each ship lies: the two tied up clear
    /// each other, and either one slid bow or stern along its keel -- the way
    /// it comes in and goes out -- clears the other tied up. Asked of the
    /// towers rather than the timetable, so a route added later cannot find
    /// a pair of berths that touch.
    #[test]
    fn a_towers_two_berths_and_their_ways_in_stay_clear() {
        const HULL: f32 = 10.0 * SCALE;
        const CLEARANCE: f32 = crate::structures::BERTH_CLEARANCE * crate::chunk::TILE_SIZE as f32;
        let lay = |berth: Berth| Deck {
            middle: berth.at,
            along: Vec2::from_angle(drawn(berth.heading)),
        };
        let slid = |deck: Deck, by: f32| Deck {
            middle: deck.middle + deck.along * by,
            ..deck
        };
        for dock in docks() {
            for north in [Vec2::X, Vec2::NEG_X] {
                for west in [Vec2::Y, Vec2::NEG_Y] {
                    let (n, w) = (
                        lay(berth_along(dock.stands, north)),
                        lay(berth_along(dock.stands, west)),
                    );
                    for (moving, still) in [(n, w), (w, n)] {
                        for step in -100..=100 {
                            let by = step as f32 * 16.0;
                            let apart = decks_apart(slid(moving, by), still) - 2.0 * HULL;
                            assert!(
                                apart >= CLEARANCE,
                                "{}: lying {north} and {west}, slid {by}, hulls {apart:.1} apart",
                                dock.row
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn nothing_jumps_from_one_moment_to_the_next() {
        let step = 0.05;
        let mut was = at(0.0);
        let mut seconds = step;
        while seconds < 2.0 * leg() + 1.0 {
            let now = at(seconds);
            assert!(
                now.at.distance(was.at) < (SPEED * step * 2.0) as f32,
                "jumped at {seconds}: {:?} -> {:?}",
                was.at,
                now.at
            );
            assert!(
                (now.up - was.up).abs() < 0.05 * CRUISE,
                "lift jumped at {seconds}"
            );
            assert!(
                (now.floor - was.floor).abs() < 0.05 * CRUISE,
                "floor jumped at {seconds}"
            );
            let turn = (now.heading - was.heading).rem_euclid(std::f32::consts::TAU);
            assert!(
                turn < 0.05 || turn > std::f32::consts::TAU - 0.05,
                "turned at once at {seconds}"
            );
            was = now;
            seconds += step;
        }
    }

    /// From the tower's deck, out along the gangway, square to the run.
    fn walk_out(from: Vec2, toward: Vec2, now: WorldTime) -> (Vec2, Storey) {
        let mut on = (from, Storey::DECK);
        for _ in 0..120 {
            on = crate::structures::step_on(on.0, on.0 + toward, on.1, 3.5, now);
        }
        on
    }

    /// Out of dock `dock`'s tower toward where the ship ties up there.
    fn square_to_the_run(dock: usize) -> Vec2 {
        berth(0, dock).face
    }

    /// On the tower's deck, a little in from where the gangway the ship ties
    /// up at leaves it.
    fn on_the_deck(dock: usize) -> Vec2 {
        let face = square_to_the_run(dock);
        crate::structures::tower_standing_at(docks()[dock].stands).gangway_foot(face) - face * 10.0
    }

    #[test]
    fn a_body_walks_off_the_deck_onto_a_ship_tied_up() {
        for (i, seconds) in [(0, 5.0), (0, HOLD / 2.0), (1, leg() + 5.0)] {
            let now = WorldTime { elapsed: seconds };
            let (at, storey) = walk_out(on_the_deck(stop(i)), square_to_the_run(stop(i)), now);
            assert_eq!(storey, Storey::ABOARD, "at {seconds}");
            assert!(
                deck(FIRST, now).holds(at),
                "{at} is off the ship at {seconds}"
            );
            assert_eq!(
                crate::structures::elevation(at, storey, now),
                deck_up(FIRST, now)
            );
        }
    }

    #[test]
    fn with_no_ship_the_gangway_ends_in_the_air() {
        // A moment no ship of any route lies at the tower.
        let now = (0..10_000)
            .map(|step| WorldTime {
                elapsed: HOLD + f64::from(step) * 5.0,
            })
            .find(|now| tied(stop(0), *now).next().is_none())
            .expect("the tower is never empty");
        let from = on_the_deck(stop(0));
        let (at, storey) = walk_out(from, square_to_the_run(stop(0)), now);
        assert_eq!(storey, Storey::ABOARD);
        assert!(at.distance(from) < 60.0 * SCALE, "walked on to {at}");
        assert_eq!(
            crate::structures::elevation(at, storey, now),
            crate::structures::deck_height()
        );
        let mut on = (at, storey);
        for _ in 0..80 {
            on =
                crate::structures::step_on(on.0, on.0 - square_to_the_run(stop(0)), on.1, 3.5, now);
        }
        assert_eq!(on.1, Storey::DECK, "never got back onto the deck: {}", on.0);
    }

    /// Aboard at one mast, carried standing still the whole flight, and off
    /// onto the other tower's deck.
    #[test]
    fn a_body_aboard_is_carried_to_the_other_dock() {
        let boarded = WorldTime { elapsed: 5.0 };
        let (mut at, storey) = walk_out(on_the_deck(stop(0)), square_to_the_run(stop(0)), boarded);
        assert_eq!(storey, Storey::ABOARD);
        let step = 1.0 / 64.0;
        let mut then = boarded;
        while then.elapsed < leg() + 5.0 {
            let now = WorldTime {
                elapsed: then.elapsed + step,
            };
            at = crate::structures::ride(at, storey, then, now);
            at = crate::structures::step_on(at, at, storey, 3.5, now).0;
            assert!(
                deck(FIRST, now).holds(at),
                "fell off the ship at {}",
                now.elapsed
            );
            then = now;
        }
        assert!(deck(FIRST, then).holds(at), "{at}");
        let on = follow((at, storey), (docks()[stop(1)].stands, Storey::DECK), then);
        assert_eq!(
            on.1,
            Storey::DECK,
            "never got onto the Meadow's deck: {}",
            on.0
        );
    }

    /// A follower walked as both ends walk one: toward where `way_to_on` says,
    /// a step at a time, standing once within a step of it.
    fn follow(mut at: (Vec2, Storey), leader: (Vec2, Storey), now: WorldTime) -> (Vec2, Storey) {
        let place = leader.0 + Vec2::new(-22.0, -14.0);
        for _ in 0..600 {
            let goal = crate::structures::way_to_on(at.0, at.1, place, leader.0, leader.1, now);
            if at.0.distance(goal) <= 4.0 {
                continue;
            }
            let to = at.0 + (goal - at.0).normalize();
            at = crate::structures::step_on(at.0, to, at.1, 3.5, now);
        }
        at
    }

    #[test]
    fn a_follower_goes_aboard_after_its_leader_and_off_again() {
        let now = WorldTime { elapsed: 5.0 };
        let dock = &docks()[stop(0)];
        let aboard = (berth(0, stop(0)).at, Storey::ABOARD);
        let (at, storey) = follow((dock.stands, Storey::DECK), aboard, now);
        assert_eq!(storey, Storey::ABOARD, "left on the deck at {at}");
        assert!(deck(FIRST, now).holds(at), "{at} is not on the ship");

        let (at, storey) = follow((at, storey), (dock.stands, Storey::DECK), now);
        assert_eq!(storey, Storey::DECK, "left aboard at {at}");
    }

    /// The gangway's end at each dock is through the gate on the ship's side
    /// toward the tower, and the hull clears the tower there.
    #[test]
    fn the_gangway_lands_in_the_gate_and_the_hull_clears_the_tower() {
        for (k, elapsed) in [(0, 5.0), (1, leg() + 5.0)] {
            let dock = stop(k);
            let at = &docks()[dock];
            let tied = WorldTime { elapsed };
            assert_eq!(course(FIRST, tied).docked, Some(dock));
            let ship = deck(FIRST, tied);
            let tower = crate::structures::tower_standing_at(at.stands);
            let face = berth(0, dock).face;
            let end = tower.gangway_foot(face) + face * tower.gangway_gap(face);
            let local = ship.local(end);
            assert!(
                (local.x - GATE_ALONG).abs() < 1.0,
                "dock {dock}: the gangway meets the rail {:.1} along, not at the gate",
                local.x
            );
            assert!(
                (local.y - GATE_PORT).abs() < 1.0 || (local.y - GATE_STARBOARD).abs() < 1.0,
                "dock {dock}: the gangway ends {:.1} across, not at a rail",
                local.y
            );
            let (low, high) = tower.core_rect();
            let hull_side = [
                low,
                high,
                Vec2::new(low.x, high.y),
                Vec2::new(high.x, low.y),
            ]
            .into_iter()
            .map(|corner| (end - corner).dot(face))
            .fold(f32::INFINITY, f32::min)
                - 2.0;
            assert!(
                hull_side > 4.0,
                "dock {dock}: the hull is {hull_side:.1} off the tower"
            );
        }
    }

    /// Round four towers at the corners of a square: every one called at in
    /// turn, tied up still, and nothing jumps from one moment to the next.
    #[test]
    fn a_loop_of_four_flies_round_without_a_jump() {
        let towers = [
            Vec2::new(0.0, 0.0),
            Vec2::new(900.0, 0.0),
            Vec2::new(900.0, 900.0),
            Vec2::new(0.0, 900.0),
        ];
        let step = 0.05;
        let mut was = course_through(&towers, 0.0);
        let mut called = vec![0];
        let mut seconds = step;
        while seconds < 1200.0 {
            let now = course_through(&towers, seconds);
            assert!(
                now.at.distance(was.at) < (SPEED * step * 2.0) as f32,
                "jumped at {seconds}"
            );
            let turn = (now.heading - was.heading).rem_euclid(std::f32::consts::TAU);
            assert!(
                turn < 0.05 || turn > std::f32::consts::TAU - 0.05,
                "turned at once at {seconds}"
            );
            if let Some(stop) = now.docked {
                assert_eq!(now.up, 0.0);
                if called.last() != Some(&stop) {
                    called.push(stop);
                }
            }
            was = now;
            seconds += step;
        }
        assert!(called.len() > 4, "{called:?}");
        for pair in called.windows(2) {
            assert_eq!(pair[1], (pair[0] + 1) % towers.len(), "{called:?}");
        }
    }

    /// Nowhere a body can stand aboard is out at the rail: the rail stands at
    /// the gates' line either side, and a body is kept its feet inside the deck.
    #[test]
    fn the_deck_ends_inside_the_rail() {
        for corner in DECK {
            assert!(
                corner.y > GATE_STARBOARD && corner.y < GATE_PORT,
                "{corner} is out past the rail"
            );
        }
        let ship = DECK_SHAPE;
        for x in (-80..150).step_by(5) {
            for wanted in [GATE_PORT + 20.0, GATE_STARBOARD - 20.0] {
                let kept = ship.keep(Vec2::new(x as f32, wanted), 3.5);
                assert!(
                    kept.y < GATE_PORT - 1.0 && kept.y > GATE_STARBOARD + 1.0,
                    "walking at the rail at {x} ends at {kept}"
                );
            }
        }
    }

    /// The hatch is not walked over: a body walking across it is kept out.
    #[test]
    fn nobody_walks_over_the_hatch() {
        let middle = (HATCH.0 + HATCH.1) / 2.0;
        assert!(!DECK_SHAPE.holds(middle));
        let mut at = Vec2::new(HATCH.0.x - 20.0, middle.y);
        for _ in 0..120 {
            at = DECK_SHAPE.keep(at + Vec2::X, 3.5);
            assert!(
                !(at.cmpgt(HATCH.0).all() && at.cmplt(HATCH.1).all()),
                "walked into the hatch at {at}"
            );
        }
    }

    /// From every side of the hatch to the far side of it, a step at a time
    /// as a follower takes them, and there: by the one corner nearest the
    /// line it went to that corner, was sent back to the other, and stood
    /// between the two until it gave up and the ship left with it.
    #[test]
    fn a_body_walks_round_the_hatch_to_the_far_side() {
        let (low, high) = HATCH;
        let middle = (low + high) / 2.0;
        let span = high - low;
        for (from, to) in [
            (
                Vec2::new(middle.x, high.y + 10.0),
                Vec2::new(middle.x, low.y - 10.0),
            ),
            (
                Vec2::new(middle.x, low.y - 10.0),
                Vec2::new(middle.x, high.y + 10.0),
            ),
            (
                Vec2::new(low.x - 10.0, middle.y),
                Vec2::new(high.x + 10.0, middle.y),
            ),
            (
                Vec2::new(low.x + span.x * 0.2, high.y + 10.0),
                Vec2::new(high.x - span.x * 0.2, low.y - 30.0),
            ),
        ] {
            let mut at = from;
            for _ in 0..400 {
                let toward = DECK_SHAPE.way(at, to, 8.0) - at;
                at = DECK_SHAPE.keep(at + toward.clamp_length_max(1.4), 3.5);
            }
            assert!(at.distance(to) < 1.0, "from {from} for {to}, stood at {at}");
        }
    }

    /// Round every ship's lap, nothing on the ground or a house's floor under
    /// its deck is ever level with a body aboard, tied up or in the air.
    #[test]
    fn nothing_below_reaches_anyone_aboard() {
        use crate::structures::Level;
        for ship in ships() {
            let lap = plans()[usize::from(ship.route)].lap;
            let mut seconds = 0.0;
            while seconds < lap {
                let now = WorldTime { elapsed: seconds };
                seconds += 2.0;
                let under = deck(ship, now).middle;
                let aboard = Level::of(under, Some(Storey::ABOARD), now);
                for below in [Storey::GROUND, Storey(1)] {
                    let below = Level::of(under, Some(below), now);
                    assert!(!below.fights(&aboard), "{below:?} and {aboard:?}");
                    assert!(!aboard.fights(&below), "{aboard:?} and {below:?}");
                }
            }
        }
    }

    /// A ship tied up level with the gangway is one level with the tower's
    /// deck: a body on each fights the other, as two on a stair do.
    #[test]
    fn the_tower_deck_and_a_ship_tied_up_fight_across_the_gangway() {
        use crate::structures::Level;
        for (i, seconds) in [(0, 5.0), (0, HOLD / 2.0), (1, leg() + 5.0)] {
            let now = WorldTime { elapsed: seconds };
            let from = on_the_deck(stop(i));
            let (at, storey) = walk_out(from, square_to_the_run(stop(i)), now);
            assert_eq!(storey, Storey::ABOARD, "at {seconds}");
            let tower = Level::of(from, Some(Storey::DECK), now);
            let ship = Level::of(at, Some(Storey::ABOARD), now);
            assert!(tower.fights(&ship), "{tower:?} and {ship:?} at {seconds}");
            assert!(ship.fights(&tower), "{ship:?} and {tower:?} at {seconds}");
        }
    }

    #[test]
    fn it_lies_square_to_the_tower_and_flies_bow_first() {
        // Come in from the last dock of its round, it lies the way it came.
        let stops = stops(&routes()[0]);
        let before = docks()[stops[stops.len() - 1]].stands;
        let came = square(keel(before, docks()[stops[0]].stands));
        assert!(same_way(at(1.0).heading, came.to_angle()));
        // Under way, its bow is the way it moves, all the way to the next.
        let mut seconds = HOLD + 0.5;
        while seconds < leg() - 0.5 {
            let (now, then) = (at(seconds), at(seconds + 0.25));
            let moving = then.at - now.at;
            if moving.length() > 0.5 {
                let gap = (now.heading - moving.to_angle()).rem_euclid(std::f32::consts::TAU);
                assert!(
                    gap.min(std::f32::consts::TAU - gap) < 0.05,
                    "bow askew at {seconds}"
                );
            }
            seconds += 3.0;
        }
    }

    /// Round every ship's whole lap, past each tower with a gangway out under
    /// its course: a body standing along its rail, once the ship is off the
    /// gangway's level, is at the deck's height over the ship's ground, and a
    /// step toward the tower keeps it aboard. The planks were answered first,
    /// and a body on a ship climbing away from a tower dropped to the tower's
    /// deck, as much as the whole cruise below the hull, until the gangway was
    /// behind it.
    #[test]
    fn a_gangway_flown_over_is_not_underfoot() {
        let rail: Vec<Vec2> = (0..DECK.len())
            .flat_map(|i| {
                let (a, b) = (DECK[i], DECK[(i + 1) % DECK.len()]);
                (0..4).map(move |k| DECK_SHAPE.keep(a + (b - a) * (k as f32 / 4.0), 4.0))
            })
            .collect();
        let mut passed = 0;
        for ship in ships() {
            let plan = &plans()[usize::from(ship.route)];
            let towers: Vec<Vec2> = plan.stops.iter().map(|&k| docks()[k].stands).collect();
            let mut seconds = 0.0;
            while seconds < plan.lap {
                let now = WorldTime { elapsed: seconds };
                seconds += 0.25;
                let flying = course(ship, now);
                let Some(tower) = towers
                    .iter()
                    .copied()
                    .find(|tower| tower.distance(flying.at) < 260.0)
                else {
                    continue;
                };
                if flying.up <= LEVEL_WITH_A_GANGWAY {
                    continue;
                }
                let deck = deck(ship, now);
                let up = deck_up(ship, now);
                // Where another ship's hull lies across this one, as one
                // casting off past a ship tied at the tower's other berth,
                // the deck is whichever `aboard` answers: not this question.
                for at in rail
                    .iter()
                    .map(|local| deck.world(*local))
                    .filter(|at| aboard(*at, now) == Some(ship))
                {
                    passed += 1;
                    assert_eq!(
                        crate::structures::elevation(at, Storey::ABOARD, now),
                        up,
                        "{ship:?} at {now:?}: {at} drawn off its deck"
                    );
                    assert_eq!(
                        crate::structures::floor(at, now),
                        Some(flying.floor),
                        "{ship:?} at {now:?}: {at} stood on the tower's ground"
                    );
                    let toward = (tower - at).normalize_or_zero() * 3.0;
                    let (to, on) =
                        crate::structures::step_on(at, at + toward, Storey::ABOARD, 3.5, now);
                    assert_eq!(on, Storey::ABOARD);
                    assert!(
                        deck.holds(to),
                        "{ship:?} at {now:?}: stepped off its deck from {at} to {to}"
                    );
                }
            }
        }
        assert!(passed > 0, "no ship was ever aloft beside a tower");
    }
}
