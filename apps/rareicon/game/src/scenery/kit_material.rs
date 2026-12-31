//! The kit's own material: the atlas, cut out and unlit as `StandardMaterial`
//! drew it, with the cutaway moved into the shader. Each vertex carries which
//! building, storey and part its piece is, packed into one `u32`, and one
//! uniform says which building is cut at which storey. A house cut open is
//! then a uniform write, not a `Visibility` flip on a mesh a storey, and a
//! chunk's every building stays one draw however many are in it.
//!
//! The same uniform says which buildings stand between the camera and the
//! player or the party, each cut as if the body were in it a dither at a time,
//! and where those bodies are, so a wall run is stubbed only round them and a
//! back wall holed: nobody is lost behind a house they are not in.
//!
//! The cutaway rule is `kit_material.wesl`'s `kit_shown`; the tests hold a
//! copy of it to the table the cutaway was written from.

use bevy::asset::uuid_handle;
use bevy::mesh::{MeshVertexAttribute, MeshVertexBufferLayoutRef};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError, VertexFormat,
};
use bevy::shader::ShaderRef;
use rareicon_world::structures;

use crate::scenery::built::shade::ShadeView;

pub struct KitMaterialPlugin;

impl Plugin for KitMaterialPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<KitMaterial>::default())
            .add_systems(Startup, compile);
    }
}

/// Which building, storey and part a vertex's piece is. A `Uint32` rather
/// than a float holding the same bits: WebGL2 reads integer attributes, and a
/// float is exact only to 2^24.
pub const ATTRIBUTE_KIT: MeshVertexAttribute =
    MeshVertexAttribute::new("Kit", 0x6b69_745f_7061_636b, VertexFormat::Uint32);

/// Past bevy's own attributes, which run to the joint weights at 7.
const KIT_LOCATION: u32 = 8;

/// What grows up a wall: a vertex's height over its building's ground, the
/// height of the building's eaves, and the seed its face grows from, nought
/// for a face nothing grows on. The face's own height, since a faced card's
/// corners are slid along the view to be sorted and its world height is not
/// the wall's.
pub const ATTRIBUTE_VINE: MeshVertexAttribute =
    MeshVertexAttribute::new("Vine", 0x7669_6e65_5f77_616c, VertexFormat::Float32x3);

const VINE_LOCATION: u32 = 9;

/// The arch a portcullis's grille is cut to, on its own mesh alone: the
/// arch's middle at its sill on the screen, in the view's units, its half
/// span -- below nought for an arch in a wall along y -- and its crown, in
/// tiles. A card is the art of a piece drawn flat, so where on the grille's
/// plane a pixel of it is follows from where on the screen it is, and one
/// grille of any length is cut to any arch.
pub const ATTRIBUTE_CLIP: MeshVertexAttribute =
    MeshVertexAttribute::new("Clip", 0x636c_6970_5f61_7263, VertexFormat::Float32x4);

const CLIP_LOCATION: u32 = 10;

/// A banner's or a flag's cloth, on a chunk's mesh only where one hangs, and
/// nought on every other piece of it: its piece's rectangle in the atlas,
/// which a row moved aside must not read past.
pub const ATTRIBUTE_CLOTH: MeshVertexAttribute =
    MeshVertexAttribute::new("Cloth", 0x636c_6f74_685f_7263, VertexFormat::Float32x4);

const CLOTH_LOCATION: u32 = 11;

/// The rest of the cloth: atlas texels to a world pixel, below nought for a
/// flag flown out from its pole rather than a banner hung from its rod; its
/// share of a beat off its neighbours'; its swing in pixels, below nought on
/// a wall along y, which the wind's north share swings; and where it is held,
/// the pole's column or the rod's row.
pub const ATTRIBUTE_CLOTH_BEAT: MeshVertexAttribute =
    MeshVertexAttribute::new("ClothBeat", 0x636c_6f74_685f_6274, VertexFormat::Float32x4);

const CLOTH_BEAT_LOCATION: u32 = 12;

const PART_BITS: u32 = 3;
const STOREY_BITS: u32 = 5;
const STOREY_SHIFT: u32 = PART_BITS;
const BUILDING_SHIFT: u32 = PART_BITS + STOREY_BITS;
const PART_MASK: u32 = (1 << PART_BITS) - 1;
const STOREY_MASK: u32 = (1 << STOREY_BITS) - 1;

