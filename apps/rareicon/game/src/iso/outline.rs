//! A body marked by its own shape: a line one art pixel wide round whatever its
//! art draws, so a goblin, a cart and a dragon need nothing of their own.
//!
//! Each card of the figure gets a grown copy of itself, all of them behind the
//! figure's rearmost card. A layer's line then lands on the figure's other
//! layers only to be covered by them, and what is left is the outer edge alone.
//! The copy reads its card's row of [`super::table`] by the card's own slot, so
//! one material a sheet draws every mark of every figure on it and binds no
//! uniform, and a figure turning to a new frame costs this nothing.

use bevy::ecs::system::SystemParam;
use bevy::mesh::{MeshTag, MeshVertexBufferLayoutRef};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use super::cards::{Blank, Card, Dealt, FaceMaterial, LAYER};
use super::{K, Sprite, view};
use crate::ui::theme;

/// Brighter than [`theme::ACCENT`], which sinks into sunlit grass.
pub(crate) const CHOSEN: Color = Color::srgb(1.0, 0.9, 0.3);

/// A tag's low bits are the card's slot, every one of which fits under them,
/// and the rest which [`Outline`].
const KIND: u32 = 16;
const _: () = assert!(super::table::HELD <= 1 << KIND);

/// How far behind its figure's rearmost card an outline stands. Not much
/// further: the card clears the ground by little more than the line under its
/// feet needs.
const BEHIND: f32 = LAYER / 2.0;

/// Materials kept before the ones no outline still shows are let go.
const SHEETS_KEPT: usize = 64;

/// What an outline says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outline {
    Chosen,
    /// What a click would take.
    Hover,
    Enemy,
}

impl Outline {
    fn tag(self, slot: u32) -> u32 {
        slot | (self as u32) << KIND
    }
}

/// On a sprite that is part of a figure, as against its shadow or the bar over
/// it: what of its cell has art, as a share of the cell from the top left. A
/// card is far wider than the figure on it, so this and not the card is the
/// size a figure is drawn.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Inked(pub Rect);

/// The bodies to outline this frame, and the outlines standing.
#[derive(Resource, Default)]
pub struct Outlines {
    wanted: Vec<(Entity, Outline)>,
    /// Card to its outline.
    drawn: HashMap<Entity, Entity>,
    sheets: HashMap<AssetId<Image>, Handle<OutlineMaterial>>,
}

impl Outlines {
    pub fn clear(&mut self) {
        self.wanted.clear();
    }

    pub fn mark(&mut self, body: Entity, outline: Outline) {
        self.wanted.push((body, outline));
    }
}

/// What of the window `body`'s art fills, as last placed.
#[derive(SystemParam)]
pub struct Figures<'w, 's> {
    dealt: Res<'w, Dealt>,
    children: Query<'w, 's, &'static Children>,
    art: Query<'w, 's, (&'static Inked, &'static Sprite)>,
    cards: Query<'w, 's, (&'static Transform, &'static Visibility), With<Card>>,
}

impl Figures<'_, '_> {
    /// Read off its cards, so a body carried up off its feet is found where it
    /// is drawn. Nothing for one that has no card yet.
    pub fn drawn(&self, body: Entity) -> Option<Rect> {
        let art = super::art_pixel()?;
        let mut whole: Option<Rect> = None;
        for sprite in self.children.iter_descendants(body) {
            let Ok((inked, drawn)) = self.art.get(sprite) else {
                continue;
            };
            let Some((placed, _)) = self
                .dealt
                .0
                .get(&sprite)
                .and_then(|card| self.cards.get(*card).ok())
                .filter(|(_, shown)| **shown != Visibility::Hidden)
            else {
                continue;
            };
            if inked.0.is_empty() {
                continue;
            }
            let middle = super::scene_to_window(placed.translation, 0.0)?;
            let size = placed.scale.truncate() * K * art;
            let inked = in_the_window(middle, size, inked.0, drawn.flip_x);
            whole = Some(whole.map_or(inked, |whole| whole.union(inked)));
        }
        whole
    }
}

