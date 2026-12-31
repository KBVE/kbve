//! Sight for a commander, who looks where they like: in a war a link's nine
//! cells stand round where it says its view is, and not round its body.

use bevy::prelude::*;
use lightyear::prelude::{ControlledBy, MessageReceiver, RoomAllocator, RoomId, Rooms};
use mmorpg_net::dim2::Driven;
use mmorpg_net::view::{FIELD_REACH, ViewAt};

use crate::sight::{cell_of, drifted};
use crate::war::field;

/// Where a link's view stands, on the link; a link without one sees round its
/// body. Marked changed only when `cell` or `own` moves: the nine and who is
/// kept awake hang off those, and the middle moves on every word of a pan.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Looking {
    pub at: Vec2,
    pub cell: IVec2,
    pub own: RoomId,
}

/// A room shared by a body and its link alone. A view that leaves the body
/// must not leave it unsent: the client's camera hangs off it, and giving the
/// link the body's cell instead would show it a tenth cell of everybody else.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Beheld(pub RoomId);

/// Where a view asked for at `asked` stands, on a field round `middle`.
pub(crate) fn held(asked: Vec2, middle: Vec2) -> Option<Vec2> {
    asked
        .is_finite()
        .then(|| asked.clamp(middle - FIELD_REACH, middle + FIELD_REACH))
}

/// A body the client is steering, with the rooms it stands in.
type Steered = (
    Entity,
    &'static ControlledBy,
    &'static Rooms,
    Option<&'static Beheld>,
);

/// Run only in a war: anywhere else a view is a word nobody reads, and
/// lightyear clears it unread.
pub fn heed(
    mut links: Query<(Entity, &mut MessageReceiver<ViewAt>, Option<&mut Looking>)>,
    bodies: Query<Steered, With<Driven>>,
    mut allocator: ResMut<RoomAllocator>,
    mut commands: Commands,
) {
    for (link, mut receiver, looking) in &mut links {
        let Some(asked) = receiver.receive().last() else {
            continue;
        };
        if let Some(at) = held(asked.at, field()) {
            take(at, link, looking, &bodies, &mut allocator, &mut commands);
        }
    }
}

