//! What is built, drawn: every structure as the kit pieces it lists, each
//! stood up as a card, all of a chunk's in one mesh off one atlas. The kit is
//! rendered by `tools/kit` (`moon run kit:render kit:pack kit:check
//! kit:install`).
//!
//! A house's walls and roof are slid along the view onto the face they stand
//! for, so a walker is sorted against them pixel by pixel. Every vertex says
//! which building, storey and part it is, and [`KitMaterial`] does every
//! cutaway from one uniform, so a city is a draw a chunk.

use crate::iso::Sprite;
use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext, RenderAssetUsages};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::sprite::Anchor;
use rareicon_world::access::{self, Access, Bearer, Door, Glazing, Sight};
use rareicon_world::bridge::{Bridge, BridgeRebuilt, InRegion, Span};
use rareicon_world::estate::{Following, Rebuilt, Swap, Town, WayRebuilt};
use rareicon_world::farming::{FALLOW, Field, Look, Sown};
use rareicon_world::generated::{self, Generated};
use rareicon_world::great_doors::{self, DoorId, Swinging};
use rareicon_world::settlement::{
    Building, Buildings, InSettlement, RowId, Settlement, SettlementRow,
};
use rareicon_world::structures::{self, Storey, Tower, Wall};
use serde::Deserialize;

use crate::actor::party::Party;
use crate::actor::player::Player;
use crate::iso::{self, DECK_OVER_WATER, K};
use crate::scenery::kit_material::{
    self, FADED, KitCut, KitFade, KitMaterial, KitMaterialPlugin, KitPart, KitSee, KitShow, SEEN,
};
use crate::world::chunk::{ChunkCoord, TILE_SIZE};

pub(crate) const ATLAS: &str = "kit/kit.png";
const LAYOUT: &str = "kit/kit.kit";

/// Toward the camera from a piece's foot, as a card is set: on the ground
/// itself it would sink into it.
const LIFTED: f32 = 0.05;

/// Toward the camera a tile of height puts a piece of a structure's body
/// before the one under it: nowhere near the half a tile its real height
/// would, which puts upper courses in front of whoever stands at its foot.
pub(crate) const STACKED: f32 = 0.002;

/// Toward the camera a flat piece is drawn per tile it is nearer than its
/// neighbour: enough to settle which of two overlapping floors is on top, and
/// a hundredth of the way to anyone standing on them.
const FLOOR_ORDER: f32 = 0.0005;

/// Added to every flat piece's order so none is negative: drawn away from the
/// camera, a chunk's north-west tiles went further than their lift off the
/// ground and sank under it, a band of bare earth across every square.
const FLOOR_ORDERS: f32 = crate::world::chunk::CHUNK_TILES as f32;

/// Toward the camera a piece stood up by its face is drawn per tile it is
/// nearer than another in the same plane: a moat's banks all lie in one, and
/// each block's end, which the nearer block covers, came through its coping
/// as a notch that came and went as the camera moved.
const FACED_ORDER: f32 = 0.0005;

/// In floor orders, how far over any floor the foot of something standing on
/// it is drawn: past the whole span a building's floors are ordered across.
const OVER_FLOOR: f32 = 80.0;

/// Toward the camera a tile of a house piece's nearness puts it before an
/// equal: two roof tiles side by side lie in one plane, and the end of the far
/// one's slab, which the near one's top covers, came through it as a seam.
const NEARER: f32 = 0.004;

pub mod shade;

pub struct BuiltPlugin;

impl Plugin for BuiltPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            KitMaterialPlugin,
            shade::ShadePlugin,
            super::lift::LiftPlugin,
        ))
        .init_asset::<KitLayout>()
        .init_asset_loader::<KitLoader>()
        .init_resource::<TownsRaised>()
        .init_resource::<Rebaking>()
        .add_systems(Startup, load)
        .add_systems(
            Update,
            (
                rehearse,
                raise,
                rebuild.after(Following),
                towns,
                bridges,
                fields,
                drawbridges,
                draw_up,
                hide,
                see,
            )
                .chain(),
        )
        .add_systems(
            Update,
            (hang_house_doors, swing_leaves, lift_portcullises)
                .chain()
                .after(Swinging)
                .after(access::rest),
        )
        .add_systems(
            PostUpdate,
            (
                (show, super::lift::fade_cars, hide_upstairs)
                    .chain()
                    .after(iso::Placing),
                follow_the_blood,
            ),
        );
    }
}

/// Compared through `get` first, as `shade::show` is: `get_mut` alone
/// re-uploads the kit's bind group.
fn follow_the_blood(
    stains: Option<Res<crate::actor::blood::StainField>>,
    kit: Option<Res<Kit>>,
    mut materials: ResMut<Assets<KitMaterial>>,
) {
    let (Some(stains), Some(kit)) = (stains, kit) else {
        return;
    };
    if let Some(drawn) = materials.get(&kit.material)
        && (drawn.blood != stains.field || drawn.blood_view != stains.view)
        && let Some(mut drawn) = materials.get_mut(&kit.material)
    {
        drawn.blood = stains.field.clone();
        drawn.blood_view = stains.view;
    }
}

#[derive(Resource)]
pub(crate) struct Kit {
    atlas: Handle<Image>,
    layout: Handle<KitLayout>,
    raised: bool,
    /// The realm's buildings being baked on a worker, every structure in it
    /// a mesh a chunk: a third of a second laid out on the frame at load.
    baking: Option<bevy_tasker::SpawnedTask<Result<Baked, IVec2>>>,
    /// Every chunk's mesh draws with this one; the cutaway and what is seen
    /// through are its uniform.
    material: Handle<KitMaterial>,
    /// Inside each walled city's walls, in tiles: where the player stands
    /// with the ring between them and the camera.
    walled: Vec<Rect>,
    /// Every building going to its cut or coming back, by building.
    fading: HashMap<u32, Fading>,
    /// How far the ring is cut to its stubs.
    ring: f32,
    /// How far the roofs round a hidden body are thinned, and the bodies
    /// last hidden, held while the roofs come back.
    roofs: f32,
    eyes: [Vec4; SEEN],
    /// Each room whose inner walls on the camera's side are seen through, or
    /// coming back: south-west and past north-east, in world tiles, and how
    /// far.
    rooms: Vec<(IVec2, IVec2, f32)>,
}

impl Kit {
    /// How far `building` is cut away, nought whole.
    pub(crate) fn faded(&self, building: u32) -> f32 {
        self.fading.get(&building).map_or(0.0, |fading| fading.fade)
    }
}

/// A kit piece as a sprite of its own, for what is drawn apart from the baked
/// ground: a market stall, which opens and shuts.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct KitSprites<'w> {
    kit: Option<Res<'w, Kit>>,
    layouts: Res<'w, Assets<KitLayout>>,
}

impl KitSprites<'_> {
    fn piece(&self, name: &str) -> Option<KitPiece> {
        let kit = self.kit.as_ref()?;
        self.layouts.get(&kit.layout)?.pieces.get(name).copied()
    }

    /// Whether the kit has loaded and has `name`.
    pub(crate) fn has(&self, name: &str) -> bool {
        self.piece(name).is_some()
    }

    /// The kit as a worker raises from it, once it and its atlas have loaded.
    pub(crate) fn apart(&self, images: &Assets<Image>) -> Option<Apart> {
        let kit = self.kit.as_ref()?;
        Some(Apart {
            layout: self.layouts.get(&kit.layout)?.clone(),
            sheet: images.get(&kit.atlas)?.size().as_vec2(),
        })
    }

    /// The sheet every piece is cut from.
    pub(crate) fn atlas(&self) -> Option<Handle<Image>> {
        Some(self.kit.as_ref()?.atlas.clone())
    }

    /// Whether `name` is laid flat on the ground rather than stood up.
    pub(crate) fn lies(&self, name: &str) -> bool {
        self.piece(name).is_some_and(|piece| piece.flat)
    }

    /// `name` drawn as a sprite stood on its ground origin.
    pub(crate) fn sprite(&self, name: &str) -> Option<(Sprite, Anchor)> {
        let piece = self.piece(name)?;
        let atlas = self.kit.as_ref()?.atlas.clone();
        Some((
            Sprite {
                image: atlas,
                rect: Some(piece.rect()),
                custom_size: Some(piece.size()),
                ..default()
            },
            piece.anchor(),
        ))
    }
}

/// A body hidden behind a building it may not see into: its cards are drawn
/// over the building as a silhouette.
#[derive(Component, Debug)]
pub struct Ghosted;

/// How near a body, in tiles, a sealed building's roof is kept whole: past
/// where any roof is thinned round one.
const SEALED_NEAR: f32 = 12.0;

/// Each building's [`Sight`] for whoever plays here, from its [`Access`]:
/// sealed where they could not go in. `RAREICON_SEAL` seals those it names,
/// `all` or house ids by commas.
fn see(
    mut commands: Commands,
    me: Option<Res<crate::net::Me>>,
    buildings: Query<(Entity, &Building, Ref<Access>, Option<&Sight>)>,
) {
    let asked = crate::dev::asked("seal");
    let known = me.as_ref().is_some_and(|me| me.is_changed());
    let bearer = Bearer {
        player: me.as_ref().map(|me| me.0.player_id),
        keys: &[],
    };
    for (entity, building, access, sight) in &buildings {
        if sight.is_some() && !access.is_changed() && !known {
            continue;
        }
        let wanted = match asked
            .as_deref()
            .is_some_and(|asked| access::named(asked, building.house))
        {
            true => Sight::Sealed,
            false => access.sight(bearer),
        };
        if sight != Some(&wanted) {
            commands.entity(entity).insert(wanted);
        }
    }
}

/// Towers are numbered after every house a packed vertex can name, so no
/// house's cut ever takes one.
pub(crate) const FIRST_TOWER: u32 = u16::MAX as u32 + 1;

/// Curtain wall runs are numbered after the towers.
const FIRST_RUN: u32 = FIRST_TOWER + 4096;

/// What a building, tower or wall run hides a body by, on its entity: a box
/// in the scene, from its footprint grown by its eaves and the ground under
/// it to its top.
#[derive(Component, Clone, Copy, Debug)]
struct Occluder {
    building: u32,
    /// South-west and north-east, in tiles.
    low: Vec2,
    high: Vec2,
    /// How far in from those its own ground starts: a body standing under
    /// the eaves outside is not in it.
    eaves: f32,
    ground: f32,
    top: f32,
    /// Of a walled city's ring, so stubbed while the ring is cut.
    ring: bool,
    /// Nought to cut it as if a body were in it, [`kit_material::SEE_THROUGH`]
    /// to see through it whole; else how far round a body it is taken, in
    /// scene units.
    radius: f32,
}

/// Past a house's room, in tiles, its walls and eaves reach.
const EAVES: f32 = 0.5;

/// Above the highest piece of a building placed, in tiles, its art reaches:
/// a ridge, a railing.
const CREST: f32 = 1.0;

/// How far below a building's top, in tiles, a body's feet still stand on it.
const ON_TOP: f32 = 0.05;

/// How high on a body the camera is looked for from, in tiles over its feet:
/// its shins and its head. Hidden at both, it is lost; at either, it is half
/// lost, which is when a player starts looking for themselves.
const LOOKED_FOR: [f32; 2] = [0.3, 1.6];

/// How far round a body a wall run in front of it goes to its stub, in scene
/// units: a run is tens of tiles long, and cut whole it opened the town.
const WALL_ROUND: f32 = 3.5;

/// How far up the screen from a body's feet the round it is stubbed in is
/// centred, and how much of its edge is dithered.
const ROUND_UP: f32 = 0.8;
const ROUND_RIM: f32 = 0.35;

/// How long a building in the way takes to go to its cut, or to stand whole
/// again, in seconds.
const FADE: f32 = 0.25;

impl Occluder {
    /// How far from `from` the line from it to the camera goes into this,
    /// if it does.
    fn hides(&self, from: Vec3) -> Option<f32> {
        let low = Vec3::new(self.low.x, self.ground, -self.high.y);
        let high = Vec3::new(self.high.x, self.top, -self.low.y);
        let toward = iso::view() * Vec3::Z;
        let (mut near, mut far) = (0.0_f32, f32::INFINITY);
        for axis in 0..3 {
            let (o, d) = (from[axis], toward[axis]);
            if d.abs() < 1e-6 {
                if o < low[axis] || o > high[axis] {
                    return None;
                }
                continue;
            }
            let (a, b) = ((low[axis] - o) / d, (high[axis] - o) / d);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        (near <= far).then_some(near)
    }

    /// Whether a body with its feet at `feet` stands on top of it, as one on
    /// a tower's deck or its gangway does: up there, it is under the body
    /// whichever side of it the body is on.
    fn bears(&self, feet: Vec3) -> bool {
        feet.y >= self.top - CREST - ON_TOP
    }

    /// How far a body at `tiles` is from its footprint, in tiles: nought in it.
    fn within(&self, tiles: Vec2) -> f32 {
        (self.low - tiles)
            .max(tiles - self.high)
            .max(Vec2::ZERO)
            .length()
    }

    /// Whether a body at `tiles` is in it, rather than behind it.
    fn holds(&self, tiles: Vec2) -> bool {
        tiles.cmpge(self.low + self.eaves).all() && tiles.cmple(self.high - self.eaves).all()
    }
}

/// Where each piece is in the atlas, as `tools/kit/pack.py` writes it, and the
/// sizes it was rendered at.
#[derive(Asset, TypePath, Deserialize, Clone)]
struct KitLayout {
    pieces: HashMap<String, KitPiece>,
    #[serde(default)]
    storey: Option<f32>,
    #[serde(default)]
    sizing: HashMap<String, f32>,
    #[serde(default = "one")]
    density: f32,
}

fn one() -> f32 {
    1.0
}

/// Tiles a side of the kit's patches of paving, cut a piece a tile.
const PAVING_PATCH: i32 = 4;

impl KitLayout {
    /// The piece for `name` laid on the tile at `at`: a paved tile is its
    /// place in its kind's patch, so the stones run on across the tiles
    /// rather than one tile's stones repeated.
    fn laid(&self, name: &str, at: Vec2) -> Option<&KitPiece> {
        let tile = at.floor().as_ivec2().rem_euclid(IVec2::splat(PAVING_PATCH));
        self.pieces
            .get(&format!("{name}_{}{}", tile.x, tile.y))
            .or_else(|| self.pieces.get(name))
    }
}

/// Every size the kit is rendered from, by the name `tools/kit`'s `sizing.py`
/// reads it by.
const SIZING: [(&str, f32); 15] = {
    use rareicon_world::sizing::*;
    [
        ("BODY", BODY),
        ("BODY_WORN", BODY_WORN),
        ("HEADROOM", HEADROOM),
        ("DOOR_HIGH", DOOR_HIGH),
        ("DOOR_WIDE", DOOR_WIDE),
        ("LINTEL", LINTEL),
        ("CEILING", CEILING),
        ("FLOOR", FLOOR),
        ("STOREY", STOREY),
        ("WALL", WALL),
        ("RAIL", RAIL),
        ("STAIR_RISE", STAIR_RISE),
        ("TABLE", TABLE),
        ("BENCH", BENCH),
        ("BED", BED),
    ]
};

/// What of the kit was rendered at other sizes than the walk rule's: a wall
/// drawn two tiles tall round a room three tall, a roof sunk into its walls.
/// Said rather than refused, since the kit still draws.
fn misfits(layout: &KitLayout) -> Vec<String> {
    let mut misfits = Vec::new();
    let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
    match layout.storey {
        Some(storey) if !near(storey, rareicon_world::sizing::STOREY) => {
            misfits.push(format!("storey {storey}"));
        }
        None => misfits.push("no storey".to_string()),
        _ => {}
    }
    for (name, size) in SIZING {
        match layout.sizing.get(name) {
            Some(drawn) if !near(*drawn, size) => misfits.push(format!("{name} {drawn}")),
            None => misfits.push(format!("no {name}")),
            _ => {}
        }
    }
    misfits
}

#[derive(Deserialize, Clone, Copy)]
struct KitPiece {
    /// x, y, width, height in the atlas.
    rect: [u32; 4],
    /// Where the piece's ground origin is, from its rectangle's top left.
    foot: [u32; 2],
    /// Laid flat at its height rather than stood up: a floor.
    #[serde(default)]
    flat: bool,
    /// Atlas texels to a world pixel, the layout's own, given each piece as
    /// it loads.
    #[serde(skip, default = "one")]
    density: f32,
}

impl KitPiece {
    /// In world pixels.
    fn size(self) -> Vec2 {
        Vec2::new(self.rect[2] as f32, self.rect[3] as f32) / self.density
    }

    /// The middle of the rectangle from the ground origin, up the screen, in
    /// world pixels.
    fn middle(self) -> Vec2 {
        let size = self.size();
        Vec2::new(
            size.x / 2.0 - self.foot[0] as f32 / self.density,
            self.foot[1] as f32 / self.density - size.y / 2.0,
        )
    }

    /// The anchor that stands a sprite of this piece on its ground origin.
    fn anchor(self) -> Anchor {
        Anchor(-self.middle() / self.size())
    }

    fn rect(self) -> Rect {
        let [x, y, w, h] = self.rect.map(|v| v as f32);
        Rect::new(x, y, x + w, y + h)
    }
}

#[derive(Debug, thiserror::Error)]
enum KitLoadError {
    #[error("reading asset: {0}")]
    Io(#[from] std::io::Error),
    #[error("parsing the kit layout: {0}")]
    Json(#[from] serde_json::Error),
}

/// Pieces the kit has no picture of its own for, drawn as another it has: a
/// trade's own counter is a stall by name, so one row works it, and a shop's
/// counter to look at, so it needs no new art. A kit that draws one of its
/// own keeps it.
const DRAWN_AS: [(&str, &str); 4] = [
    ("stall_arcana_s", "counter_x"),
    ("stall_arcana_s_closed", "counter_x"),
    ("stall_arcana_e", "counter_y"),
    ("stall_arcana_e_closed", "counter_y"),
];

#[derive(Default, TypePath)]
struct KitLoader;

impl AssetLoader for KitLoader {
    type Asset = KitLayout;
    type Settings = ();
    type Error = KitLoadError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _context: &mut LoadContext<'_>,
    ) -> Result<KitLayout, KitLoadError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let mut layout: KitLayout = serde_json::from_slice(&bytes)?;
        for piece in layout.pieces.values_mut() {
            piece.density = layout.density;
        }
        for (name, drawn) in DRAWN_AS {
            if let Some(piece) = layout.pieces.get(drawn).copied() {
                layout.pieces.entry(name.to_string()).or_insert(piece);
            }
        }
        Ok(layout)
    }

