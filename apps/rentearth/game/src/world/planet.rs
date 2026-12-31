//! The planet the game opens on, and where on it the ground underfoot lies.
//! The ground stays flat: it is one cell's tangent plane, and at this size the
//! planet falls away under a kilometre of it by less than a tenth of a metre.
//! The world's origin is kept near the eye (`anchor`): it lies `offset` from
//! the plane's middle, and the plane is laid again under a far-off eye.

use std::collections::HashSet;
#[cfg(not(test))]
use std::sync::RwLock;

use bevy::math::{DQuat, DVec2, DVec3};
use bevy::prelude::*;
use hexglobe::{Cell, Frame, Planet, Way};

use crate::actors::camera::Eye;
use crate::world::terrain::SEA;
use crate::world::terrain::land::{Land, STARTER};

/// Metres. Earth's own.
pub const RADIUS: f64 = 6_371_000.0;
/// Metres after which every pattern drawn on the world repeats: noise,
/// textures and foam are made to fit it exactly (`terrain.wesl`,
/// `ocean.wesl`, `surface.wesl`), so the world's origin is told to them
/// within it.
pub const TILE: f64 = 4_096.0;
/// Metres across a cell, on average.
const CELL: f64 = 1_000.0;
/// Degrees north and east. Well inside a face of the grid, where a cell is
/// closest to a true hexagon and the meadow's 512 m square fits clear of its
/// sides.
const HOME: (f64, f64) = (35.0, 36.0);

#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Globe {
    pub planet: Planet,
    pub home: Cell,
    home_frame: Frame,
    frame: Frame,
    /// Metres east and south of the plane's middle at which the world's
    /// origin lies.
    offset: DVec2,
    /// The world's origin on the patterns drawn over it (waves, noise,
    /// textures): moved as the world moves and never reset, so a pattern
    /// stays in its place however the plane is laid.
    pattern: DVec2,
    /// How many times the plane has been laid again; a place on it is
    /// another place after.
    pub lays: u32,
    /// The planet's land, its middle from home's in home's axes, and which
    /// of the bodies it is (`space::Bodies`): home's is the first.
    pub land: Land,
    pub centre: DVec3,
    pub body: usize,
}

/// The globe as it is now, for what cannot ask the world for it: the ground's
/// height read deep in a figure's step. Set only with the resource.
#[cfg(not(test))]
static NOW: RwLock<Option<Globe>> = RwLock::new(None);

/// The globe as it is now.
#[cfg(not(test))]
pub fn now() -> Globe {
    let held = *NOW.read().unwrap_or_else(|e| e.into_inner());
    held.unwrap_or_else(Globe::starter)
}

/// Made the globe as it is now, with the resource.
#[cfg(not(test))]
pub fn publish(globe: Globe) {
    *NOW.write().unwrap_or_else(|e| e.into_inner()) = Some(globe);
}

