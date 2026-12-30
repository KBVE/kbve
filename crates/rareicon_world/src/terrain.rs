//! Where the ground is bare, wet or under water, read at tile corners.
//!
//! The decisions only: whether a corner is water, dirt, damp or dry grass, and
//! which of the eight [`Footing`]s that adds up to. What colour the grass is
//! drawn in and which tile index carries it stay in the game crate, which is
//! the line `lib` draws between what decides and what draws.

use bevy_math::{IVec2, Vec2};

use crate::noise::{field, lerp, smoothstep, value_noise, warp};

/// Large, because at patch scale trails close into a net.
const PATH_SCALE: f32 = 64.0;

/// In tiles either side of the middle; [`path`] divides by the slope so the width holds where the
/// field flattens.
const PATH_HALF_WIDTH: f32 = 1.7;

/// Only this near the middle is the slope, four more samples, worth measuring.
const PATH_BAND: f32 = 0.16;

/// In dirt-field units. The floor sits just under [`DIRT_SPLIT`] so the verge stays grass; the
/// depth sits above it and below [`DAMP_SPLIT`] so a trail is bare but never damp.
const PATH_FLOOR: f32 = 0.655;
const PATH_DEPTH: f32 = 0.82;

/// Fades rather than switching at a mark, so a trail narrows out instead of ending in a stub.
const PATH_TRAFFIC_SCALE: f32 = 90.0;
const PATH_TRAFFIC_SPLIT: f32 = 0.42;
const PATH_TRAFFIC_FADE: f32 = 0.16;

const PATH_OFFSET: Vec2 = Vec2::new(-812.3, 455.9);
const PATH_TRAFFIC_OFFSET: Vec2 = Vec2::new(233.1, -677.5);

/// Read from the same field as the patch, so a hollow never straddles a patch edge.
const DAMP_SPLIT: f32 = 0.875;

/// Ponds get their own field, since the hollow field's upper tail is too thin to cut them from, and
/// raise the hollow field where they sit so the existing damp, crust and earth layers draw their
/// shore.
const POND_SCALE: f32 = 45.0;
/// Chosen so a large pond is in view from the spawn point at the origin.
const POND_OFFSET: Vec2 = Vec2::new(3042.5, -5141.7);

/// Measured: a median pond about sixteen tiles across, under two percent of the world.
const POND_SPLIT: f32 = 0.91;

/// Waterline wander at three scales. [`pond_shape`] is one smooth octave, so all of a pond's
/// irregularity comes from here, and every ring reads the same level so they stay nested. The total
/// stays under about a fifth of the smallest pond, or ponds tear into islands.
const POND_LOBE: f32 = 0.021;
const POND_LOBE_SCALE: f32 = 23.0;
const POND_LOBE_OFFSET: Vec2 = Vec2::new(512.6, -318.2);
const POND_KINK: f32 = 0.010;
const POND_KINK_SCALE: f32 = 10.0;
const POND_KINK_OFFSET: Vec2 = Vec2::new(-901.4, -142.8);
const POND_RAGGED: f32 = 0.004;
const POND_RAGGED_SCALE: f32 = 3.5;
const POND_RAGGED_OFFSET: Vec2 = Vec2::new(-244.1, 771.5);

/// Measured standard deviation of [`pond_shape`]; one octave, so not a full fbm's.
const POND_WANDER_SPREAD: f32 = 0.213;

/// How far apart, in tiles, the samples that measure the pond field's slope sit,
/// and the shallowest slope that measurement is allowed to report.
const POND_SLOPE_SPAN: f32 = 2.0;
const POND_SLOPE_FLOOR: f32 = 0.0025;

/// How far from the shore the water reads as fully deep, in tiles.
const POND_DEEP: f32 = 12.0;

/// The bank's width, measured out from the waterline in tiles: the pond
/// field's slope differs by an order of magnitude between a steep shore and a
/// flat one.
const POND_BANK_TILES: f32 = 3.6;

/// A cheap gate in field units, so the slope -- four more samples of the pond field -- is only
/// measured near water. Generous: it is a bound on the widest bank, not the bank.
const POND_BANK_GATE: f32 = 0.33;

/// Varies the bank's width on its own slow field; an even ring reads as a stroked outline. Lower
/// than it was in field units: the same share of a narrow bank is a thin spot rather than a bay,
/// and wet sand with no sand outside it is a hollow at the edge of its patch.
const POND_BANK_VARY: f32 = 0.20;
const POND_BANK_VARY_SCALE: f32 = 34.0;
const POND_BANK_VARY_OFFSET: Vec2 = Vec2::new(388.9, 1204.5);

/// Applied to the bank's crossing, not its output: on a wide bank an offset to the output barely
/// moves the edge. Scaled down when the bank went from a width in field units to one in tiles: the
/// same swing that ruffled a nine-tile beach eats a four-tile bank down to the water in places.
const POND_BANK_BAY: f32 = 0.42;
const POND_BANK_BAY_SCALE: f32 = 17.0;
const POND_BANK_BAY_OFFSET: Vec2 = Vec2::new(77.2, -463.1);
const POND_BANK_ROUGH: f32 = 0.62;
const POND_BANK_ROUGH_SCALE: f32 = 6.5;
const POND_BANK_ROUGH_OFFSET: Vec2 = Vec2::new(-655.3, 219.8);
const POND_BANK_BITE: f32 = 0.47;
const POND_BANK_BITE_SCALE: f32 = 3.0;
const POND_BANK_BITE_OFFSET: Vec2 = Vec2::new(931.4, 512.7);

/// In the bank's crossing. Must reach zero before the waterline, which only [`pond_level`] may
/// move; lets go late so the outer edge keeps its roughness.
const POND_BANK_HOLD: f32 = 0.15;
const POND_BANK_LET_GO: f32 = 0.60;

