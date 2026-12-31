//! The Memao rig: a character as a stack of forty greyscale sheets, one child
//! sprite per layer, re-sorted by facing.
//!
//! The layer order is transcribed rather than read from the pack because the
//! art is gitignored (licence forbids redistribution); missing sheets draw
//! nothing. Cells are 48 square, eight to a row; Main and Battle have twenty
//! rows, Daily Life seventeen. Row contents were measured off the art, not
//! documented by the pack: see [`CLIPS`] and [`Browsing`].

mod bake;
mod recoil;
mod stance;
pub use bake::Whole;

use crate::iso::Sprite;
use crate::iso::outline::Inked;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageLoaderSettings;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension};
use bevy::sprite::Anchor;
use bevy::tasks::{block_on, poll_once};
use bevy_tasker::SpawnedTask;

use crate::actor::downed::Downed;
use crate::actor::shadow;
use crate::actor::vitals::Dead;

use crate::GameSet;
use crate::actor::player::{Character, Gait, Player, Velocity};

/// Left and right share `side`: the pack gives them the same numbers.
pub struct Layer {
    pub folder: &'static str,
    pub front: u8,
    pub side: u8,
    pub back: u8,
}

impl Layer {
    fn z(&self, facing: Facing) -> u8 {
        match facing {
            Facing::Front => self.front,
            Facing::Back => self.back,
            Facing::Left | Facing::Right => self.side,
        }
    }
}

/// From `z_index_player_library.json`, except its `Tool` layer is the Battle
/// set's `Sword` folder. Every garment needs a row here: `attire::outfit`
/// silently drops one written to a layer that does not exist.
pub const LAYERS: [Layer; 40] = [
    Layer {
        folder: "Sword",
        front: 31,
        side: 31,
        back: 31,
    },
    Layer {
        folder: "AccessoryA",
        front: 29,
        side: 22,
        back: 2,
    },
    Layer {
        folder: "AccessoryB",
        front: 27,
        side: 28,
        back: 23,
    },
    Layer {
        folder: "AccessoryC",
        front: 23,
        side: 23,
        back: 25,
    },
    Layer {
        folder: "AccessoryD",
        front: 28,
        side: 29,
        back: 24,
    },
    Layer {
        folder: "Arms",
        front: 19,
        side: 18,
        back: 12,
    },
    Layer {
        folder: "BackA",
        front: 2,
        side: 25,
        back: 31,
    },
    Layer {
        folder: "BackB",
        front: 3,
        side: 9,
        back: 30,
    },
    Layer {
        folder: "Body",
        front: 11,
        side: 10,
        back: 11,
    },
    Layer {
        folder: "BottomA",
        front: 14,
        side: 13,
        back: 18,
    },
    Layer {
        folder: "BottomB",
        front: 16,
        side: 15,
        back: 20,
    },
    Layer {
        folder: "ChopA",
        front: 32,
        side: 32,
        back: 32,
    },
    Layer {
        folder: "ChopB",
        front: 1,
        side: 1,
        back: 1,
    },
    Layer {
        folder: "Drink",
        // Held out in front: over the body from front and sides, behind it from
        // the back, where the pack draws nothing on this layer.
        front: 32,
        side: 32,
        back: 1,
    },
    Layer {
        folder: "Ears",
        front: 9,
        side: 7,
        back: 7,
    },
    Layer {
        folder: "Eyebrows",
        front: 6,
        side: 4,
        back: 5,
    },
    Layer {
        folder: "Eyes",
        front: 5,
        side: 3,
        back: 4,
    },
    Layer {
        folder: "Face",
        front: 25,
        side: 26,
        back: 3,
    },
    Layer {
        folder: "Gloves",
        front: 22,
        side: 21,
        back: 17,
    },
    Layer {
        folder: "HairA",
        front: 7,
        side: 5,
        back: 9,
    },
    Layer {
        folder: "HairB",
        front: 8,
        side: 6,
        back: 27,
    },
    Layer {
        folder: "HairC",
        front: 26,
        side: 27,
        back: 8,
    },
    Layer {
        folder: "HairD",
        front: 31,
        side: 31,
        back: 29,
    },
    Layer {
        folder: "Head",
        front: 4,
        side: 2,
        back: 6,
    },
    Layer {
        folder: "Horns",
        front: 30,
        side: 30,
        back: 28,
    },
    Layer {
        folder: "JacketA",
        front: 17,
        side: 16,
        back: 21,
    },
    Layer {
        folder: "JacketB",
        front: 21,
        side: 20,
        back: 16,
    },
    Layer {
        folder: "Mid",
        front: 18,
        side: 17,
        back: 22,
    },
    Layer {
        folder: "Read",
        // Same as `Drink`; the blank back frames are what pin the rows in [`CLIPS`].
        front: 32,
        side: 32,
        back: 1,
    },
    Layer {
        folder: "Reap",
        front: 32,
        side: 32,
        back: 1,
    },
    Layer {
        folder: "Seed",
        front: 32,
        side: 32,
        back: 1,
    },
    Layer {
        folder: "Shoes",
        front: 13,
        side: 12,
        back: 14,
    },
    Layer {
        folder: "ShoulderA",
        front: 24,
        side: 24,
        back: 26,
    },
    Layer {
        folder: "ShoulderB",
        front: 10,
        side: 8,
        back: 10,
    },
    Layer {
        folder: "Socks",
        front: 12,
        side: 11,
        back: 13,
    },
    Layer {
        folder: "StrikeA",
        front: 32,
        side: 32,
        back: 32,
    },
    Layer {
        folder: "StrikeB",
        front: 1,
        side: 1,
        back: 1,
    },
    Layer {
        folder: "TopA",
        front: 15,
        side: 14,
        back: 19,
    },
    Layer {
        folder: "TopB",
        front: 20,
        side: 19,
        back: 15,
    },
    Layer {
        folder: "Water",
        front: 32,
        side: 32,
        back: 1,
    },
];

/// Measured off the gaps between figures: 384 divides by 64 as well as 48, and
/// the wrong cut tiles cleanly while drawing half-figures (see `actor::summoning`).
const CELL: UVec2 = UVec2::splat(48);

const COLUMNS: u32 = 8;

/// `Main` is movement and standing, `Battle` fighting, `Daily` work and eating,
/// drinking, reading.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Set {
    Main,
    Battle,
    Daily,
}

impl Set {
    pub const ALL: [Set; 3] = [Set::Main, Set::Battle, Set::Daily];

    /// The folder name, spaces and all.
    fn dir(self) -> &'static str {
        match self {
            Set::Main => "Main",
            Set::Battle => "Battle",
            Set::Daily => "Daily Life",
        }
    }

    /// Asking a set for a layer it does not draw is a missing file, which the asset
    /// server logs every frame the figure is on screen.
    fn draws(self, folder: &str) -> bool {
        const TOOLS: [&str; 7] = [
            "ChopA", "ChopB", "StrikeA", "StrikeB", "Reap", "Seed", "Water",
        ];
        // Only `Daily Life` has these folders.
        const DAILY: [&str; 4] = ["Drink", "Eat", "Paint", "Read"];
        match self {
            Set::Battle => !TOOLS.contains(&folder) && !DAILY.contains(&folder),
            Set::Main => folder != "Sword" && !DAILY.contains(&folder),
            // The tool folders here hold only the empty `_000` sheet.
            Set::Daily => !TOOLS.contains(&folder) && folder != "Sword",
        }
    }

    fn rows(self) -> u32 {
        match self {
            Set::Main | Set::Battle => 20,
            Set::Daily => 17,
        }
    }
}

/// The pack draws all four directions, so nothing is mirrored.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Facing {
    #[default]
    Front,
    Back,
    Right,
    Left,
}

impl Facing {
    /// `None` when not moving. Diagonals draw as profiles; front/back need movement
    /// mostly vertical. Two thresholds ([`SQUARE_ON`] to enter, [`STAYS_SQUARE`] to
    /// stay) so a stick wobbling at the boundary does not flicker the figure.
    pub fn of(going: Vec2, was: Facing) -> Option<Facing> {
        // The figure turns the way the step goes on screen, not on the map.
        let going = crate::actor::camera::on_screen(going);
        if going.length_squared() < 1e-4 {
            return None;
        }
        let square_on = match was {
            Facing::Front | Facing::Back => STAYS_SQUARE,
            Facing::Left | Facing::Right => SQUARE_ON,
        };
        if going.y.abs() >= going.x.abs() * square_on {
            return Some(match going.y < 0.0 {
                true => Facing::Front,
                false => Facing::Back,
            });
        }
        Some(match going.x < 0.0 {
            true => Facing::Left,
            false => Facing::Right,
        })
    }

    /// For a swing with no target, which has only the body's pointing to go on:
    /// the way it is turned on the screen, as a way along the ground. Taken as
    /// one already, a blow aimed down the screen went off along a diagonal of
    /// the diamond and missed what the figure was facing.
    pub fn heading(self) -> Vec2 {
        crate::actor::camera::from_screen(match self {
            Facing::Front => Vec2::NEG_Y,
            Facing::Back => Vec2::Y,
            Facing::Left => Vec2::NEG_X,
            Facing::Right => Vec2::X,
        })
    }

    /// Which way to face to work at `there`. Unlike [`Facing::of`], no hysteresis:
    /// a target does not wobble. Ties go to the profile; underfoot keeps `was`.
    pub fn toward(there: Vec2, was: Facing) -> Facing {
        if there.length_squared() < AT_ARMS_LENGTH {
            return was;
        }
        Facing::along(there, was)
    }

    /// For a direction rather than a place: [`Facing::toward`] would treat any unit
    /// vector as underfoot and never turn.
    pub fn along(dir: Vec2, was: Facing) -> Facing {
        let dir = crate::actor::camera::on_screen(dir);
        if dir == Vec2::ZERO {
            return was;
        }
        if dir.y.abs() > dir.x.abs() {
            return match dir.y < 0.0 {
                true => Facing::Front,
                false => Facing::Back,
            };
        }
        match dir.x < 0.0 {
            true => Facing::Left,
            false => Facing::Right,
        }
    }
}

/// Squared world units (two pixels). Nearer is rounding noise and would spin
/// the body.
const AT_ARMS_LENGTH: f32 = 4.0;

/// Vertical-to-horizontal ratio (~68 degrees) at which a figure turns square on.
const SQUARE_ON: f32 = 2.5;

/// Lower than [`SQUARE_ON`], making a buffer so a wobble does not spin the figure.
const STAYS_SQUARE: f32 = 1.7;

/// Row and column, because that is how clips are found by eye on the sheet.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Clip {
    pub set: Set,
    pub row: u32,
    pub column: u32,
    pub frames: u32,
}

impl Clip {
    const fn main(row: u32, column: u32, frames: u32) -> Clip {
        Clip {
            set: Set::Main,
            row,
            column,
            frames,
        }
    }

    const fn battle(row: u32, column: u32, frames: u32) -> Clip {
        Clip {
            set: Set::Battle,
            row,
            column,
            frames,
        }
    }

    /// Its clips stream across row ends, so `column` may exceed the row;
    /// [`Clip::cell`] flattens row and column.
    const fn daily(row: u32, column: u32, frames: u32) -> Clip {
        Clip {
            set: Set::Daily,
            row,
            column,
            frames,
        }
    }

    /// Dying and sitting down: either cycling would get back up to go down
    /// again.
    fn once(self) -> bool {
        let flat = self.row * COLUMNS + self.column;
        (self.set == Set::Battle && self.row >= DEATH_ROW)
            || (self.set == Set::Daily && SITTING.contains(&flat))
    }

    /// Holds the last frame of a clip that only runs once.
    fn cell(self, step: u32) -> usize {
        let frames = self.frames.max(1);
        let frame = self.column
            + match self.once() {
                true => step.min(frames - 1),
                false => step % frames,
            };
        (self.row * COLUMNS + frame) as usize
    }
}

/// Daily Life's flat cells the sit-down is drawn on, which plays once.
const SITTING: std::ops::Range<u32> = 84..100;

/// Battle rows from here on are the death collapse, which plays once.
const DEATH_ROW: u32 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Doing {
    Idle,
    Walk,
    Run,
    Chop,
    /// Pickaxe or hoe: the pack draws one clip for both.
    Strike,
    /// Main rows 8-9: the only rows not claimed by the tool or farm layers.
    Gather,
    /// The only one asked for directly (see `combat`). Battle set only: the only
    /// set with a sword layer.
    Slash,
    /// See `actor::vitals`.
    Downed,
    /// The one clip that does not cycle.
    Death,
    /// Out of `Daily Life`. See `ui::inventory` and `Working::drinking`.
    Drink,
    /// Casting: a spell is read off a rune the cast spends. Four frames, not
    /// `Drink`'s three, because that is what the pack draws. See `actor::spell`.
    Read,
    /// Down onto a seat, then held there. See `actor::seat`.
    Sit,
    /// The watering rows with no can in the hand: a hand into a purse. See
    /// `ui::thievery`.
    Pickpocket,
    /// Under a canopy, hands up on the risers: the last frame of the pick-up,
    /// held. See `rareicon_world::airdrop`.
    Glide,
    /// Battle row 2: feet wide, hands up, the weight rocking between two
    /// frames. Stood still in a fight. See `stance`.
    Guard,
}

/// Read off the pack, checkably: `Face`/`Eyes` draw only where a face is visible,
/// so their centroid gives a cell's facing, and tool layers draw only where
/// their tool is in shot, which pins the work rows. Unused Main rows are a job
/// for [`Browsing`]. The idle moves only the torso; see [`hold_for`].
pub(crate) const CLIPS: [(Doing, Facing, Clip); 60] = [
    (Doing::Idle, Facing::Front, Clip::main(0, 0, 4)),
    (Doing::Idle, Facing::Back, Clip::main(0, 4, 4)),
    (Doing::Idle, Facing::Left, Clip::main(1, 0, 4)),
    (Doing::Idle, Facing::Right, Clip::main(1, 4, 4)),
    (Doing::Walk, Facing::Front, Clip::main(2, 0, 6)),
    (Doing::Walk, Facing::Back, Clip::main(2, 6, 6)),
    (Doing::Walk, Facing::Left, Clip::main(3, 4, 6)),
    (Doing::Walk, Facing::Right, Clip::main(4, 2, 6)),
    (Doing::Run, Facing::Front, Clip::main(5, 0, 6)),
    (Doing::Run, Facing::Back, Clip::main(5, 6, 6)),
    (Doing::Run, Facing::Left, Clip::main(6, 4, 6)),
    (Doing::Run, Facing::Right, Clip::main(7, 2, 6)),
    // `StrikeA` draws only on rows 10-11, `ChopA` only on 12-13.
    (Doing::Strike, Facing::Front, Clip::main(10, 0, 4)),
    (Doing::Strike, Facing::Back, Clip::main(10, 4, 4)),
    (Doing::Strike, Facing::Left, Clip::main(11, 0, 4)),
    (Doing::Strike, Facing::Right, Clip::main(11, 4, 4)),
    (Doing::Chop, Facing::Front, Clip::main(12, 0, 4)),
    (Doing::Chop, Facing::Back, Clip::main(12, 4, 4)),
    (Doing::Chop, Facing::Left, Clip::main(13, 0, 4)),
    (Doing::Chop, Facing::Right, Clip::main(13, 4, 4)),
    (Doing::Gather, Facing::Front, Clip::main(8, 0, 4)),
    (Doing::Gather, Facing::Back, Clip::main(8, 4, 4)),
    (Doing::Gather, Facing::Left, Clip::main(9, 0, 4)),
    (Doing::Gather, Facing::Right, Clip::main(9, 4, 4)),
    // `Sword` draws only on these two rows.
    (Doing::Slash, Facing::Front, Clip::battle(0, 0, 4)),
    (Doing::Slash, Facing::Back, Clip::battle(0, 4, 4)),
    (Doing::Slash, Facing::Left, Clip::battle(1, 0, 4)),
    (Doing::Slash, Facing::Right, Clip::battle(1, 4, 4)),
    // Row 3: two-frame kneel. Rows 4-5: three-frame collapse, crossing row ends.
    (Doing::Downed, Facing::Front, Clip::battle(3, 0, 2)),
    (Doing::Downed, Facing::Back, Clip::battle(3, 2, 2)),
    (Doing::Downed, Facing::Left, Clip::battle(3, 4, 2)),
    (Doing::Downed, Facing::Right, Clip::battle(3, 6, 2)),
    (Doing::Death, Facing::Front, Clip::battle(4, 0, 3)),
    (Doing::Death, Facing::Back, Clip::battle(4, 3, 3)),
    (Doing::Death, Facing::Left, Clip::battle(4, 6, 3)),
    (Doing::Death, Facing::Right, Clip::battle(5, 1, 3)),
    // `Drink` draws on flat cells 12-23. The back clip crosses into row two
    // (legal, `cell` flattens) and shows an empty hand: the vessel is hidden.
    (Doing::Drink, Facing::Front, Clip::daily(1, 4, 3)),
    (Doing::Drink, Facing::Back, Clip::daily(1, 7, 3)),
    (Doing::Drink, Facing::Left, Clip::daily(2, 2, 3)),
    (Doing::Drink, Facing::Right, Clip::daily(2, 5, 3)),
    // Four frames, not three. `Read` draws on flat cells 100-115 with the back
    // run blank, and `Eyes` agrees on facing; no run crosses a row end.
    (Doing::Read, Facing::Front, Clip::daily(12, 4, 4)),
    (Doing::Read, Facing::Back, Clip::daily(13, 0, 4)),
    (Doing::Read, Facing::Left, Clip::daily(13, 4, 4)),
    (Doing::Read, Facing::Right, Clip::daily(14, 0, 4)),
    // Flat cells 84-99, onto a chair: the body drops onto a seat the pack
    // does not draw, its feet kept on the ground row.
    (Doing::Sit, Facing::Front, Clip::daily(10, 4, 4)),
    (Doing::Sit, Facing::Back, Clip::daily(11, 0, 4)),
    (Doing::Sit, Facing::Right, Clip::daily(11, 4, 4)),
    (Doing::Sit, Facing::Left, Clip::daily(12, 0, 4)),
    // `Water` draws on flat cells 124-139, and `Eyes` agrees on facing.
    (Doing::Pickpocket, Facing::Front, Clip::main(15, 4, 4)),
    (Doing::Pickpocket, Facing::Back, Clip::main(16, 0, 4)),
    (Doing::Pickpocket, Facing::Left, Clip::main(16, 4, 4)),
    (Doing::Pickpocket, Facing::Right, Clip::main(17, 0, 4)),
    // The pick-up's last frame, where its arms are straight up.
    (Doing::Glide, Facing::Front, Clip::main(8, 3, 1)),
    (Doing::Glide, Facing::Back, Clip::main(8, 7, 1)),
    (Doing::Glide, Facing::Left, Clip::main(9, 3, 1)),
    (Doing::Glide, Facing::Right, Clip::main(9, 7, 1)),
    // Front has `Eyes`, back none; the side whose eyes sit left of its head
    // is the one `Slash` turns left on.
    (Doing::Guard, Facing::Front, Clip::battle(2, 0, 2)),
    (Doing::Guard, Facing::Back, Clip::battle(2, 2, 2)),
    (Doing::Guard, Facing::Left, Clip::battle(2, 4, 2)),
    (Doing::Guard, Facing::Right, Clip::battle(2, 6, 2)),
];