    fn extensions(&self) -> &[&str] {
        &["kit"]
    }
}

fn load(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(Kit {
        atlas: assets.load(ATLAS),
        layout: assets.load(LAYOUT),
        raised: false,
        baking: None,
        material: Handle::default(),
        walled: Vec::new(),
        fading: HashMap::default(),
        ring: 0.0,
        roofs: 0.0,
        eyes: [Vec4::ZERO; SEEN],
        rooms: Vec::new(),
    });
}

/// What every house of a settlement hides a body by, on the settlement's
/// entity and by house: a building respawned by a swap takes its own from
/// here again, and a generated place's go when it goes.
#[derive(Component, Default)]
struct Hides(HashMap<u16, Occluder>);

/// A chunk mesh of what is baked, by its chunk: a swap draws again only the
/// chunks it touched.
#[derive(Component)]
struct OfChunk(ChunkCoord);

/// Everything baked into the world, a mesh a chunk -- towers, houses, wall
/// runs and each settlement's ground -- and what each hides a body by.
struct Baked {
    chunks: HashMap<ChunkCoord, Quads>,
    towers: HashMap<usize, Occluder>,
    runs: HashMap<u16, Occluder>,
    hides: HashMap<RowId, Hides>,
    walled: Vec<Rect>,
}

/// The baked world raised from the estate as it stands.
fn bake(layout: &KitLayout, sheet: Vec2, dresses: &HashMap<u16, Option<Glazing>>) -> Baked {
    let mut chunks: HashMap<ChunkCoord, Quads> = HashMap::default();
    let mut towers = HashMap::default();
    // The rows' towers alone: a town's dock tower is raised with its town as
    // it streams in. Raising every one here asked the ground under towers
    // across the realm, and the roads of every province round them, before
    // the first frame.
    for (dock, structure) in structures::baked().enumerate() {
        towers.insert(
            dock,
            raise_tower(&mut chunks, layout, sheet, dock, &structure, None),
        );
    }

    let mut hides: HashMap<RowId, Hides> = HashMap::default();
    for standing in rareicon_world::settlement::standing() {
        let house = structures::House {
            id: standing.house,
            corner: standing.lot.corner,
            plan: standing.plan,
        };
        let occluder = raise_house(
            &mut chunks,
            layout,
            sheet,
            &house,
            dresses.get(&house.id),
            None,
        );
        hides
            .entry(standing.settlement.id)
            .or_default()
            .0
            .insert(house.id, occluder);
    }

    // A run is its own building, so the one it hides a body behind is holed
    // and no other; the south and east ones are the ring, cut to their stubs
    // from inside the walls.
    let mut runs = HashMap::default();
    let mut walled: HashMap<usize, Rect> = HashMap::default();
    for run in structures::runs() {
        let wall = run.wall;
        let (low, size) = (wall.low.as_vec2(), wall.size.as_vec2());
        let ground = iso::ground_at(low + size / 2.0);
        let raising = Raising {
            building: FIRST_RUN + u32::from(run.id),
            origin: Vec2::ZERO,
            ground,
            middle: low + size / 2.0,
            ring: wall.outward.faces_the_camera(),
            roomed: false,
            dress: &UNDRESSED,
        };
        let top = raising.raise(&mut chunks, layout, sheet, &run.pieces());
        runs.insert(
            run.id,
            Occluder {
                building: raising.building,
                low,
                high: low + size,
                eaves: 0.0,
                ground,
                top: ground + top + CREST,
                ring: raising.ring,
                radius: WALL_ROUND,
            },
        );
        let key = std::ptr::from_ref(run.settlement) as usize;
        let reach = Rect::from_corners(low, low + size);
        walled
            .entry(key)
            .and_modify(|all| *all = all.union(reach))
            .or_insert(reach);
    }

    for settlement in rareicon_world::settlement::settlements() {
        lay_ground(&mut chunks, layout, sheet, settlement);
    }

    Baked {
        chunks,
        towers,
        runs,
        hides,
        // Inside the walls is inside the runs' reach and off the runs
        // themselves.
        walled: walled
            .into_values()
            .map(|reach| reach.inflate(-2.0))
            .collect(),
    }
}

/// A tower's shafts and the pieces round its deck into `chunks`, and what it
/// hides a body by. Its core is its house's, which hides by its own.
fn raise_tower(
    chunks: &mut HashMap<ChunkCoord, Quads>,
    layout: &KitLayout,
    sheet: Vec2,
    dock: usize,
    structure: &structures::Structure,
    on: Option<f32>,
) -> Occluder {
    let building = FIRST_TOWER + dock as u32;
    let ground = on.unwrap_or_else(|| iso::ground_at(structure.stands / TILE_SIZE as f32));
    // Its shafts: the core is its house's, which hides by its own.
    let (low, high) = structure.shafts();
    let occluder = Occluder {
        building,
        low: low / TILE_SIZE as f32,
        high: high / TILE_SIZE as f32,
        eaves: 0.0,
        ground,
        top: ground + structures::deck_height() + CREST,
        ring: false,
        radius: kit_material::SEE_THROUGH,
    };
    for placed in structure.pieces() {
        let Some(piece) = layout.pieces.get(placed.piece) else {
            warn!("the kit has no {}", placed.piece);
            continue;
        };
        let world = structure.stands + placed.at * TILE_SIZE as f32;
        let foot = iso::on_the_grid(iso::scene(world / TILE_SIZE as f32, ground + placed.up));
        let quads = chunks.entry(ChunkCoord::from_world(world)).or_default();
        quads.kit = kit_material::pack(Some(building), 0, KitPart::Body);
        if piece.flat {
            quads.floor(foot, *piece, sheet, placed.at.x - placed.at.y);
        } else if placed.up >= structures::deck_height() - 0.01 {
            // Among whoever stands on the deck, so sorted at its height
            // as they are.
            quads.card(foot, *piece, sheet);
        } else {
            // The body of the structure: sorted where it stands on the
            // ground, its height moving it up the screen and no nearer.
            let back = iso::view() * Vec3::Z;
            let sunk = match super::lift::of_the_shaft(placed.piece) {
                true => foot + back * super::lift::sunk(placed.up),
                false => foot - back * (placed.up * back.y) + back * (placed.up * STACKED),
            };
            match placed.up < 0.01 {
                true => quads.grounded(sunk, *piece, sheet, placed.at.x - placed.at.y),
                false => quads.card(sunk, *piece, sheet),
            }
        }
    }
    occluder
}

/// As soon as the sheet is in rather than once the world's buildings are
/// baked: the museum lifts its cover long before the bake is done, and every
/// wing then waited a frame for the kit's pipelines to compile.
fn rehearse(
    mut commands: Commands,
    kit: Res<Kit>,
    images: Res<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<KitMaterial>>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
    mut staged: Local<bool>,
) {
    if *staged || images.get(&kit.atlas).is_none() {
        return;
    }
    *staged = true;
    let material = materials.add(KitMaterial::new(kit.atlas.clone()));
    for quads in Quads::rehearsals() {
        crate::rehearse::stage(
            &mut commands,
            rehearsing.as_deref(),
            meshes.add(quads.mesh()),
            material.clone(),
        );
    }
}

/// Once the kit is in, every structure is put up: a mesh a chunk for what
/// stands still, a sprite for each lift's car, and each tower, run and
/// settlement given what it hides a body by.
#[allow(clippy::too_many_arguments)]
fn raise(
    mut commands: Commands,
    mut kit: ResMut<Kit>,
    layouts: Res<Assets<KitLayout>>,
    images: Res<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<KitMaterial>>,
    towers: Query<(Entity, &Tower)>,
    walls: Query<(Entity, &Wall)>,
    settlements: Query<(Entity, &Settlement), Without<Generated>>,
    dressing: Query<(&Building, Option<&Glazing>), Without<Generated>>,
) {
    if kit.raised || towers.is_empty() {
        return;
    }
    let (Some(layout), Some(atlas)) = (layouts.get(&kit.layout), images.get(&kit.atlas)) else {
        return;
    };
    let sheet = atlas.size().as_vec2();
    let Some(baking) = kit.baking.as_mut() else {
        let misfits = misfits(layout);
        if !misfits.is_empty() {
            warn!(
                "{LAYOUT} was rendered at other sizes than rareicon_world::sizing: {}",
                misfits.join(", ")
            );
        }
        let (layout, dresses) = (layout.clone(), dresses(dressing.iter()));
        kit.baking = Some(bevy_tasker::spawn(async move {
            rareicon_world::settle::network::building_whole(|| bake(&layout, sheet, &dresses))
        }));
        return;
    };
    let Some(done) = bevy::tasks::block_on(bevy::tasks::poll_once(baking)) else {
        return;
    };
    kit.baking = None;
    // A province another worker was laying out went without; baked again
    // once asked again, which is the next frame.
    let Ok(mut baked) = done else {
        return;
    };
    kit.raised = true;
    for (entity, tower) in &towers {
        if let Some(occluder) = baked.towers.remove(&tower.dock) {
            commands.entity(entity).insert(occluder);
        }
        super::lift::raise(
            &mut commands,
            tower,
            FIRST_TOWER + tower.dock as u32,
            |name| {
                let piece = layout.pieces.get(name)?;
                Some((
                    Sprite {
                        image: kit.atlas.clone(),
                        rect: Some(piece.rect()),
                        custom_size: Some(piece.size()),
                        ..default()
                    },
                    piece.anchor(),
                    piece.flat,
                ))
            },
        );
    }
    hang_great_doors(&mut commands, layout, &kit.atlas);
    for (entity, wall) in &walls {
        if let Some(occluder) = baked.runs.remove(&wall.run) {
            commands.entity(entity).insert(occluder);
        }
    }
    for (entity, settlement) in &settlements {
        let hides = baked.hides.remove(&settlement.id).unwrap_or_default();
        commands.entity(entity).insert(hides);
    }
    kit.walled = baked.walled;

    let material = materials.add(KitMaterial::new(kit.atlas.clone()));
    kit.material = material.clone();
    hang_portcullises(&mut commands, layout, sheet, &mut meshes, &material);
    for (chunk, quads) in baked.chunks {
        commands.spawn((
            Mesh3d(meshes.add(quads.mesh())),
            MeshMaterial3d(material.clone()),
            Transform::default(),
            OfChunk(chunk),
        ));
    }
}

/// Every building without what it hides a body by given it from its
/// settlement's: as it is first spawned, and again when a swap respawns it.
fn hide(
    mut commands: Commands,
    bare: Query<(Entity, &Building, &InSettlement), Without<Occluder>>,
    hides: Query<&Hides>,
) {
    for (entity, building, settlement) in &bare {
        if let Ok(hides) = hides.get(settlement.0)
            && let Some(occluder) = hides.0.get(&building.house)
        {
            commands.entity(entity).insert(*occluder);
        }
    }
}

/// A building whose glazing has changed since it was first given one.
type Reglazed<'a> = (
    &'a Building,
    Ref<'a, Glazing>,
    Option<&'a Generated>,
    &'a InSettlement,
);

/// What a swap or a re-glazing left to bake again: the baked chunks it
/// touched, and the baked towns whose buildings take what they hide a body by
/// afresh. Gathered while a bake is in flight and baked next.
#[derive(Resource, Default)]
struct Rebaking {
    queued: Unbaked,
    baking: Option<(Unbaked, bevy_tasker::SpawnedTask<Result<Baked, IVec2>>)>,
}

#[derive(Default)]
struct Unbaked {
    chunks: HashSet<ChunkCoord>,
    towns: HashSet<Town>,
}

impl Unbaked {
    fn is_empty(&self) -> bool {
        self.chunks.is_empty() && self.towns.is_empty()
    }
}

/// Each swap this end's estate took drawn. The baked world is baked again on
/// a worker and the chunks it touched swapped once done; a generated place is
/// raised again by [`towns`].
#[allow(clippy::too_many_arguments)]
fn rebuild(
    mut commands: Commands,
    mut rebuilt: MessageReader<Rebuilt>,
    mut relaid: MessageReader<WayRebuilt>,
    mut bridged: MessageReader<BridgeRebuilt>,
    mut rebaking: ResMut<Rebaking>,
    kit: Res<Kit>,
    layouts: Res<Assets<KitLayout>>,
    images: Res<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    baked: Query<(Entity, &OfChunk)>,
    towns: Query<(Entity, &Settlement, Option<&Generated>, Option<&Buildings>)>,
    drawn: Query<(Entity, &OfTown)>,
    reglazed: Query<Reglazed>,
    dressing: Query<(&Building, Option<&Glazing>), Without<Generated>>,
) {
    let mut chunks: HashSet<ChunkCoord> = HashSet::default();
    let mut swapped: HashSet<Town> = HashSet::default();
    let mut redrawn: HashSet<Entity> = HashSet::default();
    let changed = |building: &Building,
                   generated: Option<&Generated>,
                   town: &InSettlement,
                   chunks: &mut HashSet<ChunkCoord>,
                   redrawn: &mut HashSet<Entity>| {
        match generated {
            Some(_) => {
                redrawn.insert(town.0);
            }
            None => chunks.extend(touched(building.corner, building.corner + building.size)),
        }
    };
    for (building, glazing, generated, town) in &reglazed {
        if glazing.is_changed() && !glazing.is_added() {
            changed(building, generated, town, &mut chunks, &mut redrawn);
        }
    }
    for rebuilt in rebuilt.read() {
        swapped.insert(match rebuilt.swap {
            Swap::Lot { lot, .. } => lot.town,
            Swap::Town { town, .. } => town,
        });
        for (low, high) in &rebuilt.touched {
            chunks.extend(touched(*low, *high));
        }
    }
    for relaid in relaid.read() {
        swapped.insert(relaid.swap.way.town);
        for (low, high) in &relaid.touched {
            chunks.extend(touched(*low, *high));
        }
    }
    for bridged in bridged.read() {
        let Some(town) = bridged.town else { continue };
        swapped.insert(town);
        chunks.extend(bridged.chunks.iter().copied().map(ChunkCoord));
    }
    if !kit.raised {
        return;
    }

    // A generated place touched is raised again whole, and its buildings
    // take what they hide by from it then; a baked town waits on the bake.
    for town in redrawn {
        drop_town(&mut commands, town, &drawn);
    }
    for (town, settlement, generated, buildings) in &towns {
        if !swapped.contains(&settlement.town) || generated.is_none() {
            continue;
        }
        drop_town(&mut commands, town, &drawn);
        for building in buildings.into_iter().flat_map(Buildings::iter) {
            commands.entity(building).remove::<Occluder>();
        }
    }
    rebaking.queued.chunks.extend(chunks);
    rebaking
        .queued
        .towns
        .extend(swapped.into_iter().filter(|town| {
            towns.iter().any(|(_, settlement, generated, _)| {
                settlement.town == *town && generated.is_none()
            })
        }));

    let (Some(layout), Some(atlas)) = (layouts.get(&kit.layout), images.get(&kit.atlas)) else {
        return;
    };
    let Some((_, task)) = rebaking.baking.as_mut() else {
        if !rebaking.queued.is_empty() {
            let unbaked = std::mem::take(&mut rebaking.queued);
            let (layout, sheet, dresses) = (
                layout.clone(),
                atlas.size().as_vec2(),
                dresses(dressing.iter()),
            );
            let task = bevy_tasker::spawn(async move {
                rareicon_world::settle::network::building_whole(|| bake(&layout, sheet, &dresses))
            });
            rebaking.baking = Some((unbaked, task));
        }
        return;
    };
    let Some(done) = bevy::tasks::block_on(bevy::tasks::poll_once(task)) else {
        return;
    };
    let Some((unbaked, _)) = rebaking.baking.take() else {
        return;
    };
    // A province another worker was laying out went without: baked again,
    // with whatever came since, next frame.
    let Ok(mut fresh) = done else {
        rebaking.queued.chunks.extend(unbaked.chunks);
        rebaking.queued.towns.extend(unbaked.towns);
        return;
    };
    for (mesh, of) in &baked {
        if unbaked.chunks.contains(&of.0) {
            commands.entity(mesh).despawn();
        }
    }
    for chunk in &unbaked.chunks {
        if let Some(quads) = fresh.chunks.remove(chunk) {
            commands.spawn((
                Mesh3d(meshes.add(quads.mesh())),
                MeshMaterial3d(kit.material.clone()),
                Transform::default(),
                OfChunk(*chunk),
            ));
        }
    }
    for (town, settlement, generated, buildings) in &towns {
        if generated.is_some() || !unbaked.towns.contains(&settlement.town) {
            continue;
        }
        let hides = fresh.hides.remove(&settlement.id).unwrap_or_default();
        commands.entity(town).insert(hides);
        for building in buildings.into_iter().flat_map(Buildings::iter) {
            commands.entity(building).remove::<Occluder>();
        }
    }
}

/// A generated place's meshes dropped, for [`towns`] to raise it again.
fn drop_town(commands: &mut Commands, town: Entity, drawn: &Query<(Entity, &OfTown)>) {
    for (mesh, of) in drawn {
        if of.0 == town {
            commands.entity(mesh).despawn();
        }
    }
    commands.entity(town).remove::<Raised>();
}

/// The chunks whose meshes hold a piece standing in the tiles from `low` to
/// short of `high`: a tile wider, since a wall's or a roof's foot can stand on
/// the edge of what it covers.
fn touched(low: IVec2, high: IVec2) -> impl Iterator<Item = ChunkCoord> {
    let (first, last) = (
        ChunkCoord::from_tile(low - IVec2::ONE).0,
        ChunkCoord::from_tile(high).0,
    );
    (first.x..=last.x)
        .flat_map(move |x| (first.y..=last.y).map(move |y| ChunkCoord(IVec2::new(x, y))))
}

/// The kit as a worker raises from it, for what stands apart from the world:
/// the museum's plinths.
#[derive(Clone)]
pub(crate) struct Apart {
    layout: KitLayout,
    sheet: Vec2,
}

impl Apart {
    /// `house` raised as the world raises it on ground `on` tiles high, with
    /// the shafts of the dock tower `tower` where it is one's core.
    pub(crate) fn house(
        &self,
        house: &structures::House,
        tower: Option<(usize, &structures::Structure)>,
        on: f32,
    ) -> Vec<Mesh> {
        let mut chunks = HashMap::default();
        raise_house(&mut chunks, &self.layout, self.sheet, house, None, Some(on));
        if let Some((dock, structure)) = tower {
            raise_tower(
                &mut chunks,
                &self.layout,
                self.sheet,
                dock,
                structure,
                Some(on),
            );
        }
        chunks.into_values().map(Quads::mesh).collect()
    }

    /// `hung` in `house` on ground `on` tiles high, lifted `by` tiles, as the
    /// world lays it.
    pub(crate) fn portcullis(
        &self,
        house: &structures::House,
        hung: structures::Portcullis,
        by: f32,
        on: f32,
    ) -> Mesh {
        portcullis(&self.layout, self.sheet, house, hung, by, Some(on)).mesh()
    }
}