/// `ink` of a card `size` across about `middle`.
fn in_the_window(middle: Vec2, size: Vec2, ink: Rect, flipped: bool) -> Rect {
    let (left, right) = match flipped {
        true => (1.0 - ink.max.x, 1.0 - ink.min.x),
        false => (ink.min.x, ink.max.x),
    };
    let corner = middle - size / 2.0;
    Rect::from_corners(
        corner + size * Vec2::new(left, ink.min.y),
        corner + size * Vec2::new(right, ink.max.y),
    )
}

/// One a sheet: which cell and whose mark are in the mesh's tag.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct OutlineMaterial {
    #[texture(3)]
    #[sampler(4)]
    sheet: Handle<Image>,
    #[texture(6, sample_type = "u_int")]
    table: Handle<Image>,
}

impl Material for OutlineMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    /// Cut out and depth written, as the cards are: a body in front covers the
    /// line of one behind it with no sorting of 500 lines against each other.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Mask(0.5)
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

const SHADER: Handle<Shader> = bevy::asset::uuid_handle!("6e0b3d57-92c4-4a1e-b7f6-41c8d2e9a350");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let colour = |name: &str, colour: Color| {
        let [r, g, b, _] = colour.to_linear().to_f32_array();
        format!("const {name} = vec3<f32>({r:?}, {g:?}, {b:?});\n")
    };
    let _ = shaders.insert(
        &SHADER,
        super::wesl(
            format!(
                "const TABLE_WIDE: u32 = {}u;\nconst KIND: u32 = {KIND}u;\nconst SLOT: u32 = {}u;\n{}{}{}{}",
                super::table::WIDE,
                (1u32 << KIND) - 1,
                colour("CHOSEN", CHOSEN),
                colour("HOVER", theme::INK),
                colour("ENEMY", theme::DANGER),
                include_str!("outline.wesl"),
            ),
            "rareicon/iso/outline.wesl",
        ),
    );
}

/// Uncompiled, the first click of a war would compile it with the whole army
/// in sight.
pub(super) fn rehearse(
    mut commands: Commands,
    blank: Res<Blank>,
    mut materials: ResMut<Assets<OutlineMaterial>>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
) {
    // A war is download only, so a page has nothing to outline and no reason to
    // risk its start on a pipeline it will never draw.
    if cfg!(target_arch = "wasm32") {
        return;
    }
    crate::rehearse::stage(
        &mut commands,
        rehearsing.as_deref(),
        blank.0.clone(),
        materials.add(OutlineMaterial {
            sheet: Handle::default(),
            table: super::table::TABLE,
        }),
    );
}