/// The pack plays its watering as six steps over four frames, the last two
/// twice.
const WATERING: [u32; 6] = [0, 1, 2, 3, 2, 3];

/// The clip for what a figure is doing, seen from where it is seen from.
pub(crate) fn clip_for(doing: Doing, facing: Facing) -> Clip {
    let mut found = None;
    let mut i = 0;
    while i < CLIPS.len() {
        let (what, from, clip) = CLIPS[i];
        if what as u8 == doing as u8 && from as u8 == facing as u8 {
            found = Some(clip);
        }
        i += 1;
    }
    match found {
        Some(clip) => clip,
        // The one clip this pack is certain to have.
        None => CLIPS[0].2,
    }
}

/// Every sheet is drawn in the same greys, so the role belongs to the layer,
/// not the art.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Skin,
    Hair,
    Eyes,
    Cloth,
}

impl Role {
    pub const ALL: [Role; 4] = [Role::Skin, Role::Hair, Role::Eyes, Role::Cloth];

    /// Unclassified layers fall back to cloth: less startling than being painted as an eye.
    fn of(folder: &str) -> Role {
        match folder {
            "Body" | "Head" | "Ears" | "Arms" | "Face" => Role::Skin,
            "HairA" | "HairB" | "HairC" | "HairD" | "Eyebrows" | "Horns" => Role::Hair,
            "Eyes" => Role::Eyes,
            _ => Role::Cloth,
        }
    }
}

/// Four steps replaced outright rather than a tint: a multiplied ramp keeps its
/// own hue and comes out muddy.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tone {
    /// Given explicitly: the artist's outlines are not a constant fraction of
    /// the shade, and a flat scale washes out pale figures and flattens dark ones.
    pub outline: [u8; 3],
    pub shade: [u8; 3],
    pub mid: [u8; 3],
    pub light: [u8; 3],
}

impl Tone {
    /// The pack's finished characters contain no pure black.
    fn outline(self) -> [u8; 3] {
        self.outline
    }

    /// Bucketed by brightness because the pack mixes two ramps (54/aa/ff and
    /// 40/80/ff). Black is kept as the outline. Only true greys (`r == g == b`)
    /// are repainted: 137 sheets carry colours of their own.
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by tests, not read by the game")
    )]
    fn repaint(self, was: [u8; 4]) -> [u8; 4] {
        Paint::of(self).repaint(was)
    }
}

/// On eye sheets `0x00` is the white of the eye, not an outline: every finished
/// character paints it `(255, 240, 247)` and the other greys are the iris.
/// Derived from ten finished characters against their greyscale sources.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Paint {
    /// `None` keeps black as a line.
    outline: Option<[u8; 3]>,
    steps: [[u8; 3]; 3],
}

impl Paint {
    /// An outline and three shades.
    pub fn of(tone: Tone) -> Paint {
        Paint {
            outline: Some(tone.outline()),
            steps: [tone.shade, tone.mid, tone.light],
        }
    }

    /// For things drawn in their own colours (a bottle, a tool), which a tone
    /// would dye. The identity rather than a skip, so the sheet takes the same
    /// cache path; the steps are the bucket greys `tools/vessel.py` draws in.
    pub fn as_drawn() -> Paint {
        Paint {
            outline: None,
            steps: [[64, 64, 64], [128, 128, 128], [255, 255, 255]],
        }
    }

    pub fn eye(iris: Tone) -> Paint {
        Paint {
            outline: Some(EYE_WHITE),
            steps: [iris.shade, iris.mid, iris.light],
        }
    }

    /// See [`Tone::repaint`].
    fn repaint(self, was: [u8; 4]) -> [u8; 4] {
        if was[3] == 0 || was[0] != was[1] || was[1] != was[2] {
            return was;
        }
        let step = match was[0] {
            grey if grey < OUTLINE => match self.outline {
                Some(step) => step,
                None => return was,
            },
            grey if grey < SHADE_UNTIL => self.steps[0],
            grey if grey < MID_UNTIL => self.steps[1],
            _ => self.steps[2],
        };
        [step[0], step[1], step[2], was[3]]
    }

    fn key(self) -> [u8; 12] {
        let mut key = [0u8; 12];
        if let Some(step) = self.outline {
            key[0] = 1;
            key[1..4].copy_from_slice(&step);
        }
        for (at, step) in self.steps.iter().enumerate() {
            key[3 + at * 3..6 + at * 3].copy_from_slice(step);
        }
        key
    }
}

/// Slightly warm, the same for every finished character whatever the iris.
const EYE_WHITE: [u8; 3] = [255, 240, 247];

/// Darker than this is outline rather than shade.
const OUTLINE: u8 = 0x20;

/// Bucket edges that take both of the pack's ramps: 0x40/0x54 shade, 0x80/0xaa
/// mid, 0xff light.
const SHADE_UNTIL: u8 = 0x6a;
const MID_UNTIL: u8 = 0xd4;

/// Read off the artist's finished characters, drawn in the `54/aa/ff` ramp over
/// a `00` outline. The two palest light steps are copied from the step below:
/// the face never uses them.
const SKINS: [Tone; 6] = [
    Tone {
        outline: [108, 63, 42],
        shade: [233, 154, 122],
        mid: [248, 180, 157],
        light: [255, 205, 185],
    },
    Tone {
        outline: [101, 57, 37],
        shade: [185, 114, 75],
        mid: [216, 152, 102],
        light: [238, 186, 140],
    },
    Tone {
        outline: [101, 56, 29],
        shade: [174, 119, 50],
        mid: [205, 150, 90],
        light: [221, 178, 119],
    },
    Tone {
        outline: [90, 44, 23],
        shade: [143, 86, 41],
        mid: [165, 112, 71],
        light: [194, 144, 104],
    },
    Tone {
        outline: [34, 9, 9],
        shade: [67, 18, 32],
        mid: [82, 35, 44],
        light: [109, 55, 64],
    },
    Tone {
        outline: [93, 30, 30],
        shade: [179, 60, 61],
        mid: [199, 82, 86],
        light: [223, 115, 109],
    },
];

/// Kept apart from [`SKINS`] so counting upward through a goblin's tones never
/// lands on a human face under goblin ears.
const GOBLIN_SKINS: [Tone; 5] = [
    Tone {
        outline: [38, 58, 22],
        shade: [92, 128, 52],
        mid: [118, 158, 70],
        light: [148, 186, 96],
    },
    Tone {
        outline: [52, 56, 20],
        shade: [120, 124, 52],
        mid: [150, 154, 74],
        light: [180, 182, 104],
    },
    Tone {
        outline: [58, 72, 34],
        shade: [142, 168, 96],
        mid: [168, 192, 120],
        light: [196, 214, 150],
    },
    Tone {
        outline: [20, 36, 18],
        shade: [50, 82, 44],
        mid: [68, 106, 58],
        light: [92, 132, 78],
    },
    Tone {
        outline: [38, 50, 40],
        shade: [96, 120, 98],
        mid: [122, 148, 122],
        light: [152, 176, 150],
    },
];

/// Eyebrows and horns take these too.
const HAIRS: [Tone; 8] = [
    Tone {
        outline: [17, 13, 14],
        shade: [34, 26, 28],
        mid: [62, 52, 56],
        light: [96, 84, 88],
    },
    Tone {
        outline: [29, 18, 12],
        shade: [58, 36, 24],
        mid: [102, 66, 40],
        light: [148, 104, 66],
    },
    Tone {
        outline: [48, 29, 14],
        shade: [96, 58, 28],
        mid: [156, 100, 48],
        light: [206, 150, 86],
    },
    Tone {
        outline: [61, 48, 20],
        shade: [122, 96, 40],
        mid: [188, 156, 76],
        light: [236, 212, 132],
    },
    Tone {
        outline: [43, 17, 15],
        shade: [86, 34, 30],
        mid: [140, 58, 46],
        light: [190, 96, 76],
    },
    Tone {
        outline: [20, 26, 32],
        shade: [40, 52, 64],
        mid: [68, 88, 108],
        light: [108, 134, 158],
    },
    Tone {
        outline: [26, 23, 35],
        shade: [52, 46, 70],
        mid: [88, 76, 118],
        light: [134, 120, 168],
    },
    Tone {
        outline: [35, 35, 37],
        shade: [70, 70, 74],
        mid: [124, 124, 130],
        light: [180, 180, 186],
    },
];

/// Irises are dark, as in the finished characters; they read as eyes because
/// the white beside them is nearly white.
const IRISES: [Tone; 6] = [
    // Purple, red, green and amber come off the sample pack.
    Tone {
        outline: [19, 8, 30],
        shade: [39, 16, 60],
        mid: [67, 27, 75],
        light: [111, 49, 114],
    },
    Tone {
        outline: [32, 9, 8],
        shade: [65, 19, 16],
        mid: [91, 22, 16],
        light: [139, 27, 22],
    },
    Tone {
        outline: [4, 15, 5],
        shade: [8, 31, 11],
        mid: [12, 44, 26],
        light: [22, 66, 47],
    },
    // Blue and grey are matched to the key of the four above.
    Tone {
        outline: [41, 11, 3],
        shade: [83, 23, 7],
        mid: [116, 23, 6],
        light: [150, 52, 12],
    },
    Tone {
        outline: [8, 15, 31],
        shade: [16, 30, 62],
        mid: [24, 46, 92],
        light: [42, 74, 132],
    },
    Tone {
        outline: [14, 14, 17],
        shade: [28, 28, 34],
        mid: [46, 46, 54],
        light: [76, 76, 86],
    },
];

/// Muted so a party does not read as UI against the meadow's greens and browns.
pub const CLOTHS: [Tone; 11] = [
    Tone {
        outline: [29, 25, 22],
        shade: [58, 50, 44],
        mid: [102, 90, 78],
        light: [148, 134, 118],
    },
    Tone {
        outline: [22, 29, 25],
        shade: [44, 58, 50],
        mid: [78, 104, 88],
        light: [118, 150, 128],
    },
    Tone {
        outline: [26, 23, 34],
        shade: [52, 46, 68],
        mid: [88, 80, 116],
        light: [128, 120, 160],
    },
    Tone {
        outline: [36, 23, 20],
        shade: [72, 46, 40],
        mid: [120, 78, 64],
        light: [166, 116, 96],
    },
    Tone {
        outline: [20, 26, 31],
        shade: [40, 52, 62],
        mid: [70, 90, 108],
        light: [110, 136, 158],
    },
    Tone {
        outline: [33, 31, 19],
        shade: [66, 62, 38],
        mid: [112, 106, 64],
        light: [158, 152, 100],
    },
    Tone {
        outline: [31, 21, 28],
        shade: [62, 42, 56],
        mid: [104, 72, 94],
        light: [148, 110, 136],
    },
    Tone {
        outline: [23, 23, 24],
        shade: [46, 46, 48],
        mid: [84, 84, 88],
        light: [128, 128, 132],
    },
    Tone {
        outline: [35, 29, 20],
        shade: [70, 58, 40],
        mid: [118, 100, 70],
        light: [164, 144, 108],
    },
    Tone {
        outline: [19, 30, 29],
        shade: [38, 60, 58],
        mid: [66, 104, 100],
        light: [104, 148, 142],
    },
    // Woad, the one cloth bright enough to stand out: a mage's, so the watch
    // can tell its casters from across the square.
    Tone {
        outline: [16, 20, 46],
        shade: [30, 42, 100],
        mid: [50, 80, 164],
        light: [94, 130, 212],
    },
];

/// `Main/Eyes` holds fourteen and all are drawn.
const EYE_SHAPES: usize = 14;

/// Written down because the pack is gitignored. Deliberately short of the real
/// count: only styles checked to sit properly on a head.
const HAIR_STYLES: usize = 16;

fn tones(role: Role) -> &'static [Tone] {
    match role {
        Role::Skin => &SKINS,
        Role::Hair => &HAIRS,
        Role::Eyes => &IRISES,
        Role::Cloth => &CLOTHS,
    }
}

/// Sheet numbers in the `Ears` folder. The head has no ears, so everyone wears one.
pub const ROUND: u16 = 3;
pub const ELF: u16 = 1;
pub const GOBLIN: u16 = 2;
pub const HALFLING: u16 = 4;

/// Sheet numbers in the `Horns` folder.
pub const CURVED: u16 = 1;
pub const CURLED: u16 = 2;
pub const ANTLERS: u16 = 3;

/// Ears and horns are chosen once at birth and the wardrobe cannot reach them.
/// The pack draws no other species difference.
pub struct Kin {
    pub called: &'static str,
    pub ears: u16,
    pub horns: Option<u16>,
    pub skins: &'static [Tone],
}

/// Only the ear/horn pairs that read as something.
pub const KINS: [Kin; 7] = [
    Kin {
        called: "Human",
        ears: ROUND,
        horns: None,
        skins: &SKINS,
    },
    Kin {
        called: "Elf",
        ears: ELF,
        horns: None,
        skins: &SKINS,
    },
    Kin {
        called: "Goblin",
        ears: GOBLIN,
        horns: None,
        skins: &GOBLIN_SKINS,
    },
    Kin {
        called: "Halfling",
        ears: HALFLING,
        horns: None,
        skins: &SKINS,
    },
    Kin {
        called: "Half Demon",
        ears: ROUND,
        horns: Some(CURVED),
        skins: &SKINS,
    },
    Kin {
        called: "Cambion",
        ears: ELF,
        horns: Some(CURLED),
        skins: &SKINS,
    },
    Kin {
        called: "Faun",
        ears: ELF,
        horns: Some(ANTLERS),
        skins: &SKINS,
    },
];

/// The [`KINS`] entry a row's `kin` names, e.g. `"goblin"`.
pub fn kin_called(kin: &str) -> Option<usize> {
    KINS.iter()
        .position(|born| born.called.eq_ignore_ascii_case(kin))
}

/// One numbered file per layer, or `None`. A companion is just a different `Look`.
#[derive(Component, Clone)]
pub struct Look {
    /// Indexed alongside [`LAYERS`].
    picks: [Option<u16>; LAYERS.len()],
    /// Indexed alongside [`Role::ALL`]. By role so both arms and all hair
    /// layers always match.
    tones: [usize; Role::ALL.len()],
    /// Per-layer override for garments, which are all cloth but not all one
    /// colour. A whole [`Tone`] because it may come from `attire::METALS` or
    /// [`CLOTHS`].
    paint: [Option<Tone>; LAYERS.len()],
    /// Index into [`KINS`], kept so nobody has to infer it from the ears.
    kin: usize,
}

impl Look {
    pub fn bare() -> Self {
        Look {
            picks: [None; LAYERS.len()],
            tones: [0; Role::ALL.len()],
            paint: [None; LAYERS.len()],
            kin: 0,
        }
    }

    /// The layers a person cannot be without; clothes and the rest go on top.
    pub fn plain() -> Self {
        let mut look = Look::bare();
        for folder in ["Body", "Head", "Face", "Eyes", "Eyebrows", "Arms", "HairA"] {
            look = look.wearing(folder, 1);
        }
        // Ears come from the kin: `Ears` sheet one is the elf's.
        look.born(0)
    }

    /// Wraps like [`Look::painted`]. Sets both layers every time so a change of
    /// kin clears the old horns.
    pub fn born(mut self, kin: usize) -> Self {
        self.kin = kin % KINS.len();
        let born = &KINS[self.kin];
        self = self.wearing("Ears", born.ears);
        match born.horns {
            Some(horns) => self.wearing("Horns", horns),
            None => self.bared("Horns"),
        }
    }

    pub fn kin(&self) -> &'static Kin {
        &KINS[self.kin % KINS.len()]
    }

    /// A folder no layer has is ignored: not every set draws every layer, and a
    /// look is written once per character, not per set.
    pub fn wearing(mut self, folder: &str, pick: u16) -> Self {
        if let Some(at) = LAYERS.iter().position(|layer| layer.folder == folder) {
            self.picks[at] = Some(pick);
        }
        self
    }

    /// By folder, for callers outside this module.
    pub fn showing(&self, folder: &str) -> Option<u16> {
        let at = LAYERS.iter().position(|layer| layer.folder == folder)?;
        self.pick(at)
    }

    fn pick(&self, at: usize) -> Option<u16> {
        self.picks.get(at).copied().flatten()
    }

    /// Clears the layer's dye too, so a garment put back on is not the last one's colour.
    pub fn bared(mut self, folder: &str) -> Self {
        if let Some(at) = LAYERS.iter().position(|layer| layer.folder == folder) {
            self.picks[at] = None;
            self.paint[at] = None;
        }
        self
    }

    pub fn dyed(mut self, folder: &str, tone: Tone) -> Self {
        if let Some(at) = LAYERS.iter().position(|layer| layer.folder == folder) {
            self.paint[at] = Some(tone);
        }
        self
    }

    /// Falls back to the role's colour so an undyed layer is not grey.
    fn paint_at(&self, at: usize) -> Paint {
        if let Some(own) = self.paint.get(at).copied().flatten() {
            return Paint::of(own);
        }
        let role = Role::of(LAYERS[at].folder);
        let tone = self.tone(role);
        match role {
            // See [`Paint`].
            Role::Eyes => Paint::eye(tone),
            _ => Paint::of(tone),
        }
    }

    fn tone(&self, role: Role) -> Tone {
        let choices = match role {
            Role::Skin => self.kin().skins,
            _ => tones(role),
        };
        choices[self.tones[role as usize] % choices.len()]
    }

    /// Wraps modulo the choices, so callers can count upward blindly.
    pub fn painted(mut self, role: Role, choice: usize) -> Self {
        self.tones[role as usize] = choice;
        self
    }

    /// Deterministic, so the same number is always the same person. Each role
    /// uses a different stride so counting upward varies them independently.
    pub fn nth(who: usize) -> Self {
        let mut look = Look::plain();
        for (role, stride) in [
            (Role::Skin, 1),
            (Role::Hair, 3),
            (Role::Eyes, 5),
            (Role::Cloth, 7),
        ] {
            look = look.painted(role, who.wrapping_mul(stride));
        }
        // Clothes are `attire::Worn::nth`: `attire::outfit` clears every
        // garment layer, so any chosen here would be stripped on the first frame.
        look.wearing("HairA", 1 + (who.wrapping_mul(3) % HAIR_STYLES) as u16)
            .wearing("Eyes", 1 + (who.wrapping_mul(11) % EYE_SHAPES) as u16)
            .born(who.wrapping_mul(13))
    }
}

/// The pack's naming: `HairA/haira_001.png`.
/// Main-world only: nothing draws the grey original, only its repaints, so
/// uploading it would double every sheet's cost for a few frames of grey. Every
/// load of a sheet goes through here because the first load of a path fixes its
/// usage for everyone who shares the handle.
fn grey_sheet(assets: &AssetServer, path: String) -> Handle<Image> {
    assets
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| {
            settings.asset_usage = RenderAssetUsages::MAIN_WORLD;
        })
        .load(path)
}

pub fn sheet_path(set: Set, folder: &str, pick: u16) -> String {
    format!(
        "memao/{}/{}/{}_{:03}.png",
        set.dir(),
        folder,
        folder.to_lowercase(),
        pick
    )
}

/// One grid per set: every sheet in a set is cut the same way.
#[derive(Resource)]
pub struct MemaoArt {
    grids: [Handle<TextureAtlasLayout>; Set::ALL.len()],
}

impl MemaoArt {
    fn grid(&self, set: Set) -> &Handle<TextureAtlasLayout> {
        &self.grids[set as usize]
    }
}

