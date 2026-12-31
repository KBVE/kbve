//! Every tree drawing, its growth and its seasons.

use bevy::prelude::*;
use rareicon_world::props::{GROWING, SHAPES, Stage, drawing_of, upright};

use crate::front::Way;
use crate::museum::{Exhibit, Focus, Hall, Knob, Shown, Wing, open, plinth};
use crate::scenery::canopy::{Canopies, CanopyMaterial, Form, Paint, season_at};
use crate::scenery::flora::sort_z_at;

pub struct GrovePlugin;

impl Plugin for GrovePlugin {
    fn build(&self, app: &mut App) {
        // In `Update`, not on entering: a museum asked for at launch is
        // entered before `Startup` has built the canopies.
        app.init_resource::<Year>()
            .add_systems(OnExit(Way::Museum), forget)
            .add_systems(
                Update,
                (plant, dress, walk_the_year)
                    .chain()
                    .run_if(open)
                    .run_if(resource_exists::<Canopies>),
            );
    }
}

const SEASON: &str = "season";
const GROWTH: &str = "growth";
const RING: &str = "ring";

/// Through the year, each held where the season reads plainest.
const SEASONS: [(&str, f32); 4] = [
    ("spring", 0.08),
    ("summer", 0.34),
    ("autumn", 0.72),
    ("winter", 0.9),
];
const WALK: usize = SEASONS.len();

/// Seconds a year takes on the walk at speed 1.
const YEAR: f32 = 48.0;

/// A paused walk's step, in seconds of it: one frame of a 48-second year
/// moves no leaf.
const STEP: f32 = 1.0;

/// One shape, drawn at whichever stage its growth knob asks for.
#[derive(Component)]
struct Tree {
    shape: u32,
}

#[derive(Resource, Default)]
struct Year {
    through: f32,
    leading: Option<Entity>,
}

fn knobs() -> Vec<Knob> {
    vec![
        Knob {
            name: SEASON.into(),
            options: SEASONS
                .iter()
                .map(|(name, _)| (*name).into())
                .chain(["walk".into()])
                .collect(),
            at: WALK,
        },
        Knob {
            name: GROWTH.into(),
            options: GROWING
                .iter()
                .map(|stage| format!("{stage:?}").to_lowercase())
                .collect(),
            at: Stage::Mature.step() as usize,
        },
        Knob {
            name: RING.into(),
            options: vec!["off".into(), "on".into()],
            at: 0,
        },
    ]
}

fn exhibit(shape: u32) -> Exhibit {
    let (kind, node) = match upright(shape) {
        true => ("Elm", "elm-tree"),
        false => ("Oak", "oak-tree"),
    };
    Exhibit {
        wing: Wing::Grove,
        n: shape as usize,
        name: format!("{kind} {shape}"),
        slug: format!("{node}/{shape}"),
        sheet: String::new(),
    }
}

fn plant(mut commands: Commands, mut canopies: ResMut<Canopies>, planted: Query<(), With<Tree>>) {
    if !planted.is_empty() {
        return;
    }
    for shape in 0..SHAPES {
        let at = plinth(Wing::Grove, shape as usize);
        canopies.want(drawing_of(shape, Stage::Mature));
        commands.spawn((
            Hall,
            exhibit(shape),
            Shown {
                knobs: knobs(),
                ..Shown::still()
            },
            Tree { shape },
            Transform::from_translation(at.extend(sort_z_at(at.y))),
            Visibility::default(),
        ));
    }
}

/// Each tree's drawing as it lands, and again whenever its slot is given to
/// another drawing: the atlases hold fewer than every stage of every shape.
fn dress(
    mut commands: Commands,
    mut canopies: ResMut<Canopies>,
    trees: Query<(Entity, &Tree, &Shown, Option<&Form>)>,
) {
    for (entity, tree, shown, form) in &trees {
        let stage = GROWING
            .get(shown.knob(GROWTH).unwrap_or(usize::MAX))
            .copied()
            .unwrap_or(Stage::Mature);
        let drawing = drawing_of(tree.shape, stage);
        let Some(held) = canopies.get(drawing) else {
            canopies.want(drawing);
            continue;
        };
        let mesh = match shown.knob(RING) == Some(1) {
            true => &held.ringed,
            false => &held.plain,
        };
        if form.is_none_or(|form| form.0 != *mesh) {
            commands
                .entity(entity)
                .insert((Form(mesh.clone()), Paint(canopies.material.clone())));
        }
    }
}

/// The forest shares one material, so one tree leads the year: the one last
/// focused, since only a focused exhibit is turned.
fn walk_the_year(
    time: Res<Time>,
    focus: Res<Focus>,
    canopies: Res<Canopies>,
    mut year: ResMut<Year>,
    mut trees: Query<(Entity, &mut Shown), With<Tree>>,
    mut materials: ResMut<Assets<CanopyMaterial>>,
) {
    if let Some(focused) = focus.0.filter(|focused| trees.contains(*focused)) {
        year.leading = Some(focused);
    }
    let Some(mut leader) = year
        .leading
        .or_else(|| trees.iter().next().map(|(entity, _)| entity))
        .and_then(|leading| trees.get_mut(leading).ok())
        .map(|(_, shown)| shown)
    else {
        return;
    };
    let season = leader.knob(SEASON).unwrap_or(WALK);
    let ahead = match (leader.paused, leader.step) {
        (false, _) => time.delta_secs() * leader.speed,
        (true, 0) => 0.0,
        (true, steps) => {
            leader.step = 0;
            steps as f32 * STEP
        }
    };
    year.through = (year.through + ahead / YEAR).rem_euclid(1.0);
    let through = SEASONS
        .get(season)
        .map_or(year.through, |(_, through)| *through);
    for (_, mut shown) in &mut trees {
        if shown.knob(SEASON).is_some_and(|at| at != season)
            && let Some(knob) = shown.knobs.iter_mut().find(|knob| knob.name == SEASON)
        {
            knob.at = season;
        }
    }
    let wanted = season_at(through);
    if materials
        .get(&canopies.material)
        .is_some_and(|material| material.season == wanted)
    {
        return;
    }
    if let Some(mut material) = materials.get_mut(&canopies.material) {
        material.season = wanted;
    }
}

/// The world's own year takes the material back on the next frame out.
fn forget(mut year: ResMut<Year>) {
    *year = Year::default();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::platform::collections::HashSet;

    #[test]
    fn every_drawing_is_a_shape_at_a_stage_the_grove_can_show() {
        let shown: HashSet<u32> = (0..SHAPES)
            .flat_map(|shape| GROWING.map(|stage| drawing_of(shape, stage)))
            .collect();
        assert_eq!(shown.len() as u32, rareicon_world::props::DRAWINGS);
        let growth = knobs().into_iter().find(|knob| knob.name == GROWTH);
        assert_eq!(growth.map(|knob| knob.options.len()), Some(GROWING.len()));
    }

    #[test]
    fn no_two_trees_share_a_plinth() {
        let plinths: HashSet<usize> = (0..SHAPES).map(|shape| exhibit(shape).n).collect();
        assert_eq!(plinths.len() as u32, SHAPES);
        assert!(
            Wing::Grove.spacing().x > crate::scenery::tree::CANVAS_WIDTH as f32,
            "the crowns overlap"
        );
    }

    #[test]
    fn the_trees_are_held_at_once() {
        assert!(
            SHAPES <= crate::scenery::canopy::SLOTS,
            "the grove takes back a slot from a tree it shows"
        );
    }
}
