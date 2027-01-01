//! Drawing a body at the spell the server says it is casting.
//!
//! A cast is this client's own: `actor::spell` pays the rune, runs the timer
//! and puts [`Gathering`] on the caster the moment the player asks, because a
//! cast that waited a round trip to begin would be a cast that felt broken.
//! Nobody makes a cast on behalf of the body across the field, so without this
//! it stood with its arms down while a bolt left its hands.
//!
//! [`Casting`] is that cast on the wire. All this does is turn one into the
//! [`Gathering`] the rig already understands -- the same component a local
//! cast inserts -- so a figure reads its rune online exactly as it does alone.
//! `net::toil` does the same for a swing, and for the same reason.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::{Blessed, CastRequest, Casting, Companion, Planted, Spell as Sent, tick_of};
use mmorpg_net::{PlayerId, TargetId};

use crate::GameSet;
use crate::actor::blessing::{Bless, Shielded};
use crate::actor::memao::Facing;
use crate::actor::player::Player;
use crate::actor::spell::{
    Cast, Cooling, Fizzle, Fizzled, Gathering, Interrupted, MinionsFull, Spell, Unanswered, Woven,
};
use crate::input::Pointing;
use crate::ui::inventory::Bag;

pub struct NetSpellPlugin;

impl Plugin for NetSpellPlugin {
    fn build(&self, app: &mut App) {
        // Before `Present`, where the rig reads what it is drawing, so a cast
        // shows on the frame it arrives rather than the one after.
        app.add_systems(
            Update,
            (
                follow_casts,
                report_casts.pipe(send_casts),
                plant_the_wand,
                bless_others,
                hear_no,
            )
                .after(GameSet::Simulate)
                .before(GameSet::Present),
        );
    }
}

pub fn on_the_wire(spell: Spell) -> Sent {
    spell.rules()
}

/// And back, for a cast somebody else is making.
fn off_the_wire(spell: Sent) -> Spell {
    crate::actor::spell::SPELLS
        .into_iter()
        .chain(crate::actor::spell::WIELDED)
        .find(|ours| ours.rules() == spell)
        .expect("every spell on the wire is one this client draws")
}

/// The cast a body was last drawn at, by its number.
#[derive(Component)]
struct Drawn(u8);

/// Starts a reading for every cast the server reports, once.
///
/// By its number, not by `Changed`: interpolation writes [`Casting`] back
/// every frame, so the reading was restarted every frame and never ended, and
/// [`Gathering`] carries the timer the rig reads the cast's length off.
///
/// Not our own body: this client began that cast itself, and the server's copy
/// of it would restart the reading a round trip after it began.
fn follow_casts(
    mut commands: Commands,
    casting: Query<
        (Entity, &Casting, Option<&Facing>, Option<&Drawn>),
        (Changed<Casting>, Without<Player>),
    >,
) {
    for (entity, cast, facing, drawn) in casting.iter() {
        if drawn.is_some_and(|drawn| drawn.0 == cast.cast) {
            continue;
        }
        let was = facing.copied().unwrap_or(Facing::Front);
        commands.entity(entity).insert((
            Gathering::of(off_the_wire(cast.spell), cast.seconds),
            Facing::toward(cast.toward, was),
            Drawn(cast.cast),
        ));
    }
}

/// Our body is walked by the server's rule, which holds it for a wand's swing
/// as the server does; stamped here, as a cast is asked, rather than a round
/// trip later.
fn plant_the_wand(
    mut commands: Commands,
    mut woven: MessageReader<Woven>,
    time: Res<Time<Fixed>>,
    timeline: Option<Res<LocalTimeline>>,
    ours: Query<(), With<Player>>,
) {
    let tick = tick_of(timeline.as_deref(), &time);
    for cast in woven.read().filter(|cast| cast.spell.wielded()) {
        if ours.contains(cast.who) {
            commands.entity(cast.who).insert(Planted::swing(tick));
        }
    }
}