/// In bands. Without it the bank ends on a smooth contour of [`pond_level`] and reads as an outline
/// however rough its inside is.
const POND_BANK_OVER: f32 = 0.75;

/// The roughness has a long tail that could push a corner far from water past [`DAMP_SPLIT`],
/// leaving a dry pond bed in the grass.
const POND_BANK_CAP: f32 = 0.62;
const _: () =
    assert!(POND_BANK_EDGE + (POND_BANK_SHORE - POND_BANK_EDGE) * POND_BANK_CAP < DAMP_SPLIT);

/// The edge must stay under [`DIRT_SPLIT`] by more than half of [`DIRT_GRAIN`], or bare earth
/// flecks break out across the world.
const POND_BANK_EDGE: f32 = 0.627;
const POND_BANK_SHORE: f32 = 0.980;

/// Where in the crossing the bank stops trusting the tile estimate and looks at its neighbours; see
/// [`against_water`]. Inner ring only: further out an error of a tile is a ruffle, not a dry rim.
const POND_BANK_ASKS_AGAIN: f32 = 0.20;

/// Where in the crossing wet sand starts, and the crossing that is still bare earth with the grain
/// working against it.
const POND_BANK_IS_DAMP: f32 = (DAMP_SPLIT - POND_BANK_EDGE) / (POND_BANK_SHORE - POND_BANK_EDGE);
const POND_BANK_IS_DIRT: f32 =
    (DIRT_SPLIT + DIRT_GRAIN / 2.0 - POND_BANK_EDGE) / (POND_BANK_SHORE - POND_BANK_EDGE);

/// Above this in the crossing the ruffle may not take the sand away. Wet sand with grass against it
/// is a hollow at the edge of its patch and there is no tile drawn for it, so every corner of a
/// tile holding wet sand has to be earth -- and a tile's corners are a diagonal step apart.
const POND_BANK_KEEPS: f32 = 0.40;

/// Wet sand starts well inside where the ruffle is allowed to reach, so the sand under it is mostly
/// kept by this rather than by [`is_damp`] having to withhold the wet sand for want of it.
const _: () = assert!(POND_BANK_IS_DAMP > POND_BANK_KEEPS && POND_BANK_KEEPS > POND_BANK_IS_DIRT);

const _: () = assert!(POND_BANK_EDGE + DIRT_GRAIN / 2.0 < DIRT_SPLIT);

/// Larger than a shade region, so dry grass is a place rather than a fleck.
const DRY_SCALE: f32 = 26.0;
const DRY_SPLIT: f32 = 0.63;
const DRY_OFFSET: Vec2 = Vec2::new(-533.7, 271.4);

const DIRT_SCALE: f32 = 40.0;

const DIRT_SPLIT: f32 = 0.70;

const DIRT_GRAIN_SCALE: f32 = 3.5;
const DIRT_GRAIN: f32 = 0.09;

/// Added to the patch's own field before the marks are read, so the patch and its rings move
/// together; the grain in [`dirt_field`] is added after and only roughens the rim.
const DIRT_BITE_SCALE: f32 = 9.0;
const DIRT_BITE: f32 = 0.24;
const DIRT_NIP_SCALE: f32 = 4.5;
const DIRT_NIP: f32 = 0.15;
const DIRT_NIP_OFFSET: Vec2 = Vec2::new(129.5, -671.3);
const DIRT_BITE_OFFSET: Vec2 = Vec2::new(-208.7, 764.1);

/// Own offsets, or every dirt patch would sit in a matching notch of dry grass.
const DRY_BITE: f32 = 0.34;
const DRY_BITE_OFFSET: Vec2 = Vec2::new(452.3, -119.6);
const DRY_NIP: f32 = 0.22;
const DRY_NIP_OFFSET: Vec2 = Vec2::new(-15.8, 908.4);
const DRY_GRAIN: f32 = 0.10;
const DRY_GRAIN_OFFSET: Vec2 = Vec2::new(-833.1, -47.2);

const DIRT_OFFSET: Vec2 = Vec2::new(617.2, -404.8);
const DIRT_GRAIN_OFFSET: Vec2 = Vec2::new(-71.4, 133.9);

/// Sized so a screen, about 26 tiles across at 3x zoom, usually shows both shade and sun.
const REGION_SCALE: f32 = 18.0;

const REGION_SPLIT: f32 = 0.52;

/// Offsets keeping the two fields off each other's lattice. Sharing corners
/// puts visible grid structure into the sum.
const REGION_OFFSET: Vec2 = Vec2::new(103.5, -61.9);

/// Its mark is above [`DIRT_SPLIT`] on the same field, so damp implies bare earth.
pub fn is_damp(corner: IVec2) -> bool {
    #[cfg(test)]
    tests::asked(corner);
    if dirt_shape(corner) <= DAMP_SPLIT {
        return false;
    }
    // A hollow at the edge of its patch has no tile drawn for it, and a corner is shared by four
    // tiles, so wet sand only where the earth holds on every side of it. Cheap in the aggregate:
    // this is only ever asked of the fraction of the world that is already damp.
    [
        IVec2::X,
        IVec2::NEG_X,
        IVec2::Y,
        IVec2::NEG_Y,
        IVec2::ONE,
        IVec2::NEG_ONE,
        IVec2::new(1, -1),
        IVec2::new(-1, 1),
    ]
    .into_iter()
    .all(|step| is_dirt(corner + step))
}

/// Whether the grass here has gone out of season.
pub fn is_dry(corner: IVec2) -> bool {
    let p = corner.as_vec2();
    let bite = field(p / DIRT_BITE_SCALE + DRY_BITE_OFFSET) - 0.5;
    let nip = field(p / DIRT_NIP_SCALE + DRY_NIP_OFFSET) - 0.5;
    let grain = field(p / DIRT_GRAIN_SCALE + DRY_GRAIN_OFFSET) - 0.5;
    field(p / DRY_SCALE + DRY_OFFSET) + bite * DRY_BITE + nip * DRY_NIP + grain * DRY_GRAIN
        > DRY_SPLIT
}

