//! A body on a seat: sat down by the deed on one, and stood back up clear of
//! the piece by whatever stands a resting body up (see `player::rest`).
//!
//! Only a body this end moves. One the server moves is sat down by the
//! server, which has yet to learn how.

use bevy::prelude::*;
use rareicon_world::seat::Seat;

use crate::GameSet;
use crate::actor::player::{Player, Velocity};
use crate::actor::vitals::{Mirrored, Resting};
use crate::iso::Perched;
use crate::scenery::harvest::{Asked, Deed, Requested, What};

/// On the seat it sat down on. `memao` draws it sitting, and it recovers as
/// a resting body does. Drawn [`Perched`] while it sits: the pack's sit puts
/// the seat a little under a bench's top, and the bench in front of a card
/// stood at its middle hid all but the sitter's head.
#[derive(Component, Clone, Copy, Debug)]
pub struct Seated {
    pub seat: Seat,
}

/// Art pixels the sitter is raised, and scene units it is brought nearer:
/// past the near edge of the deepest seat, a pew.
pub const ON_A_SEAT: Perched = Perched {
    up: 2.0,
    nearer: 0.35,
};

impl Seated {
    /// Off the seat the way it faced, clear of the piece it sat inside.
    pub fn rise(&self, at: &mut Transform) {
        let to = self.seat.rise_to();
        at.translation.x = to.x;
        at.translation.y = to.y;
    }
}

pub struct SeatPlugin;

impl Plugin for SeatPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, sit_down.after(Asked).in_set(GameSet::Simulate));
    }
}

/// Whether a seat at `at` has somebody on it already.
pub fn taken(seated: &Query<&Seated>, at: Vec2) -> bool {
    seated.iter().any(|seated| seated.seat.at == at)
}

type Sitter<'a> = (Entity, &'a mut Transform, &'a mut Velocity);

fn sit_down(
    mut commands: Commands,
    mut asked: MessageReader<Requested>,
    mut player: Query<Sitter, (With<Player>, Without<Mirrored>, Without<Seated>)>,
) {
    let wanted = asked
        .read()
        .filter(|asked| asked.deed == Deed::Sit && asked.found.in_reach)
        .find_map(|asked| match asked.found.what {
            What::Seat(seat) => Some(seat),
            _ => None,
        });
    let Some(seat) = wanted else {
        return;
    };
    let Ok((who, mut at, mut velocity)) = player.single_mut() else {
        return;
    };
    let seat = seat.faced_from(at.translation.truncate());
    at.translation.x = seat.at.x;
    at.translation.y = seat.at.y;
    velocity.0 = Vec2::ZERO;
    commands
        .entity(who)
        .insert((Seated { seat }, ON_A_SEAT, Resting));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenery::harvest::Focused;
    use rareicon_world::structures::Storey;

    const ACROSS: &[Vec2] = &[Vec2::Y, Vec2::NEG_Y];

    fn bench() -> Seat {
        Seat {
            at: Vec2::new(100.0, 100.0),
            storey: Storey::GROUND,
            faces: Vec2::Y,
            ways: ACROSS,
            name: "Bench",
        }
    }

    fn app(mirrored: bool) -> (App, Entity) {
        let mut app = App::new();
        app.add_message::<Requested>().add_systems(Update, sit_down);
        let mut body = app.world_mut().spawn((
            Player,
            Transform::from_xyz(100.0, 80.0, 0.0),
            Velocity(Vec2::ZERO),
        ));
        if mirrored {
            body.insert(Mirrored);
        }
        let who = body.id();
        (app, who)
    }

    fn ask(app: &mut App, in_reach: bool) {
        app.world_mut().write_message(Requested {
            deed: Deed::Sit,
            found: Focused {
                entity: Entity::PLACEHOLDER,
                foot: bench().at,
                what: What::Seat(bench()),
                in_reach,
                pointed: true,
                lacking: None,
            },
        });
        app.update();
    }

    #[test]
    fn a_body_sits_on_the_seat_facing_the_side_it_came_from() {
        let (mut app, who) = app(false);
        ask(&mut app, true);
        let seated = app.world().get::<Seated>(who).expect("sat down");
        assert_eq!(
            seated.seat.faces,
            Vec2::NEG_Y,
            "came from below, so faces down"
        );
        let at = app
            .world()
            .get::<Transform>(who)
            .unwrap()
            .translation
            .truncate();
        assert_eq!(at, bench().at, "put on the seat");
        assert!(app.world().get::<Resting>(who).is_some(), "rests while sat");
        assert_eq!(
            app.world().get::<Perched>(who),
            Some(&ON_A_SEAT),
            "drawn on the seat"
        );
    }

    #[test]
    fn a_seat_out_of_reach_is_not_sat_on() {
        let (mut app, who) = app(false);
        ask(&mut app, false);
        assert!(app.world().get::<Seated>(who).is_none());
    }

    #[test]
    fn a_body_the_server_moves_is_left_for_the_server_to_seat() {
        let (mut app, who) = app(true);
        ask(&mut app, true);
        assert!(app.world().get::<Seated>(who).is_none());
    }

    #[test]
    fn rising_puts_the_body_clear_of_the_seat_the_way_it_faced() {
        let seated = Seated {
            seat: bench().faced_from(Vec2::new(100.0, 80.0)),
        };
        let mut at = Transform::from_xyz(100.0, 100.0, 0.0);
        seated.rise(&mut at);
        assert!(at.translation.y < 100.0, "stood up on the side it faced");
    }
}