/// The top bit: a piece of the ring a walled city shows the camera -- its
/// south and east wall runs and what stands on their lines -- which is cut
/// to its stubs while the player is inside the walls.
const RING: u32 = 1 << 31;

/// The next: a wall of a building's body, its back walls, which still stand
/// between the camera and a body behind the building when it is cut as if
/// the body were in it, and are holed round the body instead.
const WALL: u32 = 1 << 30;

/// The next: a wall inside a building, a partition, as against its shell.
/// The house the player is in is holed round them through its inner walls
/// alone: through its shell was a window onto the street from upstairs.
const INNER: u32 = 1 << 29;
const BUILDING_MASK: u32 = (INNER >> BUILDING_SHIFT) - 1;

/// How far round a body behind a building its back walls are holed, in
/// scene units.
pub const BACK_ROUND: f32 = 1.8;

/// A [`KitFade`]'s radius for a building seen through whole rather than cut:
/// a dock tower has no storeys to cut it at, and holed round a body it hid
/// the body's whole way up its stair.
pub const SEE_THROUGH: f32 = -1.0;

/// How far round a hidden body every roof nearer the camera than it is
/// thinned, in scene units: past what one building's cut reaches, so a
/// crowded street's roofs part however many stand in the way.
const ROOF_ROUND: f32 = 4.5;

/// How much of a room's inner walls on the camera's side is dithered away,
/// seen through all the way: a partition is still there, only thinner.
const ROOM_THROUGH: f32 = 0.6;

/// How far off a room's edge, in tiles, a wall's face is still on it: past
/// half a partition's thickness, short of the next tile's middle.
const ROOM_EDGE: f32 = 0.35;

/// How much of a building seen through is dithered away, faded all the way:
/// enough to see who is behind it, not so much that it is lost.
const THROUGH: f32 = 0.6;

/// The most buildings a packed vertex can name, nought being none.
pub const MOST_BUILDINGS: u32 = BUILDING_MASK;
/// The highest storey a packed vertex can name.
pub const MOST_STOREYS: u8 = STOREY_MASK as u8;

/// The alpha below which an atlas texel is not there: `AlphaMode::Mask`'s.
const MASK: f32 = 0.5;

/// How many bodies a wall is stubbed round at once: the player and the first
/// of the party.
pub const SEEN: usize = 4;

/// How many buildings can be cut away for a body behind them at once,
/// nearest the camera first, each at its own point of its fade.
pub const FADED: usize = 4;

/// What a cutaway does with a piece: [`structures::Part`], and a floor apart
/// from the rest of a storey's body, which a cut takes with its storey. A
/// ground floor is never seen through: it lies on the ground, and a hole in it
/// in front of a body only shows the dirt under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum KitPart {
    Body = 0,
    Front = 1,
    Stub = 2,
    Roof = 3,
    Floor = 4,
    /// Open water laid flat, which the shader moves.
    Water = 5,
}

impl From<structures::Part> for KitPart {
    fn from(part: structures::Part) -> Self {
        match part {
            structures::Part::Body => KitPart::Body,
            structures::Part::Front => KitPart::Front,
            structures::Part::Stub => KitPart::Stub,
            structures::Part::Roof => KitPart::Roof,
        }
    }
}

/// A piece of `building`, or of nothing that is cut away or seen through -- a
/// settlement's fence, a prop -- for `None`, on `storey`, as `part`.
pub fn pack(building: Option<u32>, storey: u8, part: KitPart) -> u32 {
    let building = building.map_or(0, packed);
    debug_assert!(storey <= MOST_STOREYS, "storey {storey} does not pack");
    building << BUILDING_SHIFT | (u32::from(storey) & STOREY_MASK) << STOREY_SHIFT | part as u32
}

/// `building` as a vertex and the uniform name it: one up, nought being none.
pub fn packed(building: u32) -> u32 {
    debug_assert!(
        building < MOST_BUILDINGS,
        "building {building} does not pack"
    );
    (building + 1) & MOST_BUILDINGS
}

/// `kit` as a piece of a walled city's ring.
pub fn ringed(kit: u32) -> u32 {
    kit | RING
}

/// `kit` as a wall.
pub fn walled(kit: u32) -> u32 {
    kit | WALL
}

/// `kit` as a wall inside a building.
pub fn inner(kit: u32) -> u32 {
    walled(kit) | INNER
}

