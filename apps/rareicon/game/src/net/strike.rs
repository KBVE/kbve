//! Telling the server who the swing was aimed at.
//!
//! The server resolves a strike by range between two bodies it owns the
//! positions of -- see `rareicon-server`'s `combat`. What it cannot work out
//! is *who*: the arc is measured off a facing that lives in a rig this client
//! draws and never sends. So the aiming is done here and the answering is done
//! there, which is the same split `deeds` already uses for a tree.
//!
//! # Named, not pointed at
//!
//! A target goes on the wire as a [`TargetId`] rather than an entity, because
//! an `Entity` here is whatever this client's replication allocated and means
//! nothing to the server.
//!
//! # Safe ground is asked about here too
//!
//! The server refuses a blow between people with either of them in a town --
//! see `mmorpg_net::dim2::sheltered` -- and this does not name a target that
//! would be refused for that. A rule only the server kept would be a player
//! swinging at somebody in a town and being quietly ignored. A creature is
//! fought anywhere: nothing keeps a slime out of a town.
//!
//! # A frame late on purpose
//!
//! The key is read in `Update`, where `just_pressed` means one press, and the
//! strike is consumed by the tick in `FixedPreUpdate`, which bevy runs earlier
//! in the frame. So a swing rides the next tick rather than this one. Reading
//! the key in the fixed schedule instead would mean a press landing in a frame
//! with no tick is lost and one in a frame with two is sent twice.

use bevy::prelude::*;
use mmorpg_net::dim2::{Beast, Companion, Surfaced, open_to_blows, sheltered};
use mmorpg_net::{PlayerId, Strike, TargetId};

use crate::GameSet;
use crate::actor::combat::{Swung, caught};
use crate::actor::memao::Facing;
use crate::actor::player::{Player, Velocity};
use crate::actor::vitals::Dead;
use crate::input::{Action, Bindings};

/// Which slot on the bar each key counts as; the server prices a rage blow
/// off it (`mmorpg_net::dim2::swing_damage`).
use mmorpg_net::dim2::{RAGE_SLOT, SLASH_SLOT};

/// The swing waiting to go out, if the player asked for one, and for how
/// many more ticks.
///
/// Sent on [`SENT_FOR`] ticks rather than one: a tick whose input never
/// reaches the server counts as standing idle there, and a swing that rode
/// that one alone was drawn here and never thrown. The server's cadence
/// throws one swing however many ticks carry it. Left set for good, a player
/// who pressed once would swing on every tick until they pressed again.
#[derive(Resource, Default)]
pub struct Aiming(Option<(Strike, u8)>);

/// Ticks a strike rides in the input.
const SENT_FOR: u8 = 3;

impl Aiming {
    fn of(strike: Strike) -> Self {
        Aiming(Some((strike, SENT_FOR)))
    }

    /// The strike to put in this tick's intent, until it has ridden
    /// [`SENT_FOR`] of them.
    pub fn take(&mut self) -> Option<Strike> {
        let (strike, left) = self.0.as_mut()?;
        let strike = *strike;
        *left -= 1;
        if *left == 0 {
            self.0 = None;
        }
        Some(strike)
    }
}

pub struct StrikePlugin;

impl Plugin for StrikePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Aiming>()
            // After `Present`, so the facing and the position this aims from
            // are the ones the frame settled on.
            .add_systems(Update, aim.after(GameSet::Present));
    }
}

/// A body the swing might be aimed at, and what the wire would call it.
type Other = (
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    Option<&'static Beast>,
    Has<Surfaced>,
    Has<Dead>,
    &'static Transform,
);