// Tests run side by side: each thread keeps its own, so one moving its world
// does not move another's ground. A test that moves the world runs its
// schedules on its own thread (`anchor::test_app`).
#[cfg(test)]
thread_local! {
    static NOW: std::cell::Cell<Option<Globe>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub fn now() -> Globe {
    NOW.with(|now| now.get()).unwrap_or_else(Globe::starter)
}

#[cfg(test)]
pub fn publish(globe: Globe) {
    NOW.with(|now| now.set(Some(globe)));
}

impl Globe {
    pub fn starter() -> Self {
        let planet = Planet::sized(RADIUS, CELL);
        let home = planet.cell_at(hexglobe::towards(HOME.0.to_radians(), HOME.1.to_radians()));
        let frame = planet.frame(home);
        Self {
            planet,
            home,
            home_frame: frame,
            frame,
            offset: DVec2::ZERO,
            pattern: DVec2::ZERO,
            lays: 0,
            land: STARTER,
            centre: DVec3::ZERO,
            body: 0,
        }
    }

    /// The world laid on another planet, `body` of the bodies, about where
    /// `at` (from home's middle) comes down to it: its plane carried over
    /// from this one's, so the world does not turn under the eye.
    pub fn landing(&self, body: usize, centre: DVec3, radius: f64, land: Land, at: DVec3) -> Self {
        let planet = Planet::sized(radius, CELL);
        let way = (at - centre).normalize().to_array();
        let home = planet.cell_at(way);
        let to = Self {
            planet,
            home,
            home_frame: planet.frame(home),
            land,
            centre,
            body,
            ..*self
        }
        .laid_over(at - centre);
        Self {
            home_frame: to.frame,
            ..to
        }
    }

    /// The home globe as the world first lays it, wherever the world is.
    pub fn home() -> &'static Globe {
        static HOME: std::sync::OnceLock<Globe> = std::sync::OnceLock::new();
        HOME.get_or_init(Globe::starter)
    }

    /// A place in the world on the plane, in metres east and south of its
    /// middle.
    pub fn plane(&self, at: Vec3) -> DVec2 {
        DVec2::new(at.x as f64, at.z as f64) + self.offset
    }

    /// The world's x and z of a place on the plane.
    pub fn from_plane(&self, on: DVec2) -> Vec2 {
        (on - self.offset).as_vec2()
    }

    /// The way out from the planet's middle through a place on the plane.
    pub fn way_at(&self, on: DVec2) -> Way {
        self.frame.lift([on.x, -on.y], self.planet.radius)
    }

    /// The way out from the planet's middle through a place in the world,
    /// whose +X is east and -Z north.
    pub fn way(&self, at: Vec3) -> Way {
        self.way_at(self.plane(at))
    }

    /// Where a way out lies on home's own plane, in metres east and south of
    /// home: what the island and anything else made by hand are measured on.
    pub fn from_home(&self, way: Way) -> Option<DVec2> {
        self.home_frame
            .flat(way, self.planet.radius)
            .map(|[east, north]| DVec2::new(east, -north))
    }

    /// A place in the world as it lies on home's plane, in f64: what is kept
    /// of a place to find it again however the world is laid then.
    pub fn to_home(&self, at: Vec3) -> DVec3 {
        if self.homely() {
            return at.as_dvec3() + DVec3::new(self.offset.x, 0.0, self.offset.y);
        }
        let home = self.from_home(self.way(at)).unwrap_or(DVec2::ZERO);
        DVec3::new(home.x, at.y as f64, home.y)
    }

    /// And back: a place on home's plane in the world as it is laid now.
    pub fn from_home_place(&self, home: DVec3) -> Vec3 {
        if self.homely() {
            return (home - DVec3::new(self.offset.x, 0.0, self.offset.y)).as_vec3();
        }
        let way = self.home_frame.lift([home.x, -home.z], self.planet.radius);
        let at = self.laid(way).unwrap_or(Vec2::ZERO);
        Vec3::new(at.x, home.y as f32, at.y)
    }

    /// A place on home's plane, on this plane: none past this plane's side of
    /// the planet.
    pub fn home_to_plane(&self, home: DVec2) -> Option<DVec2> {
        let way = self.home_frame.lift([home.x, -home.y], self.planet.radius);
        self.frame
            .flat(way, self.planet.radius)
            .map(|[east, north]| DVec2::new(east, -north))
    }

    /// The world moved `by` metres east and south, on the same plane.
    pub fn shifted(&self, by: Vec2) -> Self {
        Self {
            offset: self.offset + by.as_dvec2(),
            pattern: self.pattern + by.as_dvec2(),
            ..*self
        }
    }

    /// The plane laid again on the cell under `at`, the world's origin at it.
    pub fn laid_under(&self, at: Vec3) -> Self {
        self.laid_over(DVec3::from_array(self.way(at)))
    }

    /// The plane laid again on the cell under a place out from the planet's
    /// middle, the world's origin under it.
    /// Its axes are this plane's carried over to the new one, not the cell's
    /// own, so the world does not turn under the eye.
    pub fn laid_over(&self, place: DVec3) -> Self {
        let way = place.normalize().to_array();
        let up = DVec3::from_array(self.planet.centre(self.planet.cell_at(way)));
        let east = DVec3::from_array(self.frame.east);
        let east = (east - up * east.dot(up))
            .try_normalize()
            .unwrap_or_else(|| DVec3::from_array(self.planet.frame(self.planet.cell_at(way)).east));
        let frame = Frame {
            up: up.to_array(),
            east: east.to_array(),
            north: up.cross(east).to_array(),
        };
        let offset = frame
            .flat(way, self.planet.radius)
            .map_or(DVec2::ZERO, |[east, north]| DVec2::new(east, -north));
        Self {
            frame,
            offset,
            lays: self.lays.wrapping_add(1),
            ..*self
        }
        .patterned_after(self)
    }

    /// This globe with its patterns where `from` had them about the eye: the
    /// origin's place on the patterns carried to wherever the origin now is.
    pub fn patterned_after(self, from: &Globe) -> Self {
        let pattern = from
            .back(self.out(Vec3::ZERO))
            .map_or(from.pattern, |was| from.pattern + was.xz().as_dvec2());
        Self { pattern, ..self }
    }

    /// Whether `other` lays the world out on the same plane, if not about the
    /// same origin.
    pub fn same_plane(&self, other: &Globe) -> bool {
        self.frame == other.frame
    }

    /// The world as laid out before it ever moved: on home's plane, its
    /// origin at home. Things made by hand are placed in it.
    pub fn at_home(&self) -> Self {
        Self {
            frame: self.home_frame,
            offset: DVec2::ZERO,
            pattern: DVec2::ZERO,
            ..*self
        }
    }

    /// The world's origin on the patterns, in full.
    pub fn pattern_origin(&self) -> DVec2 {
        self.pattern
    }

    /// The world's origin on the patterns that repeat every [`TILE`] metres,
    /// as an f32 fine to a fraction of a millimetre.
    pub fn tiled_origin(&self) -> Vec2 {
        self.pattern.rem_euclid(DVec2::splat(TILE)).as_vec2()
    }

    /// A place in the world on those patterns.
    pub fn tiled(&self, at: Vec2) -> Vec2 {
        at + self.tiled_origin()
    }

    /// The world's origin on home's plane, where the island's shore is read:
    /// far off in a world not laid on home's plane, where the island is not.
    pub fn home_origin(&self) -> Vec2 {
        match self.homely() && self.land.island {
            true => self.offset.as_vec2(),
            false => Vec2::splat(1.0e7),
        }
    }

    /// Whether the world is laid on home's plane, where the island and its
    /// shore lie at their own places on the patterns.
    pub fn homely(&self) -> bool {
        self.frame == self.home_frame
    }

    /// Metres from the plane's middle to the world's origin.
    pub fn off_middle(&self) -> f64 {
        self.offset.length()
    }

    pub fn cell(&self, at: Vec3) -> Cell {
        self.planet.cell_at(self.way(at))
    }

    /// Degrees north and east.
    pub fn spot(&self, at: Vec3) -> (f64, f64) {
        let (lat, long) = hexglobe::lat_long(self.way(at));
        (lat.to_degrees(), long.to_degrees())
    }

    /// How the planet is turned in space: home by the hour, the rest not.
    fn spin(&self) -> DQuat {
        match self.body {
            0 => crate::world::spin::turn(crate::world::spin::now()),
            _ => DQuat::IDENTITY,
        }
    }

    /// A place in space, as it lies on the planet in its own axes.
    pub fn grounded(&self, at: DVec3) -> DVec3 {
        self.centre + self.spin().inverse() * (at - self.centre)
    }

    /// A place in the world as it lies in space from home's middle: where
    /// the fighter is as it leaves the air.
    pub fn out(&self, at: Vec3) -> DVec3 {
        self.centre + self.spin() * (self.out_ground(at) - self.centre)
    }

    /// A place in the world as it lies on the planet, in the planet's own axes.
    pub fn out_ground(&self, at: Vec3) -> DVec3 {
        self.centre + DVec3::from_array(self.way(at)) * (self.planet.radius + (at.y - SEA) as f64)
    }

    /// And back: a place in space as it lies in the world, if it is on the
    /// world's side of the planet at all.
    pub fn back(&self, at: DVec3) -> Option<Vec3> {
        self.back_ground(self.grounded(at))
    }

    /// A place on the planet, in its own axes, as it lies in the world.
    pub fn back_ground(&self, at: DVec3) -> Option<Vec3> {
        let at = at - self.centre;
        let flat = self.laid(at.normalize().to_array())?;
        Some(Vec3::new(
            flat.x,
            (at.length() - self.planet.radius) as f32 + SEA,
            flat.y,
        ))
    }

    /// A way along space's axes, along the world's.
    pub fn turned(&self, way: DVec3) -> Vec3 {
        self.turned_ground(self.spin().inverse() * way)
    }

    /// A way along the planet's own axes, along the world's.
    pub fn turned_ground(&self, way: DVec3) -> Vec3 {
        let [east, up, north] =
            [self.frame.east, self.frame.up, self.frame.north].map(DVec3::from_array);
        Vec3::new(
            way.dot(east) as f32,
            way.dot(up) as f32,
            -way.dot(north) as f32,
        )
    }

    /// A way along the world's axes, along space's.
    pub fn planetward(&self, way: Vec3) -> DVec3 {
        self.spin() * self.planetward_ground(way)
    }

    /// A way along the world's axes, along the planet's own.
    pub fn planetward_ground(&self, way: Vec3) -> DVec3 {
        let [east, up, north] =
            [self.frame.east, self.frame.up, self.frame.north].map(DVec3::from_array);
        east * way.x as f64 + up * way.y as f64 - north * way.z as f64
    }

    /// A place on the planet as it lies on the world's flat ground.
    fn laid(&self, way: Way) -> Option<Vec2> {
        self.frame
            .flat(way, self.planet.radius)
            .map(|[east, north]| self.from_plane(DVec2::new(east, -north)))
    }
}