/// Which of the two shade regions a corner falls in.
pub fn is_sunlit(corner: IVec2) -> bool {
    field(corner.as_vec2() / REGION_SCALE + REGION_OFFSET) > REGION_SPLIT
}

/// Named as a player would see it: shore and hollow, and sand, trail and earth, split one field by
/// what raised it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bevy", derive(bevy_reflect::Reflect))]
pub enum Footing {
    /// Open water.
    Water,
    /// The wet edge of it.
    Shore,
    /// A dip the water has left.
    Hollow,
    /// Dry sand.
    Sand,
    /// Ground walked bare.
    Trail,
    /// Bare earth.
    Earth,
    /// Grass the season has gone out of.
    DryGrass,
    /// Grass.
    Grass,
}

impl Footing {
    /// The row name in `docs/tiledb`. Not derived from [`Footing::name`], which is display prose.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Water => "water",
            Self::Shore => "wet-sand",
            Self::Hollow => "hollow",
            Self::Sand => "sand",
            Self::Trail => "trail",
            Self::Earth => "bare-earth",
            Self::DryGrass => "dry-grass",
            Self::Grass => "grass",
        }
    }

    /// Every footing, in draw order.
    pub const ALL: [Footing; 8] = [
        Self::Water,
        Self::Shore,
        Self::Hollow,
        Self::Sand,
        Self::Trail,
        Self::Earth,
        Self::DryGrass,
        Self::Grass,
    ];

    /// How a player is told what they are standing on.
    pub fn name(self) -> &'static str {
        match self {
            Self::Water => "water",
            Self::Shore => "wet sand",
            Self::Hollow => "hollow",
            Self::Sand => "sand",
            Self::Trail => "trail",
            Self::Earth => "bare earth",
            Self::DryGrass => "dry grass",
            Self::Grass => "grass",
        }
    }
}

/// Checked in draw order, so the answer is the topmost visible layer.
pub fn footing_at(corner: IVec2) -> Footing {
    if is_water(corner) {
        return Footing::Water;
    }
    if is_damp(corner) {
        return if from_bank(corner) {
            Footing::Shore
        } else {
            Footing::Hollow
        };
    }
    if is_dirt(corner) {
        if from_bank(corner) {
            return Footing::Sand;
        }
        return if path(corner) > dirt_blob(corner) {
            Footing::Trail
        } else {
            Footing::Earth
        };
    }
    if is_dry(corner) {
        Footing::DryGrass
    } else {
        Footing::Grass
    }
}

/// [`dirt_shape`] takes the `max`, so the highest contributor is what raised it.
fn from_bank(corner: IVec2) -> bool {
    let bank = pond_bank(corner);
    bank > dirt_blob(corner) && bank > path(corner)
}

/// Whether the grass here is worn through to earth.
pub fn is_dirt(corner: IVec2) -> bool {
    dirt_field(corner) > DIRT_SPLIT
}

/// Worn to earth by the ground alone, without the trails and pond banks [`is_dirt`] adds: what a
/// map shows from far enough away that a trail is a line, and asking for one would lay its roads.
pub fn is_bare(corner: IVec2) -> bool {
    dirt_blob(corner) > DIRT_SPLIT
}

fn dirt_field(corner: IVec2) -> f32 {
    let p = corner.as_vec2();
    let grain = field(p / DIRT_GRAIN_SCALE + DIRT_GRAIN_OFFSET) - 0.5;
    dirt_shape(corner) + grain * DIRT_GRAIN
}

/// Without trails or pond banks.
fn dirt_blob(corner: IVec2) -> f32 {
    let p = corner.as_vec2();
    let bite = field(p / DIRT_BITE_SCALE + DIRT_BITE_OFFSET) - 0.5;
    let nip = field(p / DIRT_NIP_SCALE + DIRT_NIP_OFFSET) - 0.5;
    let scree = smoothstep(SCREE_FROM, 1.0, crate::height::massif(p)) * SCREE;
    let held = crate::drainage::held(p) * DIRT_HELD;
    field(p / DIRT_SCALE + DIRT_OFFSET) + bite * DIRT_BITE + nip * DIRT_NIP + scree - held
}

/// How far a hand-placed settlement presses the country's earth down, so its
/// lots never stand in wet sand the row was not laid out round.
const DIRT_HELD: f32 = 0.08;

/// How far into a range its turf starts wearing through to scree, and how far
/// that raises the earth's field at a range's heart.
const SCREE_FROM: f32 = 0.45;
const SCREE: f32 = 0.07;

/// Without the grain: a band drawn around the grainy field grows a ring around every pinhole.
fn dirt_shape(corner: IVec2) -> f32 {
    let blob = dirt_blob(corner);
    // Max rather than sum, so a trail crossing a patch does not deepen it into water.
    blob.max(path(corner))
        .max(pond_bank(corner))
        .max(worn(corner))
        .max(crate::field::bank(corner))
}

/// Ground trodden bare around what is built, as deep as a trail's middle at
/// its walls and fading to the trail's verge: a tower stands in earth it has
/// worn, rather than on lawn that runs up to its stone in a straight line.
fn worn(corner: IVec2) -> f32 {
    let trodden = crate::structures::worn(corner);
    match trodden > 0.0 {
        true => PATH_FLOOR + (PATH_DEPTH - PATH_FLOOR) * trodden,
        false => 0.0,
    }
}

/// One smooth warped octave rather than [`field`]: [`pond_distance`] differentiates it, and extra
/// octaves add as much slope as the base while barely changing the value.
fn pond_shape(p: Vec2) -> f32 {
    value_noise(p + warp(p)).clamp(0.0, 1.0)
}

