//! The places of `docs/mapdb` each player comes into, reported for quests:
//! and one they are in already, when a step that wants it opens.

use std::time::Duration;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use lightyear::prelude::ControlledBy;
use mmorpg_net::PlayerId;
use mmorpg_net::dim2::{Companion, Position, Storey};
use rareicon_world::chunk::world_to_tile;
use rareicon_world::quests::{self, Deed, Underway};
use rareicon_world::settlement::settlements;

use crate::quests::Journals;

const LOOKS_EVERY: Duration = Duration::from_secs(1);

pub struct VisitsPlugin;

impl Plugin for VisitsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Asks(asks))
            .add_systems(Update, visit.run_if(on_timer(LOOKS_EVERY)));
    }
}

/// Whether each objective of the step a quest is on counts a deed, and how
/// many it wants.
#[derive(Resource)]
struct Asks(fn(&Underway, &Deed) -> Vec<(bool, u32)>);

fn asks(open: &Underway, deed: &Deed) -> Vec<(bool, u32)> {
    quests::quest(&open.quest)
        .and_then(|quest| quest.steps.get(usize::from(open.step)))
        .map_or_else(Vec::new, |step| {
            step.objectives
                .iter()
                .map(|objective| {
                    let need = objective.required_amount.max(1) as u32;
                    (quests::counts(objective, deed) > 0, need)
                })
                .collect()
        })
}

/// A player at the last look: the places they were in, and the step each of
/// their quests was on.
#[derive(Default)]
struct Seen {
    places: Vec<usize>,
    steps: Vec<(String, u16)>,
}

impl Seen {
    /// Whether a step of `open` begun since counts `deed`. Not while an older
    /// one does: it heard of this visit, and would count it twice.
    fn begun(&self, open: &[Underway], deed: &Deed, asks: &Asks) -> bool {
        let mut begun = false;
        for quest in open {
            let old = self
                .steps
                .iter()
                .any(|(slug, step)| *slug == quest.quest && *step == quest.step);
            for ((counts, need), have) in (asks.0)(quest, deed).into_iter().zip(&quest.counts) {
                if !counts || *have >= need {
                    continue;
                }
                if old || *have > 0 {
                    return false;
                }
                begun = true;
            }
        }
        begun
    }
}

type Visitor = (
    Entity,
    &'static PlayerId,
    &'static ControlledBy,
    &'static Position,
    Option<&'static Storey>,
);

/// Each place a player was not in at the last look, or that a step begun since
/// wants. One flown over aboard an airship is not come into.
fn visit(
    mut seen: Local<HashMap<Entity, Seen>>,
    asks: Res<Asks>,
    journals: Option<Res<Journals>>,
    players: Query<Visitor, Without<Companion>>,
    mut did: crate::quests::Tell,
) {
    let mut was = std::mem::take(&mut *seen);
    for (body, id, by, at, storey) in &players {
        if storey == Some(&Storey::ABOARD) {
            continue;
        }
        let before = was.remove(&body).unwrap_or_default();
        let open: &[Underway] = journals
            .as_deref()
            .and_then(|journals| journals.0.get(&id.0))
            .map_or(&[], |journal| &journal.open);
        let mut places = Vec::new();
        let tile = world_to_tile(at.0);
        for (nth, place) in settlements().iter().enumerate() {
            if !place.within(tile) {
                continue;
            }
            places.push(nth);
            let visited = Deed::Visited(place.slug.clone());
            if !before.places.contains(&nth) || before.begun(open, &visited, &asks) {
                crate::quests::tell(&mut did, by.owner, visited);
            }
        }
        let steps = open
            .iter()
            .map(|open| (open.quest.clone(), open.step))
            .collect();
        seen.insert(body, Seen { places, steps });
    }
}

#[cfg(test)]
mod tests {
    use bevy::time::TimeUpdateStrategy;
    use rareicon_world::TILE_SIZE;

    use super::*;
    use crate::quests::Did;