/// Metres up at which the cells' borders begin to show on the ground below,
/// and at which they are plain. On foot they would be lines drawn across the
/// meadow; from the air they are the planet's own map.
const SHOWN_FROM: f32 = 150.0;
const SHOWN_BY: f32 = 500.0;
/// Metres up over which they go again: from high they are a lattice on the
/// sea, too fine for the pixels.
const HIDDEN_FROM: f32 = 1_000.0;
const HIDDEN_BY: f32 = 2_000.0;
/// Cells out from the middle that are drawn, for each metre up and at least
/// and at most: more from higher, where more ground is in view.
const RINGS_A_METRE: f32 = 1.0 / 250.0;
const RINGS: (u32, u32) = (6, 22);
/// How far along its look the eye's ground is sought, short of the horizon.
const LOOK: f32 = 30_000.0;
/// Metres the lines lie over the sea.
const OVER: f32 = 1.0;
const LINE: Color = Color::srgb(0.75, 0.9, 1.0);
const HOME_LINE: Color = Color::srgb(1.0, 0.8, 0.3);

struct Border {
    points: Vec<Vec2>,
    /// Each point's fade toward the patch's edge, which does not move with
    /// the eye: worked out once, with the patch.
    fades: Vec<f32>,
    home: bool,
}

struct Patch {
    around: Cell,
    middle: Vec2,
    rings: u32,
    borders: Vec<Border>,
}