/// Which building is cut open, at which storey.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
pub struct KitCut {
    /// As packed: the building's id plus one.
    pub building: u32,
    pub storey: u32,
    pub enabled: u32,
    /// What everything but the cut storey is multiplied by while a cut is on.
    pub dim: f32,
    /// How far the ring is cut to its stubs: nought whole, one cut.
    pub ring: f32,
}

impl KitCut {
    /// Nothing cut, nothing dimmed.
    pub const WHOLE: KitCut = KitCut {
        building: 0,
        storey: 0,
        enabled: 0,
        dim: 1.0,
        ring: 0.0,
    };

    /// `building` cut open at `storey`, or [`Self::WHOLE`] for `None`: the
    /// `(house, storey)` the player is in.
    pub fn at(cut: Option<(u32, u8)>) -> Self {
        match cut {
            Some((building, storey)) => KitCut {
                building: packed(building),
                storey: u32::from(storey),
                enabled: 1,
                ..Self::WHOLE
            },
            None => Self::WHOLE,
        }
    }

    /// The same, with the ring `ring` of the way cut to its stubs.
    pub fn ringed(self, ring: f32) -> Self {
        KitCut { ring, ..self }
    }
}

impl Default for KitCut {
    fn default() -> Self {
        Self::WHOLE
    }
}

/// A building cut away for a body behind it: cut as if the body were in it,
/// at the body's storey, `fade` of the way -- an ordered dither, since one
/// mesh a chunk cut by a mask blends nothing. With a `radius`, only what of
/// it is within that of a body on the screen goes: a wall run hundreds of
/// tiles long, stubbed round the body and whole past it.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq, Default)]
pub struct KitFade {
    /// As packed; nought is none.
    pub building: u32,
    pub storey: u32,
    pub fade: f32,
    /// In scene units; nought for the whole building, [`SEE_THROUGH`] for
    /// all of it seen through.
    pub radius: f32,
}

/// Where the bodies a wall is stubbed round are.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq, Default)]
pub struct KitSee {
    /// Each body: its feet in the scene, `w` one where there is a body and
    /// nought where there is none.
    pub eyes: [Vec4; SEEN],
    /// How far the roofs round a hidden body are thinned, nought to one; how
    /// far above its feet the stubbed round is centred, in scene units; how
    /// much of its edge is dithered, as a fraction of its width; and canvas
    /// texels to an art pixel, which every dither is stepped by.
    pub reach: Vec4,
}

/// Everything the kit's uniform says.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq, Default)]
pub struct KitShow {
    /// First: a uniform's array starts on sixteen bytes, and the cut is
    /// twenty.
    pub faded: [KitFade; FADED],
    pub cut: KitCut,
    pub see: KitSee,
    /// What flies over, as [`crate::iso::Overhead::craft`] gives it.
    pub craft: Vec4,
    /// The rooms of the house the player is in whose inner walls on the
    /// camera's side are seen through, each its south-west and past its
    /// north-east in world tiles: the one they are in, and the one they left.
    pub rooms: [Vec4; 2],
    /// How far each of those is seen through, nought to one.
    pub room: Vec4,
    /// Up to four sealed buildings near the bodies, as packed, nought for
    /// none: never cut, faded or thinned for anyone outside them.
    pub sealed: UVec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct KitMaterial {
    #[texture(0)]
    #[sampler(1)]
    pub atlas: Handle<Image>,
    #[uniform(2)]
    pub show: KitShow,
    /// What is built round about, for the shade it throws on a street.
    #[texture(20)]
    pub field: Option<Handle<Image>>,
    #[uniform(21)]
    pub shade: ShadeView,
    /// What was spilled on a street; see `actor::blood`.
    #[texture(22)]
    pub blood: Option<Handle<Image>>,
    #[uniform(23)]
    pub blood_view: Vec4,
}

impl KitMaterial {
    pub fn new(atlas: Handle<Image>) -> Self {
        KitMaterial {
            atlas,
            show: KitShow::default(),
            field: None,
            shade: ShadeView::default(),
            blood: None,
            blood_view: Vec4::ZERO,
        }
    }
}

impl Material for KitMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Mask(MASK)
    }

    /// Bevy's own prepass and shadow shaders would read neither the kit
    /// attribute nor the uniform, and draw every piece whole into depth: a
    /// cut storey's walls, unseen, still hiding whoever stands behind them.
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    /// Both faces, as the cards are, and the kit attribute where the shader
    /// reads it: a mesh without one fails here, said in the log, rather than
    /// drawing every piece of it as an uncut body.
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        let mut attributes = vec![
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
            ATTRIBUTE_KIT.at_shader_location(KIT_LOCATION),
            ATTRIBUTE_VINE.at_shader_location(VINE_LOCATION),
        ];
        // A portcullis's mesh alone carries its arch, and is the one variant
        // that cuts to it: every other mesh pays nothing for it.
        if layout.0.contains(ATTRIBUTE_CLIP) {
            attributes.push(ATTRIBUTE_CLIP.at_shader_location(CLIP_LOCATION));
            descriptor.vertex.shader_defs.push("KIT_CLIP".into());
            if let Some(fragment) = descriptor.fragment.as_mut() {
                fragment.shader_defs.push("KIT_CLIP".into());
            }
        } else if layout.0.contains(ATTRIBUTE_CLOTH) {
            attributes.push(ATTRIBUTE_CLOTH.at_shader_location(CLOTH_LOCATION));
            attributes.push(ATTRIBUTE_CLOTH_BEAT.at_shader_location(CLOTH_BEAT_LOCATION));
            descriptor.vertex.shader_defs.push("KIT_CLOTH".into());
            if let Some(fragment) = descriptor.fragment.as_mut() {
                fragment.shader_defs.push("KIT_CLOTH".into());
            }
        }
        descriptor.vertex.buffers = vec![layout.0.get_layout(&attributes)?];
        Ok(())
    }
}

