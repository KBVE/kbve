//! What a caster raises.

use crate::iso::Sprite;
use bevy::prelude::*;
use rareicon_world::art::{Motion, Play};

use crate::actor::fauna::art::Rig;
use crate::actor::fauna::{Clip, Playing};
use crate::actor::memao::Facing;
use crate::actor::minion::{self, Minions, RawEris, Risen, RisenArt};
use crate::actor::summoning::{self, ACTS, AgisArt};
use crate::museum::paced;
use crate::museum::{Exhibit, Hall, Knob, Shown, Wing, plinth};
use crate::world::terrain::Footing;

pub struct MinionsPlugin;

impl Plugin for MinionsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (raise, (show, recolour), loom)
                .chain()
                .run_if(crate::museum::open),
        );
    }
}

/// The knob that says whose ground a minion was raised from.
const GROUND: &str = "ground";

/// A minion takes its colours from the ground it rose out of; on a plinth it
/// stands on grass until the knob says otherwise.
const STANDS_ON: Footing = Footing::Grass;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Raised {
    Golem,
    Risen,
}

impl Raised {
    fn rig(self) -> Rig {
        match self {
            Raised::Golem => Rig::of("minion"),
            Raised::Risen => Rig::form("minion", "risen"),
        }
    }

    /// Mirrors are baked into the minion's atlases, so nothing here flips.
    fn clip(self, motion: Motion, facing: Facing) -> Clip {
        let clip = match self {
            Raised::Golem => minion::clip(motion, facing),
            Raised::Risen => minion::risen_clip(motion, facing),
        };
        let play = match clip.play {
            Play::Once => Play::Loop,
            play => play,
        };
        Clip { play, ..clip }
    }

    fn name(self) -> &'static str {
        match self {
            Raised::Golem => "Golem",
            Raised::Risen => "Risen",
        }
    }

    fn slug(self) -> &'static str {
        match self {
            Raised::Golem => "minion",
            Raised::Risen => "minion/risen",
        }
    }
}

/// Where each stands, west to east; Agis after the two he raises.
const RAISED: [Raised; 2] = [Raised::Golem, Raised::Risen];
const AGIS: usize = RAISED.len();

#[derive(Component)]
struct Drawn {
    raised: Raised,
    motions: Vec<Motion>,
    ground: Footing,
}

#[derive(Component)]
struct Figure {
    act: usize,
    step: u32,
    timer: Timer,
}

fn named(motion: Motion) -> String {
    format!("{motion:?}").to_lowercase()
}

fn grounds() -> Knob {
    Knob {
        name: GROUND.to_string(),
        options: Footing::ALL
            .iter()
            .map(|kind| kind.name().to_string())
            .collect(),
        at: Footing::ALL
            .iter()
            .position(|kind| *kind == STANDS_ON)
            .unwrap_or(0),
    }
}

fn exhibit(n: usize, name: &str, slug: &str, sheet: String) -> Exhibit {
    Exhibit {
        wing: Wing::Minions,
        n,
        name: name.to_string(),
        slug: slug.to_string(),
        sheet,
    }
}

/// Every sheet his acts are cut from, once each: the rising is the giving run
/// backwards.
fn sheets() -> String {
    let mut files: Vec<&str> = ACTS.iter().map(|act| act.file()).collect();
    files.dedup();
    files.join(", ")
}

fn stands(at: Vec2) -> Vec3 {
    at.extend(crate::scenery::flora::sort_z_at(at.y))
}

fn shown_for(raised: Raised) -> Shown {
    Shown {
        knobs: vec![grounds()],
        ..Shown::turning(
            minion::FACING_ORDER.len() as u8,
            raised.rig().motions().map(named),
        )
    }
}

