//! A figure that wears anything is unseen until it has all of it on: its
//! body comes in before its clothes.

use bevy::prelude::*;

use crate::actors::model::Worn;
use crate::items::gear::{Clothed, Wears};

/// Seconds it is waited for before it is seen as it is: a piece not found
/// never comes.
const LATE: f32 = 12.0;

pub struct DressedPlugin;

impl Plugin for DressedPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (seen, hide).chain());
    }
}

/// On a figure whose model is hidden till it is dressed.
#[derive(Component)]
struct Undressed {
    model: Entity,
    since: f32,
}

/// On a figure seen dressed: the model it was seen as.
#[derive(Component)]
struct SeenAs(Entity);

type Fresh = (Without<Undressed>, Or<(Changed<Worn>, Added<Wears>)>);

/// A model newly worn.
fn hide(
    mut commands: Commands,
    time: Res<Time<Real>>,
    figures: Query<(Entity, &Worn, &Wears, Option<&SeenAs>), Fresh>,
) {
    for (figure, worn, wears, seen) in &figures {
        if wears.0.is_empty() || seen.is_some_and(|seen| seen.0 == worn.model) {
            continue;
        }
        commands.entity(worn.model).try_insert(Visibility::Hidden);
        commands.entity(figure).insert(Undressed {
            model: worn.model,
            since: time.elapsed_secs(),
        });
    }
}

fn seen(
    mut commands: Commands,
    time: Res<Time<Real>>,
    figures: Query<(Entity, &Undressed, Has<Clothed>)>,
) {
    for (figure, undressed, clothed) in &figures {
        if clothed || time.elapsed_secs() - undressed.since > LATE {
            commands
                .entity(undressed.model)
                .try_insert(Visibility::Inherited);
            commands
                .entity(figure)
                .remove::<Undressed>()
                .insert(SeenAs(undressed.model));
        }
    }
}