/// Texture coordinates of a cell, for the shadow shader, which samples a texture
/// rather than an atlas. See `actor::shadow`.
fn cell_uv(set: Set, index: usize) -> Vec4 {
    let columns = COLUMNS as f32;
    let rows = set.rows() as f32;
    let column = (index % COLUMNS as usize) as f32;
    let row = (index / COLUMNS as usize) as f32;
    Vec4::new(column / columns, row / rows, 1.0 / columns, 1.0 / rows)
}

fn cut_the_grids(mut commands: Commands, mut layouts: ResMut<Assets<TextureAtlasLayout>>) {
    let grids = Set::ALL.map(|set| {
        layouts.add(TextureAtlasLayout::from_grid(
            CELL,
            COLUMNS,
            set.rows(),
            None,
            None,
        ))
    });
    commands.insert_resource(MemaoArt { grids });
}

#[derive(Component)]
pub struct MemaoRig;

#[derive(Component)]
pub struct MemaoLayer {
    at: usize,
    /// So [`refit`] can tell a figure drawn from the wrong set (only a downed
    /// body draws from `Battle`).
    set: Set,
    /// So [`refit`] can tell a changed garment from no change.
    pick: u16,
    /// The greyscale original, kept until [`repaint`] can read it once loaded.
    raw: Option<Handle<Image>>,
    paint: Paint,
}

impl MemaoLayer {
    fn path(&self) -> String {
        sheet_path(self.set, LAYERS[self.at].folder, self.pick)
    }
}

/// A repaint by the path of its grey sheet rather than the grey's id, so the
/// grey can be let go once baked and loaded again for a paint nobody has yet.
type Repaint = (String, [u8; 12]);

/// Repainted sheets by source and paint, so shared sheets are baked once.
#[derive(Resource, Default)]
pub struct Painted(bevy::platform::collections::HashMap<Repaint, Held>);

/// A cached image and when [`forget_looks`] last found it wanted. `None` until
/// the first sweep after it was made, which counts as wanted, so nothing is
/// dropped before whoever asked for it has had a frame to draw it.
struct Held {
    image: Handle<Image>,
    seen: Option<f64>,
}

impl Held {
    fn new(image: Handle<Image>) -> Self {
        Self { image, seen: None }
    }
}

/// How long a sheet or repaint outlives the last figure that wanted it, so one
/// stepping out of view and back, or a bag shut and reopened, is not rebaked.
const GRACE: f64 = 30.0;

/// Seconds between sweeps: one formats a path per layer per set per figure.
const SWEEP_EVERY: f64 = 5.0;

/// The paths every present figure's look wears, worked out on a worker: on the
/// frame it was a spike every [`SWEEP_EVERY`] with a town in view.
#[derive(Resource, Default)]
struct Sweeping(Option<SpawnedTask<bevy::platform::collections::HashSet<Repaint>>>);

fn worn_by(looks: &[Look]) -> bevy::platform::collections::HashSet<Repaint> {
    let mut keys = bevy::platform::collections::HashSet::new();
    for look in looks {
        for (at, layer) in LAYERS.iter().enumerate() {
            let Some(pick) = look.pick(at) else {
                continue;
            };
            let paint = look.paint_at(at).key();
            for set in PLAYED {
                if set.draws(layer.folder) {
                    keys.insert((sheet_path(set, layer.folder, pick), paint));
                }
            }
        }
    }
    keys
}

fn forget_unwanted<K>(
    cache: &mut bevy::platform::collections::HashMap<K, Held>,
    now: f64,
    wanted: impl Fn(&K, &Held) -> bool,
) {
    cache.retain(|key, held| {
        if held.seen.is_none() || wanted(key, held) {
            held.seen = Some(now);
        }
        held.seen.is_some_and(|seen| now - seen < GRACE)
    });
}

/// Without it [`Kept`], [`Painted`] and the bake's grey sheets hold every look
/// ever seen, a grey and a repainted sheet per layer per set, for the rest of
/// the game. A figure still present keeps every set of its look, so a swing or
/// a fall finds its art baked exactly as when nothing was ever dropped.
fn forget_looks(
    time: Res<Time>,
    mut next: Local<f64>,
    mut sweeping: ResMut<Sweeping>,
    mut sheets: ResMut<Kept>,
    mut painted: ResMut<Painted>,
    mut pages: ResMut<bake::Pages>,
    mut baking: ResMut<Baking>,
    bodies: Query<&Look, With<Character>>,
    layers: Query<(&MemaoLayer, &Sprite)>,
    icons: Query<(&MemaoIcon, &ImageNode)>,
) {
    use bevy::platform::collections::HashSet;

    let now = time.elapsed_secs_f64();
    if sweeping.0.is_none() {
        if now < *next {
            return;
        }
        *next = now + SWEEP_EVERY;
        let looks: Vec<Look> = bodies.iter().cloned().collect();
        sweeping.0 = Some(bevy_tasker::spawn(async move { worn_by(&looks) }));
    }
    let Some(keys) = sweeping
        .0
        .as_mut()
        .and_then(|task| block_on(poll_once(task)))
    else {
        return;
    };
    sweeping.0 = None;
    let unbaked: HashSet<&str> = keys
        .iter()
        .filter(|key| !painted.0.contains_key(*key))
        .map(|(path, _)| path.as_str())
        .collect();
    // Icons are not looks, and a layer or icon still waiting on its paint
    // holds the grey sheet it will be baked from.
    let drawn: HashSet<AssetId<Image>> = layers
        .iter()
        .flat_map(|(layer, sprite)| [Some(sprite.image.id()), layer.raw.as_ref().map(Handle::id)])
        .chain(
            icons.iter().flat_map(|(icon, node)| {
                [Some(node.image.id()), icon.raw.as_ref().map(Handle::id)]
            }),
        )
        .flatten()
        .collect();
    let asked: HashSet<Repaint> = layers
        .iter()
        .filter(|(layer, _)| layer.raw.is_some())
        .map(|(layer, _)| (layer.path(), layer.paint.key()))
        .collect();

    forget_unwanted(&mut sheets.0, now, |path, held| {
        unbaked.contains(path.as_str()) || drawn.contains(&held.image.id())
    });
    forget_unwanted(&mut painted.0, now, |key, held| {
        keys.contains(key) || drawn.contains(&held.image.id())
    });
    let worn: HashSet<&str> = keys.iter().map(|(path, _)| path.as_str()).collect();
    pages.forget_greys(now, |path| worn.contains(path));
    // A bake whose figure left before it finished would otherwise sit here
    // with its pixels forever, since only an asker collects it.
    baking
        .0
        .retain(|key, _| keys.contains(key) || asked.contains(key));
}

/// In-flight repaints, keyed like [`Painted`], so a sheet still baking is not
/// started again every frame. Off-thread because dressing one character is
/// forty full-sheet walks in a frame; on builds without workers it runs on the
/// microtask queue (see `crate::threads`).
#[derive(Resource, Default)]
struct Baking(bevy::platform::collections::HashMap<Repaint, SpawnedTask<Vec<u8>>>);

/// The same sheet with its greys replaced.
fn repaint_bytes(mut data: Vec<u8>, paint: Paint) -> Vec<u8> {
    // The caller checked the length against width * height * 4.
    let (pixels, _) = data.as_chunks_mut::<4>();
    for pixel in pixels {
        *pixel = paint.repaint(*pixel);
    }
    data
}

/// A bag icon awaiting paint.
#[derive(Component)]
pub struct MemaoIcon {
    path: String,
    raw: Option<Handle<Image>>,
    paint: Paint,
    cell: usize,
}

/// One cell of the garment's own sheet, which is already a picture of it.
/// Already painted, it is worn as it is: the grey would be loaded and decoded
/// again for nothing every time the bag is opened.
#[allow(clippy::too_many_arguments)]
pub fn icon(
    assets: &AssetServer,
    art: &MemaoArt,
    painted: &Painted,
    set: Set,
    folder: &str,
    pick: u16,
    paint: Paint,
    cell: usize,
    size: f32,
) -> impl Bundle {
    let path = sheet_path(set, folder, pick);
    let (image, raw, texture_atlas) = match painted.0.get(&icon_key(&path, cell, paint)) {
        Some(cut) => (cut.image.clone(), None, None),
        None => {
            let sheet = grey_sheet(assets, path.clone());
            let grid = TextureAtlas {
                layout: art.grid(set).clone(),
                index: 0,
            };
            (sheet.clone(), Some(sheet), Some(grid))
        }
    };
    (
        MemaoIcon {
            path,
            raw,
            paint,
            cell,
        },
        ImageNode {
            image,
            texture_atlas,
            ..default()
        },
        Node {
            width: Val::Px(size),
            height: Val::Px(size),
            ..default()
        },
    )
}

/// The UI counterpart of [`repaint`], painting only the cell an icon shows: the
/// whole sheet repainted for one square in the bag was 1.4 MiB of GPU a slot.
fn paint_icons(
    mut painted: ResMut<Painted>,
    mut images: ResMut<Assets<Image>>,
    mut icons: Query<(&mut MemaoIcon, &mut ImageNode)>,
) {
    for (mut icon, mut drawn) in &mut icons {
        let Some(raw) = icon.raw.clone() else {
            continue;
        };
        let key = icon_key(&icon.path, icon.cell, icon.paint);
        let handle = match painted.0.get(&key) {
            Some(baked) => baked.image.clone(),
            None => {
                let Some(sheet) = images.get(&raw) else {
                    continue;
                };
                let Some(cut) = icon_image(sheet, icon.cell, icon.paint) else {
                    warn!("memao: a sheet is not 8-bit rgba and will not be drawn");
                    icon.raw = None;
                    continue;
                };
                let handle = images.add(cut);
                painted.0.insert(key, Held::new(handle.clone()));
                handle
            }
        };
        drawn.image = handle;
        drawn.texture_atlas = None;
        drawn.rect = None;
        icon.raw = None;
    }
}

fn icon_key(path: &str, cell: usize, paint: Paint) -> Repaint {
    (format!("{path}#{cell}"), paint.key())
}

/// The cell's [`framed_in`] square, painted. An empty cell is one clear pixel;
/// `None` is a sheet this cannot read.
fn icon_image(sheet: &Image, cell: usize, paint: Paint) -> Option<Image> {
    let (width, height) = (sheet.width(), sheet.height());
    let data = sheet.data.as_ref()?;
    if data.len() != (width * height * 4) as usize {
        return None;
    }
    let (side, pixels) = match framed_in(data, width, height, cell) {
        Some(rect) => {
            let (left, top, side) = (rect.min.x as u32, rect.min.y as u32, rect.width() as u32);
            let mut cut = Vec::with_capacity((side * side * 4) as usize);
            for y in top..top + side {
                let at = ((y * width + left) * 4) as usize;
                cut.extend_from_slice(&data[at..at + (side * 4) as usize]);
            }
            (side, repaint_bytes(cut, paint))
        }
        None => (1, vec![0; 4]),
    };
    let mut image = Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        sheet.texture_descriptor.format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = sheet.sampler.clone();
    Some(image)
}

/// Pixels at sheet scale, so the outline is not shaved off.
const ICON_MARGIN: u32 = 2;

/// The drawn part of a cell, squared off and clamped to the cell. A cell is
/// mostly empty space, so cropping is what makes a small garment legible.
/// `None` for an empty cell (the `_000` "not wearing it" sheet). Off raw
/// pixels, so tests can hand it a sheet read from disk.
fn framed_in(data: &[u8], width: u32, height: u32, cell: usize) -> Option<Rect> {
    // Held things are only drawn on frames where they are in shot (`Drink` is
    // empty until cell twelve), so the cell is the caller's to choose.
    let (ox, oy) = (
        (cell as u32 % COLUMNS) * CELL.x,
        (cell as u32 / COLUMNS) * CELL.y,
    );
    if ox + CELL.x > width || oy + CELL.y > height {
        return None;
    }
    let (mut left, mut top) = (CELL.x, CELL.y);
    let (mut right, mut bottom) = (0u32, 0u32);
    for y in 0..CELL.y.min(height) {
        for x in 0..CELL.x.min(width) {
            let at = (((oy + y) * width + ox + x) * 4 + 3) as usize;
            if data[at] == 0 {
                continue;
            }
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
    }
    if right <= left || bottom <= top {
        return None;
    }

    let side = (right - left).max(bottom - top) + ICON_MARGIN * 2;
    let side = side.min(CELL.x).min(CELL.y);
    let middle = |low: u32, high: u32, span: u32| {
        let centre = (low + high) / 2;
        centre.saturating_sub(side / 2).min(span - side)
    };
    let x = ox + middle(left, right, CELL.x);
    let y = oy + middle(top, bottom, CELL.y);
    Some(Rect::new(
        x as f32,
        y as f32,
        (x + side) as f32,
        (y + side) as f32,
    ))
}

enum Baked {
    /// Not loaded yet; ask again next frame.
    Waiting,
    Ready(Handle<Image>),
    /// Not a form this can repaint.
    Unreadable,
}

/// The one place a repaint happens, baking it if nobody has yet.
fn painted_handle(
    painted: &mut Painted,
    baking: &mut Baking,
    images: &mut Assets<Image>,
    path: &str,
    raw: &Handle<Image>,
    paint: Paint,
) -> Baked {
    let key = (path.to_owned(), paint.key());
    if let Some(already) = painted.0.get(&key) {
        return Baked::Ready(already.image.clone());
    }

    if baking.0.contains_key(&key) {
        let Some(data) = baking
            .0
            .get_mut(&key)
            .and_then(|task| block_on(poll_once(task)))
        else {
            return Baked::Waiting;
        };
        baking.0.remove(&key);

        // The source sheet is still loaded, so read its shape back rather than
        // carrying a descriptor alongside the task.
        let Some((size, dimension, format, sampler)) = images.get(raw).map(|sheet| {
            (
                sheet.texture_descriptor.size,
                sheet.texture_descriptor.dimension,
                sheet.texture_descriptor.format,
                sheet.sampler.clone(),
            )
        }) else {
            return Baked::Unreadable;
        };
        let mut fresh = Image::new(
            size,
            dimension,
            data,
            format,
            RenderAssetUsages::RENDER_WORLD,
        );
        fresh.sampler = sampler;
        let handle = images.add(fresh);
        painted.0.insert(key, Held::new(handle.clone()));
        return Baked::Ready(handle);
    }

    let Some(sheet) = images.get(raw) else {
        return Baked::Waiting;
    };
    // Checked here: the worker cannot report.
    let Some(source) = sheet.data.as_ref() else {
        return Baked::Unreadable;
    };
    if source.len() != (sheet.width() * sheet.height() * 4) as usize {
        return Baked::Unreadable;
    }

    // The worker needs owned bytes; a memcpy is cheaper than the walk it moves.
    let data = source.clone();
    baking.0.insert(
        key,
        bevy_tasker::spawn(async move { repaint_bytes(data, paint) }),
    );
    Baked::Waiting
}

/// Painted lazily because the sheet is not loaded when the figure is dressed
/// (same shape as `minion::stitch_sheets`).
fn repaint(
    mut painted: ResMut<Painted>,
    mut baking: ResMut<Baking>,
    mut images: ResMut<Assets<Image>>,
    mut layers: Query<(&mut MemaoLayer, &mut Sprite)>,
) {
    for (mut layer, mut drawn) in &mut layers {
        let Some(raw) = layer.raw.clone() else {
            continue;
        };
        let path = layer.path();
        match painted_handle(
            &mut painted,
            &mut baking,
            &mut images,
            &path,
            &raw,
            layer.paint,
        ) {
            Baked::Waiting => continue,
            Baked::Ready(handle) => drawn.image = handle,
            Baked::Unreadable => {
                warn!("memao: a sheet is not 8-bit rgba and will not be drawn");
            }
        }
        layer.raw = None;
    }
}

/// A grey saved over: what was painted and baked from it is made again.
#[cfg(feature = "dev")]
fn resheet(
    mut events: MessageReader<AssetEvent<Image>>,
    assets: Res<AssetServer>,
    mut painted: ResMut<Painted>,
    mut baking: ResMut<Baking>,
    mut pages: ResMut<bake::Pages>,
    mut layers: Query<&mut MemaoLayer>,
    mut icons: Query<&mut MemaoIcon>,
) {
    let mut saved = false;
    for id in crate::dev::reload::saved(&mut events) {
        let (Some(path), Some(grey)) = (assets.get_path(id), assets.get_id_handle(id)) else {
            continue;
        };
        let Some(path) = path
            .path()
            .to_str()
            .filter(|path| path.starts_with("memao/"))
        else {
            continue;
        };
        let cut = format!("{path}#");
        painted
            .0
            .retain(|(key, _), _| key != path && !key.starts_with(&cut));
        baking.0.retain(|(key, _), _| key != path);
        for mut layer in &mut layers {
            if layer.path() == path {
                layer.raw = Some(grey.clone());
            }
        }
        for mut icon in &mut icons {
            if icon.path == path {
                icon.raw = Some(grey.clone());
            }
        }
        info!("reload: {path} painted again");
        saved = true;
    }
    if saved {
        pages.forget();
    }
}

/// A body mid-swing. The pack only draws a tool on its working frames, so this
/// is what makes one visible. A component so the several things that start a
/// swing need not be known to the rig.
#[derive(Component, Debug)]
pub struct Working {
    doing: Doing,
    /// Not necessarily the way the body was walking.
    facing: Facing,
    left: Timer,
    /// Not yet drawn: its clip starts from the first frame, even over the
    /// same clip still playing.
    begun: bool,
}

impl Working {
    /// Runs the go on by `delta`: whether it ended on this one.
    pub(crate) fn run_on(&mut self, delta: std::time::Duration) -> bool {
        self.left.tick(delta).just_finished()
    }

    /// What motion this is, so a caller can tell work from a sword swing or a
    /// drink without repeating the decision that chose it.
    #[cfg_attr(
        not(feature = "net"),
        allow(dead_code, reason = "offline nobody else has to be told")
    )]
    pub fn doing(&self) -> Doing {
        self.doing
    }

    /// Which way the body is turned for this job, so a second blow can carry on
    /// from the facing the first settled on.
    #[cfg_attr(
        not(feature = "net"),
        allow(dead_code, reason = "offline the deed that starts the work is local")
    )]
    pub fn facing(&self) -> Facing {
        self.facing
    }

    pub fn chopping(facing: Facing) -> Self {
        Working::of(Doing::Chop, facing)
    }

    /// Pickaxe or hoe: one clip for both.
    pub fn striking(facing: Facing) -> Self {
        Working::of(Doing::Strike, facing)
    }

    /// Not a swing, but equally a brief, directed busy state.
    pub fn gathering(facing: Facing) -> Self {
        Working::of(Doing::Gather, facing)
    }

    /// Asked for by a key rather than aimed at work. See `combat::swing`.
    pub fn slashing(facing: Facing) -> Self {
        Working::of(Doing::Slash, facing)
    }

    /// Undirected: the caller passes its current facing.
    pub fn drinking(facing: Facing) -> Self {
        Working::of(Doing::Drink, facing)
    }

    /// Undirected: even a thrown spell aims at release (`spell::let_go`), so the
    /// caller passes its current facing.
    pub fn reading(facing: Facing) -> Self {
        Working::of(Doing::Read, facing)
    }

    /// Held for as long as the lift takes rather than one pass of the clip.
    pub fn pickpocketing(facing: Facing, secs: f32) -> Self {
        Working {
            doing: Doing::Pickpocket,
            facing,
            left: Timer::from_seconds(secs, TimerMode::Once),
            begun: true,
        }
    }

    fn of(doing: Doing, facing: Facing) -> Self {
        Working {
            doing,
            facing,
            // Frame count asked for, not assumed: Daily clips are three frames,
            // and holding one for four replays its first frame.
            left: Timer::from_seconds(
                hold_for(doing, None) * clip_for(doing, facing).frames as f32,
                TimerMode::Once,
            ),
            begun: true,
        }
    }
}