/// The borders drawn now, and the next lot being worked out off the frame.
#[derive(Resource, Default)]
struct Borders {
    patch: Option<Patch>,
    next: crate::base::Offload<Patch>,
}

/// The lines drawn move with the world; a lot worked out before it moved is
/// worked out again.
impl crate::world::anchor::Carried for Borders {
    fn carry(&mut self, by: &crate::world::anchor::Rebased) {
        self.next.cancel();
        if let Some(patch) = &mut self.patch {
            patch.middle.carry(by);
            for border in &mut patch.borders {
                border.points.carry(by);
            }
        }
    }
}

fn patch(globe: Globe, around: Cell, rings: u32) -> Patch {
    let mut cells = HashSet::from([around]);
    let mut edge = vec![around];
    for _ in 0..rings {
        let mut further = Vec::new();
        for cell in edge {
            for &next in globe.planet.neighbours(cell).iter() {
                if cells.insert(next) {
                    further.push(next);
                }
            }
        }
        edge = further;
    }
    let middle = globe
        .laid(globe.planet.centre(around))
        .unwrap_or(Vec2::ZERO);
    let reach = rings as f32 * globe.planet.width() as f32 * 0.85;
    let fade = |point: Vec2| 1.0 - ((point.distance(middle) / reach - 0.6) / 0.4).clamp(0.0, 1.0);
    let mut borders = Vec::with_capacity(cells.len() * 3);
    for &cell in &cells {
        for (next, side) in globe.planet.sides(cell, 2) {
            // A border between two cells of the patch is drawn once.
            if cells.contains(&next) && next < cell {
                continue;
            }
            let points: Vec<Vec2> = side.into_iter().filter_map(|way| globe.laid(way)).collect();
            let fades: Vec<f32> = points.iter().map(|&point| fade(point)).collect();
            // Wholly faded out past the patch's reach: not drawn at all.
            if fades.iter().all(|&f| f <= 0.0) {
                continue;
            }
            borders.push(Border {
                points,
                fades,
                home: cell == globe.home || next == globe.home,
            });
        }
    }
    Patch {
        around,
        middle,
        rings,
        borders,
    }
}

