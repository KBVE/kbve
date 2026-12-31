//! The whole field in a corner: its ground, our squads and generals, the enemy
//! only as far as the fog has let them be known, and the view as a box. A click
//! or a drag on it moves the view, and a right click points at the ground there
//! for `command` to send on as one on the field is.

use std::f32::consts::SQRT_2;

use bevy::asset::RenderAssetUsages;
use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::MouseButtonInput;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::tasks::{block_on, poll_once};
use bevy::window::PrimaryWindow;
use bevy_tasker::SpawnedTask;
use kbve_i18n::I18n;
use mmorpg_net::dim2::SquadRoll;
use rareicon_world::array;
use rareicon_world::height::{LEVELS, level_value};
use rareicon_world::terrain::{is_bare, is_water};

use super::panel::OnPanel;
use super::{Order, PAN_REACH, REMEMBERED_FOR, Said};
use crate::i18n::keys::war;
use crate::ui::map::WorldMap;
use crate::ui::options::Showing;
use crate::ui::pointed::Pressable;
use crate::ui::theme;
use crate::ui::widget::label;
use crate::world::chunk::TILE_SIZE;
use crate::world::terrain::{DIRT_PALETTE, PALETTE, WATER_SHALLOW};

/// Not M, which is the world's map in a war as out of one.
pub(super) const TOGGLE: KeyCode = KeyCode::Tab;

const SIDE: f32 = 152.0;
const MARGIN: f32 = 10.0;

const TEXELS: u32 = 160;

/// Of the disc's radius, the ring drawn as its edge.
const RIM: f32 = 0.025;

pub(super) const DOT: f32 = 6.0;
const GENERAL_DOT: f32 = 9.0;

/// Seconds between two layings of the dots: a squad crosses a map pixel in
/// about that.
const DOTS_EVERY: f32 = 0.2;

/// A dot for every squad and general of both sides.
pub(super) fn dots() -> usize {
    2 * usize::from(array::squads() + array::generals())
}

/// What a remembered enemy fades to before it is forgotten.
const FADED: f32 = 0.3;

#[derive(Resource, Default)]
pub(super) struct Minimap {
    pub(super) hidden: bool,
    dragging: bool,
    baked_for: Option<Vec2>,
    baking: Option<SpawnedTask<Vec<u8>>>,
}

#[derive(Component)]
pub(super) struct Corner;

#[derive(Component)]
pub(super) struct Face;

#[derive(Component)]
pub(super) struct ViewBox;

#[derive(Component)]
pub(super) struct Dot(usize);

/// Where `offset` from the field's middle falls on the map, as a share of its
/// side from the top left. Turned as the view is, so up the map is up the
/// screen, but not squashed: the view's reach is a circle and fills the disc.
fn on_map(offset: Vec2) -> Vec2 {
    let turned = Vec2::new(offset.x + offset.y, offset.y - offset.x) / SQRT_2;
    Vec2::splat(0.5) + Vec2::new(turned.x, -turned.y) / (2.0 * PAN_REACH)
}

/// The other way: the offset from the field's middle at `share` of the map.
fn off_map(share: Vec2) -> Vec2 {
    let turned = Vec2::new(share.x - 0.5, 0.5 - share.y) * 2.0 * PAN_REACH;
    Vec2::new(turned.x - turned.y, turned.x + turned.y) / SQRT_2
}

/// `share` held on the disc: one past the view's reach is drawn at the edge.
fn kept_on(share: Vec2) -> Vec2 {
    Vec2::splat(0.5) + (share - 0.5).clamp_length_max(0.5)
}

impl Order {
    /// The view put at `share` of the map, as far as it may go.
    fn look_at(&mut self, share: Vec2) {
        let at = off_map(share).clamp_length_max(PAN_REACH);
        if self.view != at {
            self.view = at;
        }
    }

    /// The ground at `share` of the map pointed at.
    fn aim_at(&mut self, share: Vec2) {
        if let Some(field) = self.roll.as_ref().map(|roll| roll.field) {
            self.aimed
                .push(field + off_map(share).clamp_length_max(PAN_REACH));
        }
    }