/// Written by [`decide`], watched by [`refit`], which swaps every layer to the
/// battle sheets when a body goes down.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shown(pub Set);

impl Default for Shown {
    fn default() -> Self {
        Shown(Set::Main)
    }
}

#[derive(Component, Default)]
pub struct MemaoAnim {
    pub facing: Facing,
    doing: Option<Doing>,
    step: u32,
    timer: Timer,
}

impl MemaoAnim {
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by tests, not read by the game")
    )]
    pub fn doing(&self) -> Option<Doing> {
        self.doing
    }

    /// Counts up and wraps rather than reducing to the clip frame, so a
    /// footfall watcher can tell cycles apart. See [`PLANTS`].
    pub fn step(&self) -> u32 {
        self.step
    }

    pub fn planted(&self) -> bool {
        matches!(self.doing, Some(Doing::Walk) | Some(Doing::Run))
            && PLANTS.contains(&(self.step % STRIDE_FRAMES))
    }

    /// For a body with no [`Velocity`], which [`decide`] passes over: the
    /// museum's, held at a step of a clip it was asked for.
    pub(crate) fn pose(&mut self, doing: Doing, step: u32) {
        self.doing = Some(doing);
        self.step = step;
    }
}

/// Seconds per frame.
const HOLD: f32 = 0.125;

pub const STRIDE_FRAMES: u32 = 6;

/// Measured off `Main/Body`: the feet are widest apart on these side-walk frames
/// and the run's lowest pixel is a row lower on them. Ask this rather than
/// counting distance, which puts prints at arbitrary points in the stride.
pub const PLANTS: [u32; 2] = [0, 3];

/// Measured: the pack's lowest body pixel is row 40 of 48.
pub const GROUND_ROW: u32 = 41;

/// Pixels from the cell bottom (the sprite anchor) up to the drawn feet. Ground
/// effects placed at the bare position land behind the boots.
pub const FEET: f32 = (CELL.y - GROUND_ROW) as f32;

/// What a figure not yet baked fills of a cell, 16 pixels wide and 30 tall from
/// [`GROUND_ROW`]: a layer's own sheet is on the GPU, and only a bake reads art.
const STOOD: Inked = Inked(Rect {
    min: Vec2::new(
        16.0 / CELL.x as f32,
        (GROUND_ROW - 30) as f32 / CELL.y as f32,
    ),
    max: Vec2::new(32.0 / CELL.x as f32, GROUND_ROW as f32 / CELL.y as f32),
});

/// The `actor::shadow` pool is 11 px wide (Mana Seed feet); these feet span 9.
const POOL_FITS: f32 = 9.0 / 11.0;

/// For trails with no rig to ask; [`PLANTS`] is better.
pub const STEPS_EVERY: f32 =
    crate::actor::player::WALK_SPEED * HOLD * STRIDE_FRAMES as f32 / PLANTS.len() as f32;

/// Raises an empty rig; [`refit`] fills it whenever the look changes, so a
/// figure can change clothes.
fn dress(
    mut commands: Commands,
    bodies: Query<Entity, (With<Character>, With<Look>, Without<MemaoAnim>)>,
    art: Res<shadow::ShadowArt>,
    mut quads: ResMut<shadow::ShadowQuads>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut inks: ResMut<Assets<shadow::ShadowMaterial>>,
) {
    // One mesh per cell shape, shared by every rig with those measurements.
    let quad = quads.of(&mut meshes, CELL.y, GROUND_ROW);
    for body in &bodies {
        commands.entity(body).insert((
            MemaoAnim::default(),
            Facing::default(),
            Shown::default(),
            bake::Hollow::default(),
            bake::Wears::default(),
            shadow::Caster,
            shadow::Lit::default(),
        ));

        let rig = commands
            .spawn((MemaoRig, Transform::default(), Visibility::Inherited))
            .id();
        commands.entity(body).add_child(rig);

        // Offset to the feet, not the position. See [`FEET`].
        let feet = Vec2::new(shadow::SLIDE, FEET);
        // Not `shadow::pool_bundle`: it carries its own `Transform`, and two in
        // one bundle panic at flush.
        let pool = commands
            .spawn((
                shadow::Pool,
                Sprite::from_image(art.0.clone()),
                // The shared ellipse is cut for bigger boots.
                Transform::from_xyz(feet.x, feet.y, shadow::POOL_Z)
                    .with_scale(Vec3::new(POOL_FITS, POOL_FITS, 1.0)),
            ))
            .id();
        commands.entity(rig).add_child(pool);

        // [`cast_shadows`] hands this its sheet and cell each frame; the lean
        // is in the mesh.
        let cast = commands
            .spawn((
                shadow::Silhouette,
                shadow::Shape(quad.clone()),
                shadow::Ink(inks.add(shadow::ShadowMaterial {
                    ink: shadow::ink(),
                    cell: cell_uv(Set::Main, 0),
                    throw: shadow::Lit::default().throw.extend(0.0).extend(0.0),
                    sheet: Handle::default(),
                })),
                Transform::from_xyz(feet.x, feet.y, shadow::SILHOUETTE_Z),
                Visibility::Inherited,
            ))
            .id();
        commands.entity(rig).add_child(cast);
    }
}

/// Feeds each silhouette the body layer's current sheet and cell, so the shadow
/// cannot fall out of step. Body only: stacked inked layers would darken where
/// they overlap.
fn cast_shadows(
    bodies: Query<(&shadow::Lit, &Children), With<MemaoAnim>>,
    rigs: Query<&Children, With<MemaoRig>>,
    layers: Query<(&MemaoLayer, &Sprite)>,
    mut casts: Query<(&shadow::Ink, &mut Visibility), With<shadow::Silhouette>>,
    // Disjoint from `layers` by this filter: both touch `Sprite`.
    mut pools: Query<&mut Sprite, (With<shadow::Pool>, Without<MemaoLayer>)>,
    mut inks: ResMut<Assets<shadow::ShadowMaterial>>,
) {
    let body_layer = LAYERS.iter().position(|layer| layer.folder == "Body");
    for (lit, children) in &bodies {
        for child in children {
            let Ok(stack) = rigs.get(*child) else {
                continue;
            };
            let showing = stack.iter().find_map(|sprite| {
                let (layer, drawn) = layers.get(sprite).ok()?;
                (Some(layer.at) == body_layer).then(|| {
                    (
                        drawn.image.clone(),
                        drawn.texture_atlas.as_ref().map_or(0, |atlas| atlas.index),
                    )
                })
            });

            for sprite in stack {
                // The pool is occlusion, so it tracks the light but never
                // fully vanishes.
                if let Ok(mut drawn) = pools.get_mut(*sprite) {
                    let color = shadow::occlusion(lit.strength);
                    if drawn.color != color {
                        drawn.color = color;
                    }
                    continue;
                }
                let Ok((handle, mut visibility)) = casts.get_mut(*sprite) else {
                    continue;
                };
                // Hidden with no light or no body above it.
                let Some((sheet, cell)) = showing.clone().filter(|_| lit.strength > 0.0) else {
                    visibility.set_if_neq(Visibility::Hidden);
                    continue;
                };
                visibility.set_if_neq(Visibility::Inherited);
                shadow::restyle(
                    &mut inks,
                    &handle.0,
                    Some(sheet),
                    cell_uv(Set::Main, cell),
                    lit,
                );
            }
        }
    }
}

/// Reconciles the sprite stack with the look, only on frames where it changed.
/// Changed layers are rebuilt rather than edited: a new sheet or colour means a
/// load and repaint anyway, which a fresh [`MemaoLayer`] already does.
///
/// A [`bake::Hollow`] figure hangs its body alone, which its shadow and its
/// baked card are read from.
pub fn refit(
    mut commands: Commands,
    art: Res<MemaoArt>,
    assets: Res<AssetServer>,
    mut sheets: ResMut<Kept>,
    painted: Res<Painted>,
    bodies: Query<
        (&Look, &Shown, &Children, Option<&bake::Hollow>),
        (
            With<Character>,
            Or<(Changed<Look>, Changed<Shown>, Changed<bake::Hollow>)>,
        ),
    >,
    rigs: Query<(Entity, Option<&Children>), With<MemaoRig>>,
    worn: Query<&MemaoLayer>,
) {
    for (look, shown, children, hollow) in &bodies {
        let set = shown.0;
        let hangs =
            |at: usize| hollow.is_none_or(|hollow| !hollow.0) || LAYERS[at].folder == "Body";
        for child in children {
            let Ok((rig, hanging)) = rigs.get(*child) else {
                continue;
            };
            let mut kept = [false; LAYERS.len()];
            for sprite in hanging.into_iter().flatten() {
                let Ok(layer) = worn.get(*sprite) else {
                    continue;
                };
                let right = look.pick(layer.at) == Some(layer.pick)
                    && look.paint_at(layer.at) == layer.paint
                    && layer.set == set
                    && hangs(layer.at);
                match right {
                    true => kept[layer.at] = true,
                    false => commands.entity(*sprite).despawn(),
                }
            }

            for (at, layer) in LAYERS.iter().enumerate() {
                let Some(pick) = look.pick(at) else {
                    continue;
                };
                if kept[at] || !set.draws(layer.folder) || !hangs(at) {
                    continue;
                }
                let paint = look.paint_at(at);
                let path = sheet_path(set, layer.folder, pick);
                let (image, raw) = match painted.0.get(&(path.clone(), paint.key())) {
                    Some(baked) => (baked.image.clone(), None),
                    None => {
                        let sheet = sheets.sheet(&assets, path);
                        (sheet.clone(), Some(sheet))
                    }
                };

                // Preload the other sets' sheets so a swing's art is ready
                // before the key; the repaint happens on first draw.
                for other in PLAYED {
                    let path = sheet_path(other, layer.folder, pick);
                    if other != set
                        && other.draws(layer.folder)
                        && !painted.0.contains_key(&(path.clone(), paint.key()))
                    {
                        sheets.sheet(&assets, path);
                    }
                }
                let sprite = commands
                    .spawn((
                        MemaoLayer {
                            at,
                            set,
                            pick,
                            raw,
                            paint,
                        },
                        Sprite {
                            image,
                            texture_atlas: Some(TextureAtlas {
                                layout: art.grid(set).clone(),
                                index: 0,
                            }),
                            ..default()
                        },
                        // Anchored at the feet like everything on the ground.
                        Anchor::BOTTOM_CENTER,
                        STOOD,
                        Transform::from_xyz(0.0, 0.0, layer.z(Facing::Front) as f32 * STACK),
                    ))
                    .id();
                commands.entity(rig).add_child(sprite);
            }
        }
    }
}

/// Sets worth preloading: distinct from [`Set::ALL`] because warming a set no
/// clip plays reads a sheet per layer per figure for nothing.
const PLAYED: [Set; 3] = [Set::Main, Set::Battle, Set::Daily];

/// Every sheet of every set a present figure could wear, kept alive until
/// [`forget_looks`] finds nobody does. Without it a set change despawns the
/// only holders of the old set's images, Bevy frees them, and a four-frame swing
/// ends before its reload does, so it never draws. Only until the sheet is
/// baked in every paint a present figure wears it in, though: from then on the
/// repaints are what a swing draws, and the grey is 1.4 MiB of heap for nothing.
#[derive(Resource, Default)]
pub struct Kept(bevy::platform::collections::HashMap<String, Held>);

impl Kept {
    /// Loads on first request.
    fn sheet(&mut self, assets: &AssetServer, path: String) -> Handle<Image> {
        self.0
            .entry(path)
            .or_insert_with_key(|path| Held::new(grey_sheet(assets, path.clone())))
            .image
            .clone()
    }
}

/// Z between layers of one figure: 1/256 of `FLORA_SORT`, so a 32-deep stack is
/// an eighth of a tile and `player::sort_by_depth` only nudges bodies a little.
/// Much narrower and f32 (~2e-6 steps near z=6) collapses layers onto one value.
pub const STACK: f32 = crate::scenery::flora::FLORA_SORT / 256.0;

const fn deepest() -> u8 {
    let mut deepest = 0;
    let mut at = 0;
    while at < LAYERS.len() {
        if LAYERS[at].front > deepest {
            deepest = LAYERS[at].front;
        }
        if LAYERS[at].side > deepest {
            deepest = LAYERS[at].side;
        }
        if LAYERS[at].back > deepest {
            deepest = LAYERS[at].back;
        }
        at += 1;
    }
    deepest
}

/// A figure's thickness plus one step: the gap `player::sort_by_depth` keeps
/// between bodies.
pub const FIGURE_DEPTH: f32 = (deepest() as f32 + 1.0) * STACK;

/// Which gait a body is *drawn* at, from how fast it is actually going.
///
/// [`Gait`] is intent -- what a player asked for by holding shift -- and it
/// decides how fast the walk rule moves them. What the legs should be doing is
/// a different question, and asking it of the speed is the only form of it
/// that has one answer for every body: nobody holds shift for a companion, and
/// online nobody on this end holds it for anything at all. The same rule then
/// draws a body the server is walking, a body `duty` is walking offline, and
/// our own -- which also stops a player on an empty bar from sprinting on the
/// spot, since `walk` gives them a walk's speed whatever they asked for.
///
/// `was` is the clip already playing, and the mark moves with it: a body whose
/// speed sits near the middle would otherwise flicker between the two.
fn afoot(speed: f32, was: Option<Doing>, speeds: &crate::actor::player::Speeds) -> Gait {
    let middle = (speeds.walk + speeds.run) / 2.0;
    let band = (speeds.run - speeds.walk) * 0.1;
    let mark = match was == Some(Doing::Run) {
        true => middle - band,
        false => middle + band,
    };
    match speed > mark {
        true => Gait::Run,
        false => Gait::Walk,
    }
}

/// Runs ahead of [`refit`] and writes [`Shown`], so a body that falls is drawn
/// from the battle set on that very frame.
fn decide(
    time: Res<Time>,
    browsing: Res<Browsing>,
    speeds: Res<crate::actor::player::Speeds>,
    mut bodies: Query<(
        Entity,
        &Velocity,
        &mut MemaoAnim,
        &mut Facing,
        &mut Shown,
        Option<&Player>,
        Option<&Downed>,
        Option<&Dead>,
        Option<&mut Working>,
        Option<&crate::actor::seat::Seated>,
        Option<&rareicon_world::airdrop::Descent>,
        Option<&stance::Fray>,
        Option<&crate::actor::player::Leaning>,
    )>,
    time_to_stop: Res<Time>,
    mut commands: Commands,
) {
    let now = crate::iso::now();
    for (
        who,
        velocity,
        mut anim,
        mut facing,
        mut shown,
        driven,
        downed,
        dead,
        working,
        seated,
        descent,
        fray,
        leaning,
    ) in &mut bodies
    {
        // A stopped body keeps its facing rather than turning to the camera,
        // unless it leans: pressed against a wall it turns to the wall, and
        // stands, its velocity being what it moved.
        let going = velocity.0;
        let moving = Facing::of(going, *facing);
        let leans = leaning.and_then(|leaning| Facing::of(leaning.0, *facing));
        if let Some(turned) = moving.or(leans) {
            *facing = turned;
        }

        // A swing faces its target, not the way the legs last went.
        let mut swinging = None;
        let mut begun = false;
        if let Some(mut working) = working {
            match working.left.tick(time_to_stop.delta()).just_finished() {
                true => {
                    commands.entity(who).remove::<Working>();
                }
                false => {
                    *facing = working.facing;
                    swinging = Some(working.doing);
                    begun = std::mem::take(&mut working.begun);
                }
            }
        }
        // A sitter faces the way the seat does, not the way it walked up.
        if let Some(seated) = seated {
            *facing = Facing::along(seated.seat.faces, *facing);
        }
        anim.facing = *facing;
        let drawn = afoot(going.length(), anim.doing, &speeds);

        // Dead beats downed beats anything the legs are doing. A trooper come
        // down kneels a moment where it lands, on the downed clip, hurt by
        // nothing.
        let coming = descent.map(|descent| descent.coming(now));
        let doing = match (dead.is_some(), downed.is_some(), swinging) {
            (true, _, _) => Doing::Death,
            (false, true, _) => Doing::Downed,
            _ if coming == Some(rareicon_world::airdrop::Coming::Gliding) => Doing::Glide,
            _ if coming == Some(rareicon_world::airdrop::Coming::Landing) => Doing::Downed,
            (false, false, _) if seated.is_some() => Doing::Sit,
            // A sword swing survives moving (backing off mid-swing); work does
            // not, or the figure chops the air as it walks away.
            (false, false, Some(Doing::Slash)) => Doing::Slash,
            (false, false, Some(work)) if moving.is_none() => work,
            (false, false, _) => match (moving.is_some(), drawn) {
                (false, _) if fray.is_some_and(stance::Fray::guarding) => Doing::Guard,
                (false, _) => Doing::Idle,
                (true, Gait::Run) => Doing::Run,
                (true, Gait::Walk) => Doing::Walk,
            },
        };
        if anim.doing != Some(doing) || (begun && swinging == Some(doing)) {
            anim.doing = Some(doing);
            anim.step = 0;
            anim.timer = Timer::from_seconds(hold_for(doing, Some(&drawn)), TimerMode::Repeating);
        }
        if anim.timer.tick(time.delta()).just_finished() {
            anim.step = anim.step.wrapping_add(1);
        }

        // Via `Shown` so a browsed clip carries its own set.
        let set = anim.clip(driven.is_some(), &browsing).set;
        if shown.0 != set {
            shown.0 = set;
        }
    }
}

impl MemaoAnim {
    /// The browsed clip on the driven figure only; everyone else plays normally.
    fn clip(&self, driven: bool, browsing: &Browsing) -> Clip {
        match (driven, browsing.showing()) {
            (true, Some(browsed)) => browsed,
            _ => clip_for(self.doing.unwrap_or(Doing::Idle), self.facing),
        }
    }
}