/// The cells' borders on the ground the eye looks at, once it is high enough
/// to read them. Like the far sea they are wrapped over the planet about the
/// eye.
fn borders(
    globe: Res<Globe>,
    (space, bodies): (
        Option<Res<crate::world::space::Space>>,
        Option<Res<crate::world::space::Bodies>>,
    ),
    pilots: Query<(), With<crate::craft::ship::Aboard>>,
    eye: Query<&Transform, With<Eye>>,
    mut held: ResMut<Borders>,
    mut gizmos: Gizmos,
) {
    // Out of the air the planet is a ball with its own, coarser, lines. And
    // they are a flier's: on foot on a deck high over the sea they lay
    // across the water below. A planet with no map has none.
    let unmapped = bodies.is_some_and(|b| b.0.get(globe.body).is_some_and(|body| !body.mapped));
    if pilots.is_empty() || unmapped || space.is_some_and(|space| space.at.is_some()) {
        return;
    }
    let Ok(eye) = eye.single() else {
        return;
    };
    let up = eye.translation.y - SEA;
    let shown = ((up - SHOWN_FROM) / (SHOWN_BY - SHOWN_FROM)).clamp(0.0, 1.0)
        * (1.0 - ((up - HIDDEN_FROM) / (HIDDEN_BY - HIDDEN_FROM)).clamp(0.0, 1.0));
    if shown <= 0.0 {
        return;
    }
    if let Some(done) = held.next.done() {
        held.patch = Some(done);
    }

    let look = eye.forward();
    let along = match look.y < -0.05 {
        true => (up / -look.y).min(LOOK),
        false => 0.0,
    };
    let ground = eye.translation + look * along;
    let around = globe.cell(ground);
    let rings = ((up * RINGS_A_METRE) as u32).clamp(RINGS.0, RINGS.1);
    let stale = held
        .patch
        .as_ref()
        .is_none_or(|patch| patch.around != around || patch.rings.abs_diff(rings) > 2);
    if stale && !held.next.busy() {
        let globe = *globe;
        held.next.start(move || patch(globe, around, rings));
    }

    let Some(patch) = &held.patch else {
        return;
    };
    let radius = globe.planet.radius as f32;
    let under = eye.translation.xz();
    for border in &patch.borders {
        let colour = match border.home {
            true => HOME_LINE,
            false => LINE,
        };
        let points = border.points.iter().zip(&border.fades);
        gizmos.linestrip_gradient(points.map(|(&point, &fade)| {
            let out = point - under;
            let over = out.length().max(1.0);
            let round = over / radius;
            let half = (round * 0.5).sin();
            let wrapped = under + out * (radius * round.sin() / over);
            (
                Vec3::new(
                    wrapped.x,
                    SEA + OVER - 2.0 * radius * half * half,
                    wrapped.y,
                ),
                colour.with_alpha(shown * fade * if border.home { 1.0 } else { 0.5 }),
            )
        }));
    }
}