/// Everything around a pond is a mark on this one value, so the rings nest. Not tiles from the
/// shore: that estimate jumps several tiles where the slope is shallow and breaks the rings apart.
fn pond_level(corner: IVec2) -> f32 {
    pond_level_at(corner.as_vec2())
}

static POND_LEVELS: crate::memo::Points = crate::memo::Points::new();

thread_local! {
    static POND_LEVELS_LAST: std::cell::RefCell<crate::memo::LastBlock> = crate::memo::LastBlock::new();
}

fn pond_level_at(p: Vec2) -> f32 {
    match crate::memo::whole(p) {
        Some(point) => crate::memo::at_point_if(
            &POND_LEVELS,
            &POND_LEVELS_LAST,
            point,
            |known| !known.is_nan() && known != DRY,
            || pond_level_worked(p),
        ),
        None => pond_level_worked(p),
    }
}

/// Kept in [`POND_LEVELS`] for a point known to be dry whose level nobody has asked yet.
const DRY: f32 = f32::NEG_INFINITY;

/// [`pond_level_worked`], or [`DRY`] where the pond's own shape and the river's edge already say
/// there is no water: every wander that raises a pond is held within [`WANDER_LIMIT`], and the
/// rest of the level only lowers it.
fn pond_level_if_wet(p: Vec2) -> f32 {
    const RAISED: f32 = WANDER_LIMIT * (POND_LOBE + POND_KINK + POND_RAGGED) + 1e-3;
    if pond_shape(p / POND_SCALE + POND_OFFSET) + RAISED > POND_SPLIT {
        return pond_level_worked(p);
    }
    let river = crate::river::edge(p);
    match joined(river, lake_edge(p)) > 0.0 {
        true => pond_level_with(p, river),
        false => DRY,
    }
}

fn pond_level_worked(p: Vec2) -> f32 {
    pond_level_with(p, crate::river::edge(p))
}

/// [`is_water`] as the levels were laid out by: see [`crate::river::edge_as_laid`]. The same but
/// beside a hand-placed settlement.
pub(crate) fn is_water_as_laid(corner: IVec2) -> bool {
    let p = corner.as_vec2();
    if !crate::drainage::beside_a_row(p) {
        return is_water(corner);
    }
    let laid = crate::river::edge_as_laid(p);
    match laid == crate::river::edge(p) {
        true => is_water(corner),
        false => pond_level_with(p, laid) > POND_SPLIT,
    }
}

fn pond_level_with(p: Vec2, river: f32) -> f32 {
    // Water gathers in the low ground. A pond cut by this field alone sat on a plateau as readily as
    // in a valley, and ground held down to meet it stood two and three levels under the land beside
    // it: a basin at the foot of a wall with a terrace next to it, which the view from above cannot
    // draw. Pressed down on high ground, a pond shrinks away from a rise before it reaches it.
    let highland = (crate::height::raised(p) - POND_LOWLAND).max(0.0) * POND_HIGHLAND;
    let wander = |scale: f32, offset: Vec2, amount: f32| {
        let reading = (pond_shape(p / scale + offset) - 0.5) / POND_WANDER_SPREAD;
        reading.clamp(-WANDER_LIMIT, WANDER_LIMIT) * amount
    };
    // Held off a river's banks too: a pond a few tiles from one left a neck of ground between
    // the two that a way squeezed through and grazed the water.
    // Joined smoothly where a river runs into a lake, or a sliver of ground a tile wide was left
    // between the two with no room for a bank.
    let river = joined(river, lake_edge(p));
    let riverside = smoothstep(POND_NEAR_RIVER, POND_OFF_RIVER, river) * POND_RIVERSIDE;
    // Nor in a hand-placed settlement, whose lots were set out on dry ground.
    let held = crate::drainage::held(p) * POND_HELD;
    let pond = pond_shape(p / POND_SCALE + POND_OFFSET)
        - wander(POND_LOBE_SCALE, POND_LOBE_OFFSET, POND_LOBE)
        - wander(POND_KINK_SCALE, POND_KINK_OFFSET, POND_KINK)
        - wander(POND_RAGGED_SCALE, POND_RAGGED_OFFSET, POND_RAGGED)
        - highland
        - riverside
        - held;
    // A river or a lake is read onto the same value, so its bank, its shallows and its sand are a
    // pond's. Not pressed down by high ground: a river opens its own valley through it.
    pond.max(POND_SPLIT + river * RIVER_SLOPE)
}

/// The greater of two signed distances, rounded off where they come within [`JOIN`] tiles of each
/// other.
fn joined(a: f32, b: f32) -> f32 {
    let h = (JOIN - (a - b).abs()).max(0.0) / JOIN;
    a.max(b) + h * h * JOIN * 0.25
}

/// Tiles over which a river and a lake run into each other.
const JOIN: f32 = 6.0;

/// Signed tiles from the shore of the realm's lakes and its sea, as [`crate::river::edge`] measures
/// a river's, faded out at the realm's edge as its rivers are; past it, the sea's alone.
fn lake_edge(p: Vec2) -> f32 {
    let reach = crate::river::REACH;
    crate::coast::at_a_port(p, lakes_and_sea(p)).clamp(-reach, reach + crate::drainage::CELL as f32)
}

fn lakes_and_sea(p: Vec2) -> f32 {
    let reach = crate::river::REACH;
    let inside = crate::drainage::inside(p);
    let lakes = match inside > 0.0 {
        true => {
            let shore = crate::drainage::realm().shore_at(p);
            (shore - (1.0 - inside) * 2.0 * reach).max(-reach)
        }
        false => -reach,
    };
    if inside >= 1.0 || crate::coast::surely_under(p, -reach) {
        return lakes;
    }
    let sea = crate::coast::reach(p).min(reach + crate::drainage::CELL as f32);
    lakes.max(sea - inside * 2.0 * reach).max(-reach)
}