fn animate(
    browsing: Res<Browsing>,
    bodies: Query<(Entity, &MemaoAnim, &Facing, Ref<Children>, Option<&Player>)>,
    rigs: Query<Ref<Children>, With<MemaoRig>>,
    mut layers: Query<(&MemaoLayer, &mut Sprite, &mut Transform)>,
    mut posed: Local<bevy::platform::collections::HashMap<Entity, (usize, Facing, bool)>>,
    mut gone: RemovedComponents<MemaoAnim>,
) {
    for body in gone.read() {
        posed.remove(&body);
    }
    for (body, anim, facing, children, driven) in &bodies {
        let lifting = anim.doing == Some(Doing::Pickpocket);
        let step = match lifting {
            true => WATERING[(anim.step % WATERING.len() as u32) as usize],
            false => anim.step,
        };
        let cell = anim.clip(driven.is_some(), &browsing).cell(step);

        // A layer is only ever new under a rig whose children changed.
        let pose = (cell, *facing, lifting);
        let restacked = children.is_changed()
            || children
                .iter()
                .any(|child| rigs.get(child).is_ok_and(|stack| stack.is_changed()));
        if !restacked && posed.get(&body) == Some(&pose) {
            continue;
        }
        posed.insert(body, pose);

        for child in children.iter() {
            let Ok(stack) = rigs.get(child) else {
                continue;
            };
            for sprite in stack.iter() {
                let Ok((layer, mut drawn, mut at)) = layers.get_mut(sprite) else {
                    continue;
                };
                // A can somebody is carrying stays out of the purse: the
                // sheet's first cell is blank.
                let cell = match lifting && LAYERS[layer.at].folder == "Water" {
                    true => 0,
                    false => cell,
                };
                // A written `Transform` re-propagates the whole stack, so a still frame is left alone.
                if drawn
                    .texture_atlas
                    .as_ref()
                    .is_some_and(|atlas| atlas.index != cell)
                    && let Some(atlas) = drawn.texture_atlas.as_mut()
                {
                    atlas.index = cell;
                }
                // Re-sorted: a face is over the hair from the front, under it from behind.
                let z = LAYERS[layer.at].z(*facing) as f32 * STACK;
                if at.translation.z != z {
                    at.translation.z = z;
                }
            }
        }
    }
}

/// The idle is slowed: it only moves the torso (~30 px torso vs 2 px leg per
/// frame) and at walk pace reads as a twitch rather than breathing.
pub(crate) fn hold_for(doing: Doing, gait: Option<&Gait>) -> f32 {
    match (doing, gait) {
        (Doing::Idle, _) => HOLD * 1.8,
        // Slowed so the raise, tip and lower each read, not a flinch.
        (Doing::Drink, _) => HOLD * 2.2,
        // Replayed for a gathering cast's whole duration; faster reads as flicker.
        (Doing::Read, _) => HOLD * 2.0,
        // Slowed so the lowering reads as settling, not a drop.
        (Doing::Sit, _) => HOLD * 1.5,
        // Two frames: any quicker and the weight shift reads as a shiver.
        (Doing::Guard, _) => HOLD * 2.6,
        (_, Some(Gait::Run)) => HOLD * 0.8,
        _ => HOLD,
    }
}

/// A debug clip browser for naming the unidentified rows: [`BROWSER`] toggles
/// it, `N`/`B` step half-rows, `V` changes set, and the driven figure plays
/// the selection. Toggled because the letters are game keys.
#[derive(Resource, Default)]
pub struct Browsing {
    /// Only meaningful while `on`.
    at: Option<Clip>,
    on: bool,
}

impl Browsing {
    pub fn showing(&self) -> Option<Clip> {
        self.at.filter(|_| self.on)
    }
}

/// A function key so a debug tool never sits on a game letter.
const BROWSER: KeyCode = KeyCode::F8;

fn browse(keys: Res<ButtonInput<KeyCode>>, mut browsing: ResMut<Browsing>) {
    if keys.just_pressed(BROWSER) {
        browsing.on = !browsing.on;
        // Forgotten on exit so re-enabling starts at the first clip.
        if !browsing.on {
            browsing.at = None;
        }
        info!(
            "memao: clip browser {}",
            match browsing.on {
                true => "on -- N forward, B back, V next set",
                false => "off",
            }
        );
        return;
    }
    if !browsing.on {
        return;
    }
    let forward = keys.just_pressed(KeyCode::KeyN);
    let back = keys.just_pressed(KeyCode::KeyB);
    let set = keys.just_pressed(KeyCode::KeyV);
    if !forward && !back && !set {
        return;
    }

    let mut clip = browsing.at.unwrap_or(Clip {
        set: Set::Main,
        row: 0,
        column: 0,
        frames: 4,
    });
    if set {
        clip.set = match clip.set {
            Set::Main => Set::Battle,
            Set::Battle => Set::Daily,
            Set::Daily => Set::Main,
        };
        clip.row = 0;
        clip.column = 0;
    }
    // Half a row at a time: a row is often two clips.
    if forward || back {
        let halves = clip.set.rows() * 2;
        let at = clip.row * 2 + clip.column / 4;
        let next = match forward {
            true => (at + 1) % halves,
            false => (at + halves - 1) % halves,
        };
        clip.row = next / 2;
        clip.column = (next % 2) * 4;
    }
    info!(
        "memao: {:?} row {} column {} -- half {} of {}",
        clip.set,
        clip.row,
        clip.column,
        clip.row * 2 + clip.column / 4,
        clip.set.rows() * 2
    );
    browsing.at = Some(clip);
}

pub struct MemaoPlugin;

/// `combat` decides the blow and direction; this decides how it looks. A swing
/// already in the air is not restarted, which would read as a stutter.
pub(crate) fn answer_a_swing(
    mut commands: Commands,
    mut swings: MessageReader<crate::actor::combat::Swung>,
    bodies: Query<(&Facing, Option<&Working>)>,
) {
    for swung in swings.read() {
        let Ok((facing, already)) = bodies.get(swung.who) else {
            continue;
        };
        // A swing cuts in over the end of the last one: the clip outlasts
        // the cooldown, and a blow thrown in that gap was drawn as nothing.
        // Work and a drink are not cut short by it.
        if already.is_some_and(|working| working.doing != Doing::Slash) {
            continue;
        }
        commands
            .entity(swung.who)
            .insert(Working::slashing(Facing::along(swung.toward, *facing)));
    }
}

/// A gathering cast is read for its whole duration: the clip replays because
/// `decide` removes [`Working`] when it ends and the next frame puts it back.
/// An instant spell has no [`Gathering`], so it is caught off [`Woven`] once.
/// Moving stops the reading via `decide`, matching `spell::break_off`.
fn read_the_rune(
    mut commands: Commands,
    mut woven: MessageReader<crate::actor::spell::Woven>,
    // `Without<Working>` makes this a replay, not a per-frame restart stuck on
    // the first cell.
    gathering: Query<
        (Entity, &Facing, &crate::actor::spell::Gathering),
        (Without<Working>, Without<Dead>),
    >,
    bodies: Query<(&Facing, Option<&Working>)>,
    mut looks: Query<&mut Look>,
) {
    // The rune stays on, like the drink vessel (`drink::swallow`): the layer
    // draws nothing outside the reading, and removing it would force a refit.
    let mut hand = |who: Entity, form: crate::actor::spell::Form| {
        let Ok(mut look) = looks.get_mut(who) else {
            return;
        };
        let sheet = form.sheet();
        if look.showing("Read") != Some(sheet) {
            *look = look.clone().wearing("Read", sheet);
        }
    };

    for (who, facing, casting) in &gathering {
        hand(who, casting.spell.form());
        commands.entity(who).insert(Working::reading(*facing));
    }

    for cast in woven.read() {
        // For a gathered spell `Woven` marks the end; restarting here would
        // replay the clip after it went off.
        if cast.spell.gathering() > 0.0 {
            continue;
        }
        let Ok((facing, already)) = bodies.get(cast.who) else {
            continue;
        };
        // As in `answer_a_swing`, do not restart a clip already playing.
        if already.is_some() {
            continue;
        }
        let facing = *facing;
        // A wand is swung as a sword is, and no rune comes out for it.
        if cast.spell.wielded() {
            commands
                .entity(cast.who)
                .insert(Working::slashing(Facing::along(cast.toward, facing)));
            continue;
        }
        hand(cast.who, cast.spell.form());
        commands.entity(cast.who).insert(Working::reading(facing));
    }
}

/// Holds the feet still for a swing, party included (keyed on [`Working`], not
/// `combat::Swinging`), so a blow cannot be walked out of.
///
/// Not for [`Doing::Read`]: `spell::break_off` reads [`Velocity`] later, in
/// `Simulate`, to cancel a cast on movement. Zeroing it here made gathering
/// casts impossible to walk out of.
fn planted(mut swinging: Query<(&mut Velocity, &Working)>) {
    for (mut velocity, working) in &mut swinging {
        if working.doing == Doing::Read {
            continue;
        }
        // Guarded to avoid triggering change detection every frame.
        if velocity.0 != Vec2::ZERO {
            velocity.0 = Vec2::ZERO;
        }
    }
}