/// Every cast rather than every gathering: an instant spell never gathers. Not
/// a summoning `cast` refused, which the server might still take.
fn report_casts(
    mut asked: MessageReader<Cast>,
    mut refused: MessageReader<Fizzled>,
    pointing: Res<Pointing>,
    ours: Query<(Entity, &Transform, Option<&Facing>), With<Player>>,
    named: Query<(Option<&PlayerId>, Option<&Companion>)>,
    full: Option<Res<MinionsFull>>,
) -> Vec<CastRequest> {
    let Ok((me, at, facing)) = ours.single() else {
        asked.clear();
        refused.clear();
        return Vec::new();
    };
    let full = full.is_some_and(|full| full.0);
    let from = at.translation.truncate();
    not_busy(me, asked.read(), refused.read())
        .into_iter()
        .filter(|ask| !(full && ask.spell.summons()))
        .map(|ask| CastRequest {
            spell: on_the_wire(ask.spell),
            toward: pointing
                .0
                .map(|aim| (aim - from).normalize_or_zero())
                .filter(|toward| *toward != Vec2::ZERO)
                .unwrap_or_else(|| facing.copied().unwrap_or(Facing::Front).heading()),
            on: ask
                .at
                .filter(|them| *them != me)
                .and_then(|them| named.get(them).ok())
                .and_then(|(id, companion)| match (id, companion) {
                    (_, Some(companion)) => Some(TargetId::Companion {
                        owner: companion.owner.0,
                        slot: companion.slot,
                    }),
                    (Some(id), None) => Some(TargetId::Player(id.0)),
                    (None, None) => None,
                }),
        })
        .collect()
}

fn send_casts(
    In(asks): In<Vec<CastRequest>>,
    mut sender: Query<&mut MessageSender<CastRequest>, With<Connected>>,
) {
    let Ok(mut sender) = sender.single_mut() else {
        return;
    };
    for ask in asks {
        sender.send::<GameChannel>(ask);
    }
}

/// `me`'s asks of a frame, less those `actor::spell` refused as already casting.
/// Of two asks for one spell the later is the refused one, as the first began.
fn not_busy<'a>(
    me: Entity,
    asked: impl Iterator<Item = &'a Cast>,
    refused: impl Iterator<Item = &'a Fizzled>,
) -> Vec<Cast> {
    let mut asks: Vec<Cast> = asked.filter(|ask| ask.who == me).copied().collect();
    for busy in refused.filter(|fizzled| fizzled.who == me && fizzled.why == Fizzle::Busy) {
        if let Some(at) = asks.iter().rposition(|ask| ask.spell == busy.spell) {
            asks.remove(at);
        }
    }
    asks
}

/// Seconds after a summoning is asked for by which a server's no has come back.
const ANSWERED_BY: f32 = 2.0;

/// Undoes a summoning the server would not begin, its rune back in the bag: a
/// minion of ours stands where this screen does not see it. [`Casting`] is the
/// yes, noted as it is seen, since it goes when the caster walks off.
fn hear_no(
    mut commands: Commands,
    time: Res<Time>,
    mut asked: Query<(
        Entity,
        &mut Unanswered,
        &Bag,
        Option<&Casting>,
        Option<&Gathering>,
        Option<&mut Cooling>,
    )>,
    mut broken: MessageWriter<Interrupted>,
    mut fizzled: MessageWriter<Fizzled>,
) {
    for (who, mut asked, bag, casting, gathering, cooling) in &mut asked {
        let spell = asked.spell;
        asked.waited += time.delta_secs();
        asked.begun |= casting.is_some_and(|casting| casting.spell == on_the_wire(spell));
        if asked.waited < ANSWERED_BY {
            continue;
        }
        commands.entity(who).remove::<Unanswered>();
        if asked.begun || bag.runes(spell) <= asked.kept {
            continue;
        }
        if let Some(mut cooling) = cooling {
            cooling.clear(spell);
        }
        if gathering.is_some_and(|gathering| gathering.spell == spell) {
            commands.entity(who).remove::<Gathering>();
            broken.write(Interrupted { who, spell });
        }
        fizzled.write(Fizzled {
            who,
            spell,
            why: Fizzle::Standing,
        });
    }
}

