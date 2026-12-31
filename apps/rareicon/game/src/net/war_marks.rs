//! Where a war's orders land, marked on the ground: there is no body there yet
//! to outline. Every layer is one mesh and one draw.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use rareicon_world::chunk::TILE_SIZE;

use crate::ui::theme;

/// Scene units a ring lies over the ground, as a shadow does.
const OVER_THE_GROUND: f32 = 0.06;

/// How wide a landing's ring starts, closing in on the spot.
const LANDING_RING: f32 = 22.0;
const LANDED_RING: f32 = 6.0;

/// World pixels across a ring under a soldier's feet: about its figure.
const UNDERFOOT: f32 = 9.0;

/// World pixels across the ring round one of the chosen: outside its side's,
/// so the two read as one mark and not a blur of colours.
const CHOSEN_RING: f32 = 14.0;

/// World pixels across where an enemy squad was last seen, at first and as it
/// is forgotten: about a squad, drawing in as the memory goes.
const LAST_SEEN: f32 = 40.0;
const FORGOTTEN: f32 = 16.0;

/// World pixels across half a road, and a stop on one.
const ROAD: f32 = 1.5;
const STOP: f32 = 4.0;

/// A landing's radius in world pixels, with how much of its time is left.
fn radius(left: f32) -> f32 {
    LANDED_RING + (LANDING_RING - LANDED_RING) * left
}

/// What a ring marks, each its own mesh and colour.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Layer {
    /// Where an order lands.
    Landing,
    /// Under one of ours.
    Ours,
    /// Under one of the enemy's.
    Theirs,
    /// Where an enemy squad was last seen, under the fog.
    LastSeen,
    /// Under one of ours whose squad has broken and is running.
    Broken,
    /// Where a squad of ours was sent, and the stops on the way.
    Road,
    /// Round one of ours an order would go to.
    Chosen,
    /// Round an outpost we hold.
    OurOutpost,
    /// Round an outpost the enemy holds.
    TheirOutpost,
}

impl Layer {
    const ALL: [Layer; 9] = [
        Layer::Landing,
        Layer::Ours,
        Layer::Theirs,
        Layer::LastSeen,
        Layer::Broken,
        Layer::Road,
        Layer::Chosen,
        Layer::OurOutpost,
        Layer::TheirOutpost,
    ];

    /// Its colour, and how far in from the edge its ring is cut: a landing a
    /// thin ring that closes, a side a thick one under the feet that a crowd
    /// still reads as a colour.
    fn look(self) -> Vec4 {
        let (colour, inner) = match self {
            Layer::Landing => (theme::INK, 0.8),
            Layer::Ours => (theme::OURS, 0.55),
            Layer::Theirs => (theme::DANGER, 0.55),
            Layer::LastSeen => (theme::DANGER, 0.9),
            Layer::Broken => (theme::FAINT, 0.55),
            Layer::Road => (theme::OURS, 0.0),
            Layer::Chosen => (crate::iso::outline::CHOSEN, 0.78),
            Layer::OurOutpost => (theme::OURS, 0.92),
            Layer::TheirOutpost => (theme::DANGER, 0.92),
        };
        let [r, g, b, _] = colour.to_linear().to_f32_array();
        Vec4::new(r, g, b, inner)
    }
}

/// One mark on the ground, from one place to another and how far out from
/// that line it reaches: a ring where the two are one place.
type Mark = (Vec3, Vec3, f32);

/// The marks to lay this frame, by layer, and what each mesh was last laid
/// with.
#[derive(Resource, Default)]
pub(super) struct Marks {
    rings: [Vec<Mark>; Layer::ALL.len()],
    laid: [Vec<Mark>; Layer::ALL.len()],
}

impl Marks {
    pub(super) fn clear(&mut self) {
        self.rings.iter_mut().for_each(Vec::clear);
    }

    /// A landing's ring round `scene`, where the iso view has a world point
    /// stand, with how much of its time is left.
    pub(super) fn lay(&mut self, scene: Vec3, left: f32) {
        self.rings[Layer::Landing as usize].push((scene, scene, radius(left)));
    }