/// How much bigger than its card an outline is, for a pixel at each edge of a
/// cell of `row` on a sheet `size` across.
fn grown(row: super::table::Row, size: Vec2) -> Vec3 {
    let [tx, ty, tz, tw] = [row[0], row[1], row[2], row[3]].map(f32::from_bits);
    let cell = Vec2::new(Vec2::new(tx, ty).length(), Vec2::new(tz, tw).length()) * size;
    (Vec2::ONE + 2.0 / cell).extend(1.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn outline(
    mut commands: Commands,
    mut outlines: ResMut<Outlines>,
    dealt: Res<Dealt>,
    blank: Res<Blank>,
    table: Res<super::table::Table>,
    (children, art): (Query<&Children>, Query<(), With<Inked>>),
    cards: Query<(
        &Card,
        &MeshMaterial3d<FaceMaterial>,
        &Transform,
        &Visibility,
    )>,
    mut drawn: Query<
        (
            &mut Transform,
            &mut MeshTag,
            &mut MeshMaterial3d<OutlineMaterial>,
        ),
        Without<Card>,
    >,
    (faces, images, mut materials): (
        Res<Assets<FaceMaterial>>,
        Res<Assets<Image>>,
        ResMut<Assets<OutlineMaterial>>,
    ),
    mut standing: Local<HashSet<Entity>>,
    mut figure: Local<Vec<Entity>>,
) {
    let outlines = &mut *outlines;
    if outlines.wanted.is_empty() && outlines.drawn.is_empty() {
        return;
    }
    if outlines.sheets.len() >= SHEETS_KEPT {
        outlines.sheets.clear();
    }
    let back = view() * Vec3::Z;
    standing.clear();
    for (body, mark) in &outlines.wanted {
        figure.clear();
        figure.extend(
            children
                .iter_descendants(*body)
                .filter(|sprite| art.contains(*sprite))
                .filter_map(|sprite| dealt.0.get(&sprite).copied())
                .filter(|card| {
                    cards
                        .get(*card)
                        .is_ok_and(|(.., shown)| *shown != Visibility::Hidden)
                }),
        );
        let rearmost = figure
            .iter()
            .filter_map(|card| cards.get(*card).ok())
            .map(|(_, _, placed, _)| placed.translation.dot(back))
            .fold(f32::MAX, f32::min);
        for card in &*figure {
            let Ok((dealt_card, face, placed, _)) = cards.get(*card) else {
                continue;
            };
            let (Some(slot), Some(face)) = (dealt_card.slot, faces.get(&face.0)) else {
                continue;
            };
            let Some(sheet) = images.get(&face.sheet) else {
                continue;
            };
            let wanted = Transform {
                translation: placed.translation
                    + back * (rearmost - BEHIND - placed.translation.dot(back)),
                rotation: placed.rotation,
                scale: placed.scale * grown(table.row(slot), sheet.size().as_vec2()),
            };
            let material = outlines
                .sheets
                .entry(face.sheet.id())
                .or_insert_with(|| {
                    materials.add(OutlineMaterial {
                        sheet: face.sheet.clone(),
                        table: super::table::TABLE,
                    })
                })
                .clone();
            let tag = MeshTag::new(mark.tag(slot));
            standing.insert(*card);
            match outlines
                .drawn
                .get(card)
                .and_then(|one| drawn.get_mut(*one).ok())
            {
                Some((mut at, mut told, mut drawn_with)) => {
                    if *at != wanted {
                        *at = wanted;
                    }
                    if *told != tag {
                        *told = tag;
                    }
                    if drawn_with.0 != material {
                        drawn_with.0 = material;
                    }
                }
                None => {
                    let one = commands
                        .spawn((
                            Mesh3d(blank.0.clone()),
                            MeshMaterial3d(material),
                            tag,
                            wanted,
                        ))
                        .id();
                    outlines.drawn.insert(*card, one);
                }
            }
        }
    }
    outlines.drawn.retain(|card, one| {
        let keep = standing.contains(card);
        if !keep {
            commands.entity(*one).despawn();
        }
        keep
    });
}

pub struct OutlinePlugin;

impl Plugin for OutlinePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<OutlineMaterial>::default())
            .init_resource::<Outlines>()
            .add_systems(Startup, compile);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INK: Rect = Rect {
        min: Vec2::new(0.25, 0.5),
        max: Vec2::new(0.5, 1.0),
    };

    #[test]
    fn a_figure_fills_what_of_its_card_has_art() {
        let drawn = in_the_window(Vec2::new(100.0, 100.0), Vec2::splat(40.0), INK, false);
        assert_eq!(
            drawn,
            Rect::new(90.0, 100.0, 100.0, 120.0),
            "its art was not where the cell has it",
        );
    }

    #[test]
    fn a_figure_turned_about_is_drawn_on_the_card_s_other_side() {
        let drawn = in_the_window(Vec2::new(100.0, 100.0), Vec2::splat(40.0), INK, true);
        assert_eq!(drawn, Rect::new(100.0, 100.0, 110.0, 120.0));
    }

    #[test]
    fn a_tag_keeps_the_slot_of_the_card_it_reads() {
        let tag = Outline::Enemy.tag(0x7fff);
        assert_eq!(tag & ((1 << KIND) - 1), 0x7fff);
        assert_eq!(tag >> KIND, 2);
    }

    #[test]
    fn an_outline_is_a_pixel_wider_at_each_edge_of_its_cell() {
        let row = [0.25_f32.to_bits(), 0, 0, 0.5_f32.to_bits(), 0, 0, 0, 0];
        let scale = grown(row, Vec2::new(192.0, 96.0));
        assert_eq!(scale, Vec3::new(50.0 / 48.0, 50.0 / 48.0, 1.0));
    }

    #[test]
    fn a_turned_cell_grows_the_same() {
        let flipped = [(-0.25_f32).to_bits(), 0, 0, 0.5_f32.to_bits(), 0, 0, 0, 0];
        let scale = grown(flipped, Vec2::new(192.0, 96.0));
        assert_eq!(scale.x, 50.0 / 48.0);
    }
}
