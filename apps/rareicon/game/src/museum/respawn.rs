//! An exhibit whose row was swapped is taken down and raised again by its own
//! wing, with the facing, clip, frame and focus it had.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use crate::actor::fauna::Playing;
use crate::dev::rows::Swapped;
use crate::museum::{Beside, Exhibit, Focus, Shown, Wing};

/// Wings that raise a missing exhibit every frame; the rest raise once on entering.
const RAISED_AGAIN: [Wing; 2] = [Wing::Beasts, Wing::Minions];

pub struct RespawnPlugin;

impl Plugin for RespawnPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Kept>()
            .add_message::<Swapped>()
            .add_systems(Update, take_down.run_if(crate::museum::open))
            // Before the wings read the Shown it puts back.
            .add_systems(PreUpdate, put_back.run_if(crate::museum::open));
    }
}

#[derive(Resource, Default)]
struct Kept {
    shown: HashMap<(Wing, usize), (Shown, Option<u32>)>,
    focus: Option<(Wing, usize)>,
}

/// `minion/risen` is drawn from `npcdb/minion.mdx`.
fn drawn_from(slug: &str, stems: &HashSet<String>) -> bool {
    slug.split('/')
        .next()
        .is_some_and(|row| stems.contains(row))
}

fn take_down(
    mut swapped: MessageReader<Swapped>,
    exhibits: Query<(Entity, &Exhibit, &Shown, Option<&Playing>)>,
    beside: Query<(Entity, &Beside)>,
    mut focus: ResMut<Focus>,
    mut kept: ResMut<Kept>,
    mut commands: Commands,
) {
    let stems: HashSet<String> = swapped
        .read()
        .flat_map(|Swapped(stems)| stems.iter().cloned())
        .collect();
    if stems.is_empty() {
        return;
    }
    for (entity, exhibit, shown, playing) in &exhibits {
        if !RAISED_AGAIN.contains(&exhibit.wing) || !drawn_from(&exhibit.slug, &stems) {
            continue;
        }
        let at = (exhibit.wing, exhibit.n);
        kept.shown
            .insert(at, (shown.clone(), playing.map(Playing::frame)));
        if focus.0 == Some(entity) {
            kept.focus = Some(at);
            focus.0 = None;
        }
        for (part, of) in &beside {
            if of.0 == entity {
                commands.entity(part).despawn();
            }
        }
        commands.entity(entity).despawn();
        info!("museum: {} raised again from its row", exhibit.slug);
    }
}

fn put_back(
    mut raised: Query<(Entity, &Exhibit, &mut Shown, Option<&mut Playing>), Added<Exhibit>>,
    mut focus: ResMut<Focus>,
    mut kept: ResMut<Kept>,
) {
    for (entity, exhibit, mut shown, playing) in &mut raised {
        let at = (exhibit.wing, exhibit.n);
        if kept.focus == Some(at) {
            kept.focus = None;
            focus.0 = Some(entity);
        }
        let Some((was, frame)) = kept.shown.remove(&at) else {
            continue;
        };
        let now = kept_as(&was, &shown);
        shown.set_if_neq(now);
        if let (Some(frame), Some(mut playing)) = (frame, playing) {
            playing.seek(frame);
        }
    }
}

/// `was` as far as the raised exhibit still has it: a row that lost a clip or
/// a facing falls back to its last.
fn kept_as(was: &Shown, raised: &Shown) -> Shown {
    let knobs = raised
        .knobs
        .iter()
        .map(|knob| {
            let mut knob = knob.clone();
            if let Some(at) = was.knob(&knob.name).filter(|at| *at < knob.options.len()) {
                knob.at = at;
            }
            knob
        })
        .collect();
    Shown {
        facing: was.facing.min(raised.facings.saturating_sub(1)),
        clip: was.clip.min(raised.clips.len().saturating_sub(1)),
        speed: was.speed,
        paused: was.paused,
        step: was.step,
        spinning: was.spinning,
        knobs,
        ..raised.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::front::Way;

    fn exhibit(wing: Wing, slug: &str, n: usize) -> Exhibit {
        Exhibit {
            wing,
            n,
            name: slug.into(),
            slug: slug.into(),
            sheet: String::new(),
        }
    }

    #[test]
    fn a_swapped_row_s_exhibit_comes_back_as_it_was_shown() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(Way::Museum)
            .init_resource::<Focus>()
            .add_plugins(RespawnPlugin);
        let shown = Shown {
            facing: 3,
            clip: 1,
            paused: true,
            ..Shown::turning(4, ["idle", "walk"])
        };
        let risen = app
            .world_mut()
            .spawn((exhibit(Wing::Minions, "minion/risen", 1), shown.clone()))
            .id();
        let shade = app.world_mut().spawn(Beside(risen)).id();
        let other = app
            .world_mut()
            .spawn((exhibit(Wing::Beasts, "box-turtle", 2), Shown::still()))
            .id();
        let once = app
            .world_mut()
            .spawn((exhibit(Wing::People, "minion", 0), Shown::still()))
            .id();
        app.world_mut().resource_mut::<Focus>().0 = Some(risen);
        app.update();

        app.world_mut()
            .write_message(Swapped(vec!["minion".into()]));
        app.update();
        assert!(app.world().get_entity(risen).is_err());
        assert!(
            app.world().get_entity(shade).is_err(),
            "its shade went with it"
        );
        assert!(app.world().get_entity(other).is_ok());
        assert!(
            app.world().get_entity(once).is_ok(),
            "a wing that raises once keeps its exhibit"
        );

        let again = app
            .world_mut()
            .spawn((
                exhibit(Wing::Minions, "minion/risen", 1),
                Shown::turning(4, ["idle", "walk"]),
            ))
            .id();
        app.update();
        assert_eq!(app.world().get::<Shown>(again), Some(&shown));
        assert_eq!(app.world().resource::<Focus>().0, Some(again));
    }

    #[test]
    fn a_row_that_lost_a_clip_falls_back_to_its_last() {
        let was = Shown {
            clip: 4,
            facing: 7,
            ..Shown::turning(8, ["a", "b", "c", "d", "e"])
        };
        let now = kept_as(&was, &Shown::turning(4, ["a", "b"]));
        assert_eq!((now.clip, now.facing), (1, 3));
    }
}
