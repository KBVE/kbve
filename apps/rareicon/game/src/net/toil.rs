//! Drawing a body at the work the server has it doing.
//!
//! A companion's jobs are decided and carried out on the server -- see
//! `rareicon-server`'s `labour` -- and the rigs that pick a chopping or a
//! gathering clip are `scenery`'s, which run off a local deed this end asked
//! for. Neither happens for somebody else's body, so a companion felling a
//! tree stood at it with its arms down on every screen, its owner's included.
//!
//! [`Toiling`] is that job on the wire. All this does is turn one into the
//! [`Working`] the rig already understands, which is the same component the
//! offline deeds insert -- so the figure chops online exactly as it does alone.
//!
//! A blow at somebody is the same shape of fact, counted on the striker's
//! `Gnashed` with what it was aimed at. `actor::afoot::follow_swings` raises
//! it as the `Swung` the player's key and `duty::defend` raise alone, whoever
//! struck, so every rig turns and swings off the one message.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::{Deed, DeedRequest, Toiling};

use crate::GameSet;
use crate::actor::memao::{Doing, Facing, Working};
use crate::actor::player::Player;
use crate::scenery::harvest::Focus;

pub struct ToilPlugin;

impl Plugin for ToilPlugin {
    fn build(&self, app: &mut App) {
        // Before `Present`, where the rig reads what it is drawing, so a blow
        // is shown on the frame it arrives rather than the one after.
        app.add_systems(
            Update,
            (follow_toil, report_blows)
                .after(GameSet::Simulate)
                .before(GameSet::Present),
        )
        // With the keys, which is where a blow alone is raised, so every rig
        // answers this one on the frame it arrives.
        .add_systems(
            Update,
            crate::actor::afoot::follow_swings
                .in_set(GameSet::Input)
                .before(crate::actor::memao::answer_a_swing),
        );
    }
}

/// The blow a body was last drawn at.
#[derive(Component)]
struct Drawn(Deed, u8);

/// Starts a swing for every blow the server reports, once.
///
/// By the blow, not by `Changed`: interpolation writes [`Toiling`] back every
/// frame, and [`Working`] carries the timer that walks the clip, so the figure
/// held the first frame of its swing for as long as it worked.
fn follow_toil(
    mut commands: Commands,
    // Not our own body: this client swung it itself, from the deed it asked
    // for, and the server's copy of that blow would restart the clip a round
    // trip after it began.
    toiling: Query<
        (Entity, &Toiling, Option<&Working>, Option<&Drawn>),
        (Changed<Toiling>, Without<Player>),
    >,
    // The server counts blows from nought again at the next job.
    idle: Query<Entity, (With<Drawn>, Without<Toiling>)>,
) {
    for entity in idle.iter() {
        commands.entity(entity).remove::<Drawn>();
    }
    for (entity, toil, working, drawn) in toiling.iter() {
        if drawn.is_some_and(|drawn| drawn.0 == toil.deed && drawn.1 == toil.blow) {
            continue;
        }
        let was = working.map_or(Facing::Front, Working::facing);
        let facing = Facing::toward(toil.toward, was);
        commands.entity(entity).insert((
            match toil.deed {
                Deed::Chop => Working::chopping(facing),
                Deed::Mine | Deed::Till | Deed::Fish => Working::striking(facing),
                Deed::Harvest | Deed::Collect => Working::gathering(facing),
                // Not work: a gate is stepped through and a villager spoken to,
                // and the server never sets one of these for either.
                Deed::Enter | Deed::Talk => continue,
            },
            Drawn(toil.deed, toil.blow),
        ));
    }
}