/// `house` into its chunks' cards, and what it hides a body by.
fn raise_house(
    chunks: &mut HashMap<ChunkCoord, Quads>,
    layout: &KitLayout,
    sheet: Vec2,
    house: &structures::House,
    dressed: Option<&Option<Glazing>>,
    on: Option<f32>,
) -> Occluder {
    let dress = Dress {
        glazing: dressed
            .copied()
            .flatten()
            .unwrap_or_else(|| Glazing::of(house.plan)),
    };
    let room = house.origin() / TILE_SIZE as f32;
    let size = house.plan.size().as_vec2();
    let raising = Raising::house(house, &dress);
    let raising = Raising {
        ground: on.unwrap_or(raising.ground),
        ..raising
    };
    let ground = raising.ground;
    let top = raising.raise(chunks, layout, sheet, &house.pieces());
    // A house walked on top -- a tower's, a dock's deck -- is stood on at its
    // walk, not its parapet's top: measured there, a body level with the walk
    // just off it was hidden by the house, and seen once it stepped on.
    let walked = house.plan.rooms.iter().any(|room| {
        room.purpose == structures::Purpose::Walk && room.storey + 1 == house.plan.storeys()
    });
    let top = match walked {
        true => f32::from(house.plan.storeys() - 1) * structures::STOREY,
        false => top,
    };
    Occluder {
        building: raising.building,
        low: room - EAVES,
        high: room + size + EAVES,
        eaves: EAVES,
        ground,
        top: ground + top + CREST,
        ring: raising.ring,
        radius: 0.0,
    }
}

/// A settlement's open ground: its squares' cobbles, its streets, water and
/// bridges, its gardens and their fences, and what stands about, as
/// rareicon_world lays them for the walk rule too.
fn lay_ground(
    chunks: &mut HashMap<ChunkCoord, Quads>,
    layout: &KitLayout,
    sheet: Vec2,
    settlement: &SettlementRow,
) {
    let mut laid = settlement.laid_up();
    laid.extend(
        cobbled_round(settlement)
            .into_iter()
            .map(|(name, tile)| (name, tile.as_vec2() + Vec2::splat(0.5), 0.0)),
    );
    let forecourts = forecourts(settlement);
    for (name, at, _) in &mut laid {
        if *name == "cobble"
            && let Some(stone) = forecourts.get(&at.floor().as_ivec2())
        {
            *name = stone;
        }
    }
    let spans: Vec<Span> = rareicon_world::estate::current()
        .grounds(settlement)
        .iter()
        .filter_map(|ground| Span::of_way(&ground.way?))
        .collect();
    // A bridge's or a pier's deck lies on the water's plane, and the two
    // fought.
    let decks: Vec<IVec2> = laid
        .iter()
        .filter(|(name, ..)| *name == "bridge_deck" || name.starts_with("pier_deck_"))
        .map(|(_, at, _)| at.floor().as_ivec2())
        .collect();
    // A farm's field is drawn by what is sown in it, apart from the bake.
    let fields: HashSet<IVec2> = rareicon_world::estate::current()
        .grounds(settlement)
        .iter()
        .filter(|ground| {
            ground.kind == rareicon_world::settlement::Lay::Garden && ground.farm.is_some()
        })
        .flat_map(|ground| ground.tiles().collect::<Vec<_>>())
        .collect();
    let middle = settlement.origin.as_vec2() + settlement.extent.as_vec2() / 2.0;
    let harboured = settlement
        .grounds
        .iter()
        .any(|ground| ground.kind == rareicon_world::settlement::Lay::Quay);
    for (name, at, up) in laid {
        if crate::scenery::cart::is_cart(name) || crate::scenery::stall::is_stall(name) {
            continue;
        }
        let Some(piece) = layout.laid(name, at) else {
            warn!("the kit has no {name}");
            continue;
        };
        if name == "water" && decks.contains(&at.floor().as_ivec2()) {
            continue;
        }
        if name == "garden" && fields.contains(&at.floor().as_ivec2()) {
            continue;
        }
        let water = name == "water";
        let tile = at.floor().as_ivec2();
        // A port's sea is drawn by the sea's own surface, square to its quays.
        if water && rareicon_world::coast::harbour(tile) == Some(true) {
            continue;
        }
        // Over water a piece stands on the row's held ground: the bed is sunk
        // under a port's sea, and a deck, a face or a step laid on it was
        // drawn under the surface.
        let ground = match !water
            && (rareicon_world::terrain::is_water(tile) || settlement.wet(tile))
        {
            true => rareicon_world::height(tile) as f32 * rareicon_world::height::LEVEL_RISE as f32,
            false => iso::ground_at(at),
        };
        // The ground is not sunk under a city's water, so its surface is
        // drawn on the ground between the banks' copings rather than under
        // it, where the ground hid it.
        let up = if water { 0.0 } else { up };
        let foot = iso::on_the_grid(iso::scene(at, ground + up));
        let chunk = ChunkCoord::from_world(at * TILE_SIZE as f32);
        // Ordered within its chunk: by world tile, a flat piece far from the
        // origin was ordered tiles behind its own ground and sank under it,
        // and a city's squares were not drawn.
        let order = {
            let near = at - chunk_origin(chunk);
            near.x - near.y
        };
        let quads = chunks.entry(chunk).or_default();
        // A street lies on the ground as a floor does, so takes the shade of
        // what stands over it and flies over it.
        quads.kit = match (water, piece.flat) {
            (true, _) => kit_material::pack(None, 0, KitPart::Water),
            (false, true) => kit_material::pack(None, 0, KitPart::Floor),
            (false, false) => 0,
        };
        // From the settlement's middle rather than the chunk's corner: a
        // line of banks crossing a chunk's edge is all one plane.
        let nearer = faced_order(at, middle);
        let slope = spans.iter().find(|span| walked_on(**span, name, at));
        if slope.is_some_and(|span| span.kind().is_some_and(|kind| kind.draw.is_some())) {
            continue;
        }
        let first = quads.positions.len();
        lay_one(
            quads,
            foot,
            (name, *piece),
            sheet,
            (order, nearer),
            ground,
            at,
            slope.copied(),
        );
        if water && rareicon_world::settlement::up_from_the_sea(tile).is_some() {
            for (corner, given) in quads.positions[first..]
                .iter()
                .zip(&mut quads.vines[first..])
            {
                given[0] = seaward(Vec2::new(corner[0], -corner[2]));
            }
        }
        let back = iso::view() * Vec3::Z;
        if let Some(whole) = in_the_harbour(name) {
            // A quoin is drawn behind the faces it closes: its sides run on
            // inside theirs, and in the one plane on the water it showed
            // through them as a pale stripe.
            let surfaced = match name {
                "quay_corner" => SURFACED - QUOIN_BEHIND,
                "quay_face_in" => SURFACED + QUOIN_BEHIND,
                // Stood out from the face and drawn whole on the water before
                // it: by its own depth above the surface, a flight's head
                // fought the face's top course and the water in turn.
                "quay_steps_s" | "quay_steps_e" => SURFACED + 2.0 * QUOIN_BEHIND,
                _ => SURFACED,
            };
            for corner in &mut quads.positions[first..] {
                let to_surface = (ground - corner[1]) / back.y + surfaced;
                if whole || to_surface > 0.0 {
                    *corner = (Vec3::from_array(*corner) + back * to_surface).to_array();
                }
            }
        } else if let Some(over) = over_the_harbour(name, harboured && piece.flat && !water) {
            for corner in &mut quads.positions[first..] {
                *corner = (Vec3::from_array(*corner) + back * over).to_array();
            }
        }
    }
}

/// How far a row's water at `at` has given way to a port's sea, from nought
/// up its river to one at the sea, between the corners of its tiles: the
/// share of its pixels the kit leaves to the sea's surface drawn under it.
fn seaward(at: Vec2) -> f32 {
    use rareicon_world::settlement::{MOUTH, up_from_the_sea};
    let up = |tile: IVec2| match rareicon_world::coast::harbour(tile) {
        Some(true) => 0,
        _ => up_from_the_sea(tile).unwrap_or(MOUTH),
    };
    let corner = |point: IVec2| {
        [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE]
            .into_iter()
            .map(|by| up(point - by))
            .min()
            .unwrap_or(MOUTH) as f32
    };
    let low = at.floor().as_ivec2();
    let f = at - at.floor();
    let south = corner(low) + (corner(low + IVec2::X) - corner(low)) * f.x;
    let north = corner(low + IVec2::Y) + (corner(low + IVec2::ONE) - corner(low + IVec2::Y)) * f.x;
    let up = south + (north - south) * f.y;
    // Gone two tiles short of where the sea's surface under it ends, so the
    // foam at that end is never seen through it.
    (1.0 - up / (MOUTH - 2) as f32).clamp(0.0, 1.0)
}

/// What stands in a settlement's water below its surface, and whether all of
/// it is: drawn at its own depth, under water drawn level with the ground,
/// the surface would cover it whole.
fn in_the_harbour(name: &str) -> Option<bool> {
    match name {
        "quay_corner" => Some(true),
        p if p.starts_with("quay_face_") || p.starts_with("pier_side_") => Some(true),
        "quay_steps_s" | "quay_steps_e" => Some(true),
        "pier_pile" => Some(false),
        p if p.starts_with("pier_end_") => Some(false),
        _ => None,
    }
}

/// How far toward the camera what lies over a port's water is drawn, before
/// what [`in_the_harbour`] draws on its surface: deck over face, coping over
/// flags, a corner's stone over both runs it joins.
fn over_the_harbour(name: &str, ground: bool) -> Option<f32> {
    match name {
        "quay_cope_corner" => Some(OVER_THE_SURFACE + 2.0 * COPED),
        p if p.starts_with("quay_cope_") => Some(OVER_THE_SURFACE + COPED),
        "bollard" => Some(OVER_THE_SURFACE),
        p if p.starts_with("pier_deck_") => Some(OVER_THE_SURFACE),
        _ => ground.then_some(OVER_THE_SURFACE),
    }
}

/// How far a coping is drawn over the flags beside it: past a tile's
/// `FLOOR_ORDER` either way, and the depth buffer's step.
const COPED: f32 = 0.002;

/// Toward the camera from the water's surface what stands in it is drawn,
/// past the furthest any flat piece is ordered over the ground (`floor`'s
/// raise and `FLOOR_ORDER`s), so the water does not cover it.
const SURFACED: f32 = 0.06;

/// How far behind a quay's faces its quoins are drawn: under
/// [`SURFACED`]'s margin over the water, and over the depth buffer's step.
const QUOIN_BEHIND: f32 = 0.002;

/// Toward the camera what lies over the water is drawn past [`SURFACED`].
const OVER_THE_SURFACE: f32 = 0.04;

/// Tiles from a building or a laid way that its cobbles run out over the
/// open ground, on the average; past them loose stones, then fewer, where the
/// paving gives out into the earth.
const COBBLED_OUT: f32 = 2.0;
/// How far either way the paving's edge strays from `COBBLED_OUT`: an edge
/// kept a set distance from a straight lane was a ruled line.
const EDGE_WANDER: f32 = 1.5;
/// Tiles over which the edge swings once. Rolled tile by tile it was salt and
/// pepper over the same straight line.
const EDGE_SWING: f32 = 6.0;
/// Tiles a single tile is rolled across the edge by.
const EDGE_FRAY: f32 = 1.5;
/// Tiles past the edge over which its stones thin out to none.
const GIVING_OUT: f32 = 4.0;
/// Tiles past the edge still strewn loose rather than scattered.
const LOOSE_OUT: f32 = 1.5;
/// The furthest any stone is laid from what anchors the paving.
const STREWN_OUT: i32 = (COBBLED_OUT + EDGE_WANDER + EDGE_FRAY / 2.0 + GIVING_OUT) as i32 + 1;

/// What a settlement's open ground is cobbled over besides what its row
/// lays: its lanes and alleys, and the bare ground round its buildings and
/// ways, so a town reads paved up to its doors rather than as patches of
/// stone in the dirt. Drawn only: the walk rule and the ways are the row's.
fn cobbled_round(settlement: &SettlementRow) -> Vec<(&'static str, IVec2)> {
    use rareicon_world::settlement::Lay;
    let estate = rareicon_world::estate::current();
    let grounds = estate.grounds(settlement);
    let built = estate.footprints(settlement);
    // Past its extent too: a way or a house at the edge was paved up to it
    // and stopped there on a straight line.
    let past = IVec2::splat(STREWN_OUT);
    let (low, size) = (settlement.origin - past, settlement.extent + past * 2);
    let index = |tile: IVec2| {
        let at = tile - low;
        (at.cmpge(IVec2::ZERO).all() && at.cmplt(size).all())
            .then(|| (at.y * size.x + at.x) as usize)
    };
    let cells = (size.x * size.y).max(0) as usize;
    // Nought for what anchors the cobbles, none for what is never cobbled.
    let mut reach: Vec<Option<i32>> = vec![Some(i32::MAX); cells];
    let mut lanes = Vec::new();
    for (corner, extent) in &built {
        for y in corner.y..corner.y + extent.y {
            for x in corner.x..corner.x + extent.x {
                if let Some(i) = index(IVec2::new(x, y)) {
                    reach[i] = Some(0);
                }
            }
        }
    }
    for ground in grounds.iter() {
        for tile in ground.tiles() {
            let Some(i) = index(tile) else { continue };
            match ground.kind {
                Lay::Paving
                | Lay::Street
                | Lay::Quay
                | Lay::Pit(_)
                | Lay::Ramp(..)
                | Lay::Bridge(_) => reach[i] = Some(0),
                Lay::Lane | Lay::Alley => {
                    if reach[i] != Some(0) {
                        lanes.push(tile);
                    }
                    reach[i] = Some(0);
                }
                Lay::Garden | Lay::Grass | Lay::Water | Lay::Pier(_) => {
                    if reach[i] != Some(0) {
                        reach[i] = None;
                    }
                }
            }
        }
    }
    for wall in &settlement.walls {
        for y in wall.low.y..wall.low.y + wall.size.y {
            for x in wall.low.x..wall.low.x + wall.size.x {
                if let Some(i) = index(IVec2::new(x, y)) {
                    reach[i] = None;
                }
            }
        }
    }
    let mut frontier: Vec<IVec2> = (0..cells)
        .filter(|i| reach[*i] == Some(0))
        .map(|i| low + IVec2::new(i as i32 % size.x, i as i32 / size.x))
        .collect();
    for step in 1..=STREWN_OUT {
        let mut next = Vec::new();
        for tile in frontier {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let near = tile + IVec2::new(dx, dy);
                    let Some(i) = index(near) else { continue };
                    if reach[i].is_some_and(|was| was > step) {
                        reach[i] = Some(step);
                        next.push(near);
                    }
                }
            }
        }
        frontier = next;
    }
    // A car's floor lies on the ground in its shaft, and stones strewn there
    // were drawn over its planks.
    let shafts: Vec<(Vec2, Vec2)> = structures::all().map(|tower| tower.shafts()).collect();
    let in_a_shaft = |tile: IVec2| {
        let at = (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
        shafts
            .iter()
            .any(|(low, high)| at.cmpge(*low).all() && at.cmplt(*high).all())
    };
    let mut cobbled: Vec<_> = lanes.into_iter().map(|tile| ("cobble", tile)).collect();
    for (i, at) in reach.iter().enumerate() {
        let tile = low + IVec2::new(i as i32 % size.x, i as i32 / size.x);
        let laid = match *at {
            Some(step) if (1..=STREWN_OUT).contains(&step) => strewn(tile, step),
            _ => None,
        };
        if let Some(name) = laid
            && !rareicon_world::terrain::is_water(tile)
            && !in_a_shaft(tile)
        {
            cobbled.push((name, tile));
        }
    }
    cobbled
}

/// The piece laid `step` tiles from what anchors the paving, if any. Each
/// tile is rolled across the edge as well, or the seams between full, loose
/// and scattered fell along whole tiles in a row.
fn strewn(tile: IVec2, step: i32) -> Option<&'static str> {
    use rareicon_world::noise::{hash, unit, value_noise, warp};
    let p = tile.as_vec2() / EDGE_SWING;
    // Value noise keeps near its middle, and the edge seldom strayed.
    let swing = ((value_noise(p + warp(p)) - 0.5) * 3.0).clamp(-1.0, 1.0);
    let edge = (COBBLED_OUT + swing * EDGE_WANDER).max(1.0);
    let roll = |salt: IVec2| unit(hash(tile * 3 + salt));
    let past = step as f32 - edge + (roll(IVec2::new(7, -11)) - 0.5) * EDGE_FRAY;
    if past <= 0.0 {
        return Some("cobble");
    }
    let piece = if past < LOOSE_OUT {
        "cobble_loose"
    } else {
        "cobble_scatter"
    };
    // Thinned slowly at first: bare earth hard against a full tile was a
    // square corner of paving.
    let thin = past / GIVING_OUT;
    (roll(IVec2::new(-13, 5)) < 1.0 - thin * thin).then_some(piece)
}

/// Tiles round a building its own paving is laid over the town's.
const FORECOURT: i32 = 2;

/// The stone each tile near a building that names its forecourt is laid in,
/// the nearest building's where two reach: the rest of the town keeps its
/// one stone, so a street does not change at every door.
fn forecourts(settlement: &SettlementRow) -> HashMap<IVec2, &'static str> {
    let mut stone: HashMap<IVec2, (i32, &'static str)> = HashMap::default();
    for (corner, size, row) in rareicon_world::estate::current().stood(settlement) {
        let Some(piece) = rareicon_world::settlement::find(row).and_then(|row| row.forecourt())
        else {
            continue;
        };
        for y in corner.y - FORECOURT..corner.y + size.y + FORECOURT {
            for x in corner.x - FORECOURT..corner.x + size.x + FORECOURT {
                let tile = IVec2::new(x, y);
                let away = (corner - tile)
                    .max(tile - (corner + size - IVec2::ONE))
                    .max(IVec2::ZERO);
                let away = away.x.max(away.y);
                if stone.get(&tile).is_none_or(|(was, _)| away < *was) {
                    stone.insert(tile, (away, piece));
                }
            }
        }
    }
    stone
        .into_iter()
        .map(|(tile, (_, piece))| (tile, piece))
        .collect()
}

/// `piece` laid at `foot` as its kind is laid -- flat, by its face, or
/// standing -- and drawn up `slope`'s deck, corner by corner, where it is a
/// piece of that deck or its sides: the deck's height at `at` is in `foot`
/// already, and each corner takes the rest.
#[allow(clippy::too_many_arguments)]
fn lay_one(
    quads: &mut Quads,
    foot: Vec3,
    (name, piece): (&str, KitPiece),
    sheet: Vec2,
    (order, nearer): (f32, f32),
    ground: f32,
    at: Vec2,
    slope: Option<Span>,
) {
    let rest = |tile: Vec2| slope.map_or(0.0, |span| span.height_at(tile) - span.height_at(at));
    let first = quads.positions.len();
    match (piece.flat, face(name)) {
        (true, _) => {
            quads.floor(foot, piece, sheet, order);
            for corner in &mut quads.positions[first..] {
                corner[1] += rest(Vec2::new(corner[0], -corner[2]));
            }
        }
        // Sorted as the deck under it rather than the ground: by the
        // ground, each side stood a step nearer than the one below it on the
        // slope, and their ends showed through one another as teeth.
        (false, Some(face)) => {
            let deck = slope.map_or(0.0, |span| span.height_at(at));
            quads.faced_up(foot, piece, sheet, face, ground + deck, nearer, rest);
        }
        (false, None) => quads.grounded(foot, piece, sheet, order),
    }
}