pub struct PlanetPlugin;

impl Plugin for PlanetPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        publish(Globe::starter());
        app.insert_resource(Globe::starter())
            .init_resource::<Borders>()
            .carry_resource::<Borders>()
            .add_systems(Update, borders);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::terrain::EDGE;

    /// A world laid on another planet puts a place over it back where it was,
    /// from home's middle, and its ground is that planet's own, with no island.
    #[test]
    fn a_world_laid_on_another_planet_keeps_its_places() {
        use crate::world::space::{ochre_at, ochre_radius};
        use crate::world::terrain::land::OCHRE;
        let home = Globe::starter();
        let over = ochre_at() - ochre_at().normalize() * (ochre_radius() + 18_000.0);
        let ochre = home.landing(1, ochre_at(), ochre_radius(), OCHRE, over);
        let at = ochre.back(over).expect("over it is on its plane");
        assert!(at.xz().length() < 1_000.0, "{at}");
        assert!((at.y - SEA - 18_000.0).abs() < 1.0, "{at}");
        assert!(ochre.out(at).distance(over) < 1.0);
        assert!(!ochre.land.island && !ochre.land.sea);
        assert_ne!(ochre.lays, home.lays);
        let ground = crate::world::terrain::height_on(&ochre, 0.0, 0.0);
        assert_eq!(
            ground,
            OCHRE.height(ochre.out(Vec3::new(0.0, SEA, 0.0)) - ochre_at())
        );
    }

    #[test]
    fn the_meadow_lies_wholly_in_its_home_cell() {
        let globe = Globe::starter();
        assert!(!globe.home.pentagon());
        assert!(globe.planet.reach(globe.home) > (EDGE as f64).hypot(EDGE as f64));
        for (x, z) in [
            (0.0, 0.0),
            (EDGE, EDGE),
            (-EDGE, EDGE),
            (EDGE, -EDGE),
            (-EDGE, -EDGE),
        ] {
            assert_eq!(globe.cell(Vec3::new(x, 0.0, z)), globe.home);
        }
    }

    #[test]
    fn a_place_goes_out_of_the_air_and_comes_back_the_same() {
        let globe = Globe::starter();
        let place = Vec3::new(3_200.0, 20_000.0, -1_750.0);
        let out = globe.out(place);
        assert!((out.length() - (RADIUS + 20_000.0)).abs() < 1e-3);
        assert!(globe.back(out).unwrap().distance(place) < 0.05);
        assert!(globe.back(-out).is_none());
        let way = Vec3::new(0.3, -2.0, 7.5);
        assert!(globe.turned(globe.planetward(way)).distance(way) < 1e-5);
    }

    #[test]
    fn a_kilometre_east_is_the_next_cell_and_further_east() {
        let globe = Globe::starter();
        let there = Vec3::new(1_000.0, 0.0, 0.0);
        let next = globe.cell(there);
        assert!(globe.planet.neighbours(globe.home).contains(&next));
        assert!(globe.spot(there).1 > globe.spot(Vec3::ZERO).1);
        assert!(globe.spot(Vec3::new(0.0, 0.0, -1_000.0)).0 > globe.spot(Vec3::ZERO).0);
    }
}