/// The caster's own screen blessed it already.
fn bless_others(
    blessed: Query<Entity, (Added<Blessed>, Without<Shielded>)>,
    mut bless: MessageWriter<Bless>,
) {
    for target in blessed.iter() {
        bless.write(Bless { target });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::vitals::Mended;

    fn watching() -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .insert_resource(Pointing(Some(Vec2::new(100.0, 0.0))))
            .add_message::<Bless>()
            .add_message::<Mended>()
            .add_message::<Fizzled>()
            .add_message::<Woven>()
            .add_systems(Update, (crate::actor::spell::let_go, follow_casts).chain());
        app
    }

    fn cast(spell: Spell, cast: u8) -> Casting {
        Casting {
            spell: on_the_wire(spell),
            seconds: spell.gathering(),
            toward: Vec2::X,
            cast,
        }
    }

    /// A frame as an interpolated body has one: its [`Casting`] written back
    /// whether or not it differs, or taken off.
    fn frame(app: &mut App, who: Entity, sent: Option<Casting>) {
        match sent {
            Some(sent) => match app.world_mut().get_mut::<Casting>(who) {
                Some(mut casting) => *casting = sent,
                None => {
                    app.world_mut().entity_mut(who).insert(sent);
                }
            },
            None => {
                app.world_mut().entity_mut(who).remove::<Casting>();
            }
        }
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(50));
        app.update();
    }

    /// The bug as it was played: another player's summoning or shield, and
    /// they stood reading it forever after, because the reading was begun again
    /// on every frame interpolation rewrote the cast. Whether the cast stays on
    /// the wire, or comes off between two updates, it ends when it ends.
    #[test]
    fn a_watched_cast_ends_when_it_ends() {
        for spell in [Spell::SummonMinion, Spell::HolyShield, Spell::VenomBolt] {
            for comes_off in [false, true] {
                let mut app = watching();
                let who = app
                    .world_mut()
                    .spawn((Transform::default(), Facing::Front))
                    .id();
                let sent = cast(spell, 0);
                let frames = (spell.gathering() / 0.05).ceil() as u32 + 3;
                // One cursor across the frames, or a message is read twice.
                let mut cursor = app.world().resource::<Messages<Woven>>().get_cursor();
                let mut woven = Vec::new();
                for at in 0..frames * 2 {
                    let wire = (!comes_off || at < frames / 2).then_some(sent);
                    frame(&mut app, who, wire);
                    let messages = app.world().resource::<Messages<Woven>>();
                    woven.extend(cursor.read(messages).copied());
                }
                assert!(
                    app.world().get::<Gathering>(who).is_none(),
                    "{spell:?} is still being read (comes off: {comes_off})"
                );
                assert_eq!(woven.len(), 1, "{spell:?} went off {} times", woven.len());
                assert_eq!(
                    woven[0].toward,
                    Vec2::ZERO,
                    "{spell:?} was aimed at this screen's cursor"
                );
            }
        }
    }

    /// The next cast is told from the last by its number, though both are
    /// the same spell.
    #[test]
    fn a_second_cast_is_read_again() {
        let mut app = watching();
        let who = app
            .world_mut()
            .spawn((Transform::default(), Facing::Front))
            .id();
        let spell = Spell::VenomBolt;
        let frames = (spell.gathering() / 0.05).ceil() as u32 + 3;
        for _ in 0..frames {
            frame(&mut app, who, Some(cast(spell, 0)));
        }
        assert!(app.world().get::<Gathering>(who).is_none());
        frame(&mut app, who, Some(cast(spell, 1)));
        assert!(
            app.world().get::<Gathering>(who).is_some(),
            "the second bolt was not read"
        );
    }

    #[test]
    fn a_cast_refused_as_already_casting_is_not_sent() {
        let mut world = World::new();
        let (me, them) = (world.spawn_empty().id(), world.spawn_empty().id());
        let asked = [
            Cast::on(me, Spell::VenomBolt),
            Cast::on(them, Spell::VenomBolt),
            Cast::on(me, Spell::SummonMinion),
            Cast::on(me, Spell::VenomBolt),
        ];
        let refused = [
            Fizzled {
                who: me,
                spell: Spell::SummonMinion,
                why: Fizzle::Busy,
            },
            Fizzled {
                who: me,
                spell: Spell::VenomBolt,
                why: Fizzle::Busy,
            },
            Fizzled {
                who: them,
                spell: Spell::VenomBolt,
                why: Fizzle::Busy,
            },
        ];
        let sent: Vec<Spell> = not_busy(me, asked.iter(), refused.iter())
            .into_iter()
            .map(|ask| ask.spell)
            .collect();
        assert_eq!(sent, [Spell::VenomBolt]);
    }

    #[test]
    fn a_cast_refused_for_another_reason_is_still_sent() {
        let me = World::new().spawn_empty().id();
        let asked = [Cast::on(me, Spell::Heal)];
        let refused = [Fizzled {
            who: me,
            spell: Spell::Heal,
            why: Fizzle::NoRune,
        }];
        assert_eq!(not_busy(me, asked.iter(), refused.iter()).len(), 1);
    }

    /// Two lists in two crates, and nothing but this holds them to the same
    /// answer. A drift here is a bolt drawn as a heal on everybody else's
    /// screen -- the same trap `net::beasts` names for its creatures.
    #[test]
    fn every_spell_survives_the_round_trip() {
        for spell in [
            Spell::HolyShield,
            Spell::VenomBolt,
            Spell::SummonMinion,
            Spell::Heal,
            Spell::IceShard,
        ] {
            assert_eq!(
                off_the_wire(on_the_wire(spell)),
                spell,
                "{spell:?} came back as something else"
            );
        }
    }

    /// A rune more in the bag is a refused one's, back from the server, unless
    /// the server was seen to begin it; walked off from or not.
    #[test]
    fn a_summoning_the_server_refuses_costs_no_cooldown_and_says_why() {
        use crate::actor::player::Velocity;
        use crate::actor::vitals::Mana;
        use crate::ui::inventory::Stack;

        let spell = Spell::SummonMinion;
        let rune = |count| Stack::Rune { spell, count };
        for (more, begun, walks) in [
            (false, false, false),
            (true, false, false),
            (true, true, false),
            (true, false, true),
            (true, true, true),
        ] {
            let refused = more && !begun;
            let mut app = App::new();
            app.init_resource::<Time>()
                .init_resource::<crate::actor::solid::Solids>()
                .insert_resource(Pointing(None))
                .add_message::<Bless>()
                .add_message::<Mended>()
                .add_plugins(crate::actor::spell::SpellPlugin)
                .add_systems(Update, hear_no.after(GameSet::Simulate));
            let mut bag = Bag::default();
            bag.take_in(rune(2));
            let who = app
                .world_mut()
                .spawn((
                    Player,
                    bag,
                    Mana::new(1000),
                    Transform::default(),
                    Velocity(Vec2::ZERO),
                ))
                .id();
            app.world_mut().write_message(Cast::on(who, spell));
            let mut cursor = app.world().resource::<Messages<Fizzled>>().get_cursor();
            let mut said = Vec::new();
            let mut cuts = app.world().resource::<Messages<Interrupted>>().get_cursor();
            let mut cut = 0;
            for frame in 0..12 {
                if frame == 1 && begun {
                    app.world_mut().entity_mut(who).insert(cast(spell, 0));
                }
                if frame == 3 && walks {
                    let mut body = app.world_mut().entity_mut(who);
                    body.insert(Velocity(Vec2::X)).remove::<Casting>();
                }
                if frame == 5 && more {
                    app.world_mut()
                        .get_mut::<Bag>(who)
                        .unwrap()
                        .take_in(rune(1));
                }
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(std::time::Duration::from_millis(250));
                app.update();
                let messages = app.world().resource::<Messages<Fizzled>>();
                said.extend(cursor.read(messages).map(|fizzled| fizzled.why));
                cut += cuts
                    .read(app.world().resource::<Messages<Interrupted>>())
                    .count();
            }
            let body = app.world().entity(who);
            assert_eq!(body.contains::<Gathering>(), !refused && !walks);
            assert_eq!(cut, usize::from(refused || walks));
            assert_eq!(body.get::<Cooling>().unwrap().ready(spell), refused);
            let why: &[Fizzle] = if refused { &[Fizzle::Standing] } else { &[] };
            assert_eq!(said, why);
        }
    }

    #[test]
    fn a_summoning_past_the_limit_is_not_sent() {
        #[derive(Resource, Default)]
        struct Posted(Vec<Sent>);

        for (full, spell, sent) in [
            (false, Spell::SummonMinion, true),
            (true, Spell::SummonMinion, false),
            (true, Spell::IceShard, true),
        ] {
            let mut app = App::new();
            app.init_resource::<Posted>()
                .insert_resource(MinionsFull(full))
                .insert_resource(Pointing(None))
                .add_message::<Cast>()
                .add_message::<Fizzled>()
                .add_systems(
                    Update,
                    report_casts.pipe(
                        |In(asks): In<Vec<CastRequest>>, mut posted: ResMut<Posted>| {
                            posted.0.extend(asks.iter().map(|ask| ask.spell));
                        },
                    ),
                );
            let who = app.world_mut().spawn((Player, Transform::default())).id();
            app.world_mut().write_message(Cast::on(who, spell));
            app.update();
            let expected: &[Sent] = if sent { &[on_the_wire(spell)] } else { &[] };
            assert_eq!(app.world().resource::<Posted>().0, expected);
        }
    }
}