/// How far toward the camera a piece stood up by its face at `at` is drawn
/// before the others in its plane, ordered from `from`.
fn faced_order(at: Vec2, from: Vec2) -> f32 {
    let near = at - from;
    (near.x - near.y) * FACED_ORDER
}

/// Whether `name` at `at` is a piece of `span`'s deck or its sides: what is
/// drawn up its slope rather than level at its own middle.
fn walked_on(span: Span, name: &str, at: Vec2) -> bool {
    let Some(kind) = span.kind() else {
        return false;
    };
    let (low, high) = (span.low.as_vec2(), span.high().as_vec2());
    let near = at.cmpge(low - Vec2::splat(0.5)).all() && at.cmple(high + Vec2::splat(0.5)).all();
    near && (name == kind.deck || name.starts_with(&format!("{}_", kind.side)))
}

/// A chunk mesh of a country bridge, by its entity: drawn again when its
/// bridge is swapped, and dropped with it as its region streams out.
#[derive(Component)]
struct OfBridge(Entity);

/// On a country bridge once its meshes are up.
#[derive(Component)]
struct BridgeDrawn;

/// Each country bridge round the player drawn, a mesh a chunk, from the
/// pieces the bridge rule lays it with; drawn again once swapped.
#[allow(clippy::type_complexity)]
fn bridges(
    mut commands: Commands,
    kit: Res<Kit>,
    layouts: Res<Assets<KitLayout>>,
    images: Res<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    fresh: Query<(Entity, &Bridge), (With<InRegion>, Or<(Changed<Bridge>, Without<BridgeDrawn>)>)>,
    standing: Query<(), With<Bridge>>,
    drawn: Query<(Entity, &OfBridge)>,
) {
    if !kit.raised {
        return;
    }
    let (Some(layout), Some(atlas)) = (layouts.get(&kit.layout), images.get(&kit.atlas)) else {
        return;
    };
    for (mesh, of) in &drawn {
        if !standing.contains(of.0) || fresh.contains(of.0) {
            commands.entity(mesh).despawn();
        }
    }
    let sheet = atlas.size().as_vec2();
    for (entity, bridge) in &fresh {
        let mut chunks: HashMap<ChunkCoord, Quads> = HashMap::default();
        lay_pieces(&mut chunks, layout, sheet, bridge.span);
        for quads in chunks.into_values() {
            commands.spawn((
                Mesh3d(meshes.add(quads.mesh())),
                MeshMaterial3d(kit.material.clone()),
                Transform::default(),
                OfBridge(entity),
            ));
        }
        commands.entity(entity).insert(BridgeDrawn);
    }
}

/// Bridge pieces laid flat on the ground or stood up by their faces. The
/// country's water is not sunk, so a deck is drawn a little over it. Ordered
/// from the bridge's own corner: ordered by chunk, a chunk's edge showed as a
/// seam.
fn lay_pieces(
    chunks: &mut HashMap<ChunkCoord, Quads>,
    layout: &KitLayout,
    sheet: Vec2,
    span: Span,
) {
    let origin = span.low.as_vec2();
    for (name, at, up) in span.pieces() {
        let Some(piece) = layout.pieces.get(name) else {
            warn!("the kit has no {name}");
            continue;
        };
        let ground = iso::ground_at(at);
        let up = if piece.flat { up + DECK_OVER_WATER } else { up };
        let foot = iso::on_the_grid(iso::scene(at, ground + up));
        let chunk = ChunkCoord::from_world(at * TILE_SIZE as f32);
        let order = {
            let near = at - origin;
            near.x - near.y
        };
        let quads = chunks.entry(chunk).or_default();
        quads.kit = 0;
        let slope = walked_on(span, name, at).then_some(span);
        lay_one(
            quads,
            foot,
            (name, *piece),
            sheet,
            (order, faced_order(at, origin)),
            ground,
            at,
            slope,
        );
    }
}

/// A farm field's meshes, by its field's entity.
#[derive(Component)]
struct OfField(Entity);

/// On a farm field once it is drawn, as it looked; and while it is being
/// laid again on a worker, as it will.
#[derive(Component)]
enum FieldDrawn {
    Laid(Look),
    Laying(Look, bevy_tasker::SpawnedTask<Vec<Mesh>>),
}

/// Each farm field drawn tile by tile as what is sown in it looks by the
/// clock, and laid again on a worker only when that moves: a stage grown, a
/// tile sown or reaped. A kit without the crop's pieces draws it a garden.
#[allow(clippy::type_complexity)]
fn fields(
    mut commands: Commands,
    kit: Res<Kit>,
    layouts: Res<Assets<KitLayout>>,
    images: Res<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    clock: Res<crate::world::clock::Clock>,
    sown: Query<&Sown>,
    mut fields: Query<(Entity, &Field, Option<&mut FieldDrawn>)>,
    drawn: Query<(Entity, &OfField)>,
) {
    if !kit.raised {
        return;
    }
    let (Some(layout), Some(atlas)) = (layouts.get(&kit.layout), images.get(&kit.atlas)) else {
        return;
    };
    for (mesh, of) in &drawn {
        if !fields.contains(of.0) {
            commands.entity(mesh).despawn();
        }
    }
    let sheet = atlas.size().as_vec2();
    let sowings: HashMap<IVec2, &Sown> = sown.iter().map(|sown| (sown.field, sown)).collect();
    for (entity, field, drawing) in &mut fields {
        let look = Look::of(sowings.get(&field.low).copied(), clock.0);
        let mut drawing = match drawing {
            Some(drawing) => drawing,
            None => {
                let laying = lay_field(layout, sheet, *field, look);
                commands
                    .entity(entity)
                    .insert(FieldDrawn::Laying(look, laying));
                continue;
            }
        };
        let laid = match &mut *drawing {
            FieldDrawn::Laid(was) if *was == look => continue,
            FieldDrawn::Laid(_) => {
                *drawing = FieldDrawn::Laying(look, lay_field(layout, sheet, *field, look));
                continue;
            }
            FieldDrawn::Laying(laid, task) => {
                let Some(done) = bevy::tasks::block_on(bevy::tasks::poll_once(task)) else {
                    continue;
                };
                (*laid, done)
            }
        };
        for (mesh, of) in &drawn {
            if of.0 == entity {
                commands.entity(mesh).despawn();
            }
        }
        for mesh in laid.1 {
            commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(kit.material.clone()),
                Transform::default(),
                OfField(entity),
            ));
        }
        *drawing = FieldDrawn::Laid(laid.0);
    }
}

/// `field` laid as `look` has it, a mesh a chunk, on a worker: each tile
/// flat on the ground as a garden's is, ordered as the bake orders its
/// chunk's floors.
fn lay_field(
    layout: &KitLayout,
    sheet: Vec2,
    field: Field,
    look: Look,
) -> bevy_tasker::SpawnedTask<Vec<Mesh>> {
    let pieces: HashMap<&'static str, KitPiece> = [look.growing, look.stubble, Some(FALLOW)]
        .into_iter()
        .flatten()
        .filter_map(|name| {
            let piece = layout
                .pieces
                .get(name)
                .or_else(|| layout.pieces.get("garden"))?;
            Some((name, *piece))
        })
        .collect();
    bevy_tasker::spawn(async move {
        let mut chunks: HashMap<ChunkCoord, Quads> = HashMap::default();
        for (nth, tile) in field.rows().into_iter().enumerate() {
            let name = look.piece(nth as u32);
            let Some(piece) = pieces.get(name) else {
                continue;
            };
            let at = tile.as_vec2() + Vec2::splat(0.5);
            let ground = iso::ground_at(at);
            let foot = iso::on_the_grid(iso::scene(at, ground));
            let chunk = ChunkCoord::from_world(at * TILE_SIZE as f32);
            let order = {
                let near = at - chunk_origin(chunk);
                near.x - near.y
            };
            let quads = chunks.entry(chunk).or_default();
            quads.kit = kit_material::pack(None, 0, KitPart::Floor);
            lay_one(
                quads,
                foot,
                (name, *piece),
                sheet,
                (order, 0.0),
                ground,
                at,
                None,
            );
        }
        chunks.into_values().map(Quads::mesh).collect()
    })
}

/// A drawbridge's leaf, drawn on an entity of its own about its hinge and
/// swung up and down as the clock draws it: by `Kind::leaf`, the angle the
/// walk rule reads, so what is drawn raised is what nobody can step onto.
#[derive(Component)]
struct DrawnLeaf {
    of: Entity,
    span: Span,
    axis: Vec3,
    angle: f32,
}

/// A drawbridge's two chains, from the gate above its hinge to its far
/// corners, laid link by link again as the leaf swings.
#[derive(Component)]
struct DrawnChains {
    of: Entity,
    span: Span,
    angle: f32,
}

/// On a drawbridge once its leaf is drawn.
#[derive(Component)]
struct LeafHung;

/// How high over its hinge a drawbridge's chains are made fast in the
/// gatehouse's face, in tiles.
const CHAINED_AT: f32 = 2.6;

/// Tiles between two runs of chain laid along its line.
const LINK_EVERY: f32 = 0.4;

/// Each drawbridge round the player given its leaf and its chains on
/// entities of their own, and those of one gone or swapped dropped.
#[allow(clippy::type_complexity)]
fn drawbridges(
    mut commands: Commands,
    kit: Res<Kit>,
    layouts: Res<Assets<KitLayout>>,
    images: Res<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    fresh: Query<(Entity, &Bridge), Or<(Changed<Bridge>, Without<LeafHung>)>>,
    standing: Query<(), With<Bridge>>,
    drawn: Query<(Entity, &DrawnLeaf)>,
    chained: Query<(Entity, &DrawnChains)>,
) {
    if !kit.raised {
        return;
    }
    let (Some(layout), Some(atlas)) = (layouts.get(&kit.layout), images.get(&kit.atlas)) else {
        return;
    };
    for (entity, leaf) in &drawn {
        if !standing.contains(leaf.of) || fresh.contains(leaf.of) {
            commands.entity(entity).despawn();
        }
    }
    for (entity, chains) in &chained {
        if !standing.contains(chains.of) || fresh.contains(chains.of) {
            commands.entity(entity).despawn();
        }
    }
    let sheet = atlas.size().as_vec2();
    for (entity, bridge) in &fresh {
        let span = bridge.span;
        if span.kind().is_none_or(|kind| kind.draw.is_none()) {
            continue;
        }
        let hinge = span.hinge();
        let (start, end) = span.ends();
        let far = if hinge == start { end } else { start };
        let out = (far - hinge).normalize_or_zero();
        let pivot = iso::scene(hinge, iso::ground_at(hinge) + DECK_OVER_WATER);
        let mut quads = Quads::default();
        for (name, at, up) in span.pieces() {
            if !walked_on(span, name, at) {
                continue;
            }
            let Some(piece) = layout.pieces.get(name) else {
                warn!("the kit has no {name}");
                continue;
            };
            let ground = iso::ground_at(at);
            let up = if piece.flat { up + DECK_OVER_WATER } else { up };
            let foot = iso::scene(at, ground + up);
            let order = {
                let near = at - span.low.as_vec2();
                near.x - near.y
            };
            lay_one(
                &mut quads,
                foot,
                (name, *piece),
                sheet,
                (order, faced_order(at, span.low.as_vec2())),
                ground,
                at,
                None,
            );
        }
        for corner in &mut quads.positions {
            *corner = (Vec3::from_array(*corner) - pivot).to_array();
        }
        let along = Vec3::new(out.x, 0.0, -out.y);
        commands.spawn((
            Mesh3d(meshes.add(quads.mesh())),
            MeshMaterial3d(kit.material.clone()),
            Transform::from_translation(pivot),
            DrawnLeaf {
                of: entity,
                span,
                axis: along.cross(Vec3::Y).normalize_or_zero(),
                angle: f32::NAN,
            },
        ));
        commands.spawn((
            Mesh3d(meshes.add(Quads::default().mesh())),
            MeshMaterial3d(kit.material.clone()),
            Transform::default(),
            DrawnChains {
                of: entity,
                span,
                angle: f32::NAN,
            },
        ));
        commands.entity(entity).insert(LeafHung);
    }
}

/// Where a leaf at `angle` swings to over `step` seconds: toward the angle
/// the clock has it at, or let down while a gate it is hung before stands
/// open, never faster than its kind swings.
fn swung_to(span: Span, angle: f32, now: rareicon_world::WorldTime, step: f32) -> f32 {
    let Some(kind) = span.kind() else {
        return 0.0;
    };
    let Some(draw) = &kind.draw else {
        return 0.0;
    };
    let wanted = match span.raised(now) {
        true => kind.leaf(now),
        false => 0.0,
    };
    // Hung fresh, it stands as it is: nothing is seen swing on coming near.
    if !angle.is_finite() {
        return wanted;
    }
    let most = draw.raised / draw.seconds.max(f32::EPSILON) * step;
    angle + (wanted - angle).clamp(-most, most)
}

/// Each leaf turned about its hinge to the angle the clock has it at, and
/// its chains laid again from the gate to its far corners while it moves.
fn draw_up(
    time: Res<Time>,
    clock: Res<crate::world::clock::Clock>,
    kit: Res<Kit>,
    layouts: Res<Assets<KitLayout>>,
    images: Res<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut leaves: Query<(&mut DrawnLeaf, &mut Transform)>,
    mut chains: Query<(&mut DrawnChains, &Mesh3d)>,
) {
    let step = time.delta_secs();
    for (mut leaf, mut at) in &mut leaves {
        let angle = swung_to(leaf.span, leaf.angle, clock.0, step);
        leaf.angle = angle;
        let rotation = Quat::from_axis_angle(leaf.axis, angle);
        if at.rotation != rotation {
            at.rotation = rotation;
        }
    }
    let (Some(layout), Some(atlas)) = (layouts.get(&kit.layout), images.get(&kit.atlas)) else {
        return;
    };
    let sheet = atlas.size().as_vec2();
    for (mut chains, mesh) in &mut chains {
        let Some(kind) = chains.span.kind() else {
            continue;
        };
        let angle = swung_to(chains.span, chains.angle, clock.0, step);
        if (angle - chains.angle).abs() < 1e-4 {
            continue;
        }
        chains.angle = angle;
        let Some(link) = kind
            .draw
            .as_ref()
            .and_then(|draw| layout.pieces.get(&draw.chain))
        else {
            continue;
        };
        let span = chains.span;
        let hinge = span.hinge();
        let (start, end) = span.ends();
        let far = if hinge == start { end } else { start };
        let out = (far - hinge).normalize_or_zero();
        let across = Vec2::new(-out.y, out.x);
        let ground = iso::ground_at(hinge);
        let pivot = iso::scene(hinge, ground + DECK_OVER_WATER);
        let along = Vec3::new(out.x, 0.0, -out.y);
        let turned = Quat::from_axis_angle(along.cross(Vec3::Y).normalize_or_zero(), angle);
        let reach = hinge.distance(far);
        let mut quads = Quads::default();
        for side in [-1.0, 1.0] {
            let off = across * side * (f32::from(span.width) / 2.0 - 0.2);
            let fast = iso::scene(hinge + off - out * 0.3, ground + CHAINED_AT);
            let tip = pivot
                + turned
                    * (iso::scene(hinge + off + out * reach, ground + DECK_OVER_WATER) - pivot);
            let links = ((fast.distance(tip) / LINK_EVERY).ceil() as usize).max(1);
            for k in 0..=links {
                let foot = fast.lerp(tip, k as f32 / links as f32);
                quads.card(iso::on_the_grid(foot), *link, sheet);
            }
        }
        if let Some(mut made) = meshes.get_mut(&mesh.0) {
            *made = quads.mesh();
        }
    }
}

/// How far a bridge piece's face stands from its line, for any kind's sides,
/// abutments and arches, by the names its row gives them.
fn bridge_face(piece: &str) -> Option<f32> {
    rareicon_world::bridge::kinds().iter().find_map(|kind| {
        let named = |stem: &str| piece.starts_with(&format!("{stem}_"));
        if named(&kind.side) {
            Some(0.15)
        } else if named(&kind.abutment) {
            Some(0.35)
        } else if kind.arch.as_deref().is_some_and(named) {
            Some(0.2)
        } else {
            None
        }
    })
}

/// A chunk mesh of a generated place, by its settlement's entity: the place
/// comes and goes with the player, and its meshes go with it.
#[derive(Component)]
struct OfTown(Entity);

/// On a generated place's settlement once its meshes are up.
#[derive(Component)]
struct Raised;

/// A generated place's meshes as last raised: from which layout of it,
/// dressed how, and what its houses and its dock's tower hide a body by.
/// Kept after the place goes, so walking back to it is the meshes again
/// rather than every house raised again.
struct TownRaised {
    place: std::sync::Arc<generated::Place>,
    dressed: HashMap<u16, Option<Glazing>>,
    meshes: Vec<Handle<Mesh>>,
    hides: HashMap<u16, Occluder>,
    tower: Option<(usize, Occluder)>,
}

/// The places raised lately, by region, the oldest let go past [`TOWNS_KEPT`].
#[derive(Resource, Default)]
struct TownsRaised {
    kept: HashMap<IVec2, TownRaised>,
    order: std::collections::VecDeque<IVec2>,
}

/// Places whose meshes are kept once they go: the few round a walk.
const TOWNS_KEPT: usize = 12;

impl TownsRaised {
    fn keep(&mut self, region: IVec2, raised: TownRaised) {
        self.order.retain(|kept| *kept != region);
        self.order.push_back(region);
        self.kept.insert(region, raised);
        while self.order.len() > TOWNS_KEPT {
            if let Some(oldest) = self.order.pop_front() {
                self.kept.remove(&oldest);
            }
        }
    }
}

/// What a worker raised of a place: a mesh a chunk, and what it hides by.
struct TownMeshes {
    meshes: Vec<Mesh>,
    hides: HashMap<u16, Occluder>,
    tower: Option<(usize, Occluder)>,
}

/// A place being raised on a worker, and how it was dressed when asked.
#[derive(Component)]
struct RaisingTown {
    task: bevy_tasker::SpawnedTask<Result<TownMeshes, IVec2>>,
    dressed: HashMap<u16, Option<Glazing>>,
}