/// Stands `link`'s view at `at`. A link with no body yet has said no hello,
/// and is told about nobody.
fn take(
    at: Vec2,
    link: Entity,
    looking: Option<Mut<Looking>>,
    bodies: &Query<Steered, With<Driven>>,
    allocator: &mut RoomAllocator,
    commands: &mut Commands,
) {
    let Some((body, _, rooms, beheld)) = bodies.iter().find(|(_, owner, ..)| owner.owner == link)
    else {
        return;
    };
    let own = beheld
        .map(|beheld| beheld.0)
        .or(looking.as_ref().map(|looking| looking.own))
        .unwrap_or_else(|| allocator.allocate());
    if beheld.is_none() {
        let mut kept = rooms.clone();
        kept.add_room(own);
        commands.entity(body).insert((Beheld(own), kept));
    }
    match looking {
        Some(mut looking) => {
            let cell = drifted(looking.cell, at);
            looking.bypass_change_detection().at = at;
            if cell != looking.cell || own != looking.own {
                looking.cell = cell;
                looking.own = own;
            }
        }
        None => {
            commands.entity(link).insert(Looking {
                at,
                cell: cell_of(at),
                own,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use lightyear::prelude::Replicate;
    use mmorpg_net::dim2::{Position, Soldier};

    use super::*;
    use crate::sight::{CELL, Parish, stand, watch};

    /// What `heed` makes of a message, less the link it came over.
    #[derive(Resource, Default)]
    struct Says(Vec<(Entity, Vec2)>);

    fn say(
        mut says: ResMut<Says>,
        mut links: Query<Option<&mut Looking>>,
        bodies: Query<Steered, With<Driven>>,
        mut allocator: ResMut<RoomAllocator>,
        mut commands: Commands,
    ) {
        for (link, asked) in says.0.drain(..) {
            if let Some(at) = held(asked, Vec2::ZERO) {
                let looking = links.get_mut(link).ok().flatten();
                take(at, link, looking, &bodies, &mut allocator, &mut commands);
            }
        }
    }

    fn sight() -> App {
        let mut app = App::new();
        app.init_resource::<Parish>()
            .init_resource::<RoomAllocator>()
            .init_resource::<Says>()
            .add_systems(Update, (say, stand, watch).chain());
        app
    }

    /// A link and the body it steers, at the middle of the field.
    fn commander(app: &mut App) -> (Entity, Entity) {
        let link = app.world_mut().spawn_empty().id();
        let body = app
            .world_mut()
            .spawn((
                Position(Vec2::ZERO),
                Driven,
                ControlledBy {
                    owner: link,
                    lifetime: Default::default(),
                },
            ))
            .id();
        app.update();
        (link, body)
    }

    fn unit(app: &mut App, at: Vec2) -> Entity {
        let unit = app
            .world_mut()
            .spawn((Replicate::default(), Position(at)))
            .id();
        app.update();
        unit
    }

    fn look(app: &mut App, link: Entity, at: Vec2) {
        app.world_mut().resource_mut::<Says>().0.push((link, at));
        app.update();
    }

    fn sees(app: &App, link: Entity, unit: Entity) -> bool {
        let of = |who| app.world().get::<Rooms>(who).unwrap();
        of(unit).rooms().any(|room| of(link).contains_room(room))
    }

    #[test]
    fn a_view_is_held_to_the_field() {
        let middle = Vec2::new(100.0, -50.0);
        let inside = middle + Vec2::new(FIELD_REACH, -FIELD_REACH) / 2.0;
        assert_eq!(held(inside, middle), Some(inside));
        assert_eq!(held(Vec2::splat(1.0e9), middle), Some(middle + FIELD_REACH),);
        assert_eq!(
            held(Vec2::new(-1.0e9, 0.0), middle),
            Some(Vec2::new(middle.x - FIELD_REACH, 0.0)),
        );
    }

    /// `NaN` compares false both ways, so `clamp` would pass it straight on.
    #[test]
    fn a_view_at_no_place_is_not_taken() {
        assert_eq!(held(Vec2::new(f32::NAN, 0.0), Vec2::ZERO), None);
        assert_eq!(held(Vec2::new(0.0, f32::INFINITY), Vec2::ZERO), None);
    }

    #[test]
    fn a_unit_far_from_the_body_is_seen_once_looked_at() {
        let mut app = sight();
        let (link, _) = commander(&mut app);
        let there = Vec2::new(CELL * 4.0, 0.0);
        let far = unit(&mut app, there);
        let near = unit(&mut app, Vec2::ZERO);
        assert!(sees(&app, link, near));
        assert!(!sees(&app, link, far));

        look(&mut app, link, there);
        assert!(sees(&app, link, far), "what is looked at went unseen");
        assert!(!sees(&app, link, near), "the body's ground stayed in sight");
    }

    #[test]
    fn a_body_looked_away_from_is_still_sent_to_its_owner() {
        let mut app = sight();
        let (link, body) = commander(&mut app);
        look(&mut app, link, Vec2::new(CELL * 4.0, 0.0));
        assert!(sees(&app, link, body), "the camera lost what it hangs off");

        app.world_mut().get_mut::<Position>(body).unwrap().0 = Vec2::new(-CELL * 4.0, 0.0);
        app.update();
        assert!(sees(&app, link, body), "a cell's change lost the body");
    }

    /// However far it is asked, a view is nine cells and the body's own room.
    #[test]
    fn a_view_is_worth_nine_cells_wherever_it_is_asked() {
        let mut app = sight();
        let (link, _) = commander(&mut app);
        look(&mut app, link, Vec2::splat(1.0e9));
        let looking = *app.world().get::<Looking>(link).unwrap();
        assert_eq!(looking.at, Vec2::splat(FIELD_REACH));
        assert_eq!(app.world().get::<Rooms>(link).unwrap().rooms().count(), 10);

        let past = unit(&mut app, Vec2::splat(FIELD_REACH + CELL * 3.0));
        assert!(!sees(&app, link, past));
    }

    /// Two sides' commanders, one view each: what either is sent is only
    /// what stands in their own, whichever side it fights for.
    #[test]
    fn each_commander_sees_only_their_own_view() {
        let mut app = sight();
        let (one, one_body) = commander(&mut app);
        let (other, other_body) = commander(&mut app);
        let (east, west) = (Vec2::new(CELL * 4.0, 0.0), Vec2::new(-CELL * 4.0, 0.0));
        let eastern = unit(&mut app, east);
        let western = unit(&mut app, west);
        let middle = unit(&mut app, Vec2::ZERO);
        app.world_mut()
            .entity_mut(eastern)
            .insert(Soldier { side: 1, squad: 0 });
        app.world_mut()
            .entity_mut(western)
            .insert(Soldier { side: 0, squad: 0 });
        app.world_mut()
            .entity_mut(middle)
            .insert(Soldier { side: 0, squad: 1 });

        look(&mut app, one, east);
        look(&mut app, other, west);
        assert!(sees(&app, one, eastern) && !sees(&app, one, western));
        assert!(sees(&app, other, western) && !sees(&app, other, eastern));
        assert!(!sees(&app, one, middle) && !sees(&app, other, middle));
        assert!(sees(&app, one, one_body) && sees(&app, other, other_body));
        assert!(!sees(&app, one, other_body) && !sees(&app, other, one_body));
    }

    #[test]
    fn a_body_moving_does_not_move_a_view_it_has_left() {
        let mut app = sight();
        let (link, body) = commander(&mut app);
        look(&mut app, link, Vec2::new(CELL * 4.0, 0.0));
        let seen = app.world().get::<Rooms>(link).unwrap().clone();
        app.world_mut().get_mut::<Position>(body).unwrap().0 = Vec2::new(0.0, CELL * 3.0);
        app.update();
        assert_eq!(app.world().get::<Rooms>(link), Some(&seen));
    }

    /// The nine hang off `Changed<Looking>`, and a word inside a cell moves
    /// nobody.
    #[test]
    fn a_pan_inside_a_cell_moves_only_the_middle() {
        let mut app = sight();
        let (link, _) = commander(&mut app);
        let from = Vec2::splat(CELL / 2.0);
        look(&mut app, link, from);
        app.update();
        let stood = app.world().entity(link).get_ref::<Looking>().unwrap();
        let (cell, changed) = (stood.cell, stood.last_changed());

        let to = from + Vec2::X * 100.0;
        look(&mut app, link, to);
        let stood = app.world().entity(link).get_ref::<Looking>().unwrap();
        assert_eq!(stood.at, to);
        assert_eq!(stood.cell, cell);
        assert_eq!(stood.last_changed(), changed);
    }

    #[test]
    fn a_link_with_no_body_is_given_no_view() {
        let mut app = sight();
        let link = app.world_mut().spawn_empty().id();
        look(&mut app, link, Vec2::ONE);
        assert!(app.world().get::<Looking>(link).is_none());
        assert!(app.world().get::<Rooms>(link).is_none());
    }
}
