//! What a click can use (a chair, the hob, a loose thing) is outlined under
//! the cursor and labelled with its name, the landmark it is in and how far.
//! So is whoever or whatever there can be talked to or opened, by what a
//! click or its key will do, and each in reach is tagged with its key.
//! `RENTEARTH_HOVER=<x,y>` puts the cursor at that pixel, for a shot to show.

use std::borrow::Cow;

use bevy::camera::primitives::Aabb;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::{Landmark, landmark_at};
use crate::actors::act::{Act, Hints, KEYS};
use crate::actors::camera::Eye;
use crate::actors::people::talk::Says;
use crate::actors::select::Through;
use crate::places::solid::Solids;
use crate::ui::{self, EDGE, FAINT, Framed, INK, PLATE, Said};

pub struct HoverPlugin;

impl Plugin for HoverPlugin {
    fn build(&self, app: &mut App) {
        app.insert_gizmo_config(
            HoverLines,
            GizmoConfig {
                // Drawn over what stands in front: the whole box shows, not
                // the edges no wall happens to hide.
                depth_bias: -1.0,
                line: GizmoLineConfig {
                    width: 2.0,
                    ..default()
                },
                ..default()
            },
        )
        .init_resource::<Hover>()
        .add_systems(
            Update,
            (aim, outline, label)
                .chain()
                .after(crate::base::Phase::Pick)
                .run_if(crate::tools::views::in_play),
        )
        .add_systems(
            PostUpdate,
            (
                tag.run_if(crate::tools::views::in_play),
                untag.run_if(not(crate::tools::views::in_play)),
            )
                .after(crate::base::Phase::Framed)
                .before(bevy::ui::UiSystems::Layout),
        );
    }
}

/// The outline's own lines, drawn on top.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct HoverLines;

const OUTLINE: Color = Color::srgb(1.0, 0.55, 0.15);

/// Metres over a person's feet, and a store's middle, its key's tag stands.
const OVER_HEAD: f32 = 2.05;
const OVER_STORE: f32 = 0.9;

/// The piece under the cursor, if any.
#[derive(Resource, Default, Debug)]
pub struct Hover(pub Option<Hovered>);

#[derive(Debug, Clone)]
pub struct Hovered {
    pub placed: Entity,
    pub name: String,
    /// Where the ray struck it in the world, and how far from the player that is.
    pub at: Vec3,
    pub distance: f32,
    /// The landmark it stands in, by name.
    pub landmark: Option<String>,
    /// Its bounds in its own frame: drawn around it.
    bounds: Option<(Vec3, Vec3)>,
}

/// The piece under the cursor, as `select::point` found it.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn aim(
    buttons: Res<ButtonInput<MouseButton>>,
    pointed: Res<crate::actors::select::Pointed>,
    usable: Query<(&crate::actors::select::Usable, &GlobalTransform)>,
    parents: Query<&ChildOf>,
    landmarks: Query<&Landmark>,
    (children, meshes): (Query<&Children>, Query<(&Aabb, &GlobalTransform)>),
    (pilots, player, bag): (
        Query<(), With<crate::craft::ship::Aboard>>,
        Query<&GlobalTransform, With<crate::actors::people::Player>>,
        Option<Res<crate::ui::inventory::Open>>,
    ),
    mut hover: ResMut<Hover>,
) {
    let found = (|| {
        // Piloting, the cursor is locked and the mouse flies the ship; with
        // the bag's screen up, the pointer is its.
        if buttons.get_pressed().next().is_some()
            || !pilots.is_empty()
            || bag.is_some_and(|bag| bag.0)
        {
            return None;
        }
        let prop = pointed.0?;
        let up = parents.get(prop.piece).ok().map(ChildOf::parent);
        let thing = [Some(prop.piece), up]
            .into_iter()
            .flatten()
            .find(|e| usable.contains(*e))?;
        let (name, frame) = usable.get(thing).ok()?;
        let off = (player.single()).map_or(prop.distance, |at| at.translation().distance(prop.at));
        Some((thing, name.0.as_str(), prop.at, off, *frame))
    })();
    let Some((entity, name, at, distance, frame)) = found else {
        if hover.0.is_some() {
            hover.0 = None;
        }
        return;
    };
    // The same piece as last frame: only where the ray struck moves.
    if let Some(last) = hover.0.as_mut()
        && last.placed == entity
    {
        last.at = at;
        last.distance = distance;
        return;
    }
    hover.0 = Some(Hovered {
        placed: entity,
        name: name.to_owned(),
        at,
        distance,
        landmark: landmark_at(at, &landmarks).map(|l| l.name),
        bounds: bounds(entity, frame, &children, &meshes),
    });
}