/// Each generated place round the player raised, a mesh a chunk, once its
/// settlement is spawned, and its meshes dropped once that is gone. Raised on
/// a worker, and kept for a place walked back into.
#[allow(clippy::too_many_arguments)]
fn towns(
    mut commands: Commands,
    kit: Res<Kit>,
    layouts: Res<Assets<KitLayout>>,
    images: Res<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut raised: ResMut<TownsRaised>,
    mut places: Query<
        (
            Entity,
            &Generated,
            Option<&Buildings>,
            Option<&mut RaisingTown>,
        ),
        (With<Settlement>, Without<Raised>),
    >,
    settled: Query<(), With<Settlement>>,
    drawn: Query<(Entity, &OfTown)>,
    dressing: Query<(&Building, Option<&Glazing>)>,
    towers: Query<(Entity, &structures::Tower)>,
) {
    if !kit.raised {
        return;
    }
    let (Some(layout), Some(atlas)) = (layouts.get(&kit.layout), images.get(&kit.atlas)) else {
        return;
    };
    for (mesh, of) in &drawn {
        if !settled.contains(of.0) {
            commands.entity(mesh).despawn();
        }
    }
    let sheet = atlas.size().as_vec2();
    for (town, generated, standing, raising) in &mut places {
        // Never laid out or waited on here: a settlement spawns once its
        // place is laid, and a lock another thread holds is next frame's.
        let Some(place) = generated::laid(generated.region) else {
            continue;
        };
        let dressed = dresses(
            standing
                .into_iter()
                .flat_map(Buildings::iter)
                .filter_map(|building| dressing.get(building).ok()),
        );
        let kept = raised
            .kept
            .get(&generated.region)
            .filter(|kept| std::sync::Arc::ptr_eq(&kept.place, &place) && kept.dressed == dressed);
        if let Some(kept) = kept {
            show_town(&mut commands, &kit, town, kept, &towers);
            continue;
        }
        let Some(mut raising) = raising else {
            let (layout, place, wanted) = (layout.clone(), place.clone(), dressed.clone());
            commands.entity(town).insert(RaisingTown {
                task: bevy_tasker::spawn(async move {
                    rareicon_world::settle::network::building_whole(|| {
                        raise_town(&layout, sheet, &place, &wanted)
                    })
                }),
                dressed,
            });
            continue;
        };
        let Some(done) = bevy::tasks::block_on(bevy::tasks::poll_once(&mut raising.task)) else {
            continue;
        };
        let asked = std::mem::take(&mut raising.dressed);
        commands.entity(town).remove::<RaisingTown>();
        // A province another worker was laying out went without, or the
        // place was dressed otherwise by the time it was done: raised again
        // next frame.
        let Ok(built) = done else {
            continue;
        };
        if asked != dressed {
            continue;
        }
        let kept = TownRaised {
            place,
            dressed,
            meshes: built
                .meshes
                .into_iter()
                .map(|mesh| meshes.add(mesh))
                .collect(),
            hides: built.hides,
            tower: built.tower,
        };
        show_town(&mut commands, &kit, town, &kept, &towers);
        raised.keep(generated.region, kept);
    }
}

/// A place's kept meshes put up for its settlement, and what it hides by on
/// it and on its dock's tower.
fn show_town(
    commands: &mut Commands,
    kit: &Kit,
    town: Entity,
    kept: &TownRaised,
    towers: &Query<(Entity, &structures::Tower)>,
) {
    for mesh in &kept.meshes {
        commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(kit.material.clone()),
            Transform::default(),
            OfTown(town),
        ));
    }
    if let Some((dock, occluder)) = kept.tower
        && let Some((tower, _)) = towers.iter().find(|(_, tower)| tower.dock == dock)
    {
        commands.entity(tower).insert(occluder);
    }
    commands
        .entity(town)
        .insert((Raised, Hides(kept.hides.clone())));
}

/// Every house of a place, its ground, and its dock's way up and tower, a
/// mesh a chunk: what [`towns`] has a worker do.
fn raise_town(
    layout: &KitLayout,
    sheet: Vec2,
    place: &generated::Place,
    dressed: &HashMap<u16, Option<Glazing>>,
) -> TownMeshes {
    let mut chunks: HashMap<ChunkCoord, Quads> = HashMap::default();
    let hides = place
        .houses
        .iter()
        .map(|raised| {
            let house = &raised.house;
            let dress = dressed.get(&house.id);
            (
                house.id,
                raise_house(&mut chunks, layout, sheet, house, dress, None),
            )
        })
        .collect();
    lay_ground(&mut chunks, layout, sheet, &place.row);
    // Its dock's way up, which its own row lays off by the road, and the
    // tower's shafts: the tower is one of its houses.
    let mut tower = None;
    if let Some(row) = &place.dock {
        lay_ground(&mut chunks, layout, sheet, row);
        let docks = rareicon_world::transport::airship::docks();
        if let Some((dock, structure)) = docks
            .iter()
            .position(|dock| dock.row == row.slug)
            .and_then(|dock| Some((dock, structures::all().nth(dock)?)))
        {
            tower = Some((
                dock,
                raise_tower(&mut chunks, layout, sheet, dock, &structure, None),
            ));
        }
    }
    TownMeshes {
        meshes: chunks.into_values().map(Quads::mesh).collect(),
        hides,
        tower,
    }
}

/// A building raised from pieces each in its storey and part, as a house is:
/// which building it is, the world point its pieces are placed from, the
/// ground under it and its middle in tiles, and whether it is of the ring.
struct Raising<'a> {
    building: u32,
    origin: Vec2,
    ground: f32,
    middle: Vec2,
    ring: bool,
    /// A house, whose walls have rooms behind them: grown on only where
    /// the camera sees their outside.
    roomed: bool,
    dress: &'a Dress,
}

/// How a house is dressed where it stands: the glass in its windows. Its
/// doors' leaves are sprites of their own, to swing (see [`Leaf`]).
#[derive(Clone, Copy, Debug, Default)]
struct Dress {
    glazing: Glazing,
}

/// Nothing changed from how the kit draws it.
const UNDRESSED: Dress = Dress {
    glazing: Glazing::Plain,
};

impl Dress {
    /// `placed` as this dress draws it: its windows glazed.
    fn dressed(
        &self,
        placed: structures::Placed,
        layer: structures::Layer,
    ) -> impl Iterator<Item = (structures::Placed, structures::Layer, String)> {
        std::iter::once((placed, layer, self.glazing.piece(placed.piece)))
    }
}

/// How each house standing as `buildings` are is glazed, by house, as its
/// entity says.
fn dresses<'a>(
    buildings: impl Iterator<Item = (&'a Building, Option<&'a Glazing>)>,
) -> HashMap<u16, Option<Glazing>> {
    buildings
        .map(|(building, glazing)| (building.house, glazing.copied()))
        .collect()
}

impl<'a> Raising<'a> {
    /// `house`, dressed as `dress`.
    fn house(house: &structures::House, dress: &'a Dress) -> Self {
        let room = house.origin() / TILE_SIZE as f32;
        let middle = room + house.plan.size().as_vec2() / 2.0;
        Raising {
            building: u32::from(house.id),
            origin: house.origin(),
            ground: iso::ground_at(middle),
            middle,
            ring: false,
            roomed: true,
            dress,
        }
    }

    /// Every piece into its chunk's cards; how high the highest stands.
    fn raise(
        &self,
        chunks: &mut HashMap<ChunkCoord, Quads>,
        layout: &KitLayout,
        sheet: Vec2,
        pieces: &[(structures::Placed, structures::Layer)],
    ) -> f32 {
        let centre = iso::scene(self.middle, self.ground);
        let back = iso::view() * Vec3::Z;
        let mut top = 0.0_f32;
        let eave = pieces
            .iter()
            .filter(|(placed, layer)| standing(layer.part) && overgrown(placed.piece))
            .map(|(placed, _)| placed.up + structures::STOREY)
            .fold(0.0_f32, f32::max);
        let pieces = pieces
            .iter()
            .flat_map(|&(placed, layer)| with_its_wall(placed, layer))
            .flat_map(|(placed, layer)| self.dress.dressed(placed, layer));
        for (placed, layer, name) in pieces {
            let name = name.as_str();
            let Some(piece) = layout.pieces.get(name) else {
                warn!("the kit has no {name}");
                continue;
            };
            top = top.max(placed.up);
            let world = self.origin + placed.at * TILE_SIZE as f32;
            let foot = iso::on_the_grid(iso::scene(
                world / TILE_SIZE as f32,
                self.ground + placed.up,
            ));
            let quads = chunks.entry(ChunkCoord::from_world(world)).or_default();
            let kit = match piece.flat && layer.part == structures::Part::Body {
                true => kit_material::pack(Some(self.building), layer.storey, KitPart::Floor),
                false => kit_material::pack(Some(self.building), layer.storey, layer.part.into()),
            };
            let kit = match self.ring {
                true => kit_material::ringed(kit),
                false => kit,
            };
            let wall = layer.part == structures::Part::Body && holed_round(name);
            quads.kit = match (wall, name.starts_with("pt_")) {
                (true, true) => kit_material::inner(kit),
                (true, false) => kit_material::walled(kit),
                (false, _) => kit,
            };
            // Sorted on its storey's floor, so whoever stands there is
            // weighed against it as a walker on the ground is; the roof on
            // the top storey's, and a walk on a roof at the walk.
            let on_a_walk = piece.flat || walked_round(name);
            let storey = match layer.part {
                structures::Part::Roof if !on_a_walk => layer.storey.saturating_sub(1),
                _ => layer.storey,
            };
            let floor = f32::from(storey) * structures::STOREY;
            let up = placed.up - floor;
            quads.cloth = blown(name, world, placed.up);
            if piece.flat {
                // A tread is sorted on its storey's floor too, or one up the
                // stair came through the wall beside it; and over that floor,
                // or the two tied and swam pixel by pixel as the camera moved.
                let sunk = foot - back * (up * back.y);
                let order = placed.at.x - placed.at.y;
                let order = match name.starts_with("stair_") {
                    true => order + OVER_FLOOR,
                    false => order,
                };
                quads.floor(sunk, *piece, sheet, order);
            } else if let Some(face) = face(name) {
                let nearer = (foot - centre).dot(back) * NEARER;
                // Level, so a roof's slope weighs as the wall under it does.
                let level = Vec3::new(face.0.x, 0.0, face.0.z);
                let outside = !self.roomed || (foot - centre).dot(level) * level.dot(back) > 0.0;
                // One seed a building's side, wall and eave alike: what hangs
                // from the eave is drawn over it from the same slot.
                let seed = 1.0 + face.0.x + 2.0 * (self.building % VINE_SEEDS) as f32;
                let eaved = layer.part == structures::Part::Roof && draped(name);
                quads.vine = match (standing(layer.part) && overgrown(name) || eaved, outside) {
                    (true, true) => Vine {
                        ground: self.ground,
                        eave,
                        seed: if eaved { -seed } else { seed },
                    },
                    _ => Vine::default(),
                };
                for (band, over) in by_storey(name, *piece) {
                    quads.faced(
                        foot,
                        band,
                        sheet,
                        face,
                        self.ground + floor + over,
                        up * STACKED + nearer,
                    );
                }
            } else {
                let sunk = foot - back * (up * back.y) + back * (up * STACKED);
                match up < 0.01 {
                    true => quads.grounded(sunk, *piece, sheet, placed.at.x - placed.at.y),
                    false => quads.card(sunk, *piece, sheet),
                }
            }
            quads.cloth = None;
        }
        top
    }
}

/// `placed` as a cutaway takes it: a fire and the breast it carries up,
/// against a wall the camera sees, go with that wall and leave a stub: left
/// whole, a cut storey's chimney breast stood between the camera and
/// whoever was inside.
fn with_its_wall(
    placed: structures::Placed,
    layer: structures::Layer,
) -> impl Iterator<Item = (structures::Placed, structures::Layer)> {
    let breast = structures::fire(placed.piece) || placed.piece.starts_with("chimney_stack");
    let front = layer.part == structures::Part::Body
        && breast
        // Backed onto a south or east wall, by the kit's names for them.
        && (placed.piece.ends_with("_s") || placed.piece.ends_with("_e"));
    let stub = (front && structures::fire(placed.piece)).then_some((
        structures::Placed {
            piece: FIRE_STUB,
            ..placed
        },
        structures::Layer {
            part: structures::Part::Stub,
            ..layer
        },
    ));
    let layer = match front {
        true => structures::Layer {
            part: structures::Part::Front,
            ..layer
        },
        false => layer,
    };
    std::iter::once((placed, layer)).chain(stub)
}

/// `piece` cut where each storey its art rises through begins, and how far
/// over its own floor each band is sorted. Only a great arch rises through
/// storeys in one piece; sorted whole on its sill's floor, the galleries
/// over the gate bay behind it were nearer than its upper storeys.
fn by_storey(name: &str, piece: KitPiece) -> Vec<(KitPiece, f32)> {
    if !name.starts_with("garch") {
        return vec![(piece, 0.0)];
    }
    let rows = structures::STOREY * (iso::view() * Vec3::Y).y * K * piece.density;
    let [x, y, w, h] = piece.rect;
    let fy = piece.foot[1];
    let row = |storeys: u32| {
        (fy as f32 - rows * storeys as f32)
            .round()
            .clamp(0.0, h as f32) as u32
    };
    let mut bands = Vec::new();
    let mut bottom = h;
    for storey in 1.. {
        let top = row(storey);
        if top < bottom {
            let band = KitPiece {
                rect: [x, y + top, w, bottom - top],
                foot: [piece.foot[0], fy - top],
                ..piece
            };
            bands.push((band, (storey - 1) as f32 * structures::STOREY));
        }
        if top == 0 {
            break;
        }
        bottom = bottom.min(top);
    }
    bands
}

/// Whether `piece` is a wall a cutaway holes round a body behind it.
fn holed_round(piece: &str) -> bool {
    face(piece).is_some() || piece.starts_with("buttress_")
}

/// Whether a vine may grow up `piece`: a stone, timber or curtain wall's
/// face, but not a door to be found or a gable over the eaves.
fn overgrown(piece: &str) -> bool {
    ["st_", "tf_", "ht_", "cw_"]
        .iter()
        .any(|stuff| piece.starts_with(stuff))
        && !["door", "dleft", "dright", "shop", "gable", "slit"]
            .iter()
            .any(|kept| piece.contains(kept))
}

/// Whether `piece` is a roof's edge the camera looks onto, which a vine hung
/// from it is draped over.
fn draped(piece: &str) -> bool {
    piece.ends_with("_eave_s") || piece.ends_with("_eave_e")
}

/// A wall's body or its front: what stands whole, not a stub or a roof.
fn standing(part: structures::Part) -> bool {
    matches!(part, structures::Part::Body | structures::Part::Front)
}

/// How many buildings grow apart before their vines repeat: few enough that
/// a seed is exact as a float.
const VINE_SEEDS: u32 = 1021;

/// A banner's or a flag's cloth, which the shader blows: see
/// `kit_material::ATTRIBUTE_CLOTH`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Blown {
    /// Flown out from a pole, as against hung from a rod against a wall.
    flies: bool,
    /// Its share of a beat off its neighbours'.
    offset: f32,
    /// Pixels its free end swings in the strongest wind; below nought on a
    /// wall along y.
    swing: f32,
}

/// Pixels a banner against a wall swings: less than one hung free.
const WALL_SWING: f32 = 2.0;

/// Pixels a flag swings at the foot of its pole, more for each tile up it
/// stands, to as much as the most.
const FLAG_SWING: f32 = 2.5;
const FLAG_SWING_A_TILE: f32 = 0.08;
const FLAG_SWING_MOST: f32 = 3.5;

/// Pixels round a cloth's art its card is grown by, for its free end to be
/// blown into; past its widest swing and a flag's droop at its strongest.
const BLOWN_ROOM: u32 = 5;

/// `piece`, at the world point `world`, `up` tiles over its building's
/// ground, as the wind blows it, if it is cloth.
fn blown(piece: &str, world: Vec2, up: f32) -> Option<Blown> {
    let offset = crate::scenery::cloth::offset_at((world / TILE_SIZE as f32).floor().as_ivec2());
    let flag = (FLAG_SWING + up.max(0.0) * FLAG_SWING_A_TILE).min(FLAG_SWING_MOST);
    let (flies, swing) = match piece {
        "banner_x" | "banner_n" => (false, WALL_SWING),
        "banner_y" | "banner_w" => (false, -WALL_SWING),
        "flag_pole" => (true, flag),
        _ => return None,
    };
    Some(Blown {
        flies,
        offset,
        swing,
    })
}

impl Blown {
    /// `piece`'s card grown by [`BLOWN_ROOM`] about its art, over it and to
    /// either side, standing where it stood.
    fn room(self, piece: KitPiece) -> KitPiece {
        let [x, y, w, h] = piece.rect;
        let room = BLOWN_ROOM * piece.density as u32;
        let (left, over) = (room.min(x), room.min(y));
        KitPiece {
            rect: [x - left, y - over, w + left + room, h + over],
            foot: [piece.foot[0] + left, piece.foot[1] + over],
            ..piece
        }
    }

    /// The two attributes each corner of `piece`'s card carries: its art's
    /// rectangle in the atlas, and the rest, held at its pole's column a
    /// pixel past the pole's middle, or at the top of its rod.
    fn of(self, piece: KitPiece) -> ([f32; 4], [f32; 4]) {
        let [x, y, w, h] = piece.rect.map(|v| v as f32);
        let (density, held) = match self.flies {
            true => (-piece.density, x + piece.foot[0] as f32 + piece.density),
            false => (piece.density, y),
        };
        (
            [x, y, x + w, y + h],
            [density, self.offset, self.swing, held],
        )
    }
}

/// Whether `piece` stands round a walk's edge.
fn walked_round(piece: &str) -> bool {
    piece.starts_with("crenel_") || piece.starts_with("parapet_")
}

/// What a fire leaves on a storey cut away.
const FIRE_STUB: &str = "fire_stub";