    /// A thin ring round where an enemy squad was last seen, with how much of
    /// its memory is left: it draws in as it is forgotten.
    pub(super) fn last_seen(&mut self, scene: Vec3, left: f32) {
        let radius = FORGOTTEN + (LAST_SEEN - FORGOTTEN) * left.clamp(0.0, 1.0);
        self.rings[Layer::LastSeen as usize].push((scene, scene, radius));
    }

    /// A ring under the feet of a soldier standing at `scene`: ours, ours
    /// running, or the enemy's.
    pub(super) fn underfoot(&mut self, scene: Vec3, ours: bool, running: bool) {
        let layer = match (ours, running) {
            (true, false) => Layer::Ours,
            (true, true) => Layer::Broken,
            (false, _) => Layer::Theirs,
        };
        self.rings[layer as usize].push((scene, scene, UNDERFOOT));
    }

    /// A ring round the feet of one of the chosen standing at `scene`.
    pub(super) fn chosen(&mut self, scene: Vec3) {
        self.rings[Layer::Chosen as usize].push((scene, scene, CHOSEN_RING));
    }

    /// A stretch of a squad's road, as wide as `share` of it is still shown.
    pub(super) fn road(&mut self, from: Vec3, to: Vec3, share: f32) {
        self.rings[Layer::Road as usize].push((from, to, ROAD * share));
    }

    /// A thin ring round an outpost standing at `scene`, as wide as a body
    /// has to come to be in it, in the colour of the side that holds it.
    pub(super) fn outpost(&mut self, scene: Vec3, ours: bool) {
        let layer = match ours {
            true => Layer::OurOutpost,
            false => Layer::TheirOutpost,
        };
        let radius = rareicon_world::beat::outposting().radius;
        self.rings[layer as usize].push((scene, scene, radius));
    }

    /// A stop on a squad's road.
    pub(super) fn stop(&mut self, scene: Vec3, share: f32) {
        self.rings[Layer::Road as usize].push((scene, scene, STOP * share));
    }
}

/// The vertices and indices of `rings`, each a square on the ground the shader
/// cuts a ring from: at this angle a circle lying flat is the view's ellipse.
/// One between two places is a strip from the one to the other, which the
/// shader cuts nothing from along its length.
fn laid_out(rings: &[Mark]) -> (Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<u32>) {
    let mut places = Vec::with_capacity(rings.len() * 4);
    let mut uvs = Vec::with_capacity(rings.len() * 4);
    let mut indices = Vec::with_capacity(rings.len() * 6);
    for (from, to, radius) in rings {
        let half = radius / TILE_SIZE as f32;
        let lift = Vec3::Y * OVER_THE_GROUND;
        let first = places.len() as u32;
        match (*to - *from).with_y(0.0).try_normalize() {
            Some(along) => {
                let across = Vec3::new(-along.z, 0.0, along.x) * half;
                for (at, side) in [(from, -1.0), (from, 1.0), (to, 1.0), (to, -1.0)] {
                    places.push((*at + lift + across * side).to_array());
                    uvs.push([(side + 1.0) / 2.0, 0.5]);
                }
            }
            None => {
                for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    places.push((*from + lift + Vec3::new(x * half, 0.0, z * half)).to_array());
                    uvs.push([(x + 1.0) / 2.0, (z + 1.0) / 2.0]);
                }
            }
        }
        indices.extend([first, first + 2, first + 1, first, first + 3, first + 2]);
    }
    (places, uvs, indices)
}

/// One mesh a layer, made again only when a ring is not where it was: at rest
/// a war's marks cost a comparison. A new mesh and not the old one rewritten:
/// rewritten in place, the rings stayed where they first lay as the bodies
/// marched off from them.
pub(super) fn lay(
    mut marks: ResMut<Marks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<MarkMaterial>>,
    mut shown: Query<(&Layer, &mut Mesh3d, &mut Visibility), With<Rings>>,
    mut commands: Commands,
) {
    let marks = &mut *marks;
    for layer in Layer::ALL {
        let at = layer as usize;
        if marks.rings[at] == marks.laid[at] {
            continue;
        }
        let (places, uvs, indices) = laid_out(&marks.rings[at]);
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, places);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
        mesh.insert_indices(Indices::U32(indices));
        let mesh = meshes.add(mesh);
        let visible = match marks.rings[at].is_empty() {
            true => Visibility::Hidden,
            false => Visibility::Inherited,
        };
        match shown.iter_mut().find(|(one, ..)| **one == layer) {
            Some((_, mut drawn, mut shown)) => {
                drawn.0 = mesh;
                shown.set_if_neq(visible);
            }
            None => {
                commands.spawn((
                    Rings,
                    layer,
                    Mesh3d(mesh),
                    MeshMaterial3d(materials.add(MarkMaterial { look: layer.look() })),
                    Transform::default(),
                    NoFrustumCulling,
                    visible,
                ));
            }
        }
        std::mem::swap(&mut marks.rings[at], &mut marks.laid[at]);
    }
}

