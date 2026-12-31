//! Carts, the airship and the boat.

use bevy::prelude::*;
use rareicon_world::transport::airship::{FACINGS as SHIP_FACINGS, drawn};
use rareicon_world::transport::cart::{CartId, Kind};
use rareicon_world::transport::vehicle::Pose;

use crate::front::Way;
use crate::iso::{Floored, packed};
use crate::museum::{Exhibit, Hall, Knob, Shown, Wing, plinth};
use crate::scenery::cart::{self, Cart};
use crate::transport::airship::{self, Beating, Reflection};
use crate::transport::boat::{self, Boat, Sailcloth};
use crate::world::reflect::Reflected;
use crate::world::wade::Wading;

use super::builds::played;
use crate::museum::paced;

/// Tiles a second a rolling cart's wheels turn as if pulled: a walk.
const ROLLS: f32 = 2.5;

/// A boat's sails, as the knob names them: set, then furled.
const SAILS: &str = "sails";

/// Facings a boat's renders are made at.
const BOAT_FACINGS: u32 = 16;

pub struct CartsPlugin;

impl Plugin for CartsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Stood>()
            .add_systems(OnExit(Way::Museum), forget)
            .add_systems(
                Update,
                (stand, roll, sail, fly).chain().run_if(crate::museum::open),
            );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drawn {
    Cart(Kind),
    Boat,
    Airship,
}

/// Every kind of cart, then the boat and the airship, which are wider.
fn drawn_all() -> Vec<Drawn> {
    let kinds = [Kind::HandCart, Kind::Wagon];
    kinds
        .into_iter()
        .map(Drawn::Cart)
        .chain([Drawn::Boat, Drawn::Airship])
        .collect()
}

impl Drawn {
    fn named(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Drawn::Cart(kind) => {
                let sheet = cart::sheets(kind)[0];
                match kind {
                    Kind::HandCart => ("Hand cart", "hand-cart", sheet),
                    Kind::Wagon => ("Wagon", "wagon", sheet),
                }
            }
            Drawn::Boat => ("Boat", "boat", "boat/hull"),
            Drawn::Airship => ("Airship", "airship", "airship/hull"),
        }
    }

    fn shown(self) -> Shown {
        let none = std::iter::empty::<&str>();
        match self {
            Drawn::Cart(_) => Shown::turning(cart::FACINGS as u8, ["still", "rolling"]),
            Drawn::Boat => Shown {
                knobs: vec![Knob {
                    name: SAILS.to_string(),
                    options: vec!["set".to_string(), "furled".to_string()],
                    at: 0,
                }],
                ..Shown::turning(BOAT_FACINGS as u8, none)
            },
            Drawn::Airship => Shown::turning(SHIP_FACINGS as u8, none),
        }
    }
}

/// The heading a ship's picture shows `facing` along: one of the steps its
/// deck turns by, as `airship::sail` draws it.
fn ship_heading(facing: usize) -> f32 {
    let step = std::f32::consts::TAU / SHIP_FACINGS as f32;
    (0..SHIP_FACINGS)
        .map(|k| k as f32 * step)
        .find(|heading| packed::facing(Vec2::from_angle(drawn(*heading)), SHIP_FACINGS) == facing)
        .unwrap_or(0.0)
}

/// Whether this visit's plinths are filled.
#[derive(Resource, Default)]
struct Stood(bool);

fn forget(mut stood: ResMut<Stood>) {
    stood.0 = false;
}

/// Every exhibit put on its plinth once the hall's floor is known, so none
/// is seen standing at another height first.
#[allow(clippy::too_many_arguments)]
fn stand(
    mut stood: ResMut<Stood>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut cloth: ResMut<Sailcloth>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut reflections: ResMut<Assets<Reflection>>,
) {
    let Some(ground) = crate::museum::floor().filter(|_| !stood.0) else {
        return;
    };
    stood.0 = true;
    for (n, drawn) in drawn_all().into_iter().enumerate() {
        let at = plinth(Wing::Carts, n);
        let entity = match drawn {
            Drawn::Cart(kind) => {
                let heading = packed::heading(0, cart::FACINGS);
                let id = CartId(u16::MAX - n as u16);
                let cart = cart::spawn(&mut commands, &assets, id, kind, at, heading);
                // The hall stands over the sea, which it never draws: sounded,
                // the carts were sunk to their roofs in water nobody sees.
                commands
                    .entity(cart)
                    .remove::<(Wading, Reflected)>()
                    .insert(Floored(ground));
                cart
            }
            Drawn::Boat => {
                let heading = packed::heading(0, BOAT_FACINGS);
                let boat = boat::moored(
                    &mut commands,
                    &assets,
                    &mut images,
                    &mut cloth,
                    at,
                    heading,
                    None,
                );
                // On the hall's floor, as if it were the water.
                commands.entity(boat).insert(Floored(ground));
                boat
            }
            Drawn::Airship => {
                let ship = commands
                    .spawn((
                        Pose {
                            at,
                            heading: ship_heading(0),
                            up: 0.0,
                            floor: ground,
                            tied: None,
                        },
                        Beating::default(),
                    ))
                    .id();
                for apart in
                    airship::dress(&mut commands, &assets, &mut meshes, &mut reflections, ship)
                {
                    commands.entity(apart).insert(Hall);
                }
                ship
            }
        };
        let (name, slug, sheet) = drawn.named();
        commands.entity(entity).insert((
            Exhibit {
                wing: Wing::Carts,
                n,
                name: name.to_string(),
                slug: slug.to_string(),
                sheet: sheet.to_string(),
            },
            drawn.shown(),
            Hall,
        ));
    }
}