/// The uniform for this frame: the house the player is in cut open, whatever
/// hides the party cut as if they were in it, wall runs stubbed and roofs
/// thinned round them.
#[allow(clippy::too_many_arguments)]
fn show(
    mut kit: ResMut<Kit>,
    time: Res<Time>,
    party: Option<Res<Party>>,
    player: Query<(Entity, &Transform, Option<&Storey>), With<Player>>,
    bodies: Query<(&Transform, Option<&Storey>)>,
    occluders: Query<(&Occluder, Option<&Sight>)>,
    ghosted: Query<Entity, With<Ghosted>>,
    mut commands: Commands,
    overhead: Res<iso::Overhead>,
    mut materials: ResMut<Assets<KitMaterial>>,
    mut probed: Option<ResMut<CutFor>>,
) {
    let Ok((me, at, storey)) = player.single() else {
        return;
    };
    let mine = at.translation.truncate();
    let storey = storey
        .copied()
        .unwrap_or_else(|| structures::storey_at(mine));
    // Out on a house's walk -- a tower's deck -- nothing is over the player
    // to cut away, and cutting it took the near parapet off underfoot.
    let cut = structures::inside(mine)
        .filter(|_| !structures::on_a_walk(mine, storey))
        .map(|house| (u32::from(house), structures::stands_on(mine, storey).0));
    // Inside the walls and on the ground, the ring hides the town from its
    // own streets: a 7.9 m wall hides thirteen tiles behind it.
    let ring = structures::stands_on(mine, storey).0 == 0
        && kit
            .walled
            .iter()
            .any(|walls| walls.contains(mine / TILE_SIZE as f32));

    let members = party
        .iter()
        .flat_map(|party| party.members().iter().map(|member| member.who));
    let mut eyes = [Vec4::ZERO; SEEN];
    let mut kept: Vec<(f32, u32)> = Vec::new();
    let mut silhouettes: HashSet<Entity> = HashSet::default();
    // In a house, its own walls on the player's storey are holed round them.
    if cut.is_some() {
        eyes[0] = iso::standing_on(mine, storey).extend(1.0);
    }
    let mut wanted: Vec<InTheWay> = Vec::new();
    if let Some(probed) = probed.as_deref_mut() {
        probed.wanted.clear();
    }
    for (slot, who) in std::iter::once(me)
        .chain(members.filter(|who| *who != me))
        .take(SEEN)
        .enumerate()
    {
        let Ok((at, storey)) = bodies.get(who) else {
            continue;
        };
        let world = at.translation.truncate();
        let storey = storey
            .copied()
            .unwrap_or_else(|| structures::storey_at(world));
        let feet = iso::standing_on(world, storey);
        let tiles = world / TILE_SIZE as f32;
        let rides = super::lift::riding(world, iso::now());
        let storey = rides.map_or(structures::stands_on(world, storey).0, |(_, band)| band);
        for (occluder, sight) in occluders.iter().filter(|(occluder, _)| {
            !occluder.holds(tiles)
                && !occluder.bears(feet)
                && !(ring && occluder.ring)
                // A rider is in front of its own tower, which is left whole
                // under it: cut at the storey it boarded from, the deck went
                // from under the car.
                && rides.is_none_or(|(house, _)| occluder.building != house)
        }) {
            let sealed = sight == Some(&Sight::Sealed);
            if sealed && occluder.within(tiles) <= SEALED_NEAR {
                kept.push((occluder.within(tiles), occluder.building));
            }
            let near = LOOKED_FOR
                .iter()
                .filter_map(|up| occluder.hides(feet + Vec3::Y * up))
                .reduce(f32::min);
            if sealed && near.is_some() {
                silhouettes.insert(who);
                continue;
            }
            if let Some(near) = near {
                if let Some(probed) = probed.as_deref_mut() {
                    probed
                        .wanted
                        .push((who, world, storey, occluder.building, near));
                }
                wanted.push(InTheWay {
                    building: occluder.building,
                    storey,
                    radius: occluder.radius,
                    near,
                });
                eyes[slot] = feet.extend(1.0);
            }
        }
    }
    for body in &ghosted {
        if !silhouettes.remove(&body) {
            commands.entity(body).remove::<Ghosted>();
        }
    }
    for body in silhouettes {
        commands.entity(body).insert(Ghosted);
    }
    kept.sort_by(|a, b| a.0.total_cmp(&b.0));
    kept.dedup_by_key(|(_, building)| *building);
    let mut sealed = [0; 4];
    for (slot, (_, building)) in sealed.iter_mut().zip(&kept) {
        *slot = kit_material::packed(*building);
    }
    let step = time.delta_secs() / FADE;
    let faded = ease(&mut kit.fading, &wanted, step);
    if let Some(probed) = probed.as_deref_mut() {
        probed.cut = kit
            .fading
            .iter()
            .map(|(building, fade)| (*building, fade.storey, fade.fade, fade.wanted))
            .collect();
    }
    kit.ring = (kit.ring + if ring { step } else { -step }).clamp(0.0, 1.0);
    let room = cut.and_then(|_| structures::room_at(mine, storey));
    let (rooms, room) = ease_rooms(&mut kit.rooms, room, step);
    let hidden = eyes.iter().any(|eye| eye.w > 0.0);
    kit.roofs = (kit.roofs + if hidden { step } else { -step }).clamp(0.0, 1.0);
    if hidden {
        kit.eyes = eyes;
    }
    let show = KitShow {
        cut: KitCut::at(cut).ringed(kit.ring),
        faded,
        see: KitSee {
            eyes: kit.eyes,
            reach: Vec4::new(kit.roofs, ROUND_UP, ROUND_RIM, iso::fine()),
        },
        craft: overhead.craft(),
        rooms,
        room,
        sealed: UVec4::from_array(sealed),
    };
    kit_material::show_to(&mut materials, &kit.material, show);
}

/// What [`show`] cut and for whom, kept only while `dev::lift` asks: each
/// body a building was wanted cut round, and every building fading.
#[derive(Resource, Default)]
pub(crate) struct CutFor {
    /// The body, where it stands, its storey band, the building, how near.
    pub(crate) wanted: Vec<(Entity, Vec2, u8, u32, f32)>,
    /// The building, its storey, how far cut, whether wanted.
    pub(crate) cut: Vec<(u32, u8, f32, bool)>,
}

/// A body this hid for standing on a storey nobody looking can see.
#[derive(Component)]
struct Upstairs;

/// Whether a body at `at` on `storey` stands where the walls are drawn
/// open: on the ground or out on a walk, or in a house the player is in at
/// or below them, or one cut away round somebody behind it. The storey rule
/// is the kit's own, so a body goes when the floor under it does.
fn seen_upstairs(at: Vec2, storey: Storey, cut: Option<(u32, u8)>, kit: &Kit) -> bool {
    let on = structures::stands_on(at, storey).0;
    if on == 0 || storey == Storey::ABOARD || structures::on_a_walk(at, storey) {
        return true;
    }
    let Some(house) = structures::inside(at).map(u32::from) else {
        return true;
    };
    cut.is_some_and(|(cut, up)| cut == house && on <= up)
        || kit
            .fading
            .get(&house)
            .is_some_and(|fading| fading.fade > 0.0 && on <= fading.storey)
}

/// Bodies upstairs in a house drawn whole, hidden: drawn, they stood in the
/// air over its roof. Only what this hid is shown again, so a body hidden
/// for anything else stays hidden.
fn hide_upstairs(
    mut commands: Commands,
    kit: Res<Kit>,
    player: Query<(&Transform, Option<&Storey>), With<Player>>,
    mut bodies: Query<
        (Entity, &Transform, &Storey, Has<Upstairs>, &mut Visibility),
        Without<Player>,
    >,
) {
    let Ok((at, storey)) = player.single() else {
        return;
    };
    let mine = at.translation.truncate();
    let storey = storey
        .copied()
        .unwrap_or_else(|| structures::storey_at(mine));
    let cut = structures::inside(mine)
        .filter(|_| !structures::on_a_walk(mine, storey))
        .map(|house| (u32::from(house), structures::stands_on(mine, storey).0));
    for (body, at, storey, hid, mut visibility) in &mut bodies {
        let seen = seen_upstairs(at.translation.truncate(), *storey, cut, &kit);
        match (seen, hid) {
            (false, false) => {
                visibility.set_if_neq(Visibility::Hidden);
                commands.entity(body).insert(Upstairs);
            }
            (true, true) => {
                visibility.set_if_neq(Visibility::Inherited);
                commands.entity(body).remove::<Upstairs>();
            }
            _ => {}
        }
    }
}

/// The room the player is in eased toward seen through and every other one
/// back, `step` of the way, and the two the uniform holds: the one they are
/// in, then the one still coming back the least far.
fn ease_rooms(
    rooms: &mut Vec<(IVec2, IVec2, f32)>,
    wanted: Option<(IVec2, IVec2)>,
    step: f32,
) -> ([Vec4; 2], Vec4) {
    if let Some((low, high)) = wanted
        && !rooms.iter().any(|room| (room.0, room.1) == (low, high))
    {
        rooms.push((low, high, 0.0));
    }
    for room in rooms.iter_mut() {
        let toward = match Some((room.0, room.1)) == wanted {
            true => step,
            false => -step,
        };
        room.2 = (room.2 + toward).clamp(0.0, 1.0);
    }
    rooms.retain(|room| room.2 > 0.0 || Some((room.0, room.1)) == wanted);
    rooms.sort_by(|a, b| {
        let mine = |room: &(IVec2, IVec2, f32)| Some((room.0, room.1)) == wanted;
        mine(b).cmp(&mine(a)).then(b.2.total_cmp(&a.2))
    });
    let mut held = [Vec4::ZERO; 2];
    let mut amounts = [0.0; 2];
    for (slot, (low, high, amount)) in rooms.iter().take(2).enumerate() {
        held[slot] = Vec4::new(low.x as f32, low.y as f32, high.x as f32, high.y as f32);
        amounts[slot] = *amount;
    }
    (held, Vec4::new(amounts[0], amounts[1], 0.0, 0.0))
}

/// A building between the camera and a body this frame: cut at the body's
/// storey, or round it within `radius`, `near` the body along the camera's
/// line.
#[derive(Clone, Copy, Debug)]
struct InTheWay {
    building: u32,
    storey: u8,
    radius: f32,
    near: f32,
}

/// A building going to its cut or coming back from it, `fade` of the way.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fading {
    storey: u8,
    radius: f32,
    fade: f32,
    near: f32,
    wanted: bool,
}

/// Each building wanted cut this frame faded `step` further toward its cut
/// and each no longer wanted `step` back, and the ones the uniform holds:
/// the wanted nearest the body first, then the ones still going back. A
/// roof eased rather than popped, as a player walks along a street.
fn ease(fading: &mut HashMap<u32, Fading>, wanted: &[InTheWay], step: f32) -> [KitFade; FADED] {
    for fade in fading.values_mut() {
        fade.wanted = false;
    }
    for way in wanted {
        let fade = fading.entry(way.building).or_insert(Fading {
            storey: way.storey,
            radius: way.radius,
            fade: 0.0,
            near: way.near,
            wanted: false,
        });
        // Two bodies behind one house cut it at the lower of their storeys.
        let (storey, near) = match fade.wanted {
            true => (fade.storey.min(way.storey), fade.near.min(way.near)),
            false => (way.storey, way.near),
        };
        *fade = Fading {
            storey,
            radius: way.radius,
            near,
            wanted: true,
            ..*fade
        };
    }
    for fade in fading.values_mut() {
        let toward = if fade.wanted { step } else { -step };
        fade.fade = (fade.fade + toward).clamp(0.0, 1.0);
    }
    fading.retain(|_, fade| fade.wanted || fade.fade > 0.0);
    let mut order: Vec<(&u32, &Fading)> = fading.iter().collect();
    order.sort_by(|(_, a), (_, b)| {
        b.wanted.cmp(&a.wanted).then(match a.wanted {
            true => a.near.total_cmp(&b.near),
            false => b.fade.total_cmp(&a.fade),
        })
    });
    let mut faded = [KitFade::default(); FADED];
    for (slot, (building, fade)) in faded.iter_mut().zip(order) {
        *slot = KitFade {
            building: kit_material::packed(*building),
            storey: u32::from(fade.storey),
            fade: fade.fade,
            radius: fade.radius,
        };
    }
    faded
}

/// The face of a house piece the camera sees, as a plane through the scene
/// from the piece's foot: `normal . p = normal . foot + offset`. A slope
/// facing away is nearly edge-on, so it is taken as level at its middle
/// height.
fn face(piece: &str) -> Option<(Vec3, f32)> {
    let half = structures::WALL / 2.0;
    // A timber wall's oak stands proud of its plaster.
    let timber = TIMBER / 2.0;
    let wall = |p: &str, axis: &str| {
        [
            "wall", "window", "door", "stub", "shop", "lancet", "dleft", "dright", "stained",
            "slancet",
        ]
        .iter()
        .any(|kind| p.ends_with(&format!("_{kind}_{axis}")))
    };
    // A roof's slab, measured up its slope to its top: each stuff its own
    // thickness, as the kit renders it.
    fn slope(p: &str) -> Option<(&str, f32)> {
        let (roof, rest) = p.split_once('_')?;
        let slab = match roof {
            "clay" => 0.15,
            "slate" => 0.1,
            "thatch" => 0.3,
            _ => return None,
        };
        Some((rest, 0.5 + slab * std::f32::consts::SQRT_2))
    }
    if let Some((rest, top)) = slope(piece) {
        // The slopes the camera looks onto, laid in their own plane; the
        // ones facing away taken level at their middle height.
        return match rest {
            "eave_s" | "ridge_s" | "roof_s" => Some((Vec3::new(0.0, 1.0, 1.0), top)),
            "eave_e" | "ridge_e" | "roof_e" => Some((Vec3::new(1.0, 1.0, 0.0), top)),
            "eave_n" | "roof_n" | "eave_w" | "roof_w" => Some((Vec3::Y, 0.5)),
            "ridge_n" | "ridge_w" => Some((Vec3::Y, 0.35)),
            _ => None,
        };
    }
    // The city's stone, by how far its face the camera sees stands out from
    // its line: a curtain wall is WALL_THICK tiles thick, and as a card at
    // its line it put whoever stood at its foot behind it.
    let city = |p: &str| match p {
        p if p.starts_with("cw_") => Some(CURTAIN),
        p if p.starts_with("crenel_") && p != "crenel_corner" => Some(0.18),
        p if p.starts_with("parapet_") || p.starts_with("bridge_rail_") => Some(0.15),
        // As a card, a great arch kept its foot's depth all the way up, and
        // the walls rising four storeys behind it came through it.
        p if p.starts_with("gate_") || p.starts_with("garch") || p.starts_with("portcullis_") => {
            Some(ARCH)
        }
        p if p.starts_with("bridge_arch_")
            || p.starts_with("bank_") && p != "bank_corner"
            || p.starts_with("quay_face_") =>
        {
            Some(0.2)
        }
        p if p.starts_with("pier_end_") => Some(0.08),
        p if p.starts_with("banner_") => Some(half + 0.05),
        p if p.starts_with("rose_") => Some(half + 0.16),
        p if p.starts_with("st_slit_") => Some(half),
        "party_y" => Some(0.2),
        p => bridge_face(p),
    };
    if let Some(offset) = city(piece) {
        return match piece.rsplit('_').next() {
            Some("x") => Some((Vec3::Z, offset)),
            Some("y") => Some((Vec3::X, offset)),
            _ => None,
        };
    }
    match piece {
        p if p.starts_with("st_") && wall(p, "x") => Some((Vec3::Z, half)),
        p if p.starts_with("st_") && wall(p, "y") => Some((Vec3::X, half)),
        p if (p.starts_with("tf_") || p.starts_with("ht_")) && wall(p, "x") => {
            Some((Vec3::Z, timber))
        }
        p if (p.starts_with("tf_") || p.starts_with("ht_")) && wall(p, "y") => {
            Some((Vec3::X, timber))
        }
        "door_leaf_x" => Some((Vec3::Z, LEAF / 2.0)),
        "door_leaf_y" => Some((Vec3::X, LEAF / 2.0)),
        p if p.starts_with("pt_") && wall(p, "x") => Some((Vec3::Z, PARTITION / 2.0)),
        p if p.starts_with("pt_") && wall(p, "y") => Some((Vec3::X, PARTITION / 2.0)),
        p if p.starts_with("st_gable_y") => Some((Vec3::X, half)),
        p if p.starts_with("tf_gable_y") || p.starts_with("ht_gable_y") => Some((Vec3::X, timber)),
        p if p.starts_with("st_gable_x") => Some((Vec3::Z, half)),
        p if p.starts_with("tf_gable_x") || p.starts_with("ht_gable_x") => Some((Vec3::Z, timber)),
        _ => None,
    }
}

/// Half a curtain wall's thickness, centred on the tiles it stands on.
const CURTAIN: f32 = rareicon_world::sizing::WALL_THICK / 2.0;

/// How far a gate arch's face stands from its line: `ARCH_T` in the kit.
const ARCH: f32 = structures::WALL / 2.0 + 0.05;

/// How thick a timber wall is drawn, its oak and all: `tf_wall_x`'s depth in
/// the kit.
const TIMBER: f32 = 0.31;

/// How thick a wall between two rooms is drawn: `pt_wall_x`'s boards, not
/// its frame.
const PARTITION: f32 = 0.16;

/// How thick a shut door's leaf stands in its doorway, its iron bands and all.
const LEAF: f32 = 0.13;

/// A chunk's south-west corner, in world tiles.
fn chunk_origin(chunk: ChunkCoord) -> Vec2 {
    chunk.0.as_vec2() * crate::world::chunk::CHUNK_TILES as f32
}

/// A tile of a door's leaf, a great door's or a house's, a sprite of its own
/// so it can swing: its door, its hinge and where its middle hangs from it
/// shut, in world pixels, and how far it has swung, nought shut to one open.
#[derive(Component)]
struct Leaf {
    door: DoorId,
    hinge: Vec2,
    from_hinge: Vec2,
    swung: f32,
}

/// Seconds a leaf takes to swing all the way, and how narrow it is seen
/// open, against its width shut: it stands almost edge on against its wall.
pub(crate) const SWINGS_FOR: f32 = 0.8;
const OPEN_EDGE_ON: f32 = 0.15;

/// Every great door's two leaves, a `door_leaf` piece a tile, hung at the
/// door's two ends and meeting in its middle.
fn hang_great_doors(commands: &mut Commands, layout: &KitLayout, atlas: &Handle<Image>) {
    for (at, door) in great_doors::doors().iter().enumerate() {
        if door.kind != great_doors::Kind::Leaves {
            continue;
        }
        let (piece, leaves) = great_leaves(door);
        let Some(piece) = layout.pieces.get(piece) else {
            continue;
        };
        for (middle, hinge) in leaves {
            commands.spawn((
                Leaf {
                    door: DoorId::Great(at as u16),
                    hinge,
                    from_hinge: middle - hinge,
                    swung: 0.0,
                },
                Sprite {
                    image: atlas.clone(),
                    rect: Some(piece.rect()),
                    custom_size: Some(piece.size()),
                    ..default()
                },
                piece.anchor(),
                Transform::from_translation(middle.extend(0.0)),
            ));
        }
    }
}

/// A great door's leaf piece, and each tile of its leaves: its middle shut
/// and the hinge it swings from, at the door's nearer end.
pub(crate) fn great_leaves(door: &great_doors::GreatDoor) -> (&'static str, Vec<(Vec2, Vec2)>) {
    let tile = TILE_SIZE as f32;
    let (along, piece) = match door.along_x() {
        true => (Vec2::X, "door_leaf_x"),
        false => (Vec2::Y, "door_leaf_y"),
    };
    let (low, high) = door.bounds();
    let across = (high - low) - along * (high - low).dot(along);
    let line = low + across / 2.0;
    let tiles = (high - low).dot(along) / tile;
    let leaves = (0..tiles as i32)
        .map(|k| {
            let middle = line + along * (k as f32 + 0.5) * tile;
            let hinge = match (k as f32) < tiles / 2.0 {
                true => line,
                false => line + along * tiles * tile,
            };
            (middle, hinge)
        })
        .collect();
    (piece, leaves)
}

/// A house door's leaf piece, its hinge and its middle shut.
pub(crate) fn house_leaf(hung: great_doors::Hung) -> (&'static str, Vec2, Vec2) {
    let piece = match hung.along_x {
        true => "door_leaf_x",
        false => "door_leaf_y",
    };
    (piece, hung.hinge(), hung.middle())
}