/// Picks who the swing is aimed at, if the player asked for one and the local
/// swing took it: one refused here -- mid-swing, no rage -- is one the player
/// never saw, and the server is not asked for it.
fn aim(
    keys: Res<ButtonInput<KeyCode>>,
    bound: Res<Bindings>,
    mut swung: MessageReader<Swung>,
    mut aiming: ResMut<Aiming>,
    me: Query<
        (
            Entity,
            &Transform,
            Option<&Facing>,
            Option<&Velocity>,
            Has<crate::actor::combat::Armed>,
        ),
        With<Player>,
    >,
    others: Query<Other, Without<Player>>,
    me_online: Option<Res<super::connect::Me>>,
) {
    let mine = me_online.map(|me| me.0.player_id);
    let ours = me.single().ok().map(|(who, ..)| who);
    // Drained every frame, or a refused press would be sent on a stale swing.
    if !swung.read().any(|swing| Some(swing.who) == ours) {
        return;
    }
    let slot = match (
        bound.just_pressed(Action::Slash, &keys),
        bound.just_pressed(Action::Rage, &keys),
    ) {
        // Both in one frame is one swing, the same call `combat::swing`
        // makes locally.
        (true, _) => SLASH_SLOT,
        (false, true) => RAGE_SLOT,
        (false, false) => return,
    };
    let Ok((_, at, facing, velocity, armed)) = me.single() else {
        return;
    };
    let from = at.translation.truncate();

    // Where the swing is thrown. The rig turns a body by its velocity, so a
    // body that is moving is facing where it is going and one that is not is
    // facing wherever it last stopped.
    let toward = velocity
        .map(|velocity| velocity.0)
        .filter(|velocity| *velocity != Vec2::ZERO)
        .map(Vec2::normalize)
        .or_else(|| facing.map(|facing| facing.heading()))
        .unwrap_or(Vec2::NEG_Y);

    // The nearest body in the swing, which is the rule `combat::caught` keeps
    // for everything the player can hit offline.
    let target = others
        .iter()
        .filter_map(|(id, companion, beast, surfaced, dead, at)| {
            let there = at.translation.truncate();
            // Whichever kind of body it is, named the way the wire
            // names it. A companion has no id of its own: whose it is
            // and where it walks is what both ends agree on.
            // Never our own: a companion heeling inside the swing was as
            // often the nearest body in it as what we were swinging at.
            let ours = match (id, companion) {
                (_, Some(companion)) => Some(companion.owner.0) == mine,
                (Some(id), None) => Some(id.0) == mine,
                (None, None) => false,
            };
            if ours {
                return None;
            }
            let named = match (id, companion, beast) {
                (_, Some(companion), _) => TargetId::Companion {
                    owner: companion.owner.0,
                    slot: companion.slot,
                },
                (Some(id), None, _) => TargetId::Player(id.0),
                // By the tile it grew on, the only name the server
                // knows it by. Leaving creatures out made every one
                // of them unkillable online: the swing went at
                // nothing, and only this client's copy died.
                (None, None, Some(beast)) => {
                    if dead || !open_to_blows(beast.npc, surfaced) {
                        return None;
                    }
                    TargetId::Beast(beast.born.x, beast.born.y, beast.brood)
                }
                (None, None, None) => return None,
            };
            if sheltered(from, there, beast.is_some()) {
                return None;
            }
            caught(from, toward, there).then(|| (named, from.distance(there)))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(named, _)| named);

    // Sent whether or not it caught anybody. A swing at air is still a swing,
    // and the server spends the cooldown on it -- which is what stops a client
    // saving up misses.
    *aiming = Aiming::of(Strike {
        slot,
        target,
        armed,
        toward: Strike::aim(toward),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Aiming is the client's half and it uses the client's own rule, so the
    /// body the server is told about is the body the player saw hit.
    #[test]
    fn the_nearest_body_in_the_swing_is_the_one_named() {
        let toward = Vec2::X;
        let near = Vec2::new(20.0, 0.0);
        let far = Vec2::new(36.0, 0.0);
        let behind = Vec2::new(-30.0, 0.0);
        assert!(caught(Vec2::ZERO, toward, near));
        assert!(caught(Vec2::ZERO, toward, far));
        assert!(!caught(Vec2::ZERO, toward, behind));
        assert!(near.length() < far.length());
    }

    /// A swing the client aims has to be one the server will accept, or the
    /// player is told they hit something and then told they did not.
    #[test]
    fn what_the_client_aims_is_inside_what_the_server_allows() {
        let far = Vec2::new(mmorpg_net::dim2::SWING_REACH, 0.0);
        assert!(
            !caught(Vec2::ZERO, Vec2::X, far),
            "the client aims further than the server will answer"
        );
    }

    /// The client does not name a person the server is going to refuse, on
    /// either side of the blow, and does name a creature wherever it is.
    #[test]
    fn nobody_is_aimed_at_on_safe_ground_but_a_creature() {
        let (middle, reach) = mmorpg_net::dim2::SANCTUARIES[0];
        let out = middle + Vec2::new(reach * 2.0, 0.0);
        assert!(sheltered(middle, out, false));
        assert!(sheltered(out, middle, false));
        assert!(!sheltered(out, out, false));
        assert!(!sheltered(middle, middle, true));
    }

    fn pressed(swung: bool) -> Option<Strike> {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Bindings>()
            .init_resource::<Aiming>()
            .add_message::<Swung>()
            .add_systems(Update, aim);
        let who = app
            .world_mut()
            .spawn((Player, Transform::default(), Facing::default()))
            .id();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyQ);
        if swung {
            app.world_mut().write_message(Swung {
                who,
                toward: Vec2::NEG_Y,
            });
        }
        app.update();
        app.world_mut().resource_mut::<Aiming>().take()
    }

    /// Mid-swing or out of rage, the local swing refuses the press, and the
    /// server is not asked for a blow the player never saw thrown.
    #[test]
    fn only_a_swing_the_player_saw_is_sent() {
        assert!(
            Bindings::default().just_pressed(Action::Slash, &{
                let mut keys = ButtonInput::default();
                keys.press(KeyCode::KeyQ);
                keys
            }),
            "slash moved off Q, so this presses nothing"
        );
        assert!(pressed(true).is_some(), "a thrown swing was not sent");
        assert!(pressed(false).is_none(), "a refused press was sent");
    }

    /// A creature has to be named for the server to take anything off it.
    /// Left out, every one of them was unkillable online and only this
    /// client's copy died.
    #[test]
    fn a_creature_in_the_swing_is_named_by_where_it_grew() {
        use mmorpg_net::dim2::Creature;

        let aimed = |kind: Creature, up: bool, dead: bool, town: bool| {
            let mut app = App::new();
            app.init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<Bindings>()
                .init_resource::<Aiming>()
                .add_message::<Swung>()
                .add_systems(Update, aim);
            let (middle, reach) = mmorpg_net::dim2::SANCTUARIES[0];
            let out = match town {
                true => middle,
                false => middle + Vec2::new(reach * 4.0, 0.0),
            };
            let who = app
                .world_mut()
                .spawn((
                    Player,
                    Transform::from_translation(out.extend(0.0)),
                    Facing::default(),
                ))
                .id();
            let toward = Facing::default().heading();
            let beast = app
                .world_mut()
                .spawn((
                    Beast::grown(kind, 0, IVec2::new(7, -3), 3),
                    Transform::from_translation((out + toward * 16.0).extend(0.0)),
                ))
                .id();
            if up {
                app.world_mut().entity_mut(beast).insert(Surfaced);
            }
            if dead {
                app.world_mut().entity_mut(beast).insert(Dead);
            }
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::KeyQ);
            app.world_mut().write_message(Swung { who, toward });
            app.update();
            app.world_mut()
                .resource_mut::<Aiming>()
                .take()
                .and_then(|strike| strike.target)
        };

        let named = Some(TargetId::Beast(7, -3, 3));
        assert_eq!(aimed(Creature::Slime, false, false, false), named);
        assert_eq!(aimed(Creature::Worm, true, false, false), named);
        assert_eq!(
            aimed(Creature::Slime, false, false, true),
            named,
            "a slime in a town could not be hit back"
        );
        assert_eq!(
            aimed(Creature::Worm, false, false, false),
            None,
            "a worm under the ground was aimed at"
        );
        assert_eq!(
            aimed(Creature::Slime, false, true, false),
            None,
            "a body was aimed at"
        );
    }

    /// One press rides a few ticks, so one lost on the way is not the
    /// swing lost, and then stops.
    #[test]
    fn one_press_rides_a_few_ticks_and_stops() {
        let mut aiming = Aiming::of(Strike {
            slot: SLASH_SLOT,
            target: None,
            armed: true,
            toward: [0, 0],
        });
        for _ in 0..SENT_FOR {
            assert!(aiming.take().is_some(), "a press went out on too few ticks");
        }
        assert!(aiming.take().is_none(), "one press rode on for good");
    }
}