/// `material`'s uniform set to `show`, written only when it changes: a write
/// marks the asset changed and re-uploads its bind group, and this is asked
/// every frame.
pub fn show_to(materials: &mut Assets<KitMaterial>, material: &Handle<KitMaterial>, show: KitShow) {
    if let Some(kit) = materials.get(material)
        && kit.show != show
        && let Some(mut kit) = materials.get_mut(material)
    {
        kit.show = show;
    }
}

const SHADER: Handle<Shader> = uuid_handle!("4b1e7c92-0d3a-4f68-b5e1-9a27c3d8f604");

/// The packing as WGSL constants, so the shader unpacks what [`pack`] packed
/// rather than its own copy of the layout.
fn shader_constants() -> String {
    let u = |name: &str, value: u32| format!("const {name}: u32 = {value}u;\n");
    [
        u("KIT_STOREY_SHIFT", STOREY_SHIFT),
        u("KIT_BUILDING_SHIFT", BUILDING_SHIFT),
        u("KIT_BUILDING_MASK", BUILDING_MASK),
        u("KIT_RING", RING),
        u("KIT_WALL", WALL),
        u("KIT_INNER", INNER),
        format!("const KIT_BACK_ROUND: f32 = {BACK_ROUND:?};\n"),
        format!("const KIT_THROUGH: f32 = {THROUGH:?};\n"),
        format!("const KIT_ROOF_ROUND: f32 = {ROOF_ROUND:?};\n"),
        format!("const KIT_ROOM_THROUGH: f32 = {ROOM_THROUGH:?};\n"),
        format!("const KIT_ROOM_EDGE: f32 = {ROOM_EDGE:?};\n"),
        u("KIT_STOREY_MASK", STOREY_MASK),
        u("KIT_PART_MASK", PART_MASK),
        u("KIT_BODY", KitPart::Body as u32),
        u("KIT_FRONT", KitPart::Front as u32),
        u("KIT_STUB", KitPart::Stub as u32),
        u("KIT_ROOF", KitPart::Roof as u32),
        u("KIT_FLOOR", KitPart::Floor as u32),
        u("KIT_WATER", KitPart::Water as u32),
        format!("const KIT_SEEN: u32 = {SEEN}u;\n"),
        format!("const KIT_FADED: u32 = {FADED}u;\n"),
        format!("const KIT_MASK: f32 = {MASK:?};\n"),
        format!("const KIT_STOREY: f32 = {:?};\n", structures::STOREY),
        format!(
            "const KIT_GREAT_SPRING: f32 = {:?};\n",
            rareicon_world::sizing::GREAT_SPRING
        ),
        format!(
            "const KIT_CLOTH_RATE: f32 = {:?};\n",
            crate::scenery::flag::RATE
        ),
        crate::iso::shader_constants(),
    ]
    .concat()
}