/// Pond-field units a hand-placed settlement presses a pond down by: past any pond's middle.
const POND_HELD: f32 = 0.5;

/// Tiles from a river's edge, negative, where a pond has been held all the way back, and how far
/// back that is in pond-field units: past the deepest pond's middle.
const POND_NEAR_RIVER: f32 = -12.0;
const POND_OFF_RIVER: f32 = -6.0;
const POND_RIVERSIDE: f32 = 0.2;

/// Pond-field units a tile across a river is worth: about a pond shore's own slope, so a bank
/// measured off either is the same width.
const RIVER_SLOPE: f32 = 0.03;

/// Level, in the height field's own units, above which ground starts to hold water back, and how
/// much of the pond field each level above that costs.
const POND_LOWLAND: f32 = 1.5;
const POND_HIGHLAND: f32 = 0.2;

/// Signed tiles from the waterline: positive in the water, negative out on the bank. The field is
/// flat-topped, so height over slope is what gives a gradient; accurate to about 0.7 tile within 8
/// tiles of the shore.
fn pond_distance(corner: IVec2) -> f32 {
    let p = corner.as_vec2();
    // The level, not the shape it starts from: the waterline is cut from the level, and the three
    // wanders carry as much slope as the base does, so a gradient off the shape alone reported the
    // bank half as wide as it is in places and twice as wide in others.
    let at = pond_level_at;

    // A wide span keeps the fine wobble out of a number that is divided by.
    let reach = POND_SLOPE_SPAN;
    let gradient = Vec2::new(
        at(p + Vec2::X * reach) - at(p - Vec2::X * reach),
        at(p + Vec2::Y * reach) - at(p - Vec2::Y * reach),
    ) / (2.0 * reach);

    let slope = gradient.length().max(POND_SLOPE_FLOOR);
    (pond_level_at(p) - POND_SPLIT) / slope
}

/// Zero below the band rather than the clamped floor: it is `max`ed into the hollow field, so any
/// floor lies under the whole world and the grain flecks it into bare earth.
fn pond_bank(corner: IVec2) -> f32 {
    crate::memo::at_point(&POND_BANKS, &POND_BANKS_LAST, corner, || {
        pond_bank_worked(corner)
    })
}

static POND_BANKS: crate::memo::Points = crate::memo::Points::new();

thread_local! {
    static POND_BANKS_LAST: std::cell::RefCell<crate::memo::LastBlock> = crate::memo::LastBlock::new();
}

fn pond_bank_worked(corner: IVec2) -> f32 {
    if pond_level(corner) < POND_SPLIT - POND_BANK_GATE {
        return 0.0;
    }

    // Slow enough that a tile's corners agree, which keeps the rings nested.
    let spread = field(corner.as_vec2() / POND_BANK_VARY_SCALE + POND_BANK_VARY_OFFSET);
    // The sea washes up a beach rather than a pond's bank.
    let sea = crate::coast::sea_edge(corner.as_vec2());
    let beach = 1.0 + (BEACH - 1.0) * smoothstep(-BEACH_FROM, -BEACH_FROM / 2.0, sea);
    let tiles = POND_BANK_TILES * beach * (1.0 + (spread - 0.5) * 2.0 * POND_BANK_VARY);

    // One at the waterline, zero at the outer edge, and allowed below zero out to the toe, where it
    // is far enough under DIRT_SPLIT that the cutoff is invisible.
    let measured = 1.0 + pond_distance(corner) / tiles;
    if measured < -POND_BANK_OVER {
        return 0.0;
    }
    // The estimate can put a corner two tiles out although it sits against the water, where the
    // level's own wobble outruns the slope the estimate divides by. A corner with water next to it
    // is at the waterline whatever the estimate makes of it, or the pond wears a dry rim.
    let plain = if measured > POND_BANK_ASKS_AGAIN && measured < 1.0 && against_water(corner) {
        1.0
    } else {
        measured
    };
    let p = corner.as_vec2();
    let bite =
        |scale: f32, offset: Vec2, amount: f32| (field(p / scale + offset) - 0.5) * 2.0 * amount;
    let ruffle = bite(POND_BANK_BAY_SCALE, POND_BANK_BAY_OFFSET, POND_BANK_BAY)
        + bite(
            POND_BANK_ROUGH_SCALE,
            POND_BANK_ROUGH_OFFSET,
            POND_BANK_ROUGH,
        )
        + bite(POND_BANK_BITE_SCALE, POND_BANK_BITE_OFFSET, POND_BANK_BITE);
    let hold = 1.0 - smoothstep(POND_BANK_HOLD, POND_BANK_LET_GO, plain);
    let bitten = (plain + ruffle * hold)
        .min(plain.max(POND_BANK_CAP))
        .clamp(-POND_BANK_OVER, 1.0);
    // The ruffle takes the sand's outer edge but is not allowed to reach in under the wet sand.
    let across = if plain > POND_BANK_KEEPS {
        bitten.max(POND_BANK_IS_DIRT)
    } else {
        bitten
    };

    lerp(POND_BANK_EDGE, POND_BANK_SHORE, across)
}

/// How many times a pond's bank the sea's beach is, and tiles from the sea's shore it reaches.
const BEACH: f32 = 2.0;
const BEACH_FROM: f32 = 20.0;

/// Whether the pond reaches the next corner over, in any of the four directions.
fn against_water(corner: IVec2) -> bool {
    [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y]
        .into_iter()
        .any(|step| is_water(corner + step))
}

/// Zero at the shore to one in the middle; zero on dry land.
pub fn water_depth(corner: IVec2) -> f32 {
    if !is_water(corner) {
        return 0.0;
    }
    (pond_distance(corner) / POND_DEEP).clamp(0.0, 1.0)
}