/// A placement's bounds in its own frame: every mesh under it (each LOD
/// alike), its box's corners brought into the placement's frame.
fn bounds(
    entity: Entity,
    frame: GlobalTransform,
    children: &Query<&Children>,
    meshes: &Query<(&Aabb, &GlobalTransform)>,
) -> Option<(Vec3, Vec3)> {
    let into = frame.affine().inverse();
    let mut low = Vec3::splat(f32::MAX);
    let mut high = Vec3::splat(f32::MIN);
    for part in children.iter_descendants(entity) {
        let Ok((aabb, at)) = meshes.get(part) else {
            continue;
        };
        let (c, h) = (Vec3::from(aabb.center), Vec3::from(aabb.half_extents));
        for i in 0..8 {
            let sign = Vec3::new(
                if i & 1 == 0 { -1.0 } else { 1.0 },
                if i & 2 == 0 { -1.0 } else { 1.0 },
                if i & 4 == 0 { -1.0 } else { 1.0 },
            );
            let local = into.transform_point3(at.transform_point(c + h * sign));
            low = low.min(local);
            high = high.max(local);
        }
    }
    (low.x <= high.x).then_some((low, high))
}

/// The hovered piece outlined, as its own frame turns it.
fn outline(hover: Res<Hover>, placed: Query<&GlobalTransform>, mut gizmos: Gizmos<HoverLines>) {
    let Some(hovered) = &hover.0 else {
        return;
    };
    let (Some((low, high)), Ok(frame)) = (hovered.bounds, placed.get(hovered.placed)) else {
        return;
    };
    let size = (high - low).max(Vec3::splat(0.01));
    let box_in_piece = Transform::from_translation((low + high) * 0.5).with_scale(size);
    gizmos.cube(frame.mul_transform(box_in_piece), OUTLINE);
}

#[derive(Component)]
struct Label;
#[derive(Component)]
struct LabelName;
#[derive(Component)]
struct LabelMore;

/// The label by the cursor: what a click or a key will do with what is
/// there, or the piece's name, then where it stands and how far off. On the eye, as the HUD is, so a shot shows it.
#[allow(clippy::too_many_arguments)]
fn label(
    mut commands: Commands,
    hover: Res<Hover>,
    hints: Res<Hints>,
    buttons: Res<ButtonInput<MouseButton>>,
    window: Query<&Window, With<PrimaryWindow>>,
    eye: Query<Entity, With<Eye>>,
    mut shown: Query<(&mut Node, &mut Visibility), With<Label>>,
    mut name: Query<&mut Text, (With<LabelName>, Without<LabelMore>)>,
    mut more: Query<&mut Text, (With<LabelMore>, Without<LabelName>)>,
) {
    let Ok((mut node, mut visibility)) = shown.single_mut() else {
        let Ok(eye) = eye.single() else {
            return;
        };
        let label = commands
            .spawn((
                Label,
                Through,
                UiTargetCamera(eye),
                GlobalZIndex(90),
                Visibility::Hidden,
                Node {
                    position_type: PositionType::Absolute,
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::axes(ui::px(14.0), ui::px(6.0)),
                    ..default()
                },
                children![
                    (LabelName, ui::heading("", 17.0, INK)),
                    (LabelMore, ui::heading("", 13.0, FAINT)),
                ],
            ))
            .id();
        ui::frame(&mut commands, label, Framed::new(PLATE, EDGE));
        return;
    };
    let at = window.single().ok().and_then(crate::actors::select::cursor);
    // A button held is turning the view or about to let go of a click.
    let hint = (hints.under.as_ref()).filter(|_| buttons.get_pressed().next().is_none());
    let says = match (hint, &hover.0) {
        (Some(hint), _) => match &hint.name {
            Some(name) => Some((name.as_str(), Cow::from(&hint.does))),
            None => Some((hint.does.as_str(), Cow::from(""))),
        },
        (None, Some(hovered)) => Some((
            hovered.name.as_str(),
            match &hovered.landmark {
                Some(landmark) => format!("{landmark}, {:.0} m", hovered.distance),
                None => format!("{:.0} m", hovered.distance),
            }
            .into(),
        )),
        (None, None) => None,
    };
    let (Some((named, where_)), Some(at)) = (says, at) else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    visibility.set_if_neq(Visibility::Inherited);
    crate::ui::moved(&mut node, at.x + 18.0, at.y + 18.0, None);
    for mut text in &mut name {
        if text.0 != named {
            text.0 = named.to_owned();
        }
    }
    for mut text in &mut more {
        if text.0 != *where_ {
            text.0 = where_.to_string();
        }
    }
}

/// Over a thing in reach, the key that acts on it: one for each of [`KEYS`].
#[derive(Component)]
struct Tag {
    key: usize,
    /// What it says the key does, and the row it says it on.
    said: Option<(Act, Entity)>,
}

