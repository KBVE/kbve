//! The player's rig in every look and set.

use bevy::prelude::*;

use rareicon_world::art::{Compass, Motion};

use crate::actor::adventurer::{self, Body};
use crate::actor::attire::{Garb, Worn};
use crate::actor::fauna::Playing as Clipped;
use crate::actor::memao::{self, CLIPS, Doing, Facing, KINS, Look, MemaoAnim, Set};
use crate::actor::player::{Character, Gait};
use crate::front::Way;
use crate::iso::Sprite;
use crate::museum::{Exhibit, Hall, Shown, Wing, open, plinth};

pub struct PeoplePlugin;

impl Plugin for PeoplePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Way::Museum), raise).add_systems(
            Update,
            (dress_some, play, turn_body)
                .chain()
                .in_set(crate::GameSet::Present)
                .before(memao::refit)
                .run_if(open),
        );
    }
}

/// In the order the pack draws them, which is the order [`Shown::facing`] counts.
pub(super) const FACINGS: [Facing; 4] = [Facing::Front, Facing::Back, Facing::Right, Facing::Left];

/// Each rig's sheets are loaded and repainted when it is dressed, so a wing
/// is dressed a few at a time rather than all on the frame the museum opens.
const DRESSED_A_FRAME: usize = 3;

/// Every doing [`CLIPS`] draws, once, in the order it lists them.
pub(super) fn doings() -> Vec<Doing> {
    let mut doings = Vec::new();
    for (doing, _, _) in CLIPS {
        if !doings.contains(&doing) {
            doings.push(doing);
        }
    }
    doings
}

pub(super) fn clip_names() -> Vec<String> {
    doings()
        .into_iter()
        .map(|doing| format!("{doing:?}").to_lowercase())
        .collect()
}

/// What a figure exhibit is to be dressed in, put on by [`dress_some`].
#[derive(Component)]
pub(super) struct Undressed {
    look: Look,
    kit: Vec<Garb>,
}

/// One figure on its plinth, undressed until [`dress_some`] gets to it.
pub(super) fn figure(exhibit: Exhibit, look: Look, kit: Vec<Garb>, clip: Doing) -> impl Bundle {
    let at = plinth(exhibit.wing, exhibit.n);
    let doings = doings();
    let mut shown = Shown::turning(FACINGS.len() as u8, clip_names());
    shown.clip = doings.iter().position(|was| *was == clip).unwrap_or(0);
    (
        exhibit,
        shown,
        Hall,
        Undressed { look, kit },
        Playing::default(),
        Transform::from_translation(at.extend(crate::scenery::flora::sort_z_at(at.y))),
        Visibility::default(),
    )
}

/// The player is kin 0; each kin after is the player born again as it.
pub(super) fn people() -> Vec<(Exhibit, Look)> {
    KINS.iter()
        .enumerate()
        .map(|(n, kin)| {
            (
                Exhibit {
                    wing: Wing::People,
                    n,
                    name: kin.called.to_string(),
                    slug: kin.called.to_lowercase().replace(' ', "-"),
                    sheet: memao::sheet_path(Set::Main, "Body", 1),
                },
                Look::nth(0).born(n),
            )
        })
        .collect()
}

pub(super) fn stock_kit() -> Vec<Garb> {
    Worn::nth(0).iter().collect()
}

fn raise(
    mut commands: Commands,
    body: Option<Res<Body>>,
    assets: Option<Res<AssetServer>>,
    mut layouts: Option<ResMut<Assets<TextureAtlasLayout>>>,
) {
    for (exhibit, look) in people() {
        commands.spawn(figure(exhibit, look, stock_kit(), Doing::Idle));
    }
    let body = match (body, assets, layouts.as_deref_mut()) {
        (Some(body), ..) => Some(body.clone()),
        (None, Some(assets), Some(layouts)) => {
            let body = Body::load(&assets, layouts);
            commands.insert_resource(body.clone());
            Some(body)
        }
        _ => None,
    };
    if let Some(body) = body {
        let exhibit = eight_way();
        let at = plinth(exhibit.wing, exhibit.n);
        let drawn = EightWay::default();
        commands.spawn((
            adventurer::body(&body, at),
            exhibit,
            Hall,
            drawn.shown(),
            drawn,
        ));
    }
}

/// The eight-way body, after every kin the Memao rig is born as.
fn eight_way() -> Exhibit {
    Exhibit {
        wing: Wing::People,
        n: KINS.len(),
        name: "Adventurer (eight-way)".to_string(),
        slug: "adventurer".to_string(),
        sheet: adventurer::ART.sheet(),
    }
}

/// What the eight-way body is drawn as, in the order [`Shown`] counts them.
#[derive(Component)]
struct EightWay {
    motions: Vec<Motion>,
    facings: Vec<Compass>,
}

impl Default for EightWay {
    fn default() -> Self {
        let motions: Vec<Motion> = adventurer::ART.motions().collect();
        let facings = Compass::EVERY
            .into_iter()
            .filter(|point| {
                motions
                    .iter()
                    .all(|motion| adventurer::ART.drawn(*motion, *point) == *point)
            })
            .collect();
        EightWay { motions, facings }
    }
}

