//! Your own line, online: who is in it, who you are steering, and asking to
//! steer somebody else.
//!
//! Every body of a party is predicted for its owner, so [`Driven`] alone says
//! which takes the keys. The rest are put on the interpolation timeline here,
//! since this end does not run `heel` and `labour`; see `rareicon-server`'s
//! `companions`.

use bevy::prelude::*;
use lightyear::input::native::prelude::InputMarker;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Companion, Driven, OWN_BODY, PlayerInput, SetStance, Soldier, TakeOver};
use mmorpg_net::{GameChannel, PlayerId, PlayerName};

use crate::GameSet;
use crate::actor::party::Party;
use crate::actor::player::Player;
use crate::ui::party::{Drive, Stand};

pub struct NetPartyPlugin;

impl Plugin for NetPartyPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            // Muster before the keys move, so a body that arrived this frame
            // can already be the one being driven.
            (muster, keys, ask, ask_stance)
                .chain()
                .in_set(GameSet::Simulate),
        )
        .add_observer(mmorpg_net::dim2::forget_prediction)
        // A host-client's bodies are the server's own and on no timeline.
        .add_systems(Update, timeline.run_if(is_client));
    }
}

/// Puts replicated bodies of ours in the party bar.
///
/// Ours alone: a companion carries whose it is, and somebody else's is a body
/// on screen rather than a row to press.
fn muster(
    mut commands: Commands,
    mut party: ResMut<Party>,
    me: Option<Res<super::connect::Me>>,
    bodies: Query<(Entity, Option<&PlayerId>, Option<&Companion>, &PlayerName)>,
) {
    let Some(me) = me else {
        return;
    };

    for (entity, id, companion, name) in bodies.iter() {
        let ours = match (id, companion) {
            (Some(id), _) => id.0 == me.0.player_id,
            (None, Some(companion)) => companion.owner.0 == me.0.player_id,
            (None, None) => false,
        };
        if !ours || party.members().iter().any(|member| member.who == entity) {
            continue;
        }
        party.enlist(&mut commands, entity, &name.0);
    }
}

/// The body of ours the server says is driven. A war's general is on no
/// prediction, and is the body the camera hangs off all the same.
type Ours = (
    With<Driven>,
    With<Controlled>,
    Or<(With<Predicted>, With<Soldier>)>,
);

/// Points the keys, the camera and the HUD at whatever the server says we are
/// steering. Both markers together, or for a frame the camera watches one
/// body and the keys drive another.
fn keys(
    mut commands: Commands,
    driven: Query<Entity, Ours>,
    playing: Query<Entity, With<Player>>,
    marked: Query<Entity, With<InputMarker<PlayerInput>>>,
) {
    let Ok(wanted) = driven.single() else {
        // No body of ours is driven, or more than one is. Either way this is a
        // frame to leave alone rather than to guess in: the answer is coming.
        return;
    };

    for was in &playing {
        if was != wanted {
            commands.entity(was).remove::<Player>();
        }
    }
    for was in &marked {
        if was != wanted {
            commands.entity(was).remove::<InputMarker<PlayerInput>>();
        }
    }

    if !playing.contains(wanted) {
        commands.entity(wanted).insert(Player);
    }
    if !marked.contains(wanted) {
        commands
            .entity(wanted)
            .insert(InputMarker::<PlayerInput>::default());
    }
}

/// How long a body let go of takes to slide back onto the interpolation
/// timeline, which runs a little behind the one it was predicted on. A request
/// to take it again waits this long at most, so it is short.
const LET_GO: f32 = 0.25;

/// Predicts the body of ours that is being driven and interpolates the
/// others. Not a general, whom the war walks.
fn timeline(
    mut commands: Commands,
    party: Query<
        (
            Entity,
            Has<Driven>,
            Has<Soldier>,
            Has<Predicted>,
            Has<Interpolated>,
        ),
        (
            With<Controlled>,
            Or<(With<Companion>, With<PlayerId>)>,
            Without<TimelineSwitch>,
            Without<SwitchBlend>,
        ),
    >,
) {
    for (body, driven, soldier, predicted, interpolated) in &party {
        let switch = match (driven && !soldier, predicted, interpolated) {
            (true, false, true) => TimelineSwitch::to_predicted().with_transition_secs(0.0),
            (false, true, false) => TimelineSwitch::to_interpolated().with_transition_secs(LET_GO),
            _ => continue,
        };
        commands.entity(body).insert(switch);
    }
}

