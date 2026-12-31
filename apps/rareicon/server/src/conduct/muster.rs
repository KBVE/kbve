//! How a band is faring, counted once a tick on the band itself, and the
//! order that follows from it: a band whose heart has broken falls back, each
//! body to its home, until its heart has rallied. Its losses are what drain it,
//! so a band with most of it down breaks; a count alone kept a band whose dead
//! do not rise, a war's, falling back for good.
//!
//! What every member reads is one component on the band's entity, so nothing
//! that weighs a band walks its members to do it.

use bevy::prelude::*;
use mmorpg_net::dim2::Downed;
use mmorpg_net::{Health, NpcId};

use rareicon_world::heart::Heart;

use crate::band::Band;
use crate::session::Fallen;
use crate::war::{Regiment, Word};

/// A band's count, and whether it is falling back.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Muster {
    /// Bodies on their feet.
    pub standing: u16,
    /// Bodies in it.
    pub of: u16,
    /// Whether its bodies are making for home.
    pub falling_back: bool,
}

/// A band's member as the count reads it.
type Member = (
    Option<&'static Health>,
    Has<Downed>,
    Has<Fallen>,
    Option<&'static NpcId>,
);

/// A band as the count reads and writes it.
type Counted = (
    Entity,
    &'static Band,
    Option<&'static mut Muster>,
    Option<&'static mut Heart>,
    Option<&'static Regiment>,
);