/// One at the waterline, falling to zero inward; zero on dry land. Its own reach, so foam width is
/// not tied to pond depth.
pub fn water_shore(corner: IVec2) -> f32 {
    if !is_water(corner) {
        return 0.0;
    }
    1.0 - (pond_distance(corner) / WATER_SHORE_REACH).clamp(0.0, 1.0)
}

/// How far in from the waterline the shore band reaches, in tiles.
const WATER_SHORE_REACH: f32 = 3.5;

/// Whether a corner is under a pond. Not a battle field's ford, which is
/// waded on the ground's own level: water is below every level, so a ford
/// counted here would pull the ground round it down to the water.
pub fn is_water(corner: IVec2) -> bool {
    let known = crate::memo::at_point(&POND_LEVELS, &POND_LEVELS_LAST, corner, || {
        pond_level_if_wet(corner.as_vec2())
    });
    known > POND_SPLIT
}

/// Tiles from `tile` to the nearest one out of the water, looking no further
/// than `look` either way: how far out into a pond it lies, and nought on dry
/// ground. Nothing where the bank is further off than that.
///
/// Measured against the bank rather than read off the pond's level, which
/// flattens out a few tiles in and put a wader chest deep and back in a step.
pub fn from_the_bank(tile: IVec2, look: i32) -> Option<f32> {
    from_the_bank_by(tile, look, is_water)
}

/// [`from_the_bank`] with the water as `wet` says, for a caller that has
/// already asked [`is_water`] of a whole stretch.
pub fn from_the_bank_by(tile: IVec2, look: i32, wet: impl Fn(IVec2) -> bool) -> Option<f32> {
    if !wet(tile) {
        return Some(0.0);
    }
    // Out on the sea the bank is further off than any look, and the look is
    // the whole square.
    if crate::coast::sea_edge(tile.as_vec2()) > look as f32 * std::f32::consts::SQRT_2 + 4.0 {
        return None;
    }
    let mut nearest = i32::MAX;
    for dy in -look..=look {
        for dx in -look..=look {
            let apart = dx * dx + dy * dy;
            if apart < nearest && !wet(tile + IVec2::new(dx, dy)) {
                nearest = apart;
            }
        }
    }
    (nearest != i32::MAX).then(|| (nearest as f32).sqrt())
}

/// In dirt-field units. A trail is more worn ground, so it inherits every earth layer.
fn path(corner: IVec2) -> f32 {
    let p = corner.as_vec2();

    let traffic = field(p / PATH_TRAFFIC_SCALE + PATH_TRAFFIC_OFFSET);
    let walked = ((traffic - PATH_TRAFFIC_SPLIT) / PATH_TRAFFIC_FADE).clamp(0.0, 1.0);
    if walked <= 0.0 {
        return 0.0;
    }

    let at = |q: Vec2| field(q / PATH_SCALE + PATH_OFFSET);
    let here = at(p) - 0.5;
    if here.abs() > PATH_BAND {
        return 0.0;
    }

    // Only this near the middle, since it costs four more samples.
    let slope = Vec2::new(
        at(p + Vec2::X) - at(p - Vec2::X),
        at(p + Vec2::Y) - at(p - Vec2::Y),
    ) / 2.0;
    let slope = slope.length();
    if slope <= f32::EPSILON {
        return 0.0;
    }

    // Distance from the middle in tiles: value offset over slope.
    let tiles = here.abs() / slope;
    if tiles > PATH_HALF_WIDTH {
        return 0.0;
    }

    let across = 1.0 - tiles / PATH_HALF_WIDTH;
    (PATH_FLOOR + (PATH_DEPTH - PATH_FLOOR) * across) * walked
}