fn raise(
    mut commands: Commands,
    minions: Option<Res<Minions>>,
    raw: Option<Res<RawEris>>,
    risen: Option<ResMut<RisenArt>>,
    agis: Option<Res<AgisArt>>,
    mut images: ResMut<Assets<Image>>,
    standing: Query<&Exhibit>,
) {
    let up = |n: usize| {
        standing
            .iter()
            .any(|exhibit| exhibit.wing == Wing::Minions && exhibit.n == n)
    };
    let first = |raised: Raised| {
        raised.clip(
            raised.rig().motions().next().expect("a minion moves"),
            Facing::Front,
        )
    };

    if let Some(minions) = minions.as_deref()
        && !up(0)
    {
        let raised = Raised::Golem;
        commands.spawn((
            minion::golem(minions, STANDS_ON, first(raised), plinth(Wing::Minions, 0)),
            Hall,
            exhibit(
                0,
                raised.name(),
                raised.slug(),
                raised.rig().sheets().join(", "),
            ),
            shown_for(raised),
            Drawn {
                raised,
                motions: raised.rig().motions().collect(),
                ground: STANDS_ON,
            },
        ));
    }

    if let (Some(raw), Some(mut art)) = (raw, risen)
        && !up(1)
        && let Risen::Sheet(sheet) = minion::risen_sheet(&raw, &mut art, &mut images, STANDS_ON)
    {
        let raised = Raised::Risen;
        commands.spawn((
            minion::risen(&art, sheet, first(raised), plinth(Wing::Minions, 1)),
            Hall,
            exhibit(
                1,
                raised.name(),
                raised.slug(),
                raised.rig().sheets().join(", "),
            ),
            shown_for(raised),
            Drawn {
                raised,
                motions: raised.rig().motions().collect(),
                ground: STANDS_ON,
            },
        ));
    }

    if let Some(agis) = agis.as_deref()
        && !up(AGIS)
    {
        let act = ACTS[0];
        let (image, layout) = agis.of(act);
        commands.spawn((
            Sprite {
                image: image.clone(),
                texture_atlas: Some(TextureAtlas {
                    layout: layout.clone(),
                    index: act.cell(0),
                }),
                ..default()
            },
            summoning::feet_anchor(),
            crate::iso::Overhangs,
            Transform::from_translation(stands(plinth(Wing::Minions, AGIS)))
                .with_scale(Vec3::splat(summoning::LOOM)),
            Hall,
            exhibit(AGIS, "Agis", "agis", sheets()),
            Shown::turning(1, ACTS.map(|act| format!("{act:?}").to_lowercase())),
            Figure {
                act: 0,
                step: 0,
                timer: Timer::from_seconds(summoning::AFTER_HOLD, TimerMode::Repeating),
            },
        ));
    }
}

/// The clip and facing [`Shown`] asks for, keeping its place in the clip.
fn show(mut minions: Query<(&Drawn, &Shown, &mut Playing), Changed<Shown>>) {
    for (drawn, shown, mut playing) in &mut minions {
        let (Some(motion), Some(facing)) = (
            drawn.motions.get(shown.clip),
            minion::FACING_ORDER.get(usize::from(shown.facing)),
        ) else {
            continue;
        };
        let at = playing.frame();
        playing.enter(drawn.raised.clip(*motion, *facing), at);
    }
}

/// The ground knob, through the same swap the world makes under a caster.
fn recolour(
    raw: Option<Res<RawEris>>,
    mut risen: Option<ResMut<RisenArt>>,
    mut images: ResMut<Assets<Image>>,
    mut minions: Query<(&mut Drawn, &Shown, &mut Playing, &mut Sprite)>,
) {
    for (mut drawn, shown, mut playing, mut sprite) in &mut minions {
        let Some(ground) = shown.knob(GROUND).and_then(|at| Footing::ALL.get(at)) else {
            continue;
        };
        if drawn.ground == *ground {
            continue;
        }
        match drawn.raised {
            Raised::Golem => playing.shift(minion::cells(*ground)),
            Raised::Risen => {
                let (Some(raw), Some(art)) = (raw.as_deref(), risen.as_deref_mut()) else {
                    continue;
                };
                let Risen::Sheet(sheet) = minion::risen_sheet(raw, art, &mut images, *ground)
                else {
                    continue;
                };
                sprite.image = sheet;
            }
        }
        drawn.ground = *ground;
    }
}

/// Agis is a film of acts rather than a rig, stepped as `summoning::loom`
/// steps him.
fn loom(
    time: Res<Time>,
    art: Option<Res<AgisArt>>,
    mut figures: Query<(&mut Figure, &mut Shown, &mut Sprite)>,
) {
    let Some(art) = art else {
        return;
    };
    for (mut figure, mut shown, mut sprite) in &mut figures {
        let Some(act) = ACTS.get(shown.clip).copied() else {
            continue;
        };
        if figure.act != shown.clip {
            figure.act = shown.clip;
            figure.step = 0;
            let (image, layout) = art.of(act);
            sprite.image = image.clone();
            sprite.texture_atlas = Some(TextureAtlas {
                layout: layout.clone(),
                index: act.cell(0),
            });
        }
        let ran = paced(&mut shown, time.delta(), summoning::AFTER_HOLD);
        if !figure.timer.tick(ran).just_finished() {
            continue;
        }
        figure.step = (figure.step + 1) % act.frames().max(1);
        let cell = act.cell(figure.step);
        if let Some(atlas) = sprite.texture_atlas.as_mut() {
            atlas.index = cell;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_minion_plays_every_motion_its_row_draws_every_way() {
        for raised in RAISED {
            let shown = shown_for(raised);
            assert_eq!(shown.facings, 4);
            for (clip, motion) in shown.clips.iter().zip(raised.rig().motions()) {
                assert_eq!(*clip, named(motion));
                for facing in minion::FACING_ORDER {
                    assert_ne!(raised.clip(motion, facing).play, Play::Once);
                }
            }
            assert_eq!(
                shown.knob(GROUND),
                Footing::ALL.iter().position(|kind| *kind == STANDS_ON)
            );
        }
    }
}