/// A leaf hung at `hinge`, its middle `from_hinge` off it shut, swung
/// `swung` of the way open: where its middle stands, and how wide it is seen.
pub(crate) fn leaf_at(hinge: Vec2, from_hinge: Vec2, swung: f32) -> (Vec2, f32) {
    // Eased in and out, and turned by up to a right angle.
    let eased = swung * swung * (3.0 - 2.0 * swung);
    let width = (eased * std::f32::consts::FRAC_PI_2)
        .cos()
        .max(OPEN_EDGE_ON);
    (hinge + from_hinge * width, width)
}

/// A leaf for each house door shut or locked at rest, hung from its edge's
/// west or south end on its storey; taken down once the door stands open at
/// rest, or is gone with its house.
fn hang_house_doors(
    mut commands: Commands,
    kit: Res<Kit>,
    layouts: Res<Assets<KitLayout>>,
    doors: Query<(Entity, &Door)>,
    changed: Query<(), Changed<Door>>,
    mut gone: RemovedComponents<Door>,
    mut hung: Local<HashMap<Entity, Entity>>,
    mut ready: Local<bool>,
) {
    let removed = gone.read().count() > 0;
    let Some(layout) = layouts.get(&kit.layout) else {
        return;
    };
    if *ready && !removed && changed.is_empty() {
        return;
    }
    *ready = true;
    hung.retain(|door, leaf| {
        let keep = doors.get(*door).is_ok_and(|(_, door)| door.state.closed());
        if !keep {
            commands.entity(*leaf).despawn();
        }
        keep
    });
    for (entity, door) in &doors {
        if !door.state.closed() || hung.contains_key(&entity) {
            continue;
        }
        let (piece, hinge, middle) = house_leaf(door.hung);
        let Some(piece) = layout.pieces.get(piece) else {
            continue;
        };
        let leaf = commands
            .spawn((
                Leaf {
                    door: DoorId::House(door.hung),
                    hinge,
                    from_hinge: middle - hinge,
                    swung: 0.0,
                },
                Sprite {
                    image: kit.atlas.clone(),
                    rect: Some(piece.rect()),
                    custom_size: Some(piece.size()),
                    ..default()
                },
                piece.anchor(),
                Storey(door.storey),
                Transform::from_translation(middle.extend(0.0)),
            ))
            .id();
        hung.insert(entity, leaf);
    }
}

/// Each leaf swung toward where its door stands: narrowing toward its hinge
/// as it turns away, so a door open stands its leaves edge on at its ends.
fn swing_leaves(
    time: Res<Time>,
    mut leaves: Query<(&mut Leaf, &mut Transform)>,
    mut heard: Local<Option<u64>>,
    mut swinging: Local<bool>,
) {
    let now = great_doors::swung();
    if !*swinging && *heard == Some(now) && !leaves.iter_mut().any(|(leaf, _)| leaf.is_added()) {
        return;
    }
    *heard = Some(now);
    *swinging = false;
    let step = time.delta_secs() / SWINGS_FOR;
    for (mut leaf, mut at) in &mut leaves {
        let wanted = if great_doors::stands_open(leaf.door) {
            1.0
        } else {
            0.0
        };
        let swung = match wanted > leaf.swung {
            true => (leaf.swung + step).min(wanted),
            false => (leaf.swung - step).max(wanted),
        };
        if swung == leaf.swung {
            continue;
        }
        *swinging |= swung != wanted;
        leaf.swung = swung;
        let (middle, width) = leaf_at(leaf.hinge, leaf.from_hinge, swung);
        at.translation = middle.extend(at.translation.z);
        at.scale.x = width;
    }
}

/// A portcullis, on a mesh of its own laid as its house lays the pieces on
/// its walls, so it is cut away with them: its door, its house, where in it,
/// how far it is drawn up, nought down to one up, and the height it is laid
/// lifted by.
#[derive(Component)]
struct Lifted {
    door: usize,
    house: structures::House,
    hung: structures::Portcullis,
    lifted: f32,
    laid: Option<f32>,
}

/// Seconds a portcullis takes to be drawn all the way up, or let down.
pub(crate) const LIFTS_FOR: f32 = 3.0;

/// Every portcullis hung, as it stands, on a mesh of its own.
fn hang_portcullises(
    commands: &mut Commands,
    layout: &KitLayout,
    sheet: Vec2,
    meshes: &mut Assets<Mesh>,
    material: &Handle<KitMaterial>,
) {
    for (door, hung) in great_doors::doors().iter().enumerate() {
        let great_doors::Kind::Portcullis { house, hung } = hung.kind else {
            continue;
        };
        let Some(house) = structures::houses().find(|standing| standing.id == house) else {
            continue;
        };
        let lifted = if great_doors::is_open(door) { 1.0 } else { 0.0 };
        let by = hung.lifted_by(lifted);
        commands.spawn((
            Mesh3d(meshes.add(portcullis(layout, sheet, &house, hung, by, None).mesh())),
            MeshMaterial3d(material.clone()),
            Transform::default(),
            // Taller let down than drawn up: bounded as first laid, it was
            // culled while its foot alone was in sight.
            NoFrustumCulling,
            Lifted {
                door,
                house,
                hung,
                lifted,
                laid: Some(by),
            },
        ));
    }
}

/// `hung` in `house` lifted `by` tiles, every bay's piece where its house
/// would have laid it, each cut to its arch by the shader: see
/// `kit_material::ATTRIBUTE_CLIP`.
fn portcullis(
    layout: &KitLayout,
    sheet: Vec2,
    house: &structures::House,
    hung: structures::Portcullis,
    by: f32,
    on: Option<f32>,
) -> Quads {
    let pieces: Vec<_> = (0..hung.bays)
        .map(|k| {
            let placed = structures::Placed {
                piece: hung.piece(),
                at: hung.at(k),
                up: by,
            };
            (placed, hung.layer())
        })
        .collect();
    let mut chunks = HashMap::default();
    let raising = Raising::house(house, &UNDRESSED);
    Raising {
        ground: on.unwrap_or(raising.ground),
        ..raising
    }
    .raise(&mut chunks, layout, sheet, &pieces);
    let mut all = Quads::default();
    for quads in chunks.into_values() {
        let first = all.positions.len() as u32;
        all.positions.extend(quads.positions);
        all.uvs.extend(quads.uvs);
        all.kits.extend(quads.kits);
        all.vines.extend(quads.vines);
        all.indices
            .extend(quads.indices.into_iter().map(|at| at + first));
    }
    let clip = arch_clip(house, hung, on);
    all.clips = vec![clip; all.positions.len()];
    all
}

/// What the shader cuts `hung` to: its arch's middle at its sill, on the
/// screen, its half span -- below nought for an arch in a wall along y --
/// and its crown.
fn arch_clip(house: &structures::House, hung: structures::Portcullis, on: Option<f32>) -> [f32; 4] {
    let tile = TILE_SIZE as f32;
    let middle = (hung.at(0) + hung.at(hung.bays - 1)) / 2.0;
    let world = house.origin() / tile + middle;
    let room = house.origin() / tile + house.plan.size().as_vec2() / 2.0;
    let sill = iso::scene(world, on.unwrap_or_else(|| iso::ground_at(room)));
    let (span, _, crown) = hung.arch();
    // A wall along x faces north or south.
    let span = match hung.side.out().y != 0 {
        true => span,
        false => -span,
    };
    [
        sill.dot(iso::view() * Vec3::X),
        sill.dot(iso::view() * Vec3::Y),
        span,
        crown,
    ]
}

/// Each portcullis drawn up or let down toward where its door stands, laid
/// again only as its frame changes.
fn lift_portcullises(
    time: Res<Time>,
    kit: Res<Kit>,
    layouts: Res<Assets<KitLayout>>,
    images: Res<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut portcullises: Query<(&mut Lifted, &Mesh3d)>,
    mut heard: Local<Option<u64>>,
    mut lifting: Local<bool>,
) {
    let now = great_doors::swung();
    if !*lifting && *heard == Some(now) {
        return;
    }
    let (Some(layout), Some(atlas)) = (layouts.get(&kit.layout), images.get(&kit.atlas)) else {
        return;
    };
    *heard = Some(now);
    *lifting = false;
    let sheet = atlas.size().as_vec2();
    let step = time.delta_secs() / LIFTS_FOR;
    for (mut lift, mesh) in &mut portcullises {
        let wanted = if great_doors::is_open(lift.door) {
            1.0
        } else {
            0.0
        };
        let lifted = match wanted > lift.lifted {
            true => (lift.lifted + step).min(wanted),
            false => (lift.lifted - step).max(wanted),
        };
        *lifting |= lifted != wanted;
        if lifted == lift.lifted {
            continue;
        }
        lift.lifted = lifted;
        let by = lift.hung.lifted_by(lifted);
        if lift.laid == Some(by) {
            continue;
        }
        lift.laid = Some(by);
        let laid = portcullis(layout, sheet, &lift.house, lift.hung, by, None);
        if let Some(mut made) = meshes.get_mut(&mesh.0) {
            *made = laid.mesh();
        }
    }
}

/// One chunk's cards, gathered into one mesh, each corner tagged with what
/// its piece is.
#[derive(Default)]
struct Quads {
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    kits: Vec<u32>,
    vines: Vec<[f32; 3]>,
    /// The arch each corner's piece is cut to, for a portcullis alone: see
    /// `kit_material::ATTRIBUTE_CLIP`. Empty for every other mesh.
    clips: Vec<[f32; 4]>,
    /// Each corner's cloth, up to the last that is one: see
    /// `kit_material::ATTRIBUTE_CLOTH`. Empty for a mesh with none.
    cloths: Vec<[f32; 4]>,
    beats: Vec<[f32; 4]>,
    indices: Vec<u32>,
    /// What the next pieces pushed are, packed: see `kit_material::pack`.
    kit: u32,
    /// The cloth the next cards pushed are.
    cloth: Option<Blown>,
    /// What grows up the next faced pieces pushed.
    vine: Vine,
}

/// A wall face's ground and eaves, as `kit_material::ATTRIBUTE_VINE` carries
/// them, and its seed: nought for a face nothing grows on, below nought for
/// an eave.
#[derive(Clone, Copy, Default)]
struct Vine {
    ground: f32,
    eave: f32,
    seed: f32,
}

impl Quads {
    /// A card for `piece` standing on `foot`, facing the camera as the cards
    /// stand a sprite.
    fn card(&mut self, foot: Vec3, piece: KitPiece, sheet: Vec2) {
        let piece = match self.cloth {
            Some(blown) => {
                let (rect, beat) = blown.of(piece);
                let first = self.positions.len();
                self.cloths.resize(first, [0.0; 4]);
                self.beats.resize(first, [0.0; 4]);
                self.cloths.extend([rect; 4]);
                self.beats.extend([beat; 4]);
                blown.room(piece)
            }
            None => piece,
        };
        let view = iso::view();
        let (right, up, back) = (view * Vec3::X, view * Vec3::Y, view * Vec3::Z);
        let middle = piece.middle() / K;
        let half = piece.size() / K / 2.0;
        let centre = foot + right * middle.x + up * middle.y + back * LIFTED;
        let rect = piece.rect();
        let (low, high) = (rect.min / sheet, rect.max / sheet);
        let first = self.positions.len() as u32;
        for (across, upward, u, v) in [
            (-1.0, -1.0, low.x, high.y),
            (1.0, -1.0, high.x, high.y),
            (1.0, 1.0, high.x, low.y),
            (-1.0, 1.0, low.x, low.y),
        ] {
            let corner = centre + right * half.x * across + up * half.y * upward;
            self.positions.push(corner.to_array());
            self.uvs.push([u, v]);
            self.kits.push(self.kit);
            self.vines.push([0.0; 3]);
        }
        self.indices
            .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }

    /// A card for `piece` with each corner slid along the view onto `face`,
    /// then sorted as the ground under that point of it is. Under an
    /// orthographic camera the slide moves nothing on the screen. `nearer`
    /// breaks a tie with what lies in the same face.
    fn faced(
        &mut self,
        foot: Vec3,
        piece: KitPiece,
        sheet: Vec2,
        face: (Vec3, f32),
        ground: f32,
        nearer: f32,
    ) {
        self.faced_up(foot, piece, sheet, face, ground, nearer, |_| 0.0);
    }

    /// [`Self::faced`] with each corner, once on its face, lifted by `up`
    /// of the tile under it and sorted as the ground lifted so: a side drawn
    /// up a slope with the deck it runs along.
    #[allow(clippy::too_many_arguments)]
    fn faced_up(
        &mut self,
        foot: Vec3,
        piece: KitPiece,
        sheet: Vec2,
        (normal, offset): (Vec3, f32),
        ground: f32,
        nearer: f32,
        up: impl Fn(Vec2) -> f32,
    ) {
        let first = self.positions.len();
        self.card(foot, piece, sheet);
        let back = iso::view() * Vec3::Z;
        let plane = normal.dot(foot) + offset;
        let vine = self.vine;
        for (corner, grown) in self.positions[first..]
            .iter_mut()
            .zip(&mut self.vines[first..])
        {
            let at = Vec3::from_array(*corner);
            let mut on = at + back * ((plane - normal.dot(at)) / normal.dot(back));
            if vine.seed != 0.0 {
                *grown = [on.y - vine.ground, vine.eave, vine.seed];
            }
            let lifted = up(Vec2::new(on.x, -on.z));
            on.y += lifted;
            let sorted = on - back * ((on.y - ground - lifted) * back.y) + back * (LIFTED + nearer);
            *corner = sorted.to_array();
        }
    }

    /// `piece` stood up above its ground origin and laid flat below it: stood
    /// up, that strip is cut off by the ground.
    fn grounded(&mut self, foot: Vec3, piece: KitPiece, sheet: Vec2, order: f32) {
        let [x, y, w, h] = piece.rect;
        let [fx, fy] = piece.foot;
        // Hung clear of the ground, a sign or a lamp off a wall: its origin
        // is below its art, and stood on the ground by its art's foot, a
        // board out of a wall over a door was drawn at the door's foot.
        if fy >= h {
            self.card(foot, piece, sheet);
            return;
        }
        if fy > 0 {
            let above = KitPiece {
                rect: [x, y, w, fy],
                foot: [fx, fy],
                flat: false,
                ..piece
            };
            self.card(foot, above, sheet);
        }
        if fy < h {
            let below = KitPiece {
                rect: [x, y + fy, w, h - fy],
                foot: [fx, 0],
                flat: true,
                ..piece
            };
            // Over whatever floor it stands on, not level with it: a hearth's
            // foot on a plank floor was the same plane at the same order as the
            // planks under it, and the two shimmered for every pixel they
            // shared.
            self.floor(foot, below, sheet, order + OVER_FLOOR);
        }
    }

    /// `piece` laid flat with its ground origin on `foot`, its art stretched
    /// back out by the view's squash. `order` is how near the camera the
    /// piece's tile is, in tiles: each is drawn a hair nearer by it, or
    /// pieces of one plane fight for the pixels they share.
    fn floor(&mut self, foot: Vec3, piece: KitPiece, sheet: Vec2, order: f32) {
        let across = iso::view() * Vec3::X;
        let away = -(iso::along_the_ground() * Vec3::Z);
        let back = iso::view() * Vec3::Z;
        let deep = K * iso::squash();
        let middle = piece.middle();
        let half = piece.size() / 2.0;
        let centre = foot
            + across * (middle.x / K)
            + away * (middle.y / deep)
            + Vec3::Y * 0.02
            + back * ((order + FLOOR_ORDERS) * FLOOR_ORDER);
        let rect = piece.rect();
        let (low, high) = (rect.min / sheet, rect.max / sheet);
        let first = self.positions.len() as u32;
        for (sideways, back, u, v) in [
            (-1.0, -1.0, low.x, high.y),
            (1.0, -1.0, high.x, high.y),
            (1.0, 1.0, high.x, low.y),
            (-1.0, 1.0, low.x, low.y),
        ] {
            let corner = centre + across * (half.x / K * sideways) + away * (half.y / deep * back);
            self.positions.push(corner.to_array());
            self.uvs.push([u, v]);
            self.kits.push(self.kit);
            self.vines.push([0.0; 3]);
        }
        self.indices
            .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }

    /// A card of each variant the kit's shader is compiled in, by the
    /// attributes its mesh carries: a plain one, a cloth and a portcullis.
    /// Seen nowhere near, a portcullis compiled on the frame it first came
    /// into sight, and held it 1.2 s.
    fn rehearsals() -> [Self; 3] {
        let card = || {
            let mut quads = Self::default();
            quads.positions.extend([[0.0; 3]; 4]);
            quads.uvs.extend([[0.0; 2]; 4]);
            quads.kits.extend([0; 4]);
            quads.vines.extend([[0.0; 3]; 4]);
            quads.indices.extend([0, 1, 2, 0, 2, 3]);
            quads
        };
        let mut cloth = card();
        cloth.cloths.extend([[0.0; 4]; 4]);
        cloth.beats.extend([[0.0; 4]; 4]);
        let mut clip = card();
        clip.clips.extend([[0.0; 4]; 4]);
        [card(), cloth, clip]
    }