#[derive(Component)]
pub(super) struct Rings;

/// A layer's colour, and how far in its ring is cut, in one uniform: a
/// material gets four on WebGL2 in Safari.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub(super) struct MarkMaterial {
    #[uniform(0)]
    look: Vec4,
}

impl Material for MarkMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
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

const SHADER: Handle<Shader> = uuid_handle!("c1f4a7d2-6e38-4b90-8f15-2ad97e3b6c04");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(
            format!(
                "{}{}",
                crate::iso::shader_constants(),
                include_str!("war_marks.wesl"),
            ),
            "rareicon/net/war_marks.wesl",
        ),
    );
}

pub(super) struct WarMarksPlugin;

impl Plugin for WarMarksPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<MarkMaterial>::default())
            .init_resource::<Marks>()
            .add_systems(Startup, compile);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_is_four_corners_and_two_triangles_however_many_there_are() {
        let rings = [
            (Vec3::ZERO, Vec3::ZERO, 10.0),
            (Vec3::X, Vec3::X, 7.0),
            (Vec3::Z, Vec3::Z * 4.0, 5.0),
        ];
        let (places, uvs, indices) = laid_out(&rings);
        assert_eq!(places.len(), 12);
        assert_eq!(uvs.len(), 12);
        assert_eq!(indices.len(), 18);
        assert!(indices.iter().all(|at| (*at as usize) < places.len()));
    }

    #[test]
    fn a_road_is_a_strip_from_one_place_to_the_other_as_wide_as_it_says() {
        let (from, to) = (Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0));
        let (places, uvs, _) = laid_out(&[(from, to, TILE_SIZE as f32)]);
        let xs: Vec<f32> = places.iter().map(|at| at[0]).collect();
        let zs: Vec<f32> = places.iter().map(|at| at[2].abs()).collect();
        assert_eq!(xs, vec![0.0, 0.0, 3.0, 3.0]);
        assert!(zs.iter().all(|z| (z - 1.0).abs() < 1e-5), "{zs:?}");
        assert!(
            uvs.iter().all(|uv| uv[1] == 0.5),
            "a road was cut as a ring"
        );
    }

    #[test]
    fn a_soldier_s_ring_goes_under_its_side_and_a_landing_under_its_own() {
        let mut marks = Marks::default();
        marks.underfoot(Vec3::ZERO, true, false);
        marks.underfoot(Vec3::X, false, false);
        marks.underfoot(Vec3::Z, false, true);
        marks.underfoot(Vec3::NEG_X, true, true);
        marks.lay(Vec3::Y, 1.0);
        marks.last_seen(Vec3::ONE, 0.5);
        marks.road(Vec3::ZERO, Vec3::X, 1.0);
        marks.stop(Vec3::X, 1.0);
        marks.chosen(Vec3::ZERO);
        marks.outpost(Vec3::ZERO, true);
        marks.outpost(Vec3::X, false);
        marks.outpost(Vec3::Z, false);
        let counts = marks.rings.each_ref().map(Vec::len);
        assert_eq!(counts, [1, 1, 2, 1, 1, 2, 1, 1, 2]);
        assert_ne!(Layer::Chosen.look(), Layer::Ours.look());
        assert_ne!(Layer::OurOutpost.look(), Layer::TheirOutpost.look());
        marks.clear();
        assert!(marks.rings.iter().all(Vec::is_empty));
        assert_ne!(Layer::Ours.look(), Layer::Theirs.look());
    }

    #[test]
    fn a_landing_closes_in_as_its_time_runs_out() {
        assert!(radius(1.0) > radius(0.1));
    }
}