/// How far the eye may be from a thing for its tag to be read.
const TAGGED: f32 = 16.0;
/// A sight line stops this short of the thing, off whatever it is made of.
const SHORT: f32 = 0.4;

/// Each thing in reach tagged with its key, until it is talking.
#[allow(clippy::type_complexity)]
fn tag(
    mut commands: Commands,
    hints: Res<Hints>,
    eye: Query<(Entity, &Camera, &Transform), With<Eye>>,
    places: Query<(&GlobalTransform, Has<Says>)>,
    solids: Solids,
    prompts: Query<(), With<crate::ui::story::panel::Prompt>>,
    mut tags: Query<(Entity, &mut Tag, &mut Node, &mut Visibility, &ComputedNode)>,
) {
    let Ok((seer, camera, eye)) = eye.single() else {
        return;
    };
    let from = &GlobalTransform::from(*eye);
    if tags.is_empty() {
        if hints.keyed.is_empty() {
            return;
        }
        for key in 0..KEYS.len() {
            let tag = commands
                .spawn((
                    Tag { key, said: None },
                    (Through, UiTargetCamera(seer), GlobalZIndex(50)),
                    Visibility::Hidden,
                    Node {
                        position_type: PositionType::Absolute,
                        padding: UiRect::axes(ui::px(10.0), ui::px(5.0)),
                        ..default()
                    },
                ))
                .id();
            ui::frame(&mut commands, tag, Framed::new(PLATE, EDGE));
        }
        return;
    }
    for (entity, mut tag, mut node, mut seen, laid) in &mut tags {
        let on_screen = || {
            let hint = (hints.keyed.iter()).find(|hint| hint.key == tag.key)?;
            let (at, talking) = places.get(hint.entity).ok()?;
            // The story's own prompt names them, and its key.
            if matches!(hint.act, Act::Talk | Act::Story) && !prompts.is_empty() {
                return None;
            }
            let over = match hint.act {
                Act::Open => OVER_STORE,
                _ => OVER_HEAD,
            };
            let at = at.translation() + Vec3::Y * over;
            let way = at - eye.translation;
            let off = way.length();
            if talking || off > TAGGED {
                return None;
            }
            let short = eye.translation + way * ((off - SHORT).max(0.0) / off.max(SHORT));
            if solids.between(eye.translation, short) {
                return None;
            }
            let at = camera.world_to_viewport(from, at).ok()?;
            Some((hint.act, at))
        };
        let Some((act, at)) = on_screen() else {
            seen.set_if_neq(Visibility::Hidden);
            continue;
        };
        if tag.said.is_none_or(|(said, _)| said != act) {
            if let Some((_, row)) = tag.said.take() {
                commands.entity(row).despawn();
            }
            if let Some(word) = act.word() {
                let pair = (Said::plain(KEYS[tag.key].1), Said::key(word));
                let row = ui::key(&mut commands, entity, pair, ui::scale() * 1.2);
                tag.said = Some((act, row));
            }
            continue;
        }
        let size = laid.size() * laid.inverse_scale_factor();
        crate::ui::moved(&mut node, at.x - size.x / 2.0, at.y - size.y, None);
        seen.set_if_neq(Visibility::Inherited);
    }
}

/// None is read out of play, where the eye is anywhere.
fn untag(mut tags: Query<&mut Visibility, With<Tag>>) {
    for mut seen in &mut tags {
        seen.set_if_neq(Visibility::Hidden);
    }
}

/// A piece's name as a person reads it: `city_buildings__sm_building_08`
/// is "Building 08", a material variant's hash and the mesh prefix gone.
pub fn title(piece: &str) -> String {
    let parts: Vec<&str> = piece.split("__").collect();
    let variant = |p: &&str| {
        p.len() == 7 && p.starts_with('v') && p[1..].chars().all(|c| c.is_ascii_hexdigit())
    };
    let mesh = parts
        .iter()
        .rev()
        .find(|p| !variant(p))
        .copied()
        .unwrap_or(piece);
    let mesh = ["sm_", "SM_", "s_"]
        .iter()
        .find_map(|prefix| mesh.strip_prefix(prefix))
        .unwrap_or(mesh);
    mesh.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|first| first.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_reads_as_its_mesh() {
        assert_eq!(title("city_buildings__sm_building_08"), "Building 08");
        assert_eq!(
            title("city_buildings__sm_building_bottom__v2c80f7"),
            "Building Bottom"
        );
        assert_eq!(title("sm_big_hologram"), "Big Hologram");
        assert_eq!(title("doors__sm_doors_04__v9660ec"), "Doors 04");
    }
}