/// Every band counted, its heart drained by whoever went down since, and its
/// order set or lifted.
pub fn muster(
    mut commands: Commands,
    time: Res<Time>,
    mut bands: Query<Counted>,
    bodies: Query<Member>,
) {
    let seconds = time.delta_secs();
    for (band, members, muster, heart, regiment) in &mut bands {
        let mut count = Muster::default();
        let kept = heart.is_some();
        let (mut will, mut willed) = (0.0, 0u16);
        for (health, downed, fallen, npc) in bodies.iter_many(members.iter()).matched() {
            count.of += 1;
            let up = !downed && !fallen && health.is_none_or(|health| !health.is_dead());
            count.standing += u16::from(up);
            if !kept
                && let Some(said) = npc.and_then(|npc| rareicon_world::sheet::NpcId(npc.0).will())
            {
                will += said as f32;
                willed += 1;
            }
        }
        let mut fresh = Heart::of_will((willed > 0).then(|| will / f32::from(willed)));
        let heart = match heart {
            Some(heart) => heart.into_inner(),
            None => &mut fresh,
        };
        heart.hold(regiment.is_some_and(|regiment| regiment.word == Word::Hold));
        if let Some(was) = muster.as_deref() {
            heart.lost(was.standing.saturating_sub(count.standing), count.of);
        }
        heart.pass(seconds);
        count.falling_back = heart.broken();
        let heart = *heart;
        match muster {
            Some(mut muster) => {
                muster.set_if_neq(count);
            }
            None => {
                commands.entity(band).insert(count);
            }
        }
        if !kept {
            commands.entity(band).insert(heart);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::band::{BandPlugin, InBand};

    fn band_of(app: &mut App, down: usize, up: usize) -> (Entity, Vec<Entity>) {
        let band = app.world_mut().spawn_empty().id();
        let bodies = (0..down + up)
            .map(|n| {
                let mut body = app.world_mut().spawn((InBand(band), Health::full(100)));
                if n < down {
                    body.insert(Downed::at(rareicon_world::WorldTime::default()));
                }
                body.id()
            })
            .collect();
        (band, bodies)
    }

    #[test]
    fn a_band_that_loses_bodies_breaks_on_its_heart_before_half_are_down() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, BandPlugin))
            .add_systems(Update, muster);
        let (band, bodies) = band_of(&mut app, 0, 5);
        app.update();
        assert!(!app.world().get::<Muster>(band).unwrap().falling_back);
        let at = rareicon_world::WorldTime::default();
        for body in &bodies[..2] {
            app.world_mut().entity_mut(*body).insert(Downed::at(at));
        }
        app.update();
        let heart = *app.world().get::<Heart>(band).unwrap();
        assert!(heart.left() < 1.0, "the losses cost no heart");
        for _ in 0..200 {
            app.world_mut()
                .get_mut::<Heart>(band)
                .unwrap()
                .struck_behind();
            app.update();
            if app.world().get::<Muster>(band).unwrap().falling_back {
                return;
            }
        }
        panic!("a band struck from behind never broke");
    }

    #[test]
    fn a_band_that_loses_most_of_itself_falls_back_and_rallies_in_time() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, BandPlugin))
            .add_systems(Update, muster);
        let (band, bodies) = band_of(&mut app, 0, 5);
        app.update();
        let at = rareicon_world::WorldTime::default();
        for body in &bodies[..3] {
            app.world_mut().entity_mut(*body).insert(Downed::at(at));
        }
        app.update();
        let counted = *app.world().get::<Muster>(band).unwrap();
        assert_eq!((counted.standing, counted.of), (2, 5));
        assert!(counted.falling_back);
        for _ in 0..600 {
            app.world_mut().get_mut::<Heart>(band).unwrap().pass(1.0);
            app.update();
            if !app.world().get::<Muster>(band).unwrap().falling_back {
                return;
            }
        }
        panic!("two of five left never rallied");
    }

    #[test]
    fn a_squad_told_to_hold_loses_less_heart_to_the_same_losses() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, BandPlugin))
            .add_systems(Update, muster);
        let (holding, held) = band_of(&mut app, 0, 5);
        let (standing, stood) = band_of(&mut app, 0, 5);
        for (band, word) in [(holding, Word::Hold), (standing, Word::Stand)] {
            let mut regiment = Regiment::raised(0, 0, Vec2::ZERO, Vec2::Y);
            regiment.word = word;
            app.world_mut().entity_mut(band).insert(regiment);
        }
        app.update();
        let at = rareicon_world::WorldTime::default();
        for body in [held[0], held[1], stood[0], stood[1]] {
            app.world_mut().entity_mut(body).insert(Downed::at(at));
        }
        app.update();
        let left = |band| app.world().get::<Heart>(band).unwrap().left();
        assert!(left(holding) > left(standing), "holding spared it nothing");
    }

    fn scout() -> NpcId {
        NpcId(rareicon_world::sheet::NpcId::of("goblin-scout").0)
    }

    #[test]
    fn a_band_starts_with_the_heart_its_bodies_will_gives_it() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, BandPlugin))
            .add_systems(Update, muster);
        let (squad, bodies) = band_of(&mut app, 0, 5);
        for body in &bodies {
            app.world_mut().entity_mut(*body).insert(scout());
        }
        let (nameless, _) = band_of(&mut app, 0, 5);
        app.update();
        let will = rareicon_world::sheet::NpcId::of("goblin-scout")
            .will()
            .expect("a scout's row says its will") as f32;
        let steady = rareicon_world::heart::rule().steady;
        assert!(will < steady, "a scout is as steady as anybody");
        let left = |band| app.world().get::<Heart>(band).unwrap().left();
        assert!(
            (left(squad) - will / steady).abs() < 0.001,
            "{}",
            left(squad)
        );
        assert_eq!(left(nameless), 1.0);
    }

    #[test]
    fn a_party_and_a_squad_fare_alike_under_the_same_losses() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, BandPlugin))
            .add_systems(Update, muster);
        let owner = mmorpg_net::PlayerId(1);
        let mut party = vec![app.world_mut().spawn((owner, Health::full(100))).id()];
        for slot in 0..4 {
            let companion = mmorpg_net::dim2::Companion { owner, slot };
            party.push(
                app.world_mut()
                    .spawn((companion, scout(), Health::full(100)))
                    .id(),
            );
        }
        let (squad, mut ranks) = band_of(&mut app, 0, 5);
        for rank in &ranks[1..] {
            app.world_mut().entity_mut(*rank).insert(scout());
        }
        app.update();
        let band = app.world().get::<InBand>(party[0]).unwrap().0;
        assert!(app.world().get::<crate::band::Party>(band).is_some());
        assert_ne!(band, squad);
        let fared = |app: &App, band| {
            let muster = *app.world().get::<Muster>(band).unwrap();
            let heart = *app.world().get::<Heart>(band).unwrap();
            (muster, heart)
        };
        let at = rareicon_world::WorldTime::default();
        // The leader goes last in a party, as a player is the last to fall.
        party.reverse();
        ranks.reverse();
        for fallen in 0..5 {
            assert_eq!(fared(&app, band), fared(&app, squad), "after {fallen} down");
            for body in [party[fallen], ranks[fallen]] {
                app.world_mut().entity_mut(body).insert(Downed::at(at));
            }
            app.update();
        }
        assert!(fared(&app, band).0.falling_back);
        for _ in 0..600 {
            for band in [band, squad] {
                app.world_mut().get_mut::<Heart>(band).unwrap().pass(1.0);
            }
            app.update();
            assert_eq!(fared(&app, band), fared(&app, squad));
        }
    }
}