    fn world() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, VisitsPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(LOOKS_EVERY / 4))
            .add_message::<Did>();
        app
    }

    fn rareford() -> Vec2 {
        let row = settlements()
            .iter()
            .find(|row| row.slug == "rareford")
            .expect("a row for rareford");
        (row.origin.as_vec2() + row.extent.as_vec2() / 2.0) * TILE_SIZE as f32
    }

    /// West of every place's reach.
    fn wilds() -> Vec2 {
        let west = settlements().iter().map(|row| row.origin.x).min().unwrap();
        Vec2::new((west - 8) as f32, 0.0) * TILE_SIZE as f32
    }

    fn player(app: &mut App, at: Vec2) -> (Entity, Entity) {
        let link = app.world_mut().spawn_empty().id();
        let by = ControlledBy {
            owner: link,
            lifetime: default(),
        };
        let body = app.world_mut().spawn((PlayerId(1), by, Position(at))).id();
        (link, body)
    }

    /// What was told over a few looks with `body` stood `at`.
    fn stood(app: &mut App, body: Entity, at: Vec2) -> Vec<(Entity, Deed)> {
        app.world_mut().get_mut::<Position>(body).unwrap().0 = at;
        let mut told = Vec::new();
        for _ in 0..13 {
            app.update();
            let mut did = app.world_mut().resource_mut::<Messages<Did>>();
            told.extend(did.drain().map(|did| (did.link, did.deed)));
        }
        told
    }

    #[test]
    fn a_place_is_told_on_each_coming_in_and_not_on_staying() {
        let mut app = world();
        let (link, body) = player(&mut app, wilds());
        let come = vec![(link, Deed::Visited("rareford".into()))];
        assert!(stood(&mut app, body, wilds()).is_empty());
        assert_eq!(stood(&mut app, body, rareford()), come);
        assert!(stood(&mut app, body, rareford()).is_empty(), "told twice");
        assert!(stood(&mut app, body, wilds()).is_empty());
        assert_eq!(stood(&mut app, body, rareford()), come);
    }

    /// Step 1 of any quest wants rareford once; step 2, twice.
    fn wants(open: &Underway, deed: &Deed) -> Vec<(bool, u32)> {
        let here = *deed == Deed::Visited("rareford".into());
        match open.step {
            1 | 2 => vec![(here, u32::from(open.step))],
            _ => vec![(false, 1)],
        }
    }

    fn on_step(app: &mut App, quests: &[(&str, u16, u32)]) {
        let open = quests
            .iter()
            .map(|(quest, step, have)| Underway {
                quest: quest.to_string(),
                step: *step,
                counts: vec![*have],
            })
            .collect();
        let mut journals = app.world_mut().resource_mut::<Journals>();
        journals.0.entry(1).or_default().open = open;
    }

    #[test]
    fn a_step_begun_in_the_place_it_wants_is_told_once() {
        let mut app = world();
        app.init_resource::<Journals>().insert_resource(Asks(wants));
        let (link, body) = player(&mut app, wilds());
        let come = vec![(link, Deed::Visited("rareford".into()))];
        on_step(&mut app, &[("tour", 0, 0)]);
        assert_eq!(stood(&mut app, body, rareford()), come);

        on_step(&mut app, &[("tour", 1, 0)]);
        assert_eq!(stood(&mut app, body, rareford()), come);
        assert!(stood(&mut app, body, rareford()).is_empty(), "told twice");

        on_step(&mut app, &[("tour", 1, 0), ("errand", 0, 0)]);
        assert!(
            stood(&mut app, body, rareford()).is_empty(),
            "another step's beginning told it"
        );
    }

    #[test]
    fn a_quest_taken_in_the_place_it_wants_is_told() {
        let mut app = world();
        app.init_resource::<Journals>().insert_resource(Asks(wants));
        let (link, body) = player(&mut app, wilds());
        let come = vec![(link, Deed::Visited("rareford".into()))];
        assert_eq!(stood(&mut app, body, rareford()), come);
        on_step(&mut app, &[("tour", 1, 0)]);
        assert_eq!(stood(&mut app, body, rareford()), come);
    }

    #[test]
    fn one_visit_is_not_counted_twice_by_a_step_begun_beside_another() {
        let mut app = world();
        app.init_resource::<Journals>().insert_resource(Asks(wants));
        let (_, body) = player(&mut app, wilds());
        on_step(&mut app, &[("twice", 2, 0)]);
        assert_eq!(stood(&mut app, body, rareford()).len(), 1);
        on_step(&mut app, &[("twice", 2, 1), ("tour", 1, 0)]);
        assert!(stood(&mut app, body, rareford()).is_empty());
    }

    #[test]
    fn a_place_flown_over_is_not_come_into() {
        let mut app = world();
        let (link, body) = player(&mut app, wilds());
        app.world_mut().entity_mut(body).insert(Storey::ABOARD);
        assert!(stood(&mut app, body, rareford()).is_empty());
        app.world_mut().entity_mut(body).insert(Storey::GROUND);
        let come = vec![(link, Deed::Visited("rareford".into()))];
        assert_eq!(stood(&mut app, body, rareford()), come);
    }

    #[test]
    fn only_a_players_own_body_comes_into_a_place() {
        let mut app = world();
        let (_, body) = player(&mut app, wilds());
        app.world_mut().entity_mut(body).insert(Companion {
            owner: PlayerId(1),
            slot: 1,
        });
        assert!(stood(&mut app, body, rareford()).is_empty());
    }
}