    /// What each place pointed at on the map tells squads, laid and marked as
    /// a right click on the ground is.
    pub(super) fn take_aimed(&mut self) -> Vec<Said> {
        let mut told = Vec::new();
        for to in std::mem::take(&mut self.aimed) {
            let Some(said) = self.word_at(to, None, false) else {
                continue;
            };
            match &said {
                Said::March(march) => self.sent_off(march),
                Said::Word(word) => self.told(word),
            }
            self.landed(to, None);
            told.push(said);
        }
        told
    }
}

/// A press at `share` of the map, or off it.
fn pressed(
    order: &mut Order,
    minimap: &mut Minimap,
    button: MouseButton,
    state: ButtonState,
    share: Option<Vec2>,
) {
    let on = share.filter(|share| share.cmpge(Vec2::ZERO).all() && share.cmple(Vec2::ONE).all());
    match (button, state, on) {
        (MouseButton::Left, ButtonState::Pressed, Some(share)) => {
            minimap.dragging = true;
            order.look_at(share);
        }
        (MouseButton::Left, ButtonState::Released, _) => minimap.dragging = false,
        (MouseButton::Right, ButtonState::Pressed, Some(share)) => order.aim_at(share),
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn press(
    showing: Res<Showing>,
    map: Res<WorldMap>,
    windows: Query<&Window, With<PrimaryWindow>>,
    faces: Query<(&ComputedNode, &UiGlobalTransform), With<Face>>,
    mut keys: MessageReader<KeyboardInput>,
    mut buttons: MessageReader<MouseButtonInput>,
    mut minimap: ResMut<Minimap>,
    mut order: ResMut<Order>,
) {
    for key in keys.read() {
        if key.key_code == TOGGLE && key.state == ButtonState::Pressed && !key.repeat && !showing.0
        {
            minimap.hidden = !minimap.hidden;
        }
    }
    let share = windows.single().ok().and_then(|window| {
        let cursor = window.cursor_position()? * window.scale_factor();
        let (node, at) = faces.single().ok()?;
        let rect = Rect::from_center_size(at.translation, node.size());
        (rect.width() > 0.0).then(|| (cursor - rect.min) / rect.size())
    });
    let blocked = showing.0 || map.shown() || minimap.hidden;
    for press in buttons.read() {
        match blocked {
            true if minimap.dragging => minimap.dragging = false,
            true => {}
            false => pressed(&mut order, &mut minimap, press.button, press.state, share),
        }
    }
    if minimap.dragging
        && let Some(share) = share
    {
        order.look_at(share.clamp(Vec2::ZERO, Vec2::ONE));
    }
}

fn ground_image(side: u32, texels: Vec<u8>) -> Image {
    Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        texels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn ground(tile: IVec2) -> [u8; 3] {
    if is_water(tile) {
        return WATER_SHALLOW;
    }
    let ramp = match is_bare(tile) {
        true => DIRT_PALETTE,
        false => PALETTE,
    };
    let height = level_value(tile.as_vec2()) / LEVELS as f32;
    let step = (height * ramp.len() as f32).clamp(0.0, ramp.len() as f32 - 1.0);
    ramp[step as usize]
}

/// The ground under the map a texel a sample, clear past the disc.
fn bake(field: Vec2) -> Vec<u8> {
    let rim = theme::PANEL_EDGE.to_srgba().to_u8_array();
    let mut texels = Vec::with_capacity((TEXELS * TEXELS * 4) as usize);
    for row in 0..TEXELS {
        for col in 0..TEXELS {
            let share = (Vec2::new(col as f32, row as f32) + 0.5) / TEXELS as f32;
            let out = (share - 0.5).length() * 2.0;
            if out > 1.0 {
                texels.extend_from_slice(&[0; 4]);
            } else if out > 1.0 - RIM {
                texels.extend_from_slice(&rim);
            } else {
                let at = field + off_map(share);
                let tile = (at / TILE_SIZE as f32).floor().as_ivec2();
                let [r, g, b] = ground(tile);
                texels.extend_from_slice(&[r, g, b, u8::MAX]);
            }
        }
    }
    texels
}

/// The field's ground baked once it is known, off the frame.
pub(super) fn keep_baked(
    order: Res<Order>,
    mut minimap: ResMut<Minimap>,
    mut images: ResMut<Assets<Image>>,
    mut faces: Query<&mut ImageNode, With<Face>>,
) {
    if let Some(task) = minimap.baking.as_mut() {
        let Some(texels) = block_on(poll_once(task)) else {
            return;
        };
        minimap.baking = None;
        let image = images.add(ground_image(TEXELS, texels));
        for mut face in &mut faces {
            let stale = std::mem::replace(&mut face.image, image.clone());
            images.remove(&stale);
        }
        return;
    }
    let Some(field) = order.roll.as_ref().map(|roll| roll.field) else {
        return;
    };
    if minimap.baked_for == Some(field) {
        return;
    }
    minimap.baked_for = Some(field);
    minimap.baking = Some(bevy_tasker::spawn(async move { bake(field) }));
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Ours {
        chosen: bool,
    },
    OurGeneral,
    /// How lately seen: one in sight now, less the longer it has been gone.
    Foe {
        fresh: f32,
    },
    FoeGeneral {
        fresh: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Mark {
    pub(super) at: Vec2,
    pub(super) kind: Kind,
}

/// Every squad and general in the world: ours by the roll, each squad where
/// `stands` has it, and the enemy only as last seen.
pub(super) fn pieces(order: &Order, stands: impl Fn(&SquadRoll) -> Vec2) -> Vec<Mark> {
    let Some(roll) = &order.roll else {
        return Vec::new();
    };
    let named = order.named();
    let ours = roll
        .squads
        .iter()
        .filter(|squad| squad.standing > 0)
        .map(|squad| Mark {
            at: stands(squad),
            kind: Kind::Ours {
                chosen: named.contains(&squad.squad),
            },
        });
    let generals = roll
        .generals
        .iter()
        .filter(|general| general.up)
        .map(|general| Mark {
            at: general.at,
            kind: Kind::OurGeneral,
        });
    let mut foes: Vec<(u8, Vec2, f32)> = order
        .last_seen
        .iter()
        .map(|(squad, (at, ago))| (*squad, *at, *ago))
        .collect();
    foes.sort_unstable_by_key(|(squad, ..)| *squad);
    let foes = foes.into_iter().map(|(squad, at, ago)| {
        let fresh = 1.0 - ago / REMEMBERED_FOR;
        Mark {
            at,
            kind: match array::general_numbered(squad) {
                Some(_) => Kind::FoeGeneral { fresh },
                None => Kind::Foe { fresh },
            },
        }
    });
    ours.chain(generals).chain(foes).take(dots()).collect()
}

/// The same on the map.
fn marks(order: &Order) -> Vec<Mark> {
    let Some(field) = order.roll.as_ref().map(|roll| roll.field) else {
        return Vec::new();
    };
    let mut marks = pieces(order, |squad| squad.at);
    for mark in &mut marks {
        mark.at = kept_on(on_map(mark.at - field));
    }
    marks
}

/// Its size, fill, rim, and corners: generals square, squads round.
pub(super) fn look(kind: Kind) -> (f32, Color, Color, f32) {
    let faded = |fresh: f32| theme::DANGER.with_alpha(FADED + (1.0 - FADED) * fresh);
    match kind {
        Kind::Ours { chosen: true } => (DOT, theme::OURS, theme::PARCHMENT, DOT),
        Kind::Ours { chosen: false } => (DOT, theme::OURS, theme::SHADOW, DOT),
        Kind::OurGeneral => (GENERAL_DOT, theme::OURS, theme::BRASS, 1.0),
        Kind::Foe { fresh } => (DOT, faded(fresh), theme::SHADOW, DOT),
        Kind::FoeGeneral { fresh } => (GENERAL_DOT, faded(fresh), theme::BRASS, 1.0),
    }
}

fn dress(node: &mut Node, back: &mut BackgroundColor, edge: &mut BorderColor, mark: Option<&Mark>) {
    let Some(mark) = mark else {
        node.display = Display::None;
        return;
    };
    let (size, fill, rim, round) = look(mark.kind);
    node.display = Display::Flex;
    node.left = Val::Percent(mark.at.x * 100.0);
    node.top = Val::Percent(mark.at.y * 100.0);
    node.width = Val::Px(size);
    node.height = Val::Px(size);
    node.margin = UiRect {
        left: Val::Px(-size / 2.0),
        top: Val::Px(-size / 2.0),
        ..default()
    };
    node.border_radius = BorderRadius::all(Val::Px(round));
    back.0 = fill;
    *edge = BorderColor::all(rim);
}

/// The window's ground on the map, as a box round its corners.
fn view_box(field: Vec2, corners: impl Iterator<Item = Vec2>) -> Option<Rect> {
    let mut shares = corners.map(|at| on_map(at - field));
    let first = shares.next()?;
    let rect = shares.fold(Rect::from_corners(first, first), |rect, at| {
        rect.union_point(at)
    });
    let rect = rect.intersect(Rect::new(0.0, 0.0, 1.0, 1.0));
    (!rect.is_empty()).then_some(rect)
}

fn window_corners(window: &Window) -> Option<[Vec2; 4]> {
    let size = window.size();
    let corner = |x: f32, y: f32| crate::iso::from_window(Vec2::new(x, y));
    Some([
        corner(0.0, 0.0)?,
        corner(size.x, 0.0)?,
        corner(0.0, size.y)?,
        corner(size.x, size.y)?,
    ])
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn show(
    time: Res<Time<Real>>,
    order: Res<Order>,
    minimap: Res<Minimap>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut corners: Query<&mut Node, (With<Corner>, Without<Dot>, Without<ViewBox>)>,
    mut dots: Query<
        (&Dot, &mut Node, &mut BackgroundColor, &mut BorderColor),
        (Without<Corner>, Without<ViewBox>),
    >,
    mut boxes: Query<&mut Node, (With<ViewBox>, Without<Corner>, Without<Dot>)>,
    mut since: Local<f32>,
    mut shown: Local<Vec<Mark>>,
    mut looked: Local<Option<Vec2>>,
) {
    let display = match minimap.hidden {
        true => Display::None,
        false => Display::Flex,
    };
    for mut node in &mut corners {
        if node.display != display {
            node.display = display;
        }
    }
    if minimap.hidden {
        return;
    }
    *since += time.delta_secs();
    let due = *since >= DOTS_EVERY;
    if due {
        *since = 0.0;
        let now = marks(&order);
        for (dot, mut node, mut back, mut edge) in &mut dots {
            let mark = now.get(dot.0);
            if mark != shown.get(dot.0) {
                dress(&mut node, &mut back, &mut edge, mark);
            }
        }
        *shown = now;
    }
    if !due && *looked == Some(order.view) {
        return;
    }
    *looked = Some(order.view);
    let field = order.roll.as_ref().map(|roll| roll.field);
    let corners = windows.single().ok().and_then(window_corners);
    let rect = field
        .zip(corners)
        .and_then(|(field, corners)| view_box(field, corners.into_iter()));
    for mut node in &mut boxes {
        let want = match rect {
            Some(rect) => (
                Display::Flex,
                Val::Percent(rect.min.x * 100.0),
                Val::Percent(rect.min.y * 100.0),
                Val::Percent(rect.width() * 100.0),
                Val::Percent(rect.height() * 100.0),
            ),
            None => (Display::None, node.left, node.top, node.width, node.height),
        };
        if (node.display, node.left, node.top, node.width, node.height) != want {
            (node.display, node.left, node.top, node.width, node.height) = want;
        }
    }
}

pub(super) fn raise(mut commands: Commands, i18n: Res<I18n>, mut images: ResMut<Assets<Image>>) {
    let blank = images.add(ground_image(1, vec![0; 4]));
    let view = commands
        .spawn((
            ViewBox,
            Node {
                position_type: PositionType::Absolute,
                border: UiRect::all(Val::Px(theme::EDGE)),
                display: Display::None,
                ..default()
            },
            BorderColor::all(theme::PARCHMENT),
        ))
        .id();
    let dots: Vec<Entity> = (0..dots())
        .map(|nth| {
            commands
                .spawn((
                    Dot(nth),
                    Node {
                        position_type: PositionType::Absolute,
                        border: UiRect::all(Val::Px(theme::EDGE)),
                        display: Display::None,
                        ..default()
                    },
                    BackgroundColor(Color::NONE),
                    BorderColor::all(Color::NONE),
                ))
                .id()
        })
        .collect();
    let face = commands
        .spawn((
            Face,
            OnPanel,
            Pressable,
            Node {
                width: Val::Px(SIDE),
                height: Val::Px(SIDE),
                ..default()
            },
            ImageNode::new(blank),
        ))
        .add_child(view)
        .add_children(&dots)
        .id();
    let hint = commands
        .spawn((
            label(i18n.get(war::MINIMAP), theme::SMALL_TEXT, theme::FAINT),
            TextLayout::justify(Justify::Center),
            Node {
                max_width: Val::Px(SIDE),
                ..default()
            },
        ))
        .id();
    commands
        .spawn((
            Corner,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(MARGIN),
                top: Val::Px(MARGIN),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(theme::GAP),
                ..default()
            },
            GlobalZIndex(theme::MENU_LAYER - 1),
        ))
        .add_children(&[face, hint]);
}

pub(super) fn fold(
    corners: Query<Entity, With<Corner>>,
    mut minimap: ResMut<Minimap>,
    mut commands: Commands,
) {
    for corner in &corners {
        commands.entity(corner).despawn();
    }
    *minimap = Minimap::default();
}

#[cfg(test)]
mod tests {
    use mmorpg_net::dim2::{March, Shape, SquadDoing, SquadStance};

    use super::super::tests::with_generals;
    use super::*;

    fn near(one: Vec2, other: Vec2) -> bool {
        one.distance(other) < 0.01
    }

    #[test]
    fn the_map_and_the_field_agree_both_ways_at_the_middle_and_the_corners() {
        assert!(near(on_map(Vec2::ZERO), Vec2::splat(0.5)));
        assert!(near(off_map(Vec2::splat(0.5)), Vec2::ZERO));
        let east_north = Vec2::new(1.0, 1.0) * PAN_REACH / SQRT_2;
        assert!(
            near(on_map(east_north), Vec2::new(1.0, 0.5)),
            "{}",
            on_map(east_north)
        );
        let west_north = Vec2::new(-1.0, 1.0) * PAN_REACH / SQRT_2;
        assert!(near(on_map(west_north), Vec2::new(0.5, 0.0)));
        for corner in [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE, Vec2::splat(0.5)] {
            let back = on_map(off_map(corner));
            assert!(near(back, corner), "{corner} came back {back}");
        }
        for at in [Vec2::new(300.0, -1200.0), Vec2::new(-4000.0, 10.0)] {
            assert!(near(off_map(on_map(at)), at));
        }
    }

    #[test]
    fn up_and_right_on_the_map_are_up_and_right_on_the_screen() {
        let screen = crate::iso::on_screen(Vec2::ONE);
        assert!(screen.x > 0.0 && screen.y.abs() < 1e-4);
        let along = on_map(Vec2::ONE * 100.0) - Vec2::splat(0.5);
        assert!(along.x > 0.0 && along.y.abs() < 1e-6);
        let screen = crate::iso::on_screen(Vec2::new(-1.0, 1.0));
        assert!(screen.y > 0.0 && screen.x.abs() < 1e-4);
        let along = on_map(Vec2::new(-1.0, 1.0) * 100.0) - Vec2::splat(0.5);
        assert!(along.y < 0.0 && along.x.abs() < 1e-6, "screen y is down");
    }

    #[test]
    fn a_click_on_the_map_moves_the_view_there_and_no_further_than_it_may_go() {
        let mut order = with_generals();
        let mut minimap = Minimap::default();
        let to = Vec2::new(-700.0, 1500.0);
        let share = Some(on_map(to));
        pressed(
            &mut order,
            &mut minimap,
            MouseButton::Left,
            ButtonState::Pressed,
            share,
        );
        assert!(near(order.view, to), "{}", order.view);
        assert!(minimap.dragging);
        pressed(
            &mut order,
            &mut minimap,
            MouseButton::Left,
            ButtonState::Released,
            None,
        );
        assert!(!minimap.dragging);
        let corner = Some(Vec2::ZERO);
        pressed(
            &mut order,
            &mut minimap,
            MouseButton::Left,
            ButtonState::Pressed,
            corner,
        );
        assert!((order.view.length() - PAN_REACH).abs() < 0.1);
        let view = order.view;
        let off = Some(Vec2::new(1.5, 0.5));
        pressed(
            &mut order,
            &mut minimap,
            MouseButton::Left,
            ButtonState::Pressed,
            off,
        );
        assert_eq!(order.view, view, "a press off the map moved the view");
    }

    #[test]
    fn a_right_click_on_the_map_marches_who_is_chosen_to_the_ground_there() {
        let mut order = with_generals();
        order.chosen = vec![0, 1];
        let field = order.roll.as_ref().unwrap().field;
        let to = Vec2::new(400.0, -250.0);
        let mut minimap = Minimap::default();
        let share = Some(on_map(to));
        pressed(
            &mut order,
            &mut minimap,
            MouseButton::Right,
            ButtonState::Pressed,
            share,
        );
        let said = order.take_aimed();
        let [Said::March(march)] = said.as_slice() else {
            panic!("{said:?}");
        };
        assert!(near(march.to, field + to), "{}", march.to);
        assert_eq!(
            *march,
            March {
                squads: vec![0, 1],
                to: march.to,
                queued: false,
                shape: Shape::Line,
                facing: None,
                engages: false,
                foe: None,
            }
        );
        assert!(order.roads.contains_key(&0), "no road laid");
        assert!(order.take_aimed().is_empty(), "sent twice");
        order.held.insert(KeyCode::ShiftLeft);
        pressed(
            &mut order,
            &mut minimap,
            MouseButton::Right,
            ButtonState::Pressed,
            share,
        );
        let said = order.take_aimed();
        assert!(matches!(
            said.as_slice(),
            [Said::March(March { queued: true, .. })]
        ));
    }

    #[test]
    fn an_enemy_never_seen_is_not_drawn_and_one_gone_from_sight_fades() {
        let mut order = with_generals();
        let mut roll = order.roll.clone().unwrap();
        roll.squads = vec![SquadRoll {
            squad: 0,
            at: roll.field,
            standing: 5,
            stance: SquadStance::Defensive,
            broken: false,
            doing: SquadDoing::Stand,
            road: Vec::new(),
        }];
        order.heard(roll);
        let foes = |order: &Order| -> Vec<Mark> {
            marks(order)
                .into_iter()
                .filter(|mark| matches!(mark.kind, Kind::Foe { .. } | Kind::FoeGeneral { .. }))
                .collect()
        };
        assert!(foes(&order).is_empty(), "an enemy nobody saw was drawn");
        assert_eq!(marks(&order).len(), 4, "one squad and three generals");
        let seen = order.roll.as_ref().unwrap().field + Vec2::X * 300.0;
        super::super::remember(&mut order.last_seen, &[(2, seen)], &[], 0.1);
        let [mark] = foes(&order)[..] else {
            panic!("the enemy in sight was not drawn");
        };
        assert_eq!(mark.kind, Kind::Foe { fresh: 1.0 });
        assert!(near(mark.at, on_map(Vec2::X * 300.0)));
        super::super::remember(&mut order.last_seen, &[], &[], REMEMBERED_FOR / 2.0);
        assert!(
            matches!(foes(&order)[..], [Mark { kind: Kind::Foe { fresh }, .. }] if fresh < 0.6)
        );
        super::super::remember(&mut order.last_seen, &[], &[], REMEMBERED_FOR);
        assert!(foes(&order).is_empty(), "a forgotten enemy was still drawn");
    }

    #[test]
    fn the_view_box_is_the_window_s_ground_on_the_map() {
        let field = Vec2::new(1000.0, 0.0);
        let half = Vec2::new(400.0, 0.0);
        let corners = [field - half, field + half, field + Vec2::Y * 400.0];
        let rect = view_box(field, corners.into_iter()).unwrap();
        assert!(rect.contains(Vec2::splat(0.5)));
        assert!(rect.width() > 0.0 && rect.height() > 0.0);
        let far = [field + Vec2::splat(1.0e5); 4];
        assert!(view_box(field, far.into_iter()).is_none());
    }
}