impl Plugin for MemaoPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(bake::BakePlugin)
            .init_resource::<Browsing>()
            .init_resource::<Painted>()
            .init_resource::<Baking>()
            .init_resource::<Sweeping>()
            .init_resource::<Kept>()
            .add_systems(Startup, cut_the_grids)
            .add_systems(Update, browse.in_set(GameSet::Input))
            // Same frame as the key press.
            .add_systems(
                Update,
                answer_a_swing
                    .after(crate::actor::combat::swing)
                    .in_set(GameSet::Input),
            )
            // In `Present`, so it sees the `Gathering` this frame's cast put on.
            .add_systems(Update, read_the_rune.in_set(GameSet::Present))
            .add_systems(
                Update,
                (
                    recoil::jolt,
                    recoil::come_back,
                    stance::engage,
                    stance::sway,
                )
                    .chain()
                    .in_set(GameSet::Present),
            )
            // After everything that sets a body's velocity, before
            // `apply_velocity` in `Movement`.
            .add_systems(
                Update,
                planted
                    .after(answer_a_swing)
                    .after(crate::actor::duty::march)
                    .after(crate::actor::player::read_input)
                    .in_set(GameSet::Input),
            )
            .add_systems(
                Update,
                // A figure spawned this frame is dressed, fitted and drawn on it.
                (
                    dress,
                    // Before `refit`, so a set change lands the same frame.
                    decide,
                    refit,
                    repaint,
                    paint_icons,
                    forget_looks,
                    animate,
                    // `?bake=0` draws every figure from its layers, to tell a
                    // phone's GPU mishandling the baked pages from the rest.
                    bake::bake.run_if(|| crate::dev::asked("bake").as_deref() != Some("0")),
                    cast_shadows,
                )
                    .chain()
                    .in_set(GameSet::Present)
                    .run_if(resource_exists::<MemaoArt>),
            );
        #[cfg(feature = "dev")]
        app.add_systems(Update, resheet.before(repaint).in_set(GameSet::Present));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(set: Set, folder: &str, pick: u16) -> Option<image::RgbaImage> {
        let art = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join(sheet_path(set, folder, pick));
        image::open(art).ok().map(|sheet| sheet.to_rgba8())
    }

    #[test]
    fn the_figure_is_drawn_in_greys() {
        // What a character is made of must stay grey or tones cannot reach it.
        // The pack's coloured sheets are covered by
        // `a_sheet_with_its_own_colours_keeps_them`.
        for (folder, pick) in [
            ("Body", 1),
            ("Head", 1),
            ("HairA", 1),
            ("TopA", 1),
            ("Eyes", 1),
        ] {
            let Some(sheet) = sheet(Set::Main, folder, pick) else {
                continue;
            };
            for pixel in sheet.pixels() {
                let [r, g, b, a] = pixel.0;
                if a == 0 {
                    continue;
                }
                assert!(
                    r == g && g == b,
                    "{folder} has a pixel of {r:02x}{g:02x}{b:02x}, which is \
                     a colour rather than a grey"
                );
            }
        }
    }

    #[test]
    fn a_sheet_with_its_own_colours_keeps_them() {
        let dye = CLOTHS[0];
        let hilt = [96, 57, 4, 255];
        assert_eq!(dye.repaint(hilt), hilt, "the hilt took the blade's colour");

        // Greys must still take the dye, or repainting was switched off.
        let grey = [0x80, 0x80, 0x80, 255];
        assert_eq!(
            dye.repaint(grey),
            [dye.mid[0], dye.mid[1], dye.mid[2], 255],
            "nothing is being repainted at all any more"
        );
    }

    #[test]
    fn every_grey_in_the_pack_lands_in_a_bucket_that_is_not_the_outline() {
        // Brightness buckets paint any stray grey something; none may be dark
        // enough to be mistaken for the outline.
        let mut seen = std::collections::BTreeSet::new();
        for folder in ["Body", "Head", "HairA", "TopA", "Eyes", "BottomA"] {
            let Some(sheet) = sheet(Set::Main, folder, 1) else {
                continue;
            };
            for pixel in sheet.pixels() {
                if pixel.0[3] > 0 {
                    seen.insert(pixel.0[0]);
                }
            }
        }
        if seen.is_empty() {
            return;
        }
        // Black is the outline and is meant to stay black.
        let greys: Vec<u8> = seen.iter().copied().filter(|grey| *grey > 0).collect();
        for grey in greys {
            assert!(
                grey >= OUTLINE,
                "{grey:02x} is drawn in the pack and is dark enough to be \
                 taken for an outline"
            );
        }
    }

    /// The async repaint must be collected and cached, or a figure stays grey
    /// while every frame starts another bake.
    #[test]
    fn a_repaint_that_left_the_frame_still_comes_back() {
        use bevy::image::Image;
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

        let mut images = Assets::<Image>::default();
        // A mid grey to be painted and a transparent pixel to be left alone.
        let raw = images.add(Image::new(
            Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            vec![0x80, 0x80, 0x80, 0xff, 0x11, 0x22, 0x33, 0x00],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        ));

        let paint = Paint::of(SKINS[0]);
        let mut painted = Painted::default();
        let mut baking = Baking::default();

        // Sleep between polls: `bevy_tasker` spawns its pool on first use, so
        // bare spins can lose the race, and spinning starves the rest of the
        // suite. Two seconds is a failure ceiling; it takes milliseconds.
        let mut handle = None;
        for _ in 0..2_000 {
            match painted_handle(
                &mut painted,
                &mut baking,
                &mut images,
                "grey.png",
                &raw,
                paint,
            ) {
                Baked::Ready(ready) => {
                    handle = Some(ready);
                    break;
                }
                Baked::Waiting => {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                    continue;
                }
                Baked::Unreadable => panic!("a plain rgba sheet was called unreadable"),
            }
        }
        let handle = handle.expect("the repaint never came back");

        let done = images.get(&handle).expect("the painted sheet is not there");
        let data = done.data.as_ref().expect("the painted sheet has no pixels");
        assert_eq!(
            &data[..4],
            &paint.repaint([0x80, 0x80, 0x80, 0xff]),
            "the grey did not take the paint"
        );
        assert_eq!(
            &data[4..],
            &[0x11, 0x22, 0x33, 0x00],
            "a transparent pixel was touched"
        );

        assert!(baking.0.is_empty(), "a finished job was left in the map");
        assert!(
            matches!(
                painted_handle(
                    &mut painted,
                    &mut baking,
                    &mut images,
                    "grey.png",
                    &raw,
                    paint
                ),
                Baked::Ready(_)
            ),
            "the second ask walked the sheet again"
        );
    }

    /// Cropping before painting must draw exactly what cropping the whole
    /// painted sheet did, and an empty cell must stay empty.
    #[test]
    fn an_icon_is_the_same_square_of_the_sheet_painted_on_its_own() {
        let (width, height) = (COLUMNS * CELL.x, 2 * CELL.y);
        let mut data = vec![0u8; (width * height * 4) as usize];
        // A grey smudge with an outline pixel, in the second cell.
        for (x, y, grey) in [
            (60, 10, 0x80),
            (61, 10, 0x90),
            (60, 11, 0x40),
            (70, 30, 0x20),
        ] {
            let at = ((y * width + x) * 4) as usize;
            data[at..at + 4].copy_from_slice(&[grey, grey, grey, 0xff]);
        }
        let sheet = Image::new(
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data.clone(),
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::MAIN_WORLD,
        );
        let paint = Paint::of(SKINS[0]);

        let icon = icon_image(&sheet, 1, paint).expect("a plain rgba sheet was unreadable");
        let rect = framed_in(&data, width, height, 1).expect("the smudge was not found");
        let whole = repaint_bytes(data.clone(), paint);
        let side = rect.width() as u32;
        let mut expected = Vec::new();
        for y in rect.min.y as u32..rect.min.y as u32 + side {
            let at = ((y * width + rect.min.x as u32) * 4) as usize;
            expected.extend_from_slice(&whole[at..at + (side * 4) as usize]);
        }
        assert_eq!(
            icon.size(),
            UVec2::splat(side),
            "the icon is not the framed square"
        );
        assert_eq!(
            icon.data.as_deref(),
            Some(expected.as_slice()),
            "the icon differs from the same square of the painted sheet"
        );

        let empty = icon_image(&sheet, 0, paint).expect("a plain rgba sheet was unreadable");
        assert_eq!(empty.size(), UVec2::ONE);
        assert_eq!(
            empty.data.as_deref(),
            Some(&[0u8; 4][..]),
            "an empty cell drew something"
        );
    }

    #[test]
    fn repainting_leaves_a_hole_alone_and_inks_the_outline() {
        let tone = SKINS[0];
        assert_eq!(tone.repaint([0xff, 0xff, 0xff, 0]), [0xff, 0xff, 0xff, 0]);
        // See [`Tone::outline`].
        assert_eq!(&tone.repaint([0, 0, 0, 255])[..3], &tone.outline()[..]);
    }

    #[test]
    fn both_of_the_packs_ramps_come_out_as_three_steps() {
        // Both ramps must land on the same three steps.
        let tone = SKINS[2];
        for (dark, mid) in [(0x54, 0xaa), (0x40, 0x80)] {
            assert_eq!(&tone.repaint([dark, dark, dark, 255])[..3], &tone.shade);
            assert_eq!(&tone.repaint([mid, mid, mid, 255])[..3], &tone.mid);
        }
        assert_eq!(&tone.repaint([0xff, 0xff, 0xff, 255])[..3], &tone.light);
    }

    #[test]
    fn a_seed_is_always_the_same_person() {
        let once = Look::nth(7);
        let again = Look::nth(7);
        for role in Role::ALL {
            assert_eq!(once.tone(role), again.tone(role));
        }
        assert_eq!(once.picks, again.picks);
    }

    /// A cell is mostly empty, which is what made icons tiny.
    #[test]
    fn an_icon_is_cropped_to_what_is_drawn() {
        let Some(sheet) = sheet(Set::Main, "Gloves", 1) else {
            return;
        };
        let (w, h) = (sheet.width(), sheet.height());
        let found = framed_in(sheet.as_raw(), w, h, 0).expect("the gloves are drawn");

        let side = found.width();
        assert_eq!(side, found.height(), "a crop that is not square stretches");
        assert!(
            side < CELL.x as f32 * 0.75,
            "cropped to {side} of a {} cell, which is barely a crop",
            CELL.x
        );

        let mut drawn = None;
        for y in 0..CELL.y {
            for x in 0..CELL.x {
                if sheet.get_pixel(x, y).0[3] > 0 {
                    let (lo, hi): &mut (UVec2, UVec2) =
                        drawn.get_or_insert((UVec2::new(x, y), UVec2::new(x, y)));
                    *lo = lo.min(UVec2::new(x, y));
                    *hi = hi.max(UVec2::new(x, y));
                }
            }
        }
        let (lo, hi) = drawn.expect("the gloves are drawn");
        assert!(
            found.min.x <= lo.x as f32
                && found.min.y <= lo.y as f32
                && found.max.x > hi.x as f32
                && found.max.y > hi.y as f32,
            "the crop {found:?} cuts off part of the glove at {lo:?}..{hi:?}"
        );
    }

    #[test]
    fn an_empty_cell_has_nothing_to_crop_to() {
        // The blank `_000` sheet.
        assert_eq!(framed_in(&[0u8; 48 * 48 * 4], 48, 48, 0), None);
    }

    /// `Drink` is empty until cell twelve, so cell nought would be a blank icon.
    #[test]
    fn a_held_thing_is_cropped_from_the_frame_it_is_drawn_on() {
        let Some(sheet) = sheet(Set::Daily, "Drink", 1) else {
            return;
        };
        let (w, h) = (sheet.width(), sheet.height());

        assert_eq!(
            framed_in(sheet.as_raw(), w, h, 0),
            None,
            "the drink layer draws on its first cell after all"
        );

        // Returned in sheet coordinates, so it must sit inside cell twelve.
        let found = framed_in(sheet.as_raw(), w, h, 12).expect("the vessel is drawn");
        let (ox, oy) = ((12 % COLUMNS) * CELL.x, (12 / COLUMNS) * CELL.y);
        assert!(
            found.min.x >= ox as f32
                && found.min.y >= oy as f32
                && found.max.x <= (ox + CELL.x) as f32
                && found.max.y <= (oy + CELL.y) as f32,
            "the crop {found:?} is not inside cell twelve at {ox},{oy}"
        );
        assert_eq!(
            found.width(),
            found.height(),
            "a crop that is not square stretches"
        );
    }

    #[test]
    fn standing_still_is_slower_than_walking() {
        // The idle is a breath and twitches at walk pace.
        let idle = hold_for(Doing::Idle, None);
        let walk = hold_for(Doing::Walk, None);
        let run = hold_for(Doing::Run, Some(&Gait::Run));
        assert!(idle > walk, "the idle is played as fast as the walk");
        assert!(run < walk, "a run is no quicker on its feet than a walk");
    }

    #[test]
    fn the_idle_stands_still_on_purpose() {
        // Reads as a bug and is not: the pack draws the idle with legs planted.
        let Some(sheet) = sheet(Set::Main, "Body", 1) else {
            return;
        };
        fn cell(sheet: &image::RgbaImage, at: u32) -> Vec<[u8; 4]> {
            let (row, column) = (at / COLUMNS, at % COLUMNS);
            (0..CELL.y)
                .flat_map(|y| {
                    (0..CELL.x)
                        .map(move |x| (x, y))
                        .collect::<Vec<_>>()
                        .into_iter()
                })
                .map(|(x, y)| sheet.get_pixel(column * CELL.x + x, row * CELL.y + y).0)
                .collect()
        }
        let changed = |a: u32, b: u32, from: u32| {
            cell(&sheet, a)
                .into_iter()
                .zip(cell(&sheet, b))
                .enumerate()
                .filter(|(at, (one, other))| *at as u32 / CELL.x >= from && one != other)
                .count()
        };
        // Below the knee against the whole cell, first two front idle frames.
        let legs = changed(0, 1, 30);
        let whole = changed(0, 1, 0);
        assert!(
            legs * 4 < whole,
            "the idle moves its legs after all -- {legs} of {whole} changed \
             pixels are below the knee, so something else is wrong"
        );
    }

    /// On eye sheets `0x00` is the sclera; the white is the artist's own value.
    #[test]
    fn the_black_in_an_eye_comes_out_white() {
        let look = Look::plain().painted(Role::Eyes, 0);
        let at = LAYERS
            .iter()
            .position(|layer| layer.folder == "Eyes")
            .expect("the pack has an eye layer");
        let paint = look.paint_at(at);
        let eye = look.tone(Role::Eyes);

        assert_eq!(
            &paint.repaint([0, 0, 0, 255])[..3],
            &EYE_WHITE[..],
            "the white of the eye is still a black hole"
        );
        assert_eq!(&paint.repaint([0x40, 0x40, 0x40, 255])[..3], &eye.shade[..]);
        assert_eq!(&paint.repaint([0x80, 0x80, 0x80, 255])[..3], &eye.mid[..]);
        assert_eq!(&paint.repaint([0xff, 0xff, 0xff, 255])[..3], &eye.light[..]);
    }

    #[test]
    fn nothing_is_left_pure_black() {
        // The artist's finished characters contain no pure black.
        let look = Look::plain();
        let black = [0, 0, 0, 255];
        for (at, layer) in LAYERS.iter().enumerate() {
            assert_ne!(
                look.paint_at(at).repaint(black),
                black,
                "{} is still outlined in black",
                layer.folder
            );
        }
    }

    /// Outlines come from a table because no flat fraction of the shade fits.
    #[test]
    fn a_skin_is_lined_the_way_the_artist_lined_it() {
        let fair = SKINS[0];
        assert_eq!(fair.shade, [233, 154, 122]);
        assert_eq!(fair.outline, [108, 63, 42]);

        // It would need about .46 of the red and .34 of the blue.
        let flat = |by: f32| fair.shade.map(|step| (step as f32 * by) as u8);
        for by in [0.4, 0.5, 0.6] {
            assert_ne!(
                flat(by),
                fair.outline,
                "a flat {by} of the shade would have done after all"
            );
        }
    }

    #[test]
    fn every_skin_is_a_ramp_that_climbs() {
        // One step out of order is a face lit from the wrong side.
        for skin in SKINS.iter().chain(&GOBLIN_SKINS) {
            let bright = |step: [u8; 3]| step.iter().map(|v| *v as u32).sum::<u32>();
            let steps = [skin.outline, skin.shade, skin.mid, skin.light];
            for pair in steps.windows(2) {
                assert!(
                    bright(pair[0]) < bright(pair[1]),
                    "{:?} is not darker than {:?}",
                    pair[0],
                    pair[1]
                );
            }
        }
    }

    #[test]
    fn an_outline_is_darker_than_what_it_goes_round() {
        for tone in SKINS
            .iter()
            .chain(&GOBLIN_SKINS)
            .chain(&HAIRS)
            .chain(&CLOTHS)
        {
            let line = tone.outline();
            let shade: u32 = tone.shade.iter().map(|step| *step as u32).sum();
            let inked: u32 = line.iter().map(|step| *step as u32).sum();
            assert!(inked < shade, "{line:?} is no darker than {:?}", tone.shade);
            assert!(inked > 0, "{:?} is outlined in black", tone.shade);
        }
    }

    #[test]
    fn a_goblin_is_never_given_a_human_face() {
        let goblin = KINS.iter().position(|kin| kin.ears == GOBLIN).unwrap();
        for choice in 0..SKINS.len() * GOBLIN_SKINS.len() {
            let skin = Look::plain()
                .born(goblin)
                .painted(Role::Skin, choice)
                .tone(Role::Skin);
            assert!(GOBLIN_SKINS.contains(&skin), "skin {choice} is {skin:?}");
            assert!(!SKINS.contains(&skin));
        }
    }

    #[test]
    fn an_iris_is_dark_enough_to_be_one() {
        // The artist's irises are all this dark.
        for iris in IRISES {
            let brightest = iris.light.iter().map(|step| *step as u32).sum::<u32>();
            assert!(
                brightest < 3 * 160,
                "an iris ends at {:?}, which is brighter than any of the \
                 artist's own",
                iris.light
            );
        }
    }

    #[test]
    fn two_paints_do_not_share_a_baked_sheet() {
        // An eye and a shirt in one tone differ only in the outline.
        assert_ne!(Paint::eye(IRISES[0]).key(), Paint::of(IRISES[0]).key());
        assert_ne!(Paint::of(SKINS[0]).key(), Paint::of(SKINS[1]).key());
    }

    /// The bright pixels sit by the nose in every variant: a catchlight, not an
    /// iris, or the whole pack would be cross-eyed.
    #[test]
    fn the_bright_pixels_of_an_eye_are_in_its_inner_corner() {
        let middle = (CELL.x - 1) as f32 / 2.0;
        for pick in 1..=4 {
            let Some(sheet) = sheet(Set::Main, "Eyes", pick) else {
                return;
            };
            let mut left = Vec::new();
            let mut right = Vec::new();
            for y in 0..CELL.y {
                for x in 0..CELL.x {
                    let [grey, _, _, alpha] = sheet.get_pixel(x, y).0;
                    if alpha == 0 || grey < MID_UNTIL {
                        continue;
                    }
                    match (x as f32) < middle {
                        true => left.push(x as f32),
                        false => right.push(x as f32),
                    }
                }
            }
            let mean = |xs: &[f32]| xs.iter().sum::<f32>() / xs.len() as f32;
            assert!(
                !left.is_empty() && !right.is_empty(),
                "eyes {pick} has no catchlight to place"
            );
            assert!(
                (middle - mean(&left)) < 2.5 && (mean(&right) - middle) < 2.5,
                "eyes {pick} puts its bright pixels at {} and {}, which is \
                 not the inner corner",
                mean(&left),
                mean(&right)
            );
        }
    }

    #[test]
    fn a_shirt_is_all_shirt() {
        // Only the eye sheet mixes in another role's colour.
        let look = Look::plain();
        for (at, layer) in LAYERS.iter().enumerate() {
            if layer.folder == "Eyes" {
                continue;
            }
            let paint = look.paint_at(at);
            assert_eq!(
                paint,
                Paint::of(look.tone(Role::of(layer.folder))),
                "{} is painted out of two tables",
                layer.folder
            );
        }
    }

    #[test]
    fn a_crowd_is_not_all_one_pair_of_eyes() {
        let eyes: std::collections::BTreeSet<Option<u16>> =
            (0..12).map(|who| Look::nth(who).showing("Eyes")).collect();
        assert!(
            eyes.len() > 3,
            "twelve people between them have {} pairs of eyes",
            eyes.len()
        );
        assert!(
            eyes.iter().all(|pick| pick.is_some_and(|pick| pick >= 1)),
            "somebody was born without eyes"
        );
    }

    #[test]
    fn two_seeds_are_two_people() {
        // Checks the strides in `nth` actually spread the roles.
        let differ = (0..8)
            .filter(|who| {
                let a = Look::nth(*who);
                let b = Look::nth(who + 1);
                Role::ALL.iter().any(|role| a.tone(*role) != b.tone(*role))
            })
            .count();
        assert!(
            differ >= 7,
            "only {differ} of eight neighbouring seeds differ"
        );
    }

    /// Joins `docs/itemdb` runes to the `Read` sheets. Sheet 0 is the empty
    /// "holding nothing" sheet, so it is not an answer.
    #[test]
    fn every_rune_is_a_sheet_the_pack_can_draw() {
        use crate::actor::spell::SPELLS;

        for spell in SPELLS {
            let pick = spell.form().sheet();
            assert!(pick >= 1, "{} is read out of the empty sheet", spell.name());
            if sheet(Set::Daily, "Read", pick).is_none()
                && std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("assets/memao/Daily Life")
                    .exists()
            {
                panic!(
                    "{} is read out of a {} on Read/{pick}, which the pack does not have",
                    spell.name(),
                    spell.form().name()
                );
            }
        }
    }

    #[test]
    fn nobody_is_dressed_in_a_file_the_pack_does_not_have() {
        // The style counts are hard-coded, so they can drift past the pack.
        for who in 0..64 {
            let look = Look::nth(who);
            for (at, layer) in LAYERS.iter().enumerate() {
                let Some(pick) = look.pick(at) else {
                    continue;
                };
                assert!(pick >= 1, "{} asked for file {pick}", layer.folder);
                if sheet(Set::Main, layer.folder, pick).is_none()
                    && std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("assets/memao/Main")
                        .exists()
                {
                    panic!(
                        "seed {who} wears {}/{pick}, which the pack does not have",
                        layer.folder
                    );
                }
            }
        }
    }

    #[test]
    fn a_figure_is_stacked_in_a_different_order_from_behind() {
        let face = LAYERS.iter().find(|layer| layer.folder == "Face").unwrap();
        let head = LAYERS.iter().find(|layer| layer.folder == "Head").unwrap();
        assert!(face.front > head.front, "a face is behind its own head");
        assert!(
            face.back < head.back,
            "a face is drawn on the back of a head"
        );
    }

    #[test]
    fn every_layer_has_somewhere_to_be_from_every_side() {
        // Transcribed by hand; a zero would draw the layer under the body.
        for layer in &LAYERS {
            for facing in [Facing::Front, Facing::Back, Facing::Right, Facing::Left] {
                assert!(
                    layer.z(facing) > 0,
                    "{} has no place in the stack from {facing:?}",
                    layer.folder
                );
            }
        }
    }

    #[test]
    fn the_stack_is_thinner_than_the_gap_between_two_bodies() {
        // Otherwise one figure's hat draws in front of the person ahead.
        let deepest = LAYERS
            .iter()
            .map(|layer| layer.front.max(layer.back).max(layer.side))
            .max()
            .unwrap_or(0);
        let thickness = deepest as f32 * STACK;
        assert!(
            thickness < crate::scenery::flora::FLORA_SORT,
            "a figure is {thickness} deep and two bodies a tile apart are \
             only {} apart, so one figure's layers reach through another",
            crate::scenery::flora::FLORA_SORT
        );
    }

    #[test]
    fn each_side_has_its_own_drawing() {
        assert_ne!(
            clip_for(Doing::Walk, Facing::Left),
            clip_for(Doing::Walk, Facing::Right)
        );
        assert_ne!(
            clip_for(Doing::Run, Facing::Left),
            clip_for(Doing::Run, Facing::Right)
        );
    }

    #[test]
    fn every_doing_is_drawn_from_every_side() {
        // A missing pair falls back to the front idle and reads as freezing.
        for doing in [
            Doing::Idle,
            Doing::Walk,
            Doing::Run,
            Doing::Glide,
            Doing::Guard,
        ] {
            for facing in [Facing::Front, Facing::Back, Facing::Left, Facing::Right] {
                let found = CLIPS
                    .iter()
                    .filter(|(what, from, _)| *what == doing && *from == facing)
                    .count();
                assert_eq!(found, 1, "{doing:?} from the {facing:?} has {found} clips");
            }
        }
    }

    #[test]
    fn no_two_clips_are_the_same_frames() {
        // Overlap means a clip was read wrong. The set is part of the key: Main
        // and Battle share row/column coordinates.
        for (a, (_, _, one)) in CLIPS.iter().enumerate() {
            for (_, _, other) in CLIPS.iter().skip(a + 1) {
                assert_ne!(
                    (one.set, one.row, one.column),
                    (other.set, other.row, other.column),
                    "two clips start at {:?} row {} column {}",
                    one.set,
                    one.row,
                    one.column
                );
            }
        }
    }

    #[test]
    fn the_walks_and_runs_read_the_cells_they_were_measured_at() {
        // Six frames per direction laid end to end, as measured off `Face`.
        let cell_of = |clip: Clip| clip.row * COLUMNS + clip.column;
        for (doing, first_row) in [(Doing::Walk, 2), (Doing::Run, 5)] {
            let start = first_row * COLUMNS;
            for (at, facing) in [
                (0, Facing::Front),
                (6, Facing::Back),
                (12, Facing::Left),
                (18, Facing::Right),
            ] {
                let clip = clip_for(doing, facing);
                assert_eq!(
                    cell_of(clip),
                    start + at,
                    "{doing:?} from the {facing:?} starts in the wrong place"
                );
                assert_eq!(clip.frames, 6, "{doing:?} is not six frames long");
            }
        }
    }

    /// The way across the ground that is drawn going `screen` way: facing is
    /// a rule about the screen.
    fn drawn(screen: Vec2) -> Vec2 {
        crate::actor::camera::VIEW.ground(Vec2::new(screen.x, screen.y / crate::iso::squash()))
    }

    #[test]
    fn a_body_going_nowhere_is_looking_nowhere_in_particular() {
        let of = |x: f32, y: f32| Facing::of(drawn(Vec2::new(x, y)), Facing::Front);
        assert_eq!(Facing::of(Vec2::ZERO, Facing::Front), None);
        assert_eq!(of(0.0, -5.0), Some(Facing::Front));
        assert_eq!(of(0.0, 5.0), Some(Facing::Back));
        assert_eq!(of(-5.0, 0.0), Some(Facing::Left));
        assert_eq!(of(5.0, 0.0), Some(Facing::Right));
    }

    #[test]
    fn a_diagonal_is_drawn_in_profile() {
        for (x, y, want) in [
            (4.0, -4.0, Facing::Right),
            (-4.0, -4.0, Facing::Left),
            (4.0, 4.0, Facing::Right),
            (-4.0, 4.0, Facing::Left),
        ] {
            for was in [Facing::Front, Facing::Back, Facing::Left, Facing::Right] {
                assert_eq!(
                    Facing::of(drawn(Vec2::new(x, y)), was),
                    Some(want),
                    "moving ({x}, {y}) while facing {was:?}"
                );
            }
        }
    }

    /// Every body that strikes turns by this, offline and online. A creature
    /// once turned by the ground's own axes, and on the diamond a slime biting
    /// somebody due north of it, up and to the right on the screen, showed
    /// them its back.
    #[test]
    fn a_blow_is_turned_to_where_its_aim_is_drawn() {
        use crate::actor::camera::from_screen;
        for (screen, want) in [
            (Vec2::NEG_Y, Facing::Front),
            (Vec2::Y, Facing::Back),
            (Vec2::NEG_X, Facing::Left),
            (Vec2::X, Facing::Right),
        ] {
            for was in [Facing::Front, Facing::Back, Facing::Left, Facing::Right] {
                assert_eq!(Facing::along(from_screen(screen), was), want, "{screen:?}");
            }
        }
        for (ground, want) in [
            (Vec2::Y, Facing::Right),
            (Vec2::X, Facing::Right),
            (Vec2::NEG_Y, Facing::Left),
            (Vec2::NEG_X, Facing::Left),
        ] {
            assert_eq!(Facing::along(ground, Facing::Front), want, "{ground:?}");
        }
        assert_eq!(Facing::along(Vec2::ZERO, Facing::Back), Facing::Back);
    }

    #[test]
    fn the_boundary_has_a_buffer() {
        let between = Vec2::new(1.0, -2.0);
        assert!(
            between.y.abs() < between.x.abs() * SQUARE_ON
                && between.y.abs() > between.x.abs() * STAYS_SQUARE,
            "the sample is not actually between the two thresholds"
        );
        assert_eq!(
            Facing::of(drawn(between), Facing::Front),
            Some(Facing::Front)
        );
        assert_eq!(
            Facing::of(drawn(between), Facing::Right),
            Some(Facing::Right)
        );
    }

    #[test]
    fn a_clip_runs_round_rather_than_off_the_end_of_its_row() {
        // `step` counts up forever; the clip must wrap within its row.
        let clip = Clip {
            set: Set::Main,
            row: 3,
            column: 4,
            frames: 4,
        };
        assert_eq!(clip.cell(0), clip.cell(4));
        for step in 0..12 {
            let cell = clip.cell(step) as u32;
            assert!(
                cell >= clip.row * COLUMNS + clip.column
                    && cell < clip.row * COLUMNS + clip.column + clip.frames,
                "step {step} reads cell {cell}, which is outside its clip"
            );
        }
    }

    #[test]
    fn a_look_is_what_it_was_dressed_in() {
        let look = Look::plain().wearing("TopA", 3);
        let top = LAYERS.iter().position(|l| l.folder == "TopA").unwrap();
        let body = LAYERS.iter().position(|l| l.folder == "Body").unwrap();
        let hat = LAYERS
            .iter()
            .position(|l| l.folder == "AccessoryB")
            .unwrap();
        assert_eq!(look.pick(top), Some(3));
        assert_eq!(look.pick(body), Some(1), "a plain figure has no body");
        assert_eq!(look.pick(hat), None, "a plain figure came with a hat on");
    }

    #[test]
    fn a_layer_this_pack_does_not_draw_is_ignored_rather_than_refused() {
        // The three sets do not all draw the same layers.
        let look = Look::bare().wearing("Nonesuch", 2);
        assert!(look.picks.iter().all(|pick| pick.is_none()));
    }

    #[test]
    fn sheets_are_named_the_way_the_pack_names_them() {
        assert_eq!(
            sheet_path(Set::Main, "Body", 1),
            "memao/Main/Body/body_001.png"
        );
        assert_eq!(
            sheet_path(Set::Daily, "HairA", 12),
            "memao/Daily Life/HairA/haira_012.png"
        );
    }

    /// Two eyes, one, or none: square on, profile, or facing away.
    fn eye_pixels(sheet: &image::RgbaImage, cell: usize) -> usize {
        let (col, row) = (cell as u32 % COLUMNS, cell as u32 / COLUMNS);
        (0..CELL.x)
            .flat_map(|x| (0..CELL.y).map(move |y| (x, y)))
            .filter(|(x, y)| sheet.get_pixel(col * CELL.x + x, row * CELL.y + y)[3] > 0)
            .count()
    }

    /// Mean x of the eye pixels from cell centre; negative is left.
    fn eye_offset(sheet: &image::RgbaImage, cell: usize) -> f32 {
        let (col, row) = (cell as u32 % COLUMNS, cell as u32 / COLUMNS);
        let drawn: Vec<u32> = (0..CELL.x)
            .flat_map(|x| (0..CELL.y).map(move |y| (x, y)))
            .filter(|(x, y)| sheet.get_pixel(col * CELL.x + x, row * CELL.y + y)[3] > 0)
            .map(|(x, _)| x)
            .collect();
        match drawn.is_empty() {
            true => 0.0,
            false => drawn.iter().sum::<u32>() as f32 / drawn.len() as f32 - CELL.x as f32 / 2.0,
        }
    }

    fn drawn_cells(sheet: &image::RgbaImage) -> Vec<usize> {
        let rows = sheet.height() / CELL.y;
        (0..(COLUMNS * rows) as usize)
            .filter(|cell| {
                let (col, row) = (*cell as u32 % COLUMNS, *cell as u32 / COLUMNS);
                (0..CELL.x).any(|x| {
                    (0..CELL.y).any(|y| sheet.get_pixel(col * CELL.x + x, row * CELL.y + y)[3] > 0)
                })
            })
            .collect()
    }

    #[test]
    fn a_swing_is_played_where_its_tool_is_drawn() {
        // Every tool cell must belong to the clip; not the reverse, because the
        // artist drew nothing on frames where the axe passes behind the body.
        for (doing, pair) in [
            (Doing::Chop, ["ChopA", "ChopB"]),
            (Doing::Strike, ["StrikeA", "StrikeB"]),
        ] {
            let mut has = Vec::new();
            for folder in pair {
                let Some(tool) = sheet(Set::Main, folder, 1) else {
                    return;
                };
                has.extend(drawn_cells(&tool));
            }

            let mut played = Vec::new();
            for facing in [Facing::Front, Facing::Back, Facing::Left, Facing::Right] {
                let clip = clip_for(doing, facing);
                let frames: Vec<usize> = (0..clip.frames).map(|step| clip.cell(step)).collect();
                assert!(
                    frames.iter().any(|cell| has.contains(cell)),
                    "{doing:?} {facing:?} plays {frames:?} and no {pair:?} is drawn on any of them"
                );
                played.extend(frames);
            }

            for cell in &has {
                assert!(
                    played.contains(cell),
                    "{pair:?} draw on cell {cell}, which no {doing:?} clip plays"
                );
            }
        }
    }

    /// Four frames per direction, unlike the drink's three. The rune is drawn on
    /// every played cell except the back run, and on no unplayed cell.
    #[test]
    fn a_rune_is_read_where_the_rune_is_drawn() {
        let Some(rune) = sheet(Set::Daily, "Read", 1) else {
            return;
        };
        let has = drawn_cells(&rune);
        assert!(!has.is_empty(), "the read layer draws nothing at all");

        let mut played = Vec::new();
        for facing in [Facing::Front, Facing::Back, Facing::Left, Facing::Right] {
            let clip = clip_for(Doing::Read, facing);
            assert_eq!(clip.set, Set::Daily, "the reading is not a Daily Life clip");
            assert_eq!(
                clip.frames, 4,
                "the reading is four frames a direction, not {}",
                clip.frames
            );
            played.extend((0..clip.frames).map(|step| clip.cell(step)));
        }

        for cell in &has {
            assert!(
                played.contains(cell),
                "the read layer draws on cell {cell}, which no reading clip plays"
            );
        }
        let back = clip_for(Doing::Read, Facing::Back);
        let behind: Vec<usize> = (0..back.frames).map(|step| back.cell(step)).collect();
        assert!(
            behind.iter().all(|cell| !has.contains(cell)),
            "the rune is drawn on {behind:?}, where the body should hide it"
        );
        assert_eq!(
            played.len() - behind.len(),
            has.len(),
            "the reading clips play cells the rune is not drawn on"
        );
    }

    /// A second, independent layer confirming facing order, which the test
    /// above cannot: swapping left and right keeps every cell played.
    #[test]
    fn the_eyes_say_which_way_each_reading_run_faces() {
        let Some(eyes) = sheet(Set::Daily, "Eyes", 1) else {
            return;
        };
        let looking = |facing: Facing| {
            let clip = clip_for(Doing::Read, facing);
            let cell = clip.cell(0);
            (eye_pixels(&eyes, cell), eye_offset(&eyes, cell))
        };

        let (front, _) = looking(Facing::Front);
        let (back, _) = looking(Facing::Back);
        let (left, left_at) = looking(Facing::Left);
        let (right, right_at) = looking(Facing::Right);

        assert!(back == 0, "the back of a head has {back} eyes drawn on it");
        assert!(
            front > left && front > right,
            "square on is {front} eye pixels against {left} and {right} in profile"
        );
        assert!(
            left_at < right_at,
            "the left profile's eye sits at {left_at} and the right's at {right_at}"
        );
    }

    /// Read off the seated frame each run ends on, which is the one held.
    #[test]
    fn the_eyes_say_which_way_each_sitting_run_faces() {
        let Some(eyes) = sheet(Set::Daily, "Eyes", 1) else {
            return;
        };
        let looking = |facing: Facing| {
            let clip = clip_for(Doing::Sit, facing);
            let cell = clip.cell(clip.frames - 1);
            (eye_pixels(&eyes, cell), eye_offset(&eyes, cell))
        };

        let (front, _) = looking(Facing::Front);
        let (back, _) = looking(Facing::Back);
        let (left, left_at) = looking(Facing::Left);
        let (right, right_at) = looking(Facing::Right);

        assert!(back == 0, "the back of a head has {back} eyes drawn on it");
        assert!(
            front > left && front > right,
            "square on is {front} eye pixels against {left} and {right} in profile"
        );
        assert!(
            left_at < right_at,
            "the left profile's eye sits at {left_at} and the right's at {right_at}"
        );
    }

    #[test]
    fn sitting_down_holds_the_seated_frame() {
        for facing in [Facing::Front, Facing::Back, Facing::Left, Facing::Right] {
            let clip = clip_for(Doing::Sit, facing);
            assert_eq!(clip.set, Set::Daily);
            assert_eq!(
                clip.cell(99),
                clip.cell(clip.frames - 1),
                "{facing:?} got back up"
            );
        }
        let walk = clip_for(Doing::Walk, Facing::Front);
        assert_ne!(
            walk.cell(walk.frames),
            walk.cell(walk.frames - 1),
            "a walk stopped cycling"
        );
    }

    #[test]
    fn a_drink_is_played_where_its_vessel_is_drawn() {
        // Daily Life clips are three frames and cross row ends. The vessel is
        // drawn on every played cell except the back run, and nowhere else.
        let Some(vessel) = sheet(Set::Daily, "Drink", 1) else {
            return;
        };
        let has = drawn_cells(&vessel);
        assert!(!has.is_empty(), "the drink layer draws nothing at all");

        let mut played = Vec::new();
        for facing in [Facing::Front, Facing::Back, Facing::Left, Facing::Right] {
            let clip = clip_for(Doing::Drink, facing);
            assert_eq!(clip.set, Set::Daily, "the drink is not a Daily Life clip");
            played.extend((0..clip.frames).map(|step| clip.cell(step)));
        }

        for cell in &has {
            assert!(
                played.contains(cell),
                "the drink layer draws on cell {cell}, which no drink clip plays"
            );
        }
        // The back is hidden by the body, not a hole in the art.
        let back = clip_for(Doing::Drink, Facing::Back);
        let behind: Vec<usize> = (0..back.frames).map(|step| back.cell(step)).collect();
        assert!(
            behind.iter().all(|cell| !has.contains(cell)),
            "the vessel is drawn on {behind:?}, where the body should hide it"
        );
        assert_eq!(
            played.len() - behind.len(),
            has.len(),
            "the drink clips play cells the vessel is not drawn on"
        );
    }

    #[test]
    fn pressing_the_swing_key_puts_the_figure_into_the_slash() {
        // Each link lives in a different module; a break reads as "the key
        // does nothing".
        use crate::actor::vitals::{Energy, Rage};
        use bevy::input::ButtonInput;

        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Browsing>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::actor::player::Speeds>()
            .init_resource::<crate::input::Bindings>()
            .add_message::<crate::actor::combat::Swung>()
            .add_message::<crate::actor::vitals::Hurt>()
            .add_message::<crate::actor::spell::Cast>()
            .add_systems(
                Update,
                (crate::actor::combat::swing, answer_a_swing, decide).chain(),
            );

        let who = app
            .world_mut()
            .spawn((
                Player,
                Character,
                Facing::Right,
                MemaoAnim::default(),
                Shown::default(),
                Velocity::default(),
                Energy::new(60 * crate::actor::stats::SCALE),
                Rage::new(60 * crate::actor::stats::SCALE),
                Transform::default(),
            ))
            .id();

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyQ);
        app.update();

        assert!(
            app.world().get::<Working>(who).is_some(),
            "the key was read and the rig was never told"
        );
        // `decide` sees the inserted `Working` a frame later, when commands land.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.update();
        assert_eq!(
            app.world().get::<MemaoAnim>(who).unwrap().doing(),
            Some(Doing::Slash),
            "the figure is doing something else while the sword is out"
        );
        assert_eq!(
            app.world().get::<Shown>(who).unwrap().0,
            Set::Battle,
            "the slash is drawn out of the set that has no sword in it"
        );
    }

    /// Leaning on a wall from a standstill, the figure turns to the wall and
    /// stands: it is not walking, as nothing moved.
    #[test]
    fn a_body_leaning_on_a_wall_turns_to_it_and_stands() {
        let wall = [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y]
            .into_iter()
            .find(|way| Facing::of(*way, Facing::Front).is_some_and(|to| to != Facing::Front))
            .expect("some way turns the figure from the front");
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Browsing>()
            .init_resource::<crate::actor::player::Speeds>()
            .add_systems(Update, decide);
        let who = app
            .world_mut()
            .spawn((
                Player,
                Character,
                Facing::Front,
                MemaoAnim::default(),
                Shown::default(),
                Velocity::default(),
                crate::actor::player::Leaning(wall),
                Transform::default(),
            ))
            .id();
        app.update();
        assert_eq!(
            Some(*app.world().get::<Facing>(who).unwrap()),
            Facing::of(wall, Facing::Front)
        );
        assert_eq!(
            app.world().get::<MemaoAnim>(who).unwrap().doing(),
            Some(Doing::Idle)
        );
    }

    /// One rule for every body, online and off: what the legs do comes off how
    /// fast the thing is going, not off what somebody asked for. Nobody holds
    /// shift for a companion, and online nobody on this end holds it at all.
    #[test]
    fn the_clip_comes_off_the_speed_not_the_asking() {
        use crate::actor::player::Speeds;

        let speeds = Speeds::default();
        let walk = speeds.walk;
        let run = speeds.run;

        // Starting from a walk, it takes more than the middle to break into a run.
        assert_eq!(afoot(walk, Some(Doing::Walk), &speeds), Gait::Walk);
        assert_eq!(afoot(run, Some(Doing::Walk), &speeds), Gait::Run);
        // `heel` keeps a companion in the line at above a run.
        assert_eq!(afoot(run * 1.1, Some(Doing::Walk), &speeds), Gait::Run);

        // And a body already running keeps running a little below the mark it
        // broke into one at, so a speed sitting near the middle cannot flicker
        // between the two clips from frame to frame.
        let middle = (walk + run) / 2.0;
        assert_eq!(afoot(middle, Some(Doing::Walk), &speeds), Gait::Walk);
        assert_eq!(afoot(middle, Some(Doing::Run), &speeds), Gait::Run);
    }

    #[test]
    fn a_body_mid_swing_does_not_slide() {
        let mut app = App::new();
        app.add_systems(Update, planted);
        let who = app
            .world_mut()
            .spawn((
                Velocity(Vec2::new(60.0, 20.0)),
                Working::slashing(Facing::Right),
            ))
            .id();
        let walking = app.world_mut().spawn(Velocity(Vec2::new(60.0, 0.0))).id();
        app.update();

        assert_eq!(
            app.world().get::<Velocity>(who).unwrap().0,
            Vec2::ZERO,
            "the swing slid"
        );
        assert_ne!(
            app.world().get::<Velocity>(walking).unwrap().0,
            Vec2::ZERO,
            "a body that is not swinging was stopped as well"
        );
    }

    /// `planted` runs in `Input`, before `spell::break_off` reads velocity in
    /// `Simulate`; planting a reader made casts impossible to walk out of.
    #[test]
    fn a_reader_keeps_its_feet_and_a_swing_does_not() {
        let mut app = App::new();
        app.add_systems(Update, planted);
        let reading = app
            .world_mut()
            .spawn((
                Velocity(Vec2::new(60.0, 20.0)),
                Working::reading(Facing::Front),
            ))
            .id();
        let slashing = app
            .world_mut()
            .spawn((
                Velocity(Vec2::new(60.0, 20.0)),
                Working::slashing(Facing::Right),
            ))
            .id();
        app.update();

        assert_ne!(
            app.world().get::<Velocity>(reading).unwrap().0,
            Vec2::ZERO,
            "a cast cannot be walked out of, because the reading stopped the feet"
        );
        assert_eq!(
            app.world().get::<Velocity>(slashing).unwrap().0,
            Vec2::ZERO,
            "the swing slid"
        );
    }

    /// Gathering spells arrive via the component, instant ones via `Woven`.
    #[test]
    fn casting_reads_out_of_the_rune() {
        use crate::actor::spell::{Gathering, Spell, Woven};

        let mut app = App::new();
        app.add_message::<Woven>()
            .add_systems(Update, read_the_rune);

        let quick = Spell::Heal;
        assert_eq!(quick.gathering(), 0.0, "the heal gathers after all");
        let reader = app.world_mut().spawn((Facing::Front, Look::bare())).id();

        let slow = Spell::VenomBolt;
        assert!(slow.gathering() > 0.0, "the bolt is instant after all");
        let gatherer = app
            .world_mut()
            .spawn((Facing::Left, Look::bare(), Gathering::of(slow, 3.0)))
            .id();

        app.world_mut().write_message(Woven {
            who: reader,
            spell: quick,
            toward: Vec2::ZERO,
        });
        app.update();

        for (who, spell, facing) in [
            (reader, quick, Facing::Front),
            (gatherer, slow, Facing::Left),
        ] {
            let working = app
                .world()
                .get::<Working>(who)
                .unwrap_or_else(|| panic!("{} left the figure idle", spell.name()));
            assert_eq!(
                working.doing,
                Doing::Read,
                "{} plays {:?} rather than the reading",
                spell.name(),
                working.doing
            );
            assert_eq!(working.facing, facing, "the reading turned the body");
            assert_eq!(
                app.world().get::<Look>(who).unwrap().showing("Read"),
                Some(spell.form().sheet()),
                "{} is read out of nothing",
                spell.name()
            );
        }
    }

    /// A swing thrown while the last one's clip is still ending starts its
    /// own from the top; one over work leaves the work be.
    #[test]
    fn a_swing_cuts_in_over_the_last_one_but_not_over_work() {
        use crate::actor::combat::Swung;

        let mut app = App::new();
        app.add_message::<Swung>()
            .add_systems(Update, answer_a_swing);
        let mut ending = Working::slashing(Facing::Front);
        ending.begun = false;
        ending.left.tick(std::time::Duration::from_secs_f32(0.45));
        let who = app.world_mut().spawn((Facing::Front, ending)).id();
        let working = app
            .world_mut()
            .spawn((Facing::Front, Working::of(Doing::Chop, Facing::Front)))
            .id();
        for body in [who, working] {
            app.world_mut().write_message(Swung {
                who: body,
                toward: Vec2::X,
            });
        }
        app.update();

        let swung = app.world().get::<Working>(who).unwrap();
        assert!(swung.begun, "the second swing was never drawn");
        assert_eq!(swung.facing, Facing::Right);
        assert_eq!(
            app.world().get::<Working>(working).unwrap().doing,
            Doing::Chop,
            "a swing cut the work short"
        );
    }

    #[test]
    fn a_wand_is_swung_rather_than_read() {
        use crate::actor::spell::{Spell, Woven};

        let mut app = App::new();
        app.add_message::<Woven>()
            .add_systems(Update, read_the_rune);
        let who = app.world_mut().spawn((Facing::Front, Look::bare())).id();
        app.world_mut().write_message(Woven {
            who,
            spell: Spell::IceShard,
            toward: Vec2::X,
        });
        app.update();

        let working = app
            .world()
            .get::<Working>(who)
            .expect("the wand left the figure idle");
        assert_eq!(working.doing, Doing::Slash, "the wand was not swung");
        assert_eq!(working.facing, Facing::Right, "the swing went another way");
        assert_eq!(
            app.world().get::<Look>(who).unwrap().showing("Read"),
            None,
            "a book came out for the wand"
        );
    }

    #[test]
    fn every_layer_a_set_draws_is_a_folder_that_exists() {
        // A layer `Set::draws` claims with no file behind it is an asset error
        // every frame. Checks the file, not the folder: `Daily Life/StrikeA`
        // exists but holds only the empty `_000`.
        for set in Set::ALL {
            for layer in &LAYERS {
                if !set.draws(layer.folder) {
                    continue;
                }
                let at = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("assets")
                    .join(sheet_path(set, layer.folder, 1));
                if !at
                    .parent()
                    .and_then(|at| at.parent())
                    .is_some_and(|set| set.is_dir())
                {
                    return;
                }
                assert!(
                    at.is_file(),
                    "{set:?} says it draws {} and the pack has no sheet for it",
                    layer.folder
                );
            }
        }
    }

    #[test]
    fn picking_something_up_is_played_where_the_tools_are_not() {
        // Every other Main row is claimed by a tool or farm layer.
        let mut claimed = Vec::new();
        for folder in [
            "StrikeA", "StrikeB", "ChopA", "ChopB", "Seed", "Water", "Reap",
        ] {
            let Some(tool) = sheet(Set::Main, folder, 1) else {
                return;
            };
            claimed.extend(drawn_cells(&tool));
        }

        for facing in [Facing::Front, Facing::Back, Facing::Left, Facing::Right] {
            let clip = clip_for(Doing::Gather, facing);
            assert_eq!(clip.set, Set::Main);
            for step in 0..clip.frames {
                assert!(
                    !claimed.contains(&clip.cell(step)),
                    "Gather {facing:?} plays a cell a tool already draws on"
                );
            }
        }
    }

    #[test]
    fn the_sword_is_drawn_on_the_slash_and_nowhere_else() {
        // `Sword` draws only on Battle rows 0-1, so those cells are the swing.
        let Some(sword) = sheet(Set::Battle, "Sword", 2) else {
            return;
        };
        let has = drawn_cells(&sword);
        assert!(!has.is_empty(), "the sword sheet draws nothing at all");

        let mut played = Vec::new();
        for facing in [Facing::Front, Facing::Back, Facing::Left, Facing::Right] {
            let clip = clip_for(Doing::Slash, facing);
            assert_eq!(clip.set, Set::Battle, "the slash came out of the wrong set");
            let frames: Vec<usize> = (0..clip.frames).map(|step| clip.cell(step)).collect();
            assert!(
                frames.iter().any(|cell| has.contains(cell)),
                "Slash {facing:?} plays {frames:?} and no sword is drawn on any of them"
            );
            played.extend(frames);
        }

        for cell in &has {
            assert!(
                played.contains(cell),
                "the sword draws on cell {cell}, which no Slash clip plays"
            );
        }
    }

    #[test]
    fn a_body_that_is_down_is_never_also_swinging() {
        // Kneel and swing share the Battle sheet; overlap would drop the figure
        // on every attack.
        let mut seen = Vec::new();
        for doing in [Doing::Slash, Doing::Downed, Doing::Death] {
            for facing in [Facing::Front, Facing::Back, Facing::Left, Facing::Right] {
                let clip = clip_for(doing, facing);
                for step in 0..clip.frames {
                    let cell = (clip.set, clip.cell(step));
                    assert!(
                        !seen.contains(&cell),
                        "{doing:?} {facing:?} plays a cell another battle clip already owns"
                    );
                    seen.push(cell);
                }
            }
        }
    }

    #[test]
    fn a_tool_is_only_in_shot_while_it_is_being_swung() {
        // The sheet decides when a tool shows; `outfit` only puts the layer on.
        let mut has = Vec::new();
        for folder in ["ChopA", "ChopB"] {
            let Some(tool) = sheet(Set::Main, folder, 1) else {
                return;
            };
            has.extend(drawn_cells(&tool));
        }
        for facing in [Facing::Front, Facing::Back, Facing::Left, Facing::Right] {
            for doing in [Doing::Idle, Doing::Walk, Doing::Run] {
                let clip = clip_for(doing, facing);
                for step in 0..clip.frames {
                    assert!(
                        !has.contains(&clip.cell(step)),
                        "an axe is drawn on {doing:?} {facing:?}, so it is carried in hand"
                    );
                }
            }
        }
    }

    #[test]
    fn a_body_turns_to_whichever_way_a_thing_mostly_is() {
        // No hysteresis for aiming, unlike `Facing::of`.
        let was = Facing::Right;
        for (there, want) in [
            (Vec2::new(0.0, 40.0), Facing::Back),
            (Vec2::new(0.0, -40.0), Facing::Front),
            (Vec2::new(-40.0, 0.0), Facing::Left),
            (Vec2::new(40.0, 0.0), Facing::Right),
            (Vec2::new(10.0, 30.0), Facing::Back),
            (Vec2::new(30.0, 10.0), Facing::Right),
            // A dead-on diagonal goes to the profile.
            (Vec2::new(20.0, 20.0), Facing::Right),
            (Vec2::new(-20.0, 20.0), Facing::Left),
        ] {
            assert_eq!(
                Facing::toward(drawn(there), was),
                want,
                "something at {there:?} is worked at facing {:?}",
                Facing::toward(drawn(there), was)
            );
        }
    }

    #[test]
    fn something_underfoot_leaves_the_body_as_it_was() {
        for was in [Facing::Front, Facing::Back, Facing::Left, Facing::Right] {
            assert_eq!(Facing::toward(Vec2::ZERO, was), was);
            assert_eq!(Facing::toward(Vec2::new(0.5, -0.5), was), was);
        }
    }

    #[test]
    fn aiming_is_not_the_rule_walking_uses() {
        // `Facing::of` would keep this in profile; aiming must not.
        let mostly_up = drawn(Vec2::new(10.0, 22.0));
        assert_eq!(Facing::toward(mostly_up, Facing::Right), Facing::Back);
        assert_eq!(
            Facing::of(mostly_up, Facing::Right),
            Some(Facing::Right),
            "the movement rule has changed, and this test is now saying nothing"
        );
    }

    #[test]
    fn a_swing_turns_the_body_to_what_it_is_swinging_at() {
        let work = Working::chopping(Facing::Left);
        assert_eq!(work.facing, Facing::Left);
        assert_eq!(work.doing, Doing::Chop);
        assert_eq!(Working::striking(Facing::Back).doing, Doing::Strike);
    }

    #[test]
    fn a_plain_figure_is_a_human() {
        // `Ears` sheet one is the elf's; a plain figure must be human.
        let look = Look::plain();
        assert_eq!(look.kin().called, "Human");
        assert_eq!(look.showing("Ears"), Some(ROUND));
        assert_eq!(look.showing("Horns"), None, "a human grew horns");
    }

    #[test]
    fn everybody_has_an_ear() {
        // The head is drawn without ears.
        for kin in &KINS {
            assert!(
                (1..=4).contains(&kin.ears),
                "{} has no ear the pack draws",
                kin.called
            );
        }
    }

    #[test]
    fn being_born_again_takes_the_horns_off() {
        // Both layers are set every time, so old horns are cleared.
        let horned = KINS
            .iter()
            .position(|kin| kin.horns.is_some())
            .expect("something in here has horns");
        let look = Look::plain().born(horned);
        assert!(look.showing("Horns").is_some());
        assert_eq!(look.born(0).showing("Horns"), None);
    }

    #[test]
    fn a_village_is_not_all_one_kind_of_person() {
        let born: Vec<&str> = (0..8).map(|seed| Look::nth(seed).kin().called).collect();
        let same = born.iter().filter(|called| **called == born[0]).count();
        assert!(same < born.len(), "eight people and one species");
        assert!(
            (0..16).any(|seed| Look::nth(seed).showing("Horns").is_some()),
            "sixteen people and not one of them horned"
        );
    }

    #[test]
    fn what_a_character_is_is_coloured_like_the_rest_of_it() {
        // Unclassified layers fall back to cloth.
        assert_eq!(Role::of("Ears"), Role::Skin);
        assert_eq!(Role::of("Horns"), Role::Hair);
    }

    /// Lowest drawn row of a `Main/Body` cell, and the feet's spread across its
    /// bottom three rows.
    fn footing(sheet: &image::RgbaImage, cell: u32) -> Option<(u32, u32)> {
        let (col, row) = (cell % COLUMNS, cell / COLUMNS);
        let (left, top) = (col * CELL.x, row * CELL.y);
        let drawn = |x: u32, y: u32| sheet.get_pixel(left + x, top + y)[3] > 0;
        let bottom = (0..CELL.y)
            .rev()
            .find(|y| (0..CELL.x).any(|x| drawn(x, *y)))?;
        let feet: Vec<u32> = (0..CELL.x)
            .filter(|x| (bottom.saturating_sub(2)..=bottom).any(|y| drawn(*x, y)))
            .collect();
        Some((bottom, feet.last()? - feet.first()? + 1))
    }

    fn held(images: &mut Assets<Image>) -> Held {
        Held::new(images.add(Image::default()))
    }

    #[test]
    fn a_cached_sheet_outlives_its_last_wearer_by_the_grace_only() {
        let mut images = Assets::<Image>::default();
        let mut cache = bevy::platform::collections::HashMap::new();
        cache.insert("worn", held(&mut images));
        cache.insert("dropped", held(&mut images));

        // A fresh entry has not been drawn yet, so it counts as wanted once.
        forget_unwanted(&mut cache, 0.0, |_, _| false);
        assert_eq!(
            cache.len(),
            2,
            "a sheet was dropped before it could be drawn"
        );

        let worn = |key: &&str, _: &Held| *key == "worn";
        forget_unwanted(&mut cache, GRACE - 1.0, worn);
        assert!(
            cache.contains_key("dropped"),
            "a figure that stepped away for a moment lost its art"
        );
        forget_unwanted(&mut cache, GRACE + 1.0, worn);
        assert!(
            !cache.contains_key("dropped"),
            "an unworn sheet is held forever"
        );
        assert!(cache.contains_key("worn"), "a sheet still worn was dropped");

        forget_unwanted(&mut cache, GRACE * 3.0, worn);
        assert!(
            cache.contains_key("worn"),
            "a sheet worn all along aged out as if it were not"
        );
    }

    pub(super) fn sweeping() -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Kept>()
            .init_resource::<Painted>()
            .init_resource::<Baking>()
            .init_resource::<bake::Pages>()
            .init_resource::<Sweeping>()
            .add_systems(Update, forget_looks);
        app
    }

    /// The sweep lands from a worker: polled with a sleep, as the repaint
    /// test does, and two seconds is a failure ceiling.
    pub(super) fn sweep_after(app: &mut App, secs: f64) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f64(secs));
        app.update();
        for _ in 0..2_000 {
            if app.world().resource::<Sweeping>().0.is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
            app.update();
        }
        panic!("the sweep never came back");
    }

    /// The sweep in a world: a present figure keeps every set of its look,
    /// as a repaint once baked and as the grey until then, and a departed one
    /// lets go of it after the grace.
    #[test]
    fn a_look_is_forgotten_once_nobody_wears_it() {
        let mut app = sweeping();

        let look = Look::plain();
        let mut worn_in_another_set = (0..LAYERS.len()).filter_map(|at| {
            let folder = LAYERS[at].folder;
            let other = PLAYED
                .into_iter()
                .find(|set| *set != Set::Main && set.draws(folder))?;
            Some((
                sheet_path(other, folder, look.pick(at)?),
                look.paint_at(at).key(),
            ))
        });
        let (unbaked, _) = worn_in_another_set
            .next()
            .expect("a plain look wears something");
        let (baked, baked_paint) = worn_in_another_set
            .next()
            .expect("a plain look wears two things");

        let world = app.world_mut();
        let mut images = world.resource_mut::<Assets<Image>>();
        let (grey, baked_grey, stray, in_bag) = (
            held(&mut images),
            held(&mut images),
            held(&mut images),
            held(&mut images),
        );
        let bag_image = in_bag.image.clone();
        let mut sheets = world.resource_mut::<Kept>();
        sheets.0.insert(unbaked.clone(), grey);
        sheets.0.insert(baked.clone(), baked_grey);
        sheets
            .0
            .insert("memao/Main/Shirt/shirt_999.png".into(), stray);
        let mut painted = world.resource_mut::<Painted>();
        painted
            .0
            .insert((baked.clone(), baked_paint), held(&mut Assets::default()));
        painted.0.insert(
            ("memao/Main/Shirt/shirt_999.png".into(), baked_paint),
            held(&mut Assets::default()),
        );
        painted.0.insert(("bag.png".into(), [0; 12]), in_bag);

        let who = world.spawn((crate::actor::player::Character, look)).id();
        world.spawn((
            MemaoIcon {
                path: "bag.png".into(),
                raw: None,
                paint: Paint::of(SKINS[0]),
                cell: 0,
            },
            ImageNode::new(bag_image),
        ));

        sweep_after(&mut app, 0.0);
        sweep_after(&mut app, GRACE + SWEEP_EVERY);

        let world = app.world();
        let sheets = world.resource::<Kept>();
        assert!(
            sheets.0.contains_key(&unbaked),
            "a present figure lost the grey of a set it has yet to be shown in"
        );
        assert!(
            !sheets.0.contains_key(&baked),
            "a grey is held after every paint of it was baked"
        );
        assert_eq!(sheets.0.len(), 1, "a sheet nobody wears is still held");
        let painted = world.resource::<Painted>();
        assert!(
            painted.0.contains_key(&(baked.clone(), baked_paint)),
            "a present figure's repaint was dropped, so its next swing is rebaked"
        );
        assert!(
            painted.0.contains_key(&("bag.png".into(), [0; 12])),
            "an icon on screen lost its repaint"
        );
        assert_eq!(painted.0.len(), 2, "a repaint nobody wears is still held");

        app.world_mut().despawn(who);
        sweep_after(&mut app, SWEEP_EVERY);
        assert_eq!(
            app.world().resource::<Kept>().0.len(),
            1,
            "a departed figure's sheet went before the grace"
        );
        sweep_after(&mut app, GRACE + SWEEP_EVERY);
        assert!(
            app.world().resource::<Kept>().0.is_empty(),
            "a departed figure's sheets are held forever"
        );
    }

    #[test]
    fn a_hollow_figure_hangs_its_body_alone_and_takes_the_rest_back() {
        let mut app = App::new();
        app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<TextureAtlasLayout>()
            .init_resource::<Kept>()
            .init_resource::<Painted>()
            .add_systems(Startup, cut_the_grids)
            .add_systems(Update, refit);
        let who = app
            .world_mut()
            .spawn((
                crate::actor::player::Character,
                Look::plain(),
                Shown::default(),
                bake::Hollow::default(),
            ))
            .id();
        let rig = app
            .world_mut()
            .spawn((MemaoRig, Transform::default(), ChildOf(who)))
            .id();
        let worn = |app: &App| {
            let world = app.world();
            world
                .entity(rig)
                .get::<Children>()
                .into_iter()
                .flatten()
                .filter_map(|part| world.entity(*part).get::<MemaoLayer>())
                .map(|layer| LAYERS[layer.at].folder)
                .collect::<Vec<_>>()
        };
        app.update();
        let dressed = worn(&app).len();
        assert!(dressed > 1, "a look of one layer proves nothing");

        app.world_mut().entity_mut(who).insert(bake::Hollow(true));
        app.update();
        app.update();
        assert_eq!(worn(&app), ["Body"]);

        app.world_mut().entity_mut(who).insert(bake::Hollow(false));
        app.update();
        app.update();
        assert_eq!(worn(&app).len(), dressed);
    }

    #[test]
    fn a_figure_is_raised_with_a_shadow_under_it() {
        // Builds a world because `dress` spells out the pool's bundle; a
        // duplicated `Transform` would only panic at flush.
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<Image>()
            .init_asset::<Mesh>()
            .init_asset::<shadow::ShadowMaterial>()
            .init_resource::<shadow::ShadowQuads>()
            .add_systems(Update, dress);
        let art = app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(Image::default());
        app.insert_resource(shadow::ShadowArt(art));

        let who = app
            .world_mut()
            .spawn((crate::actor::player::Character, Look::plain()))
            .id();
        app.update();

        let rig = *app
            .world()
            .entity(who)
            .get::<Children>()
            .expect("a dressed figure has a rig")
            .first()
            .expect("one rig");
        let hanging = app
            .world()
            .entity(rig)
            .get::<Children>()
            .expect("the rig carries the shadow");
        let world = app.world();
        assert!(
            hanging
                .iter()
                .any(|part| world.entity(part).contains::<shadow::Pool>()),
            "a figure standing in no pool of shade at all"
        );
        assert!(
            hanging
                .iter()
                .any(|part| world.entity(part).contains::<shadow::Silhouette>()),
            "a figure casting nothing"
        );
        assert!(
            world.entity(who).contains::<shadow::Caster>(),
            "nothing is asking what is lighting it"
        );
    }

    #[test]
    fn the_shadow_is_planted_on_the_feet_rather_than_the_cell() {
        // The quad measures up from the feet, so these must sum to the cell.
        assert_eq!(GROUND_ROW + FEET as u32, CELL.y);
        assert!(FEET > 0.0, "a shadow pinned to the bottom of the cell");
    }

    #[test]
    fn the_feet_are_seven_pixels_above_where_the_figure_stands() {
        // Sprites anchor at the cell bottom; the drawn feet sit above it.
        let Some(body) = sheet(Set::Main, "Body", 1) else {
            return;
        };
        let (bottom, _) = footing(&body, 0).expect("the idle is drawn");
        assert_eq!(
            GROUND_ROW,
            bottom + 1,
            "the pack draws the lowest pixel on row {bottom}, so the ground is the row under it"
        );
        assert_eq!(FEET, (CELL.y - bottom - 1) as f32);
    }

    #[test]
    fn a_walking_foot_comes_down_where_the_stride_is_widest() {
        // A walk never leaves the ground, so footfalls are the widest stride.
        let Some(body) = sheet(Set::Main, "Body", 1) else {
            return;
        };
        for facing in [Facing::Left, Facing::Right] {
            let clip = clip_for(Doing::Walk, facing);
            let spreads: Vec<u32> = (0..STRIDE_FRAMES)
                .map(|step| {
                    footing(&body, clip.cell(step) as u32)
                        .expect("a drawn frame")
                        .1
                })
                .collect();
            let widest = *spreads.iter().max().expect("six frames");
            let planted: Vec<u32> = (0..STRIDE_FRAMES)
                .filter(|step| spreads[*step as usize] * 3 > widest * 2)
                .collect();
            assert_eq!(
                planted,
                PLANTS.to_vec(),
                "walking {facing:?} plants on {planted:?}, not {PLANTS:?} -- spreads {spreads:?}"
            );
        }
    }

    #[test]
    fn a_running_foot_comes_down_where_the_figure_is_lowest() {
        // A run's widest stride is airborne, so footfalls are the lowest frames.
        let Some(body) = sheet(Set::Main, "Body", 1) else {
            return;
        };
        for facing in [Facing::Front, Facing::Back] {
            let clip = clip_for(Doing::Run, facing);
            let bottoms: Vec<u32> = (0..STRIDE_FRAMES)
                .map(|step| {
                    footing(&body, clip.cell(step) as u32)
                        .expect("a drawn frame")
                        .0
                })
                .collect();
            let lowest = *bottoms.iter().max().expect("six frames");
            let planted: Vec<u32> = (0..STRIDE_FRAMES)
                .filter(|step| bottoms[*step as usize] == lowest)
                .collect();
            assert_eq!(
                planted,
                PLANTS.to_vec(),
                "running {facing:?} lands on {planted:?}, not {PLANTS:?} -- bottoms {bottoms:?}"
            );
            assert!(
                bottoms.iter().any(|row| *row < lowest),
                "running {facing:?} never leaves the ground"
            );
        }
    }

    #[test]
    fn a_figure_standing_still_is_not_leaving_prints() {
        // An idle frame nought must not stamp a print.
        let mut anim = MemaoAnim::default();
        assert!(!anim.planted(), "a figure with no clip yet is walking");
        anim.doing = Some(Doing::Idle);
        anim.step = PLANTS[0];
        assert!(!anim.planted());
        anim.doing = Some(Doing::Walk);
        assert!(anim.planted());
    }

    #[test]
    fn a_walk_plants_twice_a_cycle_and_they_are_different_feet() {
        // Alternating feet.
        assert_eq!(PLANTS.len(), 2);
        assert!(PLANTS.iter().all(|step| *step < STRIDE_FRAMES));
        assert_ne!(
            PLANTS[0] % 2,
            PLANTS[1] % 2,
            "both plants are the same foot"
        );
    }
}