fn source() -> String {
    format!(
        "{}{}",
        shader_constants(),
        include_str!("kit_material.wesl")
    )
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(source(), "rareicon/scenery/kit_material.wesl"),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use structures::{Layer, Part};

    /// [`pack`] for a house's piece in its layer.
    fn pack_layer(house: u16, layer: Layer) -> u32 {
        pack(Some(u32::from(house)), layer.storey, layer.part.into())
    }

    /// What [`pack`] packed.
    fn unpack(kit: u32) -> (Option<u32>, u8, KitPart) {
        let building = kit >> BUILDING_SHIFT & BUILDING_MASK;
        let part = [
            KitPart::Body,
            KitPart::Front,
            KitPart::Stub,
            KitPart::Roof,
            KitPart::Floor,
            KitPart::Water,
        ]
        .into_iter()
        .find(|part| *part as u32 == kit & PART_MASK)
        .unwrap_or(KitPart::Body);
        (
            building.checked_sub(1),
            ((kit >> STOREY_SHIFT) & STOREY_MASK) as u8,
            part,
        )
    }

    /// What the shader does with a piece's pixels.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Way {
        Gone,
        Drawn,
        FadesOut(f32),
        FadesIn(f32),
        RoundOut(f32),
        RoundIn(f32),
    }

    /// `kit_cutaway`, line for line, but for whether it is for a body
    /// outside the building, which [`drawn`] asks after itself.
    fn cutaway(kit: u32, show: &KitShow) -> Option<(u32, f32, f32)> {
        let building = kit >> BUILDING_SHIFT & BUILDING_MASK;
        let cut = show.cut;
        if cut.enabled != 0 && building != 0 && building == cut.building {
            return Some((cut.storey, 1.0, 0.0));
        }
        if sealed(kit, show) {
            return None;
        }
        if building != 0
            && let Some(faded) = show
                .faded
                .iter()
                .find(|faded| faded.building == building && faded.fade > 0.0)
        {
            return Some((faded.storey, faded.fade, faded.radius));
        }
        (kit & RING != 0 && cut.ring > 0.0).then_some((0, cut.ring, 0.0))
    }

    /// `kit_sealed`, line for line.
    fn sealed(kit: u32, show: &KitShow) -> bool {
        let building = kit >> BUILDING_SHIFT & BUILDING_MASK;
        building != 0 && show.sealed.to_array().contains(&building)
    }

    /// `kit_drawn`, line for line.
    fn drawn(kit: u32, show: &KitShow) -> Way {
        let (_, storey, part) = unpack(kit);
        let storey = u32::from(storey);
        let Some((at, fade, radius)) = cutaway(kit, show) else {
            return match part {
                KitPart::Stub => Way::Gone,
                KitPart::Roof if show.see.reach.x > 0.0 && !sealed(kit, show) => {
                    Way::RoundOut(show.see.reach.x)
                }
                _ => Way::Drawn,
            };
        };
        let gone = part == KitPart::Roof || storey > at || (part == KitPart::Front && storey == at);
        let stub = part == KitPart::Stub && storey == at;
        if part == KitPart::Stub && !stub {
            return Way::Gone;
        }
        if radius < 0.0 {
            return match part {
                KitPart::Stub => Way::Gone,
                _ => Way::FadesOut(fade * THROUGH),
            };
        }
        let round = radius > 0.0;
        let building = kit >> BUILDING_SHIFT & BUILDING_MASK;
        let mine = show.cut.enabled != 0 && building == show.cut.building;
        let for_a_body = (mine && kit & INNER != 0)
            || (!mine && show.faded.iter().any(|faded| faded.building == building));
        if for_a_body && !round && kit & WALL != 0 && part == KitPart::Body && storey == at {
            return Way::RoundOut(fade);
        }
        match (fade >= 1.0 && !round, gone, stub, round) {
            (true, true, _, _) => Way::Gone,
            (true, false, _, _) => Way::Drawn,
            (false, true, _, false) => Way::FadesOut(fade),
            (false, true, _, true) => Way::RoundOut(fade),
            (false, false, true, false) => Way::FadesIn(fade),
            (false, false, true, true) => Way::RoundIn(fade),
            (false, false, false, _) => Way::Drawn,
        }
    }

    /// Whether a piece is drawn whole under `cut` and nothing else.
    fn shown(kit: u32, cut: KitCut) -> bool {
        let show = KitShow { cut, ..default() };
        drawn(kit, &show) == Way::Drawn
    }

    /// `built::shown`, the rule the toggled meshes were cut by.
    fn toggled(layer: Layer, cut: Option<u8>) -> bool {
        match cut {
            None => layer.part != Part::Stub,
            Some(cut) => match layer.part {
                Part::Roof => false,
                _ if layer.storey > cut => false,
                Part::Body => true,
                Part::Front => layer.storey < cut,
                Part::Stub => layer.storey == cut,
            },
        }
    }

    #[test]
    fn what_is_packed_unpacks() {
        for building in [None, Some(0), Some(1), Some(99), Some(MOST_BUILDINGS - 1)] {
            for storey in 0..=MOST_STOREYS {
                for part in [KitPart::Body, KitPart::Stub, KitPart::Floor, KitPart::Water] {
                    let kit = pack(building, storey, part);
                    assert_eq!(unpack(kit), (building, storey, part));
                    assert_eq!(unpack(ringed(kit)), (building, storey, part));
                    assert_eq!(unpack(walled(ringed(kit))), (building, storey, part));
                }
            }
        }
        assert_eq!(unpack(0), (None, 0, KitPart::Body));
    }

    #[test]
    fn a_cut_is_the_toggled_meshes_cut() {
        let parts = [Part::Body, Part::Front, Part::Stub, Part::Roof];
        for house in [0u16, 7] {
            for storey in 0..4 {
                for part in parts {
                    let layer = Layer { storey, part };
                    let kit = pack_layer(house, layer);
                    assert_eq!(shown(kit, KitCut::WHOLE), toggled(layer, None));
                    for at in 0..4 {
                        let ours = KitCut::at(Some((u32::from(house), at)));
                        let theirs = KitCut::at(Some((u32::from(house) + 1, at)));
                        assert_eq!(shown(kit, ours), toggled(layer, Some(at)), "{layer:?} {at}");
                        assert_eq!(shown(kit, theirs), toggled(layer, None), "{layer:?} {at}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_ring_cut_is_a_cut_at_the_ground_of_everything_ringed() {
        let ring = KitCut::WHOLE.ringed(1.0);
        let wall = |storey, part| ringed(pack(Some(9), storey, part));
        assert!(shown(wall(0, KitPart::Body), ring));
        assert!(shown(wall(0, KitPart::Stub), ring));
        assert!(!shown(wall(0, KitPart::Front), ring));
        assert!(!shown(wall(1, KitPart::Front), ring));
        assert!(!shown(wall(2, KitPart::Roof), ring));
        // Unringed, the same building stands whole; ringed, it stands whole
        // until the ring is cut.
        assert!(shown(pack(Some(9), 1, KitPart::Front), ring));
        assert!(shown(wall(1, KitPart::Front), KitCut::WHOLE));
        assert!(!shown(wall(0, KitPart::Stub), KitCut::WHOLE));
        // The house the player is in is cut at their storey, ring or none.
        let inside = KitCut::at(Some((9, 1))).ringed(1.0);
        assert!(shown(wall(1, KitPart::Body), inside));
        assert!(shown(wall(0, KitPart::Front), inside));
        assert!(!shown(wall(2, KitPart::Front), inside));
        assert_eq!(unpack(wall(2, KitPart::Roof)), (Some(9), 2, KitPart::Roof));
    }

    /// A building between the camera and a body is cut as the body's own
    /// would be, a dither at a time: what the cut takes fades out, its stubs
    /// fade in, its floors and lower walls stay.
    #[test]
    fn a_building_in_the_way_fades_to_its_cut() {
        let faded = |fade, radius| KitShow {
            faded: [
                KitFade {
                    building: packed(5),
                    storey: 1,
                    fade,
                    radius,
                },
                KitFade::default(),
                KitFade::default(),
                KitFade::default(),
            ],
            ..default()
        };
        let piece = |storey, part| pack(Some(5), storey, part);
        let half = faded(0.5, 0.0);
        assert_eq!(drawn(piece(2, KitPart::Roof), &half), Way::FadesOut(0.5));
        assert_eq!(drawn(piece(2, KitPart::Body), &half), Way::FadesOut(0.5));
        assert_eq!(drawn(piece(1, KitPart::Front), &half), Way::FadesOut(0.5));
        assert_eq!(drawn(piece(1, KitPart::Stub), &half), Way::FadesIn(0.5));
        assert_eq!(drawn(piece(1, KitPart::Body), &half), Way::Drawn);
        assert_eq!(drawn(piece(1, KitPart::Floor), &half), Way::Drawn);
        assert_eq!(drawn(piece(0, KitPart::Front), &half), Way::Drawn);
        assert_eq!(drawn(piece(0, KitPart::Stub), &half), Way::Gone);
        // Faded all the way, it is the cut itself, collapsed rather than
        // dithered; not faded at all, it is whole.
        for layer in [(2, KitPart::Roof), (1, KitPart::Front), (1, KitPart::Stub)] {
            let piece = piece(layer.0, layer.1);
            let cut = KitCut::at(Some((5, 1)));
            assert_eq!(
                drawn(piece, &faded(1.0, 0.0)) == Way::Drawn,
                shown(piece, cut)
            );
            assert_eq!(
                drawn(piece, &faded(0.0, 0.0)) == Way::Drawn,
                shown(piece, KitCut::WHOLE)
            );
        }
        // Its back walls are holed round the body behind them rather than
        // cut, and only on the body's storey.
        let back = |storey| walled(piece(storey, KitPart::Body));
        assert_eq!(drawn(back(1), &half), Way::RoundOut(0.5));
        assert_eq!(drawn(back(1), &faded(1.0, 0.0)), Way::RoundOut(1.0));
        assert_eq!(drawn(back(0), &half), Way::Drawn);
        // In the house it stands in, an inner wall on its storey is holed
        // round it as well, where it stands between the body and the camera;
        // the house's shell is not, nor an inner wall on another storey.
        let inside = KitShow {
            cut: KitCut::at(Some((5, 1))),
            ..default()
        };
        let partition = |storey| inner(piece(storey, KitPart::Body));
        assert_eq!(drawn(partition(1), &inside), Way::RoundOut(1.0));
        assert_eq!(drawn(partition(0), &inside), Way::Drawn);
        assert_eq!(drawn(back(1), &inside), Way::Drawn);
        // Another building is untouched.
        assert_eq!(drawn(pack(Some(6), 2, KitPart::Roof), &half), Way::Drawn);
        // A wall is taken only round the body, however far it has faded.
        let wall = faded(1.0, 3.0);
        assert_eq!(drawn(piece(1, KitPart::Front), &wall), Way::RoundOut(1.0));
        assert_eq!(drawn(piece(1, KitPart::Stub), &wall), Way::RoundIn(1.0));
    }

    /// A building seen through goes partly, every piece of it alike and
    /// whatever storey the body is on, and never all the way.
    #[test]
    fn a_building_seen_through_thins_whole() {
        let through = |fade| KitShow {
            faded: [
                KitFade {
                    building: packed(5),
                    storey: 0,
                    fade,
                    radius: SEE_THROUGH,
                },
                KitFade::default(),
                KitFade::default(),
                KitFade::default(),
            ],
            ..default()
        };
        for fade in [0.5, 1.0] {
            let show = through(fade);
            for storey in 0..3 {
                for part in [KitPart::Body, KitPart::Front, KitPart::Roof, KitPart::Floor] {
                    let piece = pack(Some(5), storey, part);
                    assert_eq!(drawn(piece, &show), Way::FadesOut(fade * THROUGH));
                    assert_eq!(drawn(walled(piece), &show), Way::FadesOut(fade * THROUGH));
                }
                assert_eq!(
                    drawn(pack(Some(5), storey, KitPart::Stub), &show),
                    Way::Gone
                );
            }
        }
        assert!(THROUGH < 1.0);
    }

    /// While a body is hidden, every roof no cut has taken is thinned round
    /// it, as far as the roofs have eased; walls and floors are left.
    #[test]
    fn a_hidden_body_thins_the_roofs_round_it() {
        let roofs = |amount| KitShow {
            see: KitSee {
                reach: Vec4::new(amount, 0.0, 0.0, 0.0),
                ..default()
            },
            ..default()
        };
        let half = roofs(0.5);
        assert_eq!(
            drawn(pack(Some(7), 1, KitPart::Roof), &half),
            Way::RoundOut(0.5)
        );
        assert_eq!(drawn(pack(Some(7), 1, KitPart::Body), &half), Way::Drawn);
        assert_eq!(drawn(pack(Some(7), 0, KitPart::Front), &half), Way::Drawn);
        assert_eq!(
            drawn(pack(Some(7), 1, KitPart::Roof), &roofs(0.0)),
            Way::Drawn
        );
        // A house already cut is cut as it was.
        let cut = KitShow {
            cut: KitCut::at(Some((7, 0))),
            ..half
        };
        assert_eq!(drawn(pack(Some(7), 1, KitPart::Roof), &cut), Way::Gone);
    }

    /// A sealed building near a body is left whole for it: not faded though a
    /// fade names it, its roof not thinned, and only the house the body is in
    /// cut open.
    #[test]
    fn a_sealed_building_is_never_opened_from_outside() {
        let show = KitShow {
            faded: [
                KitFade {
                    building: packed(5),
                    storey: 0,
                    fade: 1.0,
                    radius: 0.0,
                },
                KitFade::default(),
                KitFade::default(),
                KitFade::default(),
            ],
            see: KitSee {
                reach: Vec4::new(1.0, 0.0, 0.0, 0.0),
                ..default()
            },
            sealed: UVec4::new(packed(5), 0, 0, 0),
            ..default()
        };
        for part in [KitPart::Roof, KitPart::Front, KitPart::Body] {
            assert_eq!(drawn(pack(Some(5), 1, part), &show), Way::Drawn, "{part:?}");
        }
        assert_eq!(drawn(pack(Some(5), 0, KitPart::Stub), &show), Way::Gone);
        let inside = KitShow {
            cut: KitCut::at(Some((5, 0))),
            ..show
        };
        assert_eq!(drawn(pack(Some(5), 1, KitPart::Roof), &inside), Way::Gone);
    }

    /// The ring eases to its stubs as a faded building does.
    #[test]
    fn the_ring_fades_to_its_stubs() {
        let ring = KitShow {
            cut: KitCut::WHOLE.ringed(0.25),
            ..default()
        };
        let wall = |storey, part| ringed(pack(Some(9), storey, part));
        assert_eq!(drawn(wall(1, KitPart::Front), &ring), Way::FadesOut(0.25));
        assert_eq!(drawn(wall(0, KitPart::Front), &ring), Way::FadesOut(0.25));
        assert_eq!(drawn(wall(0, KitPart::Stub), &ring), Way::FadesIn(0.25));
        assert_eq!(drawn(pack(Some(9), 1, KitPart::Front), &ring), Way::Drawn);
    }

    /// Laid out as a uniform may be: an array off sixteen bytes panics in
    /// the render world, not here, unless asked.
    #[test]
    fn the_uniform_is_a_uniform() {
        use bevy::render::render_resource::encase::UniformBuffer;
        let mut buffer = UniformBuffer::new(Vec::<u8>::new());
        buffer.write(&KitShow::default()).unwrap();
    }

    #[test]
    fn a_floor_goes_with_its_storey() {
        let cut = KitCut::at(Some((3, 1)));
        assert!(shown(pack(Some(3), 0, KitPart::Floor), cut));
        assert!(shown(pack(Some(3), 1, KitPart::Floor), cut));
        assert!(!shown(pack(Some(3), 2, KitPart::Floor), cut));
    }

    #[test]
    fn what_is_no_building_is_never_cut() {
        for at in 0..4 {
            let cut = KitCut::at(Some((0, at)));
            for storey in 0..4 {
                assert!(shown(pack(None, storey, KitPart::Roof), cut));
                assert!(!shown(pack(None, storey, KitPart::Stub), cut));
            }
        }
    }

    #[test]
    fn the_shader_unpacks_with_the_packing_constants() {
        let source = source();
        for name in [
            "KIT_STOREY_SHIFT",
            "KIT_BUILDING_SHIFT",
            "KIT_STOREY_MASK",
            "KIT_PART_MASK",
            "KIT_FRONT",
            "KIT_STUB",
            "KIT_ROOF",
            "KIT_FLOOR",
            "KIT_WATER",
            "KIT_RING",
            "KIT_WALL",
            "KIT_INNER",
            "KIT_BACK_ROUND",
            "KIT_THROUGH",
            "KIT_ROOF_ROUND",
            "KIT_ROOM_THROUGH",
            "KIT_ROOM_EDGE",
            "KIT_BUILDING_MASK",
            "KIT_SEEN",
            "KIT_FADED",
            "KIT_MASK",
            "KIT_STOREY",
        ] {
            assert!(source.contains(&format!("const {name}")), "{name}");
            assert!(
                include_str!("kit_material.wesl").contains(name),
                "the shader never reads {name}"
            );
        }
        assert!(source.contains(&format!("@location({KIT_LOCATION}) kit: u32")));
        assert!(source.contains(&format!("@location({VINE_LOCATION}) vine: vec3<f32>")));
    }
}