/// In standard deviations; a larger displacement tears the shape apart.
const WANDER_LIMIT: f32 = 2.2;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    thread_local! {
        static ASKED: std::cell::RefCell<Option<std::collections::HashSet<IVec2>>> =
            const { std::cell::RefCell::new(None) };
    }

    pub(super) fn asked(corner: IVec2) {
        ASKED.with_borrow_mut(|asked| {
            if let Some(asked) = asked {
                asked.insert(corner);
            }
        });
    }

    /// Every corner this thread asks [`is_damp`] of while `work` runs.
    pub(crate) fn damp_asked(work: impl FnOnce()) -> std::collections::HashSet<IVec2> {
        ASKED.set(Some(Default::default()));
        work();
        ASKED.take().unwrap_or_default()
    }

    /// Water told by the short way is the water the whole level gives, on dry ground, ponds, rivers
    /// and the sea; and a level asked after it is the whole level.
    #[test]
    fn water_told_short_is_the_water_there() {
        for middle in [
            IVec2::ZERO,
            IVec2::new(600, 700),
            IVec2::new(1450, -1450),
            IVec2::new(-7680, 5120),
        ] {
            let mut wet = 0;
            for y in (-150..150).step_by(2) {
                for x in (-150..150).step_by(2) {
                    let tile = middle + IVec2::new(x, y);
                    let level = pond_level_worked(tile.as_vec2());
                    let short = pond_level_if_wet(tile.as_vec2());
                    assert!(
                        short == level || short == DRY,
                        "{tile}: {short} for {level}"
                    );
                    assert_eq!(short > POND_SPLIT, level > POND_SPLIT, "{tile}");
                    assert_eq!(is_water(tile), level > POND_SPLIT, "{tile}");
                    assert_eq!(pond_level(tile), level, "{tile}");
                    wet += usize::from(level > POND_SPLIT);
                }
            }
            assert!(wet > 0, "no water round {middle}");
        }
    }

    #[test]
    fn ponds_are_pond_sized_and_not_everywhere() {
        let mut runs = Vec::new();
        let mut wet = 0usize;
        let mut total = 0usize;
        for y in (-900..900).step_by(7) {
            let mut run = 0usize;
            for x in -900..900 {
                total += 1;
                // A pond, not a river or one of the realm's lakes.
                let at = Vec2::new(x as f32, y as f32);
                if is_water(IVec2::new(x, y)) && !crate::river::is_river(at) && lake_edge(at) <= 0.0
                {
                    wet += 1;
                    run += 1;
                } else {
                    if run > 0 {
                        runs.push(run);
                    }
                    run = 0;
                }
            }
        }

        let share = wet as f32 / total as f32;
        // Lower than it was before the mountains, whose high ground holds ponds back, and lower
        // again under the drainage's rivers, whose banks do.
        assert!(
            (0.002..0.05).contains(&share),
            "ponds cover {share:.4} of the world"
        );

        runs.sort_unstable();
        let median = runs[runs.len() / 2];
        // A little smaller than before the drainage, whose rivers' banks clip the ponds near them.
        assert!(
            (6..40).contains(&median),
            "the median pond is {median} tiles across"
        );
    }

    #[test]
    fn a_pond_deepens_away_from_its_shore() {
        let mut shallow = 0usize;
        let mut deep = 0usize;
        for y in (-900..900).step_by(3) {
            for x in -900..900 {
                let corner = IVec2::new(x, y);
                if !is_water(corner) {
                    continue;
                }
                match water_depth(corner) {
                    d if d < 0.2 => shallow += 1,
                    d if d > 0.8 => deep += 1,
                    _ => {}
                }
            }
        }
        assert!(
            shallow > 0 && deep > 0,
            "no gradient: {shallow} shallow, {deep} deep"
        );
        let ratio = deep as f32 / shallow as f32;
        assert!(
            (0.1..10.0).contains(&ratio),
            "{deep} deep to {shallow} shallow"
        );
    }

    #[test]
    fn the_distance_to_shore_is_a_real_distance() {
        let mut checked = 0usize;
        let mut error = 0.0f32;
        for y in (-400..400).step_by(7) {
            for x in (-400..400).step_by(7) {
                let corner = IVec2::new(x, y);
                let estimate = pond_distance(corner);
                if !(0.0..8.0).contains(&estimate) {
                    continue;
                }

                let mut nearest = None;
                for radius in 1..24 {
                    let found = (-radius..=radius).any(|dx| {
                        [-radius, radius].iter().any(|dy| {
                            !is_water(corner + IVec2::new(dx, *dy))
                                || !is_water(corner + IVec2::new(*dy, dx))
                        })
                    });
                    if found {
                        nearest = Some(radius as f32);
                        break;
                    }
                }
                let Some(nearest) = nearest else { continue };
                error += (estimate - nearest).abs();
                checked += 1;
            }
        }

        assert!(checked > 100, "only {checked} shore samples");
        let mean = error / checked as f32;
        assert!(mean < 2.0, "the shore distance is out by {mean:.2} tiles");
    }

    #[test]
    fn a_pond_brings_its_own_shore_with_it() {
        let mut banks = 0usize;
        for y in (-900..900).step_by(13) {
            for x in -900..900 {
                let here = IVec2::new(x, y);
                // A waterline, walking left out of the pond.
                if !(is_water(here) && !is_water(here - IVec2::X)) {
                    continue;
                }
                let out = |step: i32| here - IVec2::X * step;

                // Wet sand or sand, not necessarily wet sand: where the bank is at its thinnest
                // [`is_damp`] withholds the wet sand rather than leave a hollow at the edge of its
                // patch. What the pond may never have against it is grass.
                assert!(
                    is_damp(out(1)) || (is_dirt(out(1)) && from_bank(out(1))),
                    "grass right at the waterline at {here}"
                );

                // Order rather than distance: the bank's width in tiles depends on the local slope.
                let reach = 40;
                let earth = (1..reach).find(|step| is_dirt(out(*step)));
                let grass = (1..reach).find(|step| !is_dirt(out(*step)));
                let Some(earth) = earth else {
                    panic!("no earth at all on the bank at {here}");
                };
                // Grass is not required: a pond may sit against a patch of bare earth.
                if let Some(grass) = grass {
                    assert!(
                        earth < grass,
                        "grass between the water and the bank at {here}"
                    );
                }

                banks += 1;
            }
        }
        assert!(banks > 50, "only {banks} shores to walk");
    }

    #[test]
    fn dry_country_is_not_touched_by_water_that_is_not_there() {
        let mut dry = 0usize;
        for y in (-900..900).step_by(11) {
            for x in (-900..900).step_by(3) {
                let corner = IVec2::new(x, y);
                // The gate the bank itself is cut off at; anything inside it may be bank.
                if pond_level(corner) >= POND_SPLIT - POND_BANK_GATE {
                    continue;
                }
                assert_eq!(pond_bank(corner), 0.0, "a bank with no pond at {corner}");
                dry += 1;
            }
        }
        assert!(dry > 1000, "only {dry} corners away from water");
    }

    #[test]
    fn nothing_grows_in_the_water() {
        // Holds by coincidence: flora avoids bare earth, and ponds are earth.
        for y in (-300..300).step_by(3) {
            for x in -300..300 {
                let corner = IVec2::new(x, y);
                if is_water(corner) {
                    assert!(is_dirt(corner), "water over growable ground at {corner}");
                }
            }
        }
    }

    #[test]
    fn trails_cross_the_world_without_covering_it() {
        let mut trodden = 0;
        let mut total = 0;
        for y in -320..320 {
            for x in -320..320 {
                total += 1;
                trodden += usize::from(path(IVec2::new(x, y)) > DIRT_SPLIT);
            }
        }
        let share = trodden as f32 / total as f32;
        assert!(
            (0.002..0.05).contains(&share),
            "trails are {share:.4} of the world"
        );
    }

    #[test]
    fn a_trail_is_bare_earth_that_holds_no_water() {
        for y in -320..320 {
            for x in -320..320 {
                let corner = IVec2::new(x, y);
                // Past the grain, which can return a corner at the split to grass.
                if path(corner) > DIRT_SPLIT + DIRT_GRAIN {
                    assert!(is_dirt(corner), "a trail with grass on it at {corner}");
                }
                // Only where the trail is what wore the ground; patches and ponds may hold water a
                // trail runs into.
                let blob = dirt_blob(corner);
                if path(corner) > blob.max(pond_bank(corner)) {
                    assert!(!is_damp(corner), "a trail full of water at {corner}");
                }
            }
        }
    }

    #[test]
    fn a_trail_keeps_its_width_where_the_field_goes_flat() {
        // Without dividing by the slope, runs of forty-plus tiles turn up.
        let mut widest = 0;
        for y in -320..320 {
            let mut run = 0;
            for x in -320..320 {
                if path(IVec2::new(x, y)) > DIRT_SPLIT {
                    run += 1;
                    widest = widest.max(run);
                } else {
                    run = 0;
                }
            }
        }
        // Loose: a trail crossed at a glancing angle is legitimately wider.
        assert!(widest < 40, "a trail {widest} tiles across");
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Edge {
        Patch,
        Bank,
        Dry,
    }

    /// [`is_dirt`] without the ground worn round what is built: a settlement's
    /// lanes are squared off on purpose, and this measures the noise.
    fn wild_dirt(corner: IVec2) -> bool {
        let p = corner.as_vec2();
        let grain = field(p / DIRT_GRAIN_SCALE + DIRT_GRAIN_OFFSET) - 0.5;
        let wild = dirt_blob(corner).max(path(corner)).max(pond_bank(corner));
        wild + grain * DIRT_GRAIN > DIRT_SPLIT
    }

    fn belongs(corner: IVec2, edge: Edge) -> bool {
        match edge {
            Edge::Dry => is_dry(corner) && !wild_dirt(corner),
            Edge::Patch | Edge::Bank => {
                if !wild_dirt(corner) || is_water(corner) {
                    return false;
                }
                let bank = pond_bank(corner);
                (bank > dirt_blob(corner).max(path(corner))) == (edge == Edge::Bank)
            }
        }
    }

    /// Boundary length over enclosed area, after blocking the map into `step`-tile squares so a
    /// straight edge with a tooth per tile does not score as ragged.
    fn raggedness(edge: Edge, step: i32) -> f32 {
        // Wide enough that the narrow bank ring still measures thousands of blocks.
        let span = 600 / step;
        let wide = (span * 2) as usize;
        let mut mask = vec![false; wide * wide];
        let at = |x: i32, y: i32| ((y + span) as usize) * wide + (x + span) as usize;
        for by in -span..span {
            for bx in -span..span {
                let mut hits = 0;
                for dy in 0..step {
                    for dx in 0..step {
                        hits +=
                            i32::from(belongs(IVec2::new(bx * step + dx, by * step + dy), edge));
                    }
                }
                // Majority, so one corner cannot claim a block.
                mask[at(bx, by)] = hits * 2 > step * step;
            }
        }
        let (mut area, mut length) = (0usize, 0usize);
        for by in -span + 1..span - 1 {
            for bx in -span + 1..span - 1 {
                if !mask[at(bx, by)] {
                    continue;
                }
                area += 1;
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    length += usize::from(!mask[at(bx + dx, by + dy)]);
                }
            }
        }
        assert!(area > 2_000, "only {area} blocks to measure");
        length as f32 / area as f32
    }

    #[test]
    fn a_shore_is_as_ragged_as_a_patch_of_bare_earth() {
        // Against the patches rather than a fixed number, so it tracks the noise.
        let shore = raggedness(Edge::Bank, 1);
        let patch = raggedness(Edge::Patch, 1);
        assert!(
            shore > patch * 0.7,
            "a shore {shore:.3} ragged beside patches {patch:.3}"
        );
    }

    #[test]
    fn every_boundary_is_broken_up_at_the_size_a_screen_shows() {
        // Two-tile blocks so per-tile teeth cannot count. Without the mid-scale bites patches score
        // 0.633; with them the three score 0.813, 0.786 and 0.881.
        for edge in [Edge::Patch, Edge::Bank, Edge::Dry] {
            let ragged = raggedness(edge, 2);
            assert!(ragged > 0.76, "a boundary only {ragged:.3} ragged");
        }
    }

    /// Every corner in and round a hand-made town that is damp or dry by what
    /// is built there: damp, but for a neighbour bare only where it is worn.
    pub(crate) fn damp_if_worn() -> Vec<IVec2> {
        let round = IVec2::splat(8);
        let shape = |corner: IVec2| {
            dirt_blob(corner)
                .max(path(corner))
                .max(pond_bank(corner))
                .max(crate::field::bank(corner))
        };
        let bare = |corner: IVec2, worn: f32| {
            let grain = field(corner.as_vec2() / DIRT_GRAIN_SCALE + DIRT_GRAIN_OFFSET) - 0.5;
            shape(corner).max(worn) + grain * DIRT_GRAIN > DIRT_SPLIT
        };
        let damp = |corner: IVec2, worn: f32| {
            shape(corner).max(worn) > DAMP_SPLIT
                && (-1..=1).all(|y| {
                    (-1..=1).all(|x| (x, y) == (0, 0) || bare(corner + IVec2::new(x, y), worn))
                })
        };
        crate::settlement::settlements()
            .iter()
            .flat_map(|town| {
                let (low, high) = (town.origin - round, town.origin + town.extent + round);
                (low.y..high.y).flat_map(move |y| (low.x..high.x).map(move |x| IVec2::new(x, y)))
            })
            .filter(|corner| damp(*corner, 0.0) != damp(*corner, PATH_DEPTH))
            .collect()
    }
}