impl EightWay {
    fn shown(&self) -> Shown {
        Shown::turning(
            self.facings.len() as u8,
            self.motions
                .iter()
                .map(|motion| format!("{motion:?}").to_lowercase()),
        )
    }

    fn at(&self, shown: &Shown) -> Option<(Motion, Compass)> {
        Some((
            *self.motions.get(shown.clip)?,
            *self.facings.get(usize::from(shown.facing))?,
        ))
    }
}

/// The clip and facing [`Shown`] asks for, through the cells `fauna` plays.
fn turn_body(mut bodies: Query<(&EightWay, &Shown, &mut Clipped, &mut Sprite), Changed<Shown>>) {
    for (drawn, shown, mut playing, mut sprite) in &mut bodies {
        let Some((motion, point)) = drawn.at(shown) else {
            continue;
        };
        let (clip, flip) = adventurer::cut(motion, point);
        // A turn keeps its place in the clip.
        let at = playing.frame();
        playing.enter(clip, at);
        if sprite.flip_x != flip {
            sprite.flip_x = flip;
        }
    }
}

/// Dressed as `spawn_player` dresses the player, without the `Velocity` that
/// would hand the figure to `memao::decide`.
fn dress_some(mut commands: Commands, waiting: Query<(Entity, &Undressed)>) {
    for (who, undressed) in waiting.iter().take(DRESSED_A_FRAME) {
        let mut worn = Worn::default();
        for garb in &undressed.kit {
            worn.wear(*garb);
        }
        commands.entity(who).remove::<Undressed>().insert((
            Character,
            undressed.look.clone(),
            worn,
        ));
    }
}

/// Where a figure exhibit is in its clip.
#[derive(Component, Default)]
pub(super) struct Playing {
    doing: Option<Doing>,
    step: u32,
    since: f32,
}

/// The rig's own clock and pose, run off [`Shown`] instead of a body's doings.
fn play(
    time: Res<Time>,
    mut figures: Query<(
        &mut Shown,
        &mut Playing,
        &mut MemaoAnim,
        &mut Facing,
        &mut memao::Shown,
    )>,
    mut doings: Local<Vec<Doing>>,
) {
    if doings.is_empty() {
        *doings = self::doings();
    }
    for (mut shown, mut playing, mut anim, mut facing, mut set) in &mut figures {
        let doing = doings.get(shown.clip).copied().unwrap_or(Doing::Idle);
        let turned = FACINGS[usize::from(shown.facing) % FACINGS.len()];
        if playing.doing != Some(doing) {
            *playing = Playing {
                doing: Some(doing),
                ..default()
            };
        }
        let gait = match doing {
            Doing::Run => Gait::Run,
            _ => Gait::Walk,
        };
        let hold = memao::hold_for(doing, Some(&gait));
        if !shown.paused {
            playing.since += time.delta_secs() * shown.speed.max(0.0);
            while playing.since >= hold {
                playing.since -= hold;
                playing.step = playing.step.wrapping_add(1);
            }
        } else if shown.step > 0 {
            playing.step = playing.step.wrapping_add(std::mem::take(&mut shown.step));
        }
        if anim.doing() != Some(doing) || anim.step() != playing.step {
            anim.pose(doing, playing.step);
        }
        if anim.facing != turned {
            anim.facing = turned;
        }
        facing.set_if_neq(turned);
        set.set_if_neq(memao::Shown(memao::clip_for(doing, turned).set));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_clip_the_rig_draws_is_one_to_pick() {
        let names = clip_names();
        assert_eq!(names.len(), doings().len());
        for (doing, facing, clip) in CLIPS {
            assert!(names.contains(&format!("{doing:?}").to_lowercase()));
            assert!(FACINGS.contains(&facing));
            assert_eq!(memao::clip_for(doing, facing), clip);
        }
        assert_eq!(names[0], "idle");
    }

    #[test]
    fn the_first_of_the_people_is_the_player() {
        let people = people();
        assert_eq!(people.len(), KINS.len());
        assert_eq!(people[0].1.kin().called, Look::nth(0).kin().called);
        for (n, (exhibit, _)) in people.iter().enumerate() {
            assert_eq!(exhibit.n, n);
        }
    }

    #[test]
    fn the_eight_way_body_turns_every_way_it_is_drawn() {
        let drawn = EightWay::default();
        let shown = drawn.shown();
        assert_eq!(shown.facings, 8);
        assert_eq!(shown.clips, ["idle", "walk", "run", "pickup"]);
        assert_eq!(eight_way().n, people().len());
    }

    #[test]
    fn a_figure_stands_in_the_clip_it_was_put_up_in() {
        let exhibit = people().remove(0).0;
        let mut app = App::new();
        app.world_mut()
            .spawn(figure(exhibit, Look::nth(0), stock_kit(), Doing::Walk));
        let shown = app
            .world_mut()
            .query::<&Shown>()
            .single(app.world())
            .unwrap()
            .clone();
        assert_eq!(shown.clip_name(), Some("walk"));
        assert_eq!(shown.facings, 4);
    }
}