/// Turns a press on the party bar into a request, by slot: an `Entity` here
/// names nothing the server knows.
fn ask(
    mut asked: MessageReader<Drive>,
    wanted: Query<(Option<&PlayerId>, Option<&Companion>)>,
    mut sender: Query<&mut MessageSender<TakeOver>, With<Connected>>,
) {
    for want in asked.read() {
        let Ok((id, companion)) = wanted.get(want.who) else {
            continue;
        };
        // A companion answers for its own slot; the body we joined as answers
        // for nought. Anything else is not in a party and cannot be driven.
        let slot = match (id, companion) {
            (_, Some(companion)) => companion.slot,
            (Some(_), None) => OWN_BODY,
            (None, None) => continue,
        };
        let Ok(mut sender) = sender.single_mut() else {
            continue;
        };
        sender.send::<GameChannel>(TakeOver { slot });
    }
}

/// Turns a stance asked for on the bar into a request, by slot as [`ask`]
/// does. Only a companion has one to set.
fn ask_stance(
    mut asked: MessageReader<Stand>,
    companions: Query<&Companion>,
    mut sender: Query<&mut MessageSender<SetStance>, With<Connected>>,
) {
    for want in asked.read() {
        let slot = match want.who {
            Some(who) => match companions.get(who) {
                Ok(companion) => Some(companion.slot),
                Err(_) => continue,
            },
            None => None,
        };
        let Ok(mut sender) = sender.single_mut() else {
            continue;
        };
        sender.send::<GameChannel>(SetStance {
            slot,
            stance: want.stance,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keys go to the body the server says is driven, and come off the one
    /// it does not -- otherwise a swap leaves two figures answering them.
    #[test]
    fn the_keys_follow_the_driven_body() {
        let mut app = App::new();
        app.add_systems(Update, keys);
        let was = app.world_mut().spawn(Player).id();
        let now = app.world_mut().spawn((Driven, Controlled, Predicted)).id();
        app.update();

        assert!(
            app.world().get::<Player>(now).is_some(),
            "the keys stayed put"
        );
        assert!(
            app.world().get::<Player>(was).is_none(),
            "two bodies answer the keys"
        );
        assert!(app.world().get::<InputMarker<PlayerInput>>(now).is_some());
    }

    /// A war's general is walked by the server, driven or not, so the keys'
    /// markers follow it onto the interpolation timeline.
    #[test]
    fn a_general_is_interpolated_and_still_the_one_the_camera_hangs_off() {
        let mut app = App::new();
        app.add_systems(Update, (keys, timeline));
        let body = app
            .world_mut()
            .spawn((
                Driven,
                Controlled,
                Predicted,
                PlayerId(1),
                Soldier { side: 0, squad: 6 },
            ))
            .id();
        app.update();
        let asked = app
            .world()
            .get::<TimelineSwitch>(body)
            .and_then(TimelineSwitch::direction);
        assert_eq!(asked, Some(SwitchDirection::ToInterpolated));

        let world = app.world_mut();
        world
            .entity_mut(body)
            .remove::<(Predicted, Player, TimelineSwitch)>()
            .insert(Interpolated);
        app.update();
        assert!(app.world().get::<Player>(body).is_some());
        assert!(app.world().get::<TimelineSwitch>(body).is_none());
    }

    /// The body driven is predicted and the rest of the line interpolated:
    /// a follower is walked by rules this end does not run, so predicting it
    /// was a rollback at every turn its leader made.
    #[test]
    fn only_the_driven_body_is_predicted() {
        let mut app = App::new();
        app.add_systems(Update, timeline);
        let taken = app
            .world_mut()
            .spawn((Driven, Controlled, Interpolated, PlayerId(1)))
            .id();
        let let_go = app
            .world_mut()
            .spawn((
                Controlled,
                Predicted,
                Companion {
                    owner: PlayerId(1),
                    slot: 1,
                },
            ))
            .id();
        let steered = app
            .world_mut()
            .spawn((Driven, Controlled, Predicted, PlayerId(1)))
            .id();
        app.update();

        let asked = |body| {
            app.world()
                .get::<TimelineSwitch>(body)
                .and_then(TimelineSwitch::direction)
        };
        assert_eq!(asked(taken), Some(SwitchDirection::ToPredicted));
        assert_eq!(asked(let_go), Some(SwitchDirection::ToInterpolated));
        assert_eq!(asked(steered), None, "the body steered was moved");
    }

    /// Nothing driven is a frame to leave alone. Guessing would hand the keys
    /// to whichever body a query happened to yield first.
    #[test]
    fn nothing_driven_moves_nothing() {
        let mut app = App::new();
        app.add_systems(Update, keys);
        let was = app.world_mut().spawn(Player).id();
        app.update();
        assert!(app.world().get::<Player>(was).is_some());
    }
}