/// Tells the server about every blow this client swings, so everyone else can
/// be shown it.
///
/// A deed is otherwise reported once per press and not once per blow: `Asking`
/// in `net::deeds` holds a held key to a single message, which is right for a
/// claim and wrong for an animation. A felling is a dozen swings and would
/// have been drawn as one.
///
/// The motion is read off the rig rather than assumed from what is under the
/// cursor, or a sword swung while standing at a tree would be reported as
/// chopping it.
fn report_blows(
    focus: Res<Focus>,
    swinging: Query<&Working, (With<Player>, Added<Working>)>,
    mut sender: Query<&mut MessageSender<DeedRequest>, With<Connected>>,
) {
    let Ok(working) = swinging.single() else {
        return;
    };
    if !matches!(working.doing(), Doing::Chop | Doing::Strike | Doing::Gather) {
        return;
    }
    let Some(focused) = focus.0 else {
        return;
    };
    let Some(deed) = focused
        .what
        .deed()
        .and_then(super::deeds::on_the_wire)
        .filter(|deed| !matches!(deed, Deed::Enter | Deed::Talk))
    else {
        return;
    };
    let Ok(mut sender) = sender.single_mut() else {
        return;
    };
    sender.send::<GameChannel>(DeedRequest {
        deed,
        at: focused.foot,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::combat::Swung;
    use mmorpg_net::dim2::Gnashed;

    fn toiling(deed: Deed, blow: u8) -> Toiling {
        Toiling {
            deed,
            toward: Vec2::new(0.0, 24.0),
            blow,
        }
    }

    /// The whole point: a body the server has working is drawn working, on
    /// every screen rather than only on the one that asked for the deed.
    #[test]
    fn a_blow_on_the_wire_is_a_swing_on_screen() {
        let mut app = App::new();
        app.add_systems(Update, follow_toil);
        let who = app.world_mut().spawn(toiling(Deed::Chop, 0)).id();
        app.update();
        assert!(
            app.world().get::<Working>(who).is_some(),
            "a companion felling a tree stood with its arms down"
        );
    }

    /// A gate is stepped through rather than swung at, and the rig has no clip
    /// for it.
    #[test]
    fn a_gate_is_not_worked_at() {
        let mut app = App::new();
        app.add_systems(Update, follow_toil);
        let who = app.world_mut().spawn(toiling(Deed::Enter, 0)).id();
        app.update();
        assert!(app.world().get::<Working>(who).is_none());
    }

    #[derive(Resource, Default)]
    struct Swings(u32);

    fn counted(trigger: On<Insert<Working>>, mut swings: ResMut<Swings>) {
        let _ = trigger;
        swings.0 += 1;
    }

    /// A frame as an interpolated body has one: its [`Toiling`] written back
    /// whether or not it differs, or taken off.
    fn frame(app: &mut App, who: Entity, sent: Option<Toiling>) -> u32 {
        match sent {
            Some(sent) => match app.world_mut().get_mut::<Toiling>(who) {
                Some(mut toiling) => *toiling = sent,
                None => {
                    app.world_mut().entity_mut(who).insert(sent);
                }
            },
            None => {
                app.world_mut().entity_mut(who).remove::<Toiling>();
            }
        }
        app.update();
        app.world().resource::<Swings>().0
    }

    /// The bug as it was played: a companion felling a tree on somebody
    /// else's screen held the first frame of its swing, because the swing was
    /// begun again on every frame interpolation rewrote the toil.
    #[test]
    fn a_watched_body_swings_once_a_blow() {
        let mut app = App::new();
        app.init_resource::<Swings>()
            .add_observer(counted)
            .add_systems(Update, follow_toil);
        let who = app.world_mut().spawn_empty().id();

        for _ in 0..10 {
            frame(&mut app, who, Some(toiling(Deed::Chop, 0)));
        }
        assert_eq!(
            app.world().resource::<Swings>().0,
            1,
            "one blow, swung again"
        );

        assert_eq!(frame(&mut app, who, Some(toiling(Deed::Chop, 1))), 2);
        assert_eq!(frame(&mut app, who, Some(toiling(Deed::Chop, 1))), 2);
        assert_eq!(
            frame(&mut app, who, Some(toiling(Deed::Mine, 1))),
            3,
            "the work changed and the swing did not"
        );

        // The next job counts from nought again.
        frame(&mut app, who, None);
        assert_eq!(frame(&mut app, who, Some(toiling(Deed::Mine, 0))), 4);
        assert_eq!(frame(&mut app, who, Some(toiling(Deed::Mine, 0))), 4);
    }

    fn swung(app: &mut App, who: Entity, toward: Vec2) {
        let mut gnashed = *app.world().get::<Gnashed>(who).unwrap();
        gnashed.swing(toward);
        app.world_mut().entity_mut(who).insert(gnashed);
        app.update();
    }

    /// A companion's blow is a slash on screen, turned at what the server says
    /// it struck. It was turned at the nearest creature, a guess, so a
    /// companion fighting one slime with another at its elbow swung at air.
    #[test]
    fn a_companions_blow_on_the_wire_is_a_slash_turned_at_its_aim() {
        use crate::actor::memao::Doing;

        let mut app = App::new();
        app.add_message::<Swung>().add_systems(
            Update,
            (
                crate::actor::afoot::follow_swings,
                crate::actor::memao::answer_a_swing,
            )
                .chain(),
        );
        let who = app
            .world_mut()
            .spawn((Gnashed::default(), Facing::Right))
            .id();
        app.update();
        assert!(
            app.world().get::<Working>(who).is_none(),
            "a swing drawn for the count it arrived with"
        );

        let left = crate::actor::camera::from_screen(Vec2::NEG_X);
        swung(&mut app, who, left);
        let working = app
            .world()
            .get::<Working>(who)
            .expect("a companion's blow was drawn as nothing");
        assert_eq!(working.doing(), Doing::Slash);
        assert_eq!(working.facing(), Facing::Left, "it swung away from its aim");
    }
}