/// Each cart turned to its facing, and its wheels turned while it rolls.
fn roll(time: Res<Time>, mut carts: Query<(&mut Shown, &mut Cart)>) {
    for (mut shown, mut cart) in &mut carts {
        let facings = cart.facings.min(u32::from(u8::MAX)) as u8;
        if shown.facings != facings {
            shown.facings = facings;
            shown.facing %= facings.max(1);
        }
        let facing = usize::from(shown.facing);
        if packed::facing(cart.heading, cart.facings) != facing {
            cart.heading = packed::heading(facing, cart.facings);
        }
        let played = played(&mut shown, time.delta_secs());
        if shown.clip_name() == Some("rolling") && played > 0.0 {
            cart.rolled += played * ROLLS;
        }
    }
}

/// Each boat turned to its facing, its sails set or furled as the knob says.
fn sail(mut boats: Query<(&Shown, &mut Boat), Without<Cart>>) {
    for (shown, mut boat) in &mut boats {
        let facing = usize::from(shown.facing);
        if packed::facing(boat.heading, BOAT_FACINGS) != facing {
            boat.heading = packed::heading(facing, BOAT_FACINGS);
        }
        boat.hold_sails(shown.knob(SAILS) != Some(1));
    }
}

/// Each airship turned to its facing, its wings beating at the pace shown: a
/// step is one pose of the beat.
#[allow(clippy::type_complexity)]
fn fly(
    time: Res<Time>,
    mut ships: Query<(&mut Shown, &mut Pose, &mut Beating), (Without<Cart>, Without<Boat>)>,
) {
    for (mut shown, mut pose, mut beating) in &mut ships {
        let facing = usize::from(shown.facing);
        let showing = packed::facing(Vec2::from_angle(drawn(pose.heading)), SHIP_FACINGS);
        if showing != facing {
            pose.heading = ship_heading(facing);
        }
        let played = paced(&mut shown, time.delta(), airship::BEAT).as_secs_f32();
        if played > 0.0 {
            beating.0 += played;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ship_facing_is_one_its_deck_turns_to() {
        for facing in 0..SHIP_FACINGS as usize {
            let heading = ship_heading(facing);
            assert_eq!(
                packed::facing(Vec2::from_angle(drawn(heading)), SHIP_FACINGS),
                facing
            );
        }
    }

    #[test]
    fn every_cart_facing_turns_it_there() {
        for facing in 0..cart::FACINGS as usize {
            let heading = packed::heading(facing, cart::FACINGS);
            assert_eq!(packed::facing(heading, cart::FACINGS), facing);
        }
        let shown = Drawn::Cart(Kind::Wagon).shown();
        assert_eq!(u32::from(shown.facings), cart::FACINGS);
        assert_eq!(shown.clips, ["still", "rolling"]);
    }

    #[test]
    fn every_kind_of_cart_stands_once() {
        let all = drawn_all();
        for kind in [Kind::HandCart, Kind::Wagon] {
            assert_eq!(all.iter().filter(|d| **d == Drawn::Cart(kind)).count(), 1);
        }
        assert_eq!(all.len(), 4);
    }

    fn beaten(shown: Shown, secs: f32) -> (f32, Shown) {
        let mut app = App::new();
        app.init_resource::<Time>().add_systems(Update, fly);
        let ship = app
            .world_mut()
            .spawn((
                shown,
                Pose {
                    at: Vec2::ZERO,
                    heading: ship_heading(0),
                    up: 0.0,
                    floor: 0.0,
                    tied: None,
                },
                Beating::default(),
            ))
            .id();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(secs));
        app.update();
        let world = app.world();
        (
            world.get::<Beating>(ship).unwrap().0,
            world.get::<Shown>(ship).unwrap().clone(),
        )
    }

    #[test]
    fn the_airship_beats_its_wings_at_the_pace_shown() {
        let ship = || Drawn::Airship.shown();
        let (beat, _) = beaten(ship(), 0.1);
        assert!((beat - 0.1).abs() < 1e-5, "{beat}");

        let (beat, _) = beaten(
            Shown {
                speed: 2.0,
                ..ship()
            },
            0.1,
        );
        assert!((beat - 0.2).abs() < 1e-5, "{beat}");

        let (beat, _) = beaten(
            Shown {
                paused: true,
                ..ship()
            },
            0.1,
        );
        assert_eq!(beat, 0.0);

        let (beat, shown) = beaten(
            Shown {
                paused: true,
                step: 2,
                ..ship()
            },
            0.1,
        );
        assert_eq!(beat, airship::BEAT);
        assert_eq!(shown.step, 1);
    }
}