    fn mesh(self) -> Mesh {
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_attribute(kit_material::ATTRIBUTE_KIT, self.kits)
        .with_inserted_attribute(kit_material::ATTRIBUTE_VINE, self.vines);
        let mesh = match self.clips.is_empty() {
            true => mesh,
            false => mesh.with_inserted_attribute(kit_material::ATTRIBUTE_CLIP, self.clips),
        };
        let corners = mesh.count_vertices();
        let (mut cloths, mut beats) = (self.cloths, self.beats);
        let mesh = match cloths.is_empty() {
            true => mesh,
            false => {
                cloths.resize(corners, [0.0; 4]);
                beats.resize(corners, [0.0; 4]);
                mesh.with_inserted_attribute(kit_material::ATTRIBUTE_CLOTH, cloths)
                    .with_inserted_attribute(kit_material::ATTRIBUTE_CLOTH_BEAT, beats)
            }
        };
        mesh.with_inserted_indices(Indices::U32(self.indices))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A portcullis is laid let down at nought and drawn up at one, eased
    /// in and out, in whole steps of the art's pixels and never back.
    #[test]
    fn a_portcullis_is_lifted_in_whole_steps_eased_in_and_out() {
        let hung = structures::houses()
            .find_map(|house| house.plan.portcullises().first().copied())
            .expect("a portcullis");
        assert_eq!(hung.lifted_by(0.0), 0.0);
        assert!((hung.lifted_by(1.0) - hung.drawn_up()).abs() <= structures::LIFT_STEP);
        let mut last = 0.0;
        for k in 0..=300 {
            let by = hung.lifted_by(k as f32 / 300.0);
            let steps = by / structures::LIFT_STEP;
            assert!(
                (steps - steps.round()).abs() < 1e-3,
                "{by} is between steps"
            );
            assert!(by >= last);
            last = by;
        }
        let early = hung.lifted_by(0.1) - hung.lifted_by(0.0);
        let middle = hung.lifted_by(0.55) - hung.lifted_by(0.45);
        assert!(early < middle, "not eased in");
    }

    /// Walking from one room into the next, the one left comes back as the
    /// one entered goes, and both are held while they do.
    #[test]
    fn a_room_left_comes_back_as_the_next_goes() {
        let (hall, parlour) = (
            (IVec2::new(0, 0), IVec2::new(4, 4)),
            (IVec2::new(4, 0), IVec2::new(8, 4)),
        );
        let mut rooms = Vec::new();
        let (_, amounts) = ease_rooms(&mut rooms, Some(hall), 1.0);
        assert_eq!(amounts.x, 1.0);
        let (held, amounts) = ease_rooms(&mut rooms, Some(parlour), 0.5);
        assert_eq!(held[0], Vec4::new(4.0, 0.0, 8.0, 4.0));
        assert_eq!((amounts.x, amounts.y), (0.5, 0.5));
        let (_, amounts) = ease_rooms(&mut rooms, Some(parlour), 0.5);
        assert_eq!((amounts.x, amounts.y), (1.0, 0.0));
        assert_eq!(rooms.len(), 1);
        let (_, amounts) = ease_rooms(&mut rooms, None, 1.0);
        assert_eq!(amounts.x, 0.0);
        assert!(rooms.is_empty());
    }

    /// A body on a tower's gangway is past the tower's core and behind it
    /// from the camera, but stands at its deck: the tower is under it, not in
    /// the way, and stepping between the deck and the gangway never fades it.
    #[test]
    fn a_body_on_top_of_a_tower_is_not_hidden_by_it() {
        let tower = Occluder {
            building: FIRST_TOWER,
            low: Vec2::ZERO,
            high: Vec2::splat(10.0),
            eaves: 0.0,
            ground: 0.0,
            top: structures::deck_height() + CREST,
            ring: false,
            radius: kit_material::SEE_THROUGH,
        };
        let behind = iso::scene(Vec2::new(5.0, 13.0), 0.0);
        assert!(!tower.bears(behind));
        let on_deck = iso::scene(Vec2::new(5.0, 13.0), structures::deck_height());
        assert!(tower.bears(on_deck));
    }

    /// A building takes what it hides a body by from its settlement's, as
    /// it is spawned and again once a swap has taken it off.
    #[test]
    fn a_building_takes_what_it_hides_by_from_its_settlement() {
        let mut app = App::new();
        app.add_systems(Startup, rareicon_world::settlement::spawn)
            .add_systems(Update, hide);
        app.update();
        let world = app.world_mut();
        let mut towns = world.query::<(Entity, &Buildings)>();
        let mut houses = world.query::<&Building>();
        let standing: Vec<(Entity, Vec<(Entity, u16)>)> = towns
            .iter(world)
            .map(|(town, buildings)| {
                let each = buildings
                    .iter()
                    .map(|building| (building, houses.get(world, building).unwrap().house))
                    .collect();
                (town, each)
            })
            .collect();
        assert!(!standing.is_empty());
        let hides_by = |house: u16| Occluder {
            building: u32::from(house),
            low: Vec2::ZERO,
            high: Vec2::ONE,
            eaves: 0.0,
            ground: 0.0,
            top: 1.0,
            ring: false,
            radius: 0.0,
        };
        for (town, buildings) in &standing {
            let hides = buildings
                .iter()
                .map(|(_, house)| (*house, hides_by(*house)))
                .collect();
            world.entity_mut(*town).insert(Hides(hides));
        }
        app.update();
        let world = app.world_mut();
        for (_, buildings) in &standing {
            for (building, house) in buildings {
                let occluder = world.get::<Occluder>(*building).expect("hides a body");
                assert_eq!(occluder.building, u32::from(*house));
            }
        }
        let (swapped, _) = standing[0].1[0];
        world.entity_mut(swapped).remove::<Occluder>();
        app.update();
        assert!(app.world().get::<Occluder>(swapped).is_some());
    }

    /// Every chunk a piece of what a swap touched can stand in is drawn
    /// again, a tile round it included.
    #[test]
    fn a_swap_draws_again_every_chunk_it_touched() {
        let (low, high) = (IVec2::new(-3, 14), IVec2::new(20, 40));
        let chunks: HashSet<ChunkCoord> = touched(low, high).collect();
        for x in low.x - 1..=high.x {
            for y in low.y - 1..=high.y {
                assert!(chunks.contains(&ChunkCoord::from_tile(IVec2::new(x, y))));
            }
        }
    }

    #[test]
    fn a_sprite_of_a_piece_stands_on_its_ground_origin() {
        let piece = KitPiece {
            rect: [0, 0, 32, 56],
            foot: [16, 48],
            flat: false,
            density: 1.0,
        };
        // The cards put a sprite's middle `-anchor * size` from its foot.
        let middle = -piece.anchor().0 * piece.size();
        assert_eq!(middle, Vec2::new(0.0, 20.0));
        assert_eq!(middle, piece.middle());
    }

    #[test]
    fn a_house_hides_who_stands_behind_it_and_not_before_it() {
        let house = Occluder {
            building: 0,
            low: Vec2::new(-0.5, -0.5),
            high: Vec2::new(6.5, 5.5),
            eaves: EAVES,
            ground: 0.0,
            top: 7.0,
            ring: false,
            radius: 0.0,
        };
        let feet = |x: f32, y: f32| iso::scene(Vec2::new(x, y), 0.0) + Vec3::Y * LOOKED_FOR[1];
        // Behind is north and west, away from the camera.
        assert!(house.hides(feet(1.0, 8.0)).is_some());
        assert!(house.hides(feet(-2.0, 3.0)).is_some());
        assert!(house.hides(feet(3.0, -3.0)).is_none());
        assert!(house.hides(feet(9.0, 3.0)).is_none());
        // Far enough behind, the line clears the roof.
        assert!(house.hides(feet(-30.0, 40.0)).is_none());
        assert!(house.holds(Vec2::new(3.0, 3.0)));
        assert!(!house.holds(Vec2::new(3.0, 5.7)));
    }

    #[test]
    fn a_kit_drawn_at_other_sizes_is_said_to_be() {
        let mut layout = KitLayout {
            pieces: HashMap::default(),
            storey: Some(rareicon_world::sizing::STOREY),
            sizing: SIZING
                .iter()
                .map(|(name, size)| (name.to_string(), *size))
                .collect(),
            density: 1.0,
        };
        assert!(misfits(&layout).is_empty());
        layout.storey = Some(2.0);
        layout.sizing.remove("DOOR_HIGH");
        assert_eq!(misfits(&layout), ["storey 2", "no DOOR_HIGH"]);
    }

    #[test]
    fn a_great_arch_is_sorted_storey_by_storey_up_its_whole_height() {
        let pier = KitPiece {
            rect: [47, 0, 46, 492],
            foot: [23, 481],
            flat: false,
            density: 2.0,
        };
        let bands = by_storey("garch15h4_14_x", pier);
        assert_eq!(bands.len(), 5);
        assert_eq!(bands.iter().map(|(band, _)| band.rect[3]).sum::<u32>(), 492);
        for (storey, (band, over)) in bands.iter().enumerate() {
            assert_eq!(*over, storey as f32 * structures::STOREY);
            assert_eq!(band.rect[1] + band.foot[1], 481);
        }
        let crown = KitPiece {
            rect: [300, 1488, 46, 36],
            ..pier
        };
        let bands = by_storey("garch15h4_7_x", crown);
        assert!(
            bands
                .iter()
                .all(|(_, over)| *over >= 3.0 * structures::STOREY)
        );
        assert_eq!(bands.iter().map(|(band, _)| band.rect[3]).sum::<u32>(), 36);
        assert_eq!(by_storey("gate_m_x", pier)[0].0.rect, pier.rect);
    }

    #[test]
    fn the_city_is_faced_on_the_side_the_camera_sees() {
        assert_eq!(face("cw_wall_x"), Some((Vec3::Z, CURTAIN)));
        assert_eq!(face("cw_slit_y"), Some((Vec3::X, CURTAIN)));
        assert_eq!(face("crenel_x"), Some((Vec3::Z, 0.18)));
        assert_eq!(face("gate_m_y"), Some((Vec3::X, ARCH)));
        assert_eq!(face("garch15h4_7_x"), Some((Vec3::Z, ARCH)));
        assert_eq!(face("garch15h2_0_y"), Some((Vec3::X, ARCH)));
        assert_eq!(face("bridge_arch_l_x"), Some((Vec3::Z, 0.2)));
        assert_eq!(face("party_y"), Some((Vec3::X, 0.2)));
        for point in [
            "crenel_corner",
            "bank_corner",
            "spire",
            "fountain",
            "street",
        ] {
            assert_eq!(face(point), None, "{point}");
        }
    }

    #[test]
    fn a_fire_against_a_wall_the_camera_sees_goes_with_it() {
        use structures::{Layer, Part, Placed};
        let at = |piece| Placed {
            piece,
            at: Vec2::ZERO,
            up: 0.0,
        };
        let body = Layer {
            storey: 1,
            part: Part::Body,
        };
        let parts = |piece| -> Vec<(&str, Part)> {
            with_its_wall(at(piece), body)
                .map(|(placed, layer)| (placed.piece, layer.part))
                .collect()
        };
        assert_eq!(
            parts("hearth_s"),
            [("hearth_s", Part::Front), (FIRE_STUB, Part::Stub)]
        );
        assert_eq!(parts("chimney_stack_e"), [("chimney_stack_e", Part::Front)]);
        assert_eq!(parts("hearth"), [("hearth", Part::Body)]);
        assert_eq!(parts("oven_w"), [("oven_w", Part::Body)]);
        assert_eq!(parts("bed_head_s"), [("bed_head_s", Part::Body)]);
    }

    #[test]
    fn a_great_arch_is_holed_round_a_body_behind_it_as_a_wall_is() {
        assert!(holed_round("garch15h2_7_x"));
        assert!(holed_round("garch15h4_0_y"));
        assert!(holed_round("st_wall_x"));
        assert!(!holed_round("floor_in"));
    }

    #[test]
    fn a_building_in_the_way_eases_to_its_cut_and_back() {
        let way = |building, storey, near| InTheWay {
            building,
            storey,
            radius: 0.0,
            near,
        };
        let mut fading = HashMap::default();
        let frame = 1.0 / 60.0 / FADE;
        // A frame in, the roof has only begun to go.
        let faded = ease(&mut fading, &[way(7, 0, 2.0)], frame);
        assert_eq!(faded[0].building, kit_material::packed(7));
        assert!((faded[0].fade - frame).abs() < 1e-6);
        // A quarter second in, it is cut.
        let mut faded = faded;
        for _ in 0..15 {
            faded = ease(&mut fading, &[way(7, 0, 2.0)], frame);
        }
        assert_eq!(faded[0].fade, 1.0);
        // Out of the way again, it comes back as gradually, and is let go.
        faded = ease(&mut fading, &[], frame);
        assert!(faded[0].fade < 1.0 && faded[0].fade > 0.9);
        for _ in 0..15 {
            faded = ease(&mut fading, &[], frame);
        }
        assert_eq!(faded[0], KitFade::default());
        assert!(fading.is_empty());
    }

    #[test]
    fn the_nearest_buildings_in_the_way_are_cut_and_at_the_lowest_storey() {
        let mut fading = HashMap::default();
        let ways: Vec<InTheWay> = (0..6)
            .map(|n| InTheWay {
                building: n,
                storey: 2,
                radius: 0.0,
                near: 10.0 - n as f32,
            })
            .chain([InTheWay {
                building: 5,
                storey: 1,
                radius: 0.0,
                near: 9.0,
            }])
            .collect();
        let faded = ease(&mut fading, &ways, 0.5);
        let held: Vec<u32> = faded.iter().map(|fade| fade.building).collect();
        let packed = |n| kit_material::packed(n);
        assert_eq!(held, [packed(5), packed(4), packed(3), packed(2)]);
        assert_eq!(faded[0].storey, 1);
    }

    /// Of two banks side by side in one plane, the nearer is drawn over the
    /// other's end wherever the two share a pixel, wherever the chunks cut.
    #[test]
    fn the_nearer_of_two_banks_covers_the_others_end() {
        let piece: KitPiece =
            serde_json::from_str(r#"{"rect": [0, 0, 24, 43], "foot": [12, 37], "flat": false}"#)
                .unwrap();
        let (right, upward, back) = (
            iso::view() * Vec3::X,
            iso::view() * Vec3::Y,
            iso::view() * Vec3::Z,
        );
        let middle = Vec2::new(40.0, 40.0);
        let depth_at = |quads: &Quads, x: f32, y: f32| {
            let p = |i: u32| {
                let v = Vec3::from_array(quads.positions[i as usize]);
                (Vec2::new(v.dot(right), v.dot(upward)), v.dot(back))
            };
            quads.indices.chunks(3).find_map(|tri| {
                let [(a, da), (b, db), (c, dc)] = [p(tri[0]), p(tri[1]), p(tri[2])];
                let area = (b - a).perp_dot(c - a);
                let u = (b - Vec2::new(x, y)).perp_dot(c - Vec2::new(x, y)) / area;
                let v = (c - Vec2::new(x, y)).perp_dot(a - Vec2::new(x, y)) / area;
                let w = 1.0 - u - v;
                (u >= 0.0 && v >= 0.0 && w >= 0.0).then_some(da * u + db * v + dc * w)
            })
        };
        // Nearer first: south along a line of `bank_y`, east along `bank_x`,
        // the second pair across a chunk's edge.
        for (nearer, farther, name) in [
            (Vec2::new(31.0, 20.5), Vec2::new(31.0, 21.5), "bank_y"),
            (Vec2::new(63.0, 31.5), Vec2::new(63.0, 32.5), "bank_y"),
            (Vec2::new(32.5, 31.0), Vec2::new(31.5, 31.0), "bank_x"),
        ] {
            let lay = |at: Vec2| {
                let mut quads = Quads::default();
                let foot = iso::on_the_grid(iso::scene(at, -1.5));
                lay_one(
                    &mut quads,
                    foot,
                    (name, piece),
                    Vec2::splat(64.0),
                    (0.0, faced_order(at, middle)),
                    0.0,
                    at,
                    None,
                );
                quads
            };
            let (near, far) = (lay(nearer), lay(farther));
            let shared = |quads: &Quads| {
                let v = Vec3::from_array(quads.positions[0]);
                Vec2::new(v.dot(right), v.dot(upward))
            };
            let (a, b) = (shared(&near), shared(&far));
            let pixel = (a + b) / 2.0 + Vec2::new(0.4, 0.6);
            let (Some(near), Some(far)) = (
                depth_at(&near, pixel.x, pixel.y),
                depth_at(&far, pixel.x, pixel.y),
            ) else {
                panic!("the two do not share {pixel}");
            };
            assert!(
                near > far + 1e-4,
                "{nearer} and {farther}: {near} against {far}"
            );
        }
    }

    #[test]
    fn a_faced_corner_keeps_its_place_on_the_screen() {
        let piece = KitPiece {
            rect: [0, 0, 32, 40],
            foot: [16, 34],
            flat: false,
            density: 1.0,
        };
        let foot = iso::scene(Vec2::new(3.0, -2.0), 0.0);
        let (mut card, mut faced) = (Quads::default(), Quads::default());
        card.card(foot, piece, Vec2::splat(64.0));
        faced.faced(foot, piece, Vec2::splat(64.0), (Vec3::Z, 0.125), 0.0, 0.0);
        let (right, upward, back) = (
            iso::view() * Vec3::X,
            iso::view() * Vec3::Y,
            iso::view() * Vec3::Z,
        );
        let depth = |p: &[f32; 3]| Vec3::from_array(*p).dot(back);
        for (a, b) in card.positions.iter().zip(&faced.positions) {
            let (a, b) = (Vec3::from_array(*a), Vec3::from_array(*b));
            assert!((a.dot(right) - b.dot(right)).abs() < 1e-4);
            assert!((a.dot(upward) - b.dot(upward)).abs() < 1e-4);
        }
        // A wall along a tile's south edge is nearer at its east end.
        let [low_left, low_right, ..] = &faced.positions[..] else {
            unreachable!()
        };
        assert!(depth(low_right) > depth(low_left));
    }

    #[test]
    fn banners_and_flags_are_blown_each_on_its_own_beat() {
        let at = |x: f32| Vec2::new(x, 3.0) * TILE_SIZE as f32;
        let (a, b) = (
            blown("banner_x", at(4.5), 3.0).expect("a banner is cloth"),
            blown("banner_x", at(20.5), 3.0).expect("a banner is cloth"),
        );
        assert!(!a.flies && a.swing > 0.0);
        assert_ne!(a.offset, b.offset, "a gate's two banners beat together");
        assert!(blown("banner_y", at(4.5), 3.0).is_some_and(|y| y.swing < 0.0));
        assert!(blown("banner_n", at(4.5), 3.0).is_some_and(|n| n.swing > 0.0));
        assert!(blown("banner_w", at(4.5), 3.0).is_some_and(|w| w.swing < 0.0));
        let low = blown("flag_pole", at(2.5), 0.0).expect("a flag is cloth");
        let high = blown("flag_pole", at(2.5), 18.0).expect("a flag is cloth");
        assert!(low.flies && high.swing > low.swing);
        assert!(blown("flag_staff", at(2.5), 0.0).is_none());
        assert!(blown("cw_wall_x", at(2.5), 0.0).is_none());
    }

    #[test]
    fn a_blown_card_draws_its_art_where_it_stood() {
        let piece = KitPiece {
            rect: [40, 40, 30, 90],
            foot: [22, 113],
            flat: false,
            density: 2.0,
        };
        let sheet = Vec2::splat(256.0);
        let foot = iso::scene(Vec2::new(3.0, -2.0), 0.0);
        let (mut still, mut blowing) = (Quads::default(), Quads::default());
        still.card(foot, piece, sheet);
        blowing.cloth = blown("banner_x", Vec2::ZERO, 0.0);
        blowing.card(foot, piece, sheet);
        let right = iso::view() * Vec3::X;
        let up = iso::view() * Vec3::Y;
        let on_screen = |quads: &Quads, texel: Vec2| {
            let [_, _, top_right, top_left] = &quads.positions[..] else {
                unreachable!()
            };
            let (left, top) = (Vec3::from_array(*top_left), Vec3::from_array(*top_right));
            let uv = Vec2::from_array(quads.uvs[3]) * sheet;
            let across =
                (top - left).dot(right) / (Vec2::from_array(quads.uvs[2]).x * sheet.x - uv.x);
            Vec2::new(
                left.dot(right) + (texel.x - uv.x) * across,
                left.dot(up) - (texel.y - uv.y) * across,
            )
        };
        let corner = Vec2::new(40.0, 40.0);
        assert!(on_screen(&still, corner).distance(on_screen(&blowing, corner)) < 1e-4);
        assert!(still.cloths.is_empty());
        assert_eq!(blowing.cloths, vec![[40.0, 40.0, 70.0, 130.0]; 4]);
        assert_eq!(blowing.beats[0][3], 40.0, "a banner is held at its rod");
        let mesh = blowing.mesh();
        assert!(mesh.attribute(kit_material::ATTRIBUTE_CLOTH).is_some());
        assert!(
            still
                .mesh()
                .attribute(kit_material::ATTRIBUTE_CLOTH)
                .is_none()
        );
    }
}
