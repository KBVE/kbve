//! What each creature is drawn with, read from its `docs/npcdb` row.
//!
//! Which sheet a clip is cut from, how many frames it runs and for how long,
//! and which row of it a creature facing each way is drawn from -- so "does a
//! slime have an east" is answered by its row rather than by the code that
//! spawns it. Here rather than in the game for the reason [`crate::sheet`] is:
//! a blow lands on the frame its art draws it landing, and the server holds
//! the blow for exactly that long ([`crate::fight::Fighter::windup`]).
use std::collections::HashMap;

use kbve_proto::kbve::npc::v1::{
    NpcClip, NpcRegistry, NpcSprite, ScreenFacing, SpriteAnim, SpriteFacingCell, SpritePlay,
};
use prost::Message;

use crate::live::Table;
use crate::sheet::NpcId;

/// An animation a sheet draws. Named as the schema's `SpriteAnim` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs, reason = "each is its `SpriteAnim` namesake")]
pub enum Motion {
    Idle,
    Walk,
    Crawl,
    Run,
    Attack,
    Cast,
    Hurt,
    Death,
    Spawn,
    Special,
    Hide,
    Eat,
    Rise,
    Sink,
    Fly,
    Sit,
    Swim,
    Chop,
    WaterIdle,
    WaterHurt,
    WaterDeath,
    Pickup,
}

impl Motion {
    fn of(code: i32) -> Option<Motion> {
        Some(match SpriteAnim::try_from(code).ok()? {
            SpriteAnim::Unspecified => return None,
            SpriteAnim::Idle => Motion::Idle,
            SpriteAnim::Walk => Motion::Walk,
            SpriteAnim::Crawl => Motion::Crawl,
            SpriteAnim::Run => Motion::Run,
            SpriteAnim::Attack => Motion::Attack,
            SpriteAnim::Cast => Motion::Cast,
            SpriteAnim::Hurt => Motion::Hurt,
            SpriteAnim::Death => Motion::Death,
            SpriteAnim::Spawn => Motion::Spawn,
            SpriteAnim::Special => Motion::Special,
            SpriteAnim::Hide => Motion::Hide,
            SpriteAnim::Eat => Motion::Eat,
            SpriteAnim::Rise => Motion::Rise,
            SpriteAnim::Sink => Motion::Sink,
            SpriteAnim::Fly => Motion::Fly,
            SpriteAnim::Sit => Motion::Sit,
            SpriteAnim::Swim => Motion::Swim,
            SpriteAnim::Chop => Motion::Chop,
            SpriteAnim::WaterIdle => Motion::WaterIdle,
            SpriteAnim::WaterHurt => Motion::WaterHurt,
            SpriteAnim::WaterDeath => Motion::WaterDeath,
            SpriteAnim::Pickup => Motion::Pickup,
        })
    }
}

/// Which way a body is turned on screen. South is toward the viewer and east
/// is screen right, whatever way the ground under it runs. Sixteen points,
/// clockwise seen from above from south, the order a turntable renders them;
/// art draws the four, eight or all sixteen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs, reason = "the compass")]
pub enum Compass {
    South,
    SouthSouthWest,
    SouthWest,
    WestSouthWest,
    West,
    WestNorthWest,
    NorthWest,
    NorthNorthWest,
    North,
    NorthNorthEast,
    NorthEast,
    EastNorthEast,
    East,
    EastSouthEast,
    SouthEast,
    SouthSouthEast,
}

impl Compass {
    /// Every point, clockwise from south.
    pub const EVERY: [Compass; 16] = [
        Compass::South,
        Compass::SouthSouthWest,
        Compass::SouthWest,
        Compass::WestSouthWest,
        Compass::West,
        Compass::WestNorthWest,
        Compass::NorthWest,
        Compass::NorthNorthWest,
        Compass::North,
        Compass::NorthNorthEast,
        Compass::NorthEast,
        Compass::EastNorthEast,
        Compass::East,
        Compass::EastSouthEast,
        Compass::SouthEast,
        Compass::SouthSouthEast,
    ];

    /// The four every clip draws.
    pub const ALL: [Compass; 4] = [Compass::South, Compass::North, Compass::West, Compass::East];

    fn of(code: i32) -> Option<Compass> {
        Some(match ScreenFacing::try_from(code).ok()? {
            ScreenFacing::Unspecified => return None,
            ScreenFacing::South => Compass::South,
            ScreenFacing::North => Compass::North,
            ScreenFacing::West => Compass::West,
            ScreenFacing::East => Compass::East,
            ScreenFacing::SouthWest => Compass::SouthWest,
            ScreenFacing::NorthWest => Compass::NorthWest,
            ScreenFacing::NorthEast => Compass::NorthEast,
            ScreenFacing::SouthEast => Compass::SouthEast,
            ScreenFacing::SouthSouthWest => Compass::SouthSouthWest,
            ScreenFacing::WestSouthWest => Compass::WestSouthWest,
            ScreenFacing::WestNorthWest => Compass::WestNorthWest,
            ScreenFacing::NorthNorthWest => Compass::NorthNorthWest,
            ScreenFacing::NorthNorthEast => Compass::NorthNorthEast,
            ScreenFacing::EastNorthEast => Compass::EastNorthEast,
            ScreenFacing::EastSouthEast => Compass::EastSouthEast,
            ScreenFacing::SouthSouthEast => Compass::SouthSouthEast,
        })
    }

    fn at(self) -> usize {
        self as usize
    }

    /// Degrees clockwise from south, seen from above.
    pub fn degrees(self) -> f32 {
        self.at() as f32 * 22.5
    }

    /// The point nearest `degrees` clockwise from south.
    pub fn toward(degrees: f32) -> Compass {
        let turn = (degrees / 22.5).round() as i64;
        Compass::EVERY[turn.rem_euclid(16) as usize]
    }

    /// Sixteenths of a turn between the two, either way round.
    fn apart(self, other: Compass) -> usize {
        let d = self.at().abs_diff(other.at());
        d.min(16 - d)
    }
}

/// How a clip runs through its frames.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Play {
    /// Round and round.
    Loop,
    /// Stops on the last frame and stays there.
    Once,
    /// Out and back, for a row not drawn to loop without a seam.
    Bounce,
}

/// Where a clip facing one way is drawn from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    /// Row of the sheet, or of the atlas, depending on who asked.
    pub row: u32,
    /// Drawn mirrored: a facing the art never drew, read off one it did.
    pub flip: bool,
    /// Pixels of the cell a blow or a breath thrown facing this way leaves
    /// from, if the row says.
    pub aim: Option<[f32; 2]>,
}

/// One animation.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    #[allow(missing_docs, reason = "what it is of")]
    pub motion: Motion,
    /// Its own sheet, when the clips do not share one.
    pub file: Option<String>,
    /// Its first row, before a facing's.
    pub row: u32,
    /// Its first frame's column. A run may carry on past the end of its row.
    pub column: u32,
    #[allow(missing_docs, reason = "how many")]
    pub frames: u32,
    /// Seconds each frame is shown.
    pub hold: f32,
    #[allow(missing_docs, reason = "how")]
    pub play: Play,
    /// The frame a blow thrown with it lands on.
    pub lands: Option<u32>,
    /// A cell of its own, pixels across and down, when it is cut to its own
    /// window rather than the sprite's.
    pub own_frame: Option<[u32; 2]>,
    /// The row of that cell the feet stand on.
    pub own_ground_row: Option<f32>,
    /// The column of that cell the feet stand over.
    pub own_foot_column: Option<f32>,
    /// In [`Compass::EVERY`]'s order, rows below [`Self::row`].
    facings: [Option<Cell>; 16],
    /// In the same order, a facing's sheet of its own, for art too big to
    /// draw every facing of a clip on one.
    sheets: [Option<String>; 16],
}

impl Clip {
    /// Rows below [`Self::row`] it is drawn from facing `compass`, if the row
    /// says.
    pub fn facing(&self, compass: Compass) -> Option<Cell> {
        self.facings[compass.at()]
    }

    /// Whether every facing it draws is a sheet of its own.
    pub fn sheet_a_facing(&self) -> bool {
        Compass::EVERY
            .iter()
            .filter(|point| self.facing(**point).is_some())
            .all(|point| self.sheets[point.at()].is_some())
    }

    /// The point it draws nearest `compass`: `compass` itself when drawn. A
    /// tie between two goes to the one nearer side-on, since a body crossing
    /// the screen on a diagonal reads as walking more than as facing.
    pub fn nearest(&self, compass: Compass) -> Option<Compass> {
        Compass::EVERY
            .into_iter()
            .filter(|point| self.facing(*point).is_some())
            .min_by_key(|point| {
                let side = point.apart(Compass::West).min(point.apart(Compass::East));
                (point.apart(compass), side)
            })
    }
}

/// One look of a creature.
#[derive(Debug, Clone, PartialEq)]
pub struct Art {
    /// `None` for the look it is born with.
    pub form: Option<String>,
    /// Under the game's asset root.
    pub folder: String,
    /// The sheet the clips share, when they share one.
    pub file: Option<String>,
    /// Pixels, across and down.
    pub frame: [u32; 2],
    /// Cells across one copy of the clips.
    pub columns: u32,
    rows: Option<u32>,
    /// Pixel row of a cell the feet stand on.
    pub ground_row: f32,
    /// Where its block starts on a sheet shared with others, in cells, across
    /// and down.
    pub origin: [u32; 2],
    /// In the row's order, which is the order sheets of their own are stacked.
    pub clips: Vec<Clip>,
}

impl Art {
    /// What it draws `motion` with, if it draws it at all.
    pub fn clip(&self, motion: Motion) -> Option<&Clip> {
        self.clips.iter().find(|clip| clip.motion == motion)
    }

    /// `clip`'s cell in pixels, across and down: its own, else the sprite's.
    pub fn frame_of(&self, clip: &Clip) -> [u32; 2] {
        clip.own_frame.unwrap_or(self.frame)
    }

    /// The pixel row of `clip`'s cell the feet stand on.
    pub fn ground_of(&self, clip: &Clip) -> f32 {
        clip.own_ground_row.unwrap_or(self.ground_row)
    }

    /// The pixel column of `clip`'s cell the feet stand over.
    pub fn foot_of(&self, clip: &Clip) -> f32 {
        clip.own_foot_column
            .unwrap_or(self.frame_of(clip)[0] as f32 / 2.0)
    }

    /// Where `motion` drawn nearest `compass` aims from, in pixels of its
    /// cell, if the row says.
    pub fn aim(&self, motion: Motion, compass: Compass) -> Option<[f32; 2]> {
        let drawn = self.nearest(motion, compass)?;
        self.clip(motion)?.facing(drawn)?.aim
    }

    /// The point `motion` is drawn from nearest `compass`.
    pub fn nearest(&self, motion: Motion, compass: Compass) -> Option<Compass> {
        self.clip(motion)?.nearest(compass)
    }

    /// The row of its own sheet `motion` is drawn from facing `compass`.
    pub fn cell(&self, motion: Motion, compass: Compass) -> Option<Cell> {
        let clip = self.clip(motion)?;
        let cell = clip.facing(compass)?;
        Some(Cell {
            row: clip.row + cell.row,
            ..cell
        })
    }

    /// Whether every clip has a sheet of its own, which a game stacks into one
    /// atlas in clip order.
    pub fn stacked(&self) -> bool {
        self.file.is_none()
    }

    /// The asset path of the sheet `clip` is cut from facing `compass`: its
    /// own sheet where it has one, else the clip's.
    pub fn path_facing(&self, clip: &Clip, compass: Compass) -> String {
        match &clip.sheets[compass.at()] {
            Some(file) => format!("{}/{file}", self.folder),
            None => self.path(clip),
        }
    }

    /// The asset path of the sheet `clip` is cut from.
    pub fn path(&self, clip: &Clip) -> String {
        let file = clip.file.as_deref().or(self.file.as_deref()).unwrap_or("");
        format!("{}/{file}", self.folder)
    }

    /// Rows of its own sheet a stacked `clip` takes: down to the lowest any
    /// facing is drawn from.
    pub fn depth(&self, clip: &Clip) -> u32 {
        clip.row
            + Compass::EVERY
                .iter()
                .filter_map(|compass| clip.facing(*compass))
                .map(|cell| cell.row + 1)
                .max()
                .unwrap_or(0)
    }

    /// Rows down the atlas a game draws it from: the shared sheet's, or every
    /// stacked sheet's one under the next.
    pub fn rows(&self) -> u32 {
        match self.rows {
            Some(rows) if !self.stacked() => rows,
            _ => self.clips.iter().map(|clip| self.depth(clip)).sum(),
        }
    }

    /// Rows of the atlas above where `motion`'s sheet is stacked: nought on
    /// a shared sheet.
    pub fn above(&self, motion: Motion) -> u32 {
        match self.stacked() {
            false => 0,
            true => self
                .clips
                .iter()
                .take_while(|clip| clip.motion != motion)
                .map(|clip| self.depth(clip))
                .sum(),
        }
    }

    /// [`Self::cell`], as a row of the atlas [`Self::rows`] measures,
    /// counted from [`Self::origin`].
    pub fn placed(&self, motion: Motion, compass: Compass) -> Option<Cell> {
        let cell = self.cell(motion, compass)?;
        Some(Cell {
            row: self.above(motion) + cell.row,
            ..cell
        })
    }

    /// Seconds from beginning the clip a blow is thrown with to its landing,
    /// or nothing for art that throws none.
    pub fn windup(&self) -> Option<f32> {
        self.clips
            .iter()
            .find_map(|clip| Some(clip.lands? as f32 * clip.hold))
    }

    /// Seconds the whole clip a blow is thrown with plays for, or nothing for
    /// art that throws none.
    pub fn blow(&self) -> Option<f32> {
        self.clips
            .iter()
            .find(|clip| clip.lands.is_some())
            .map(|clip| clip.frames as f32 * clip.hold)
    }

    /// What stops it being drawn as its row says, one line each: every clip
    /// faces at least the four ways, and every cell any of them asks for is
    /// on the sheet.
    /// Empty for art a game can draw.
    pub fn faults(&self) -> Vec<String> {
        let mut faults = Vec::new();
        let own = self
            .clips
            .iter()
            .filter(|clip| clip.file.is_some() || clip.sheet_a_facing())
            .count();
        let sheets = match self.stacked() {
            true => own == self.clips.len(),
            false => own == 0,
        };
        if !sheets {
            faults.push("is neither one shared sheet nor a sheet a clip".to_string());
        }
        let cells = self.columns * self.rows();
        for clip in &self.clips {
            let motion = clip.motion;
            // A sheet a facing is cut to its clip, and wraps a long run.
            let wraps = clip.sheet_a_facing();
            if clip.frames == 0 || (clip.frames > self.columns && !wraps) {
                faults.push(format!(
                    "{motion:?} runs {} frames on a sheet {} across",
                    clip.frames, self.columns
                ));
            }
            for compass in Compass::ALL {
                if clip.facing(compass).is_none() {
                    faults.push(format!("{motion:?} has no {compass:?}"));
                }
            }
            for compass in Compass::EVERY {
                let Some(cell) = self.placed(motion, compass).filter(|_| !wraps) else {
                    continue;
                };
                let last = (self.origin[1] + cell.row) * self.columns
                    + self.origin[0]
                    + clip.column
                    + clip.frames.saturating_sub(1);
                if last >= cells {
                    faults.push(format!("{motion:?} {compass:?} runs off the sheet"));
                }
            }
            if clip.lands.is_some_and(|lands| lands >= clip.frames) {
                faults.push(format!("{motion:?} lands past its last frame"));
            }
        }
        faults
    }
}

impl NpcId {
    /// The look its row is born with.
    pub fn art(self) -> Option<&'static Art> {
        self.looks().iter().find(|art| art.form.is_none())
    }

    /// Its row's look called `form`.
    pub fn art_as(self, form: &str) -> Option<&'static Art> {
        self.looks()
            .iter()
            .find(|art| art.form.as_deref() == Some(form))
    }

    /// Every look its row has.
    pub fn looks(self) -> &'static [Art] {
        ARTS.get(&self).map(Vec::as_slice).unwrap_or_default()
    }
}

/// Every row's looks, read once from the baked registry.
static ARTS: Table<HashMap<NpcId, Vec<Art>>> = Table::new(|| {
    let registry =
        NpcRegistry::decode(kbve_registry::NPCDB).expect("the baked creature registry decodes");
    looks(&registry).unwrap_or_else(|fault| panic!("{fault}"))
});

fn looks(registry: &NpcRegistry) -> Result<HashMap<NpcId, Vec<Art>>, String> {
    registry
        .npcs
        .iter()
        .filter(|npc| !npc.sprites.is_empty())
        .map(|npc| {
            let looks = npc
                .sprites
                .iter()
                .map(|sprite| {
                    art(sprite).ok_or_else(|| format!("{}'s art does not decode", npc.r#ref))
                })
                .collect::<Result<_, _>>()?;
            Ok((NpcId::of(&npc.r#ref), looks))
        })
        .collect()
}

/// Puts the looks `registry` holds in place of every row's, for every later
/// [`NpcId::art`]; on a row whose art does not decode, keeps the last and
/// says which.
#[cfg(feature = "dev")]
pub fn swap(registry: &NpcRegistry) -> Result<(), String> {
    ARTS.replace(looks(registry)?);
    Ok(())
}

/// `None` on anything the generator would have refused, which a baked
/// registry never holds.
pub(crate) fn art(sprite: &NpcSprite) -> Option<Art> {
    let count = |n: i32| u32::try_from(n).ok();
    let clips = sprite
        .clips
        .iter()
        .map(|clip| self::clip(clip, &sprite.facings))
        .collect::<Option<Vec<_>>>()?;
    Some(Art {
        form: sprite.form.clone(),
        folder: sprite.folder.clone(),
        file: sprite.file.clone(),
        frame: [count(sprite.frame_width)?, count(sprite.frame_height)?],
        columns: count(sprite.columns)?,
        rows: match sprite.rows {
            Some(rows) => Some(count(rows)?),
            None => None,
        },
        ground_row: sprite.ground_row,
        origin: [
            count(sprite.origin_column.unwrap_or(0))?,
            count(sprite.origin_row.unwrap_or(0))?,
        ],
        clips,
    })
}

fn clip(clip: &NpcClip, shared: &[SpriteFacingCell]) -> Option<Clip> {
    let count = |n: i32| u32::try_from(n).ok();
    let mut facings = [None; 16];
    let mut sheets: [Option<String>; 16] = Default::default();
    let cells = match clip.facings.is_empty() {
        true => shared,
        false => &clip.facings,
    };
    for cell in cells {
        let at = Compass::of(cell.facing)?.at();
        facings[at] = Some(Cell {
            row: count(cell.row?)?,
            flip: cell.mirror.unwrap_or(false),
            aim: cell.aim_x.zip(cell.aim_y).map(|(x, y)| [x, y]),
        });
        sheets[at] = cell.file.clone();
    }
    Some(Clip {
        motion: Motion::of(clip.motion)?,
        file: clip.file.clone(),
        row: count(clip.row.unwrap_or(0))?,
        column: count(clip.column.unwrap_or(0))?,
        frames: count(clip.frames)?,
        hold: clip.hold_secs,
        play: match SpritePlay::try_from(clip.play).ok()? {
            SpritePlay::Unspecified => return None,
            SpritePlay::Loop => Play::Loop,
            SpritePlay::Once => Play::Once,
            SpritePlay::Bounce => Play::Bounce,
        },
        lands: match clip.lands {
            Some(lands) => Some(count(lands)?),
            None => None,
        },
        facings,
        sheets,
        own_frame: match clip.frame_width.zip(clip.frame_height) {
            Some((w, h)) => Some([count(w)?, count(h)?]),
            None => None,
        },
        own_ground_row: clip.ground_row,
        own_foot_column: clip.foot_column,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::{BIRDS, SLIMES};

    /// Every creature the game spawns, and the forms it draws them in.
    fn drawn() -> Vec<(&'static str, Option<&'static str>)> {
        let mut drawn: Vec<_> = SLIMES
            .iter()
            .chain(&BIRDS)
            .map(|slug| (*slug, None))
            .collect();
        drawn.extend([
            ("box-turtle", None),
            ("garden-worm", None),
            ("dragon", None),
            ("minion", None),
            ("minion", Some("risen")),
            ("adventurer", None),
        ]);
        drawn
    }

    #[test]
    fn every_creature_the_game_draws_faces_every_way_in_every_clip() {
        for (slug, form) in drawn() {
            let id = NpcId::of(slug);
            let art = match form {
                None => id.art(),
                Some(form) => id.art_as(form),
            }
            .unwrap_or_else(|| panic!("{slug} {form:?} has no art"));
            assert!(!art.clips.is_empty(), "{slug} draws nothing");
            assert_eq!(art.faults(), Vec::<String>::new(), "{slug} {form:?}");
        }
    }

    #[test]
    fn a_borrowed_facing_is_its_lender_mirrored() {
        let worm = NpcId::of("garden-worm").art().unwrap();
        let east = worm.cell(Motion::Attack, Compass::East).unwrap();
        let west = worm.cell(Motion::Attack, Compass::West).unwrap();
        assert_eq!((east.row, east.flip), (1, false));
        assert_eq!((west.row, west.flip), (1, true));
    }

    #[test]
    fn stacked_sheets_are_laid_one_under_the_next() {
        let slime = NpcId::of("poison-slime").art().unwrap();
        assert!(slime.stacked());
        assert_eq!(slime.rows(), 6 * 4);
        let death = slime.placed(Motion::Death, Compass::East).unwrap();
        assert_eq!(death.row, 5 * 4 + 3);
        assert_eq!(
            slime.path(slime.clip(Motion::Idle).unwrap()),
            "slime/poison/idle.png"
        );
    }

    #[test]
    fn a_missing_facing_is_a_fault() {
        let mut worm = NpcId::of("garden-worm").art().unwrap().clone();
        worm.clips[0].facings[Compass::North.at()] = None;
        assert_eq!(worm.faults(), ["Rise has no North"]);
        worm.clips[0].frames = 9;
        assert!(worm.faults().len() > 1, "nine frames fit a row of eight");
    }

    #[test]
    fn a_heading_rounds_to_the_nearest_point_round_the_clock() {
        assert_eq!(Compass::toward(0.0), Compass::South);
        assert_eq!(Compass::toward(44.0), Compass::SouthWest);
        assert_eq!(Compass::toward(90.0), Compass::West);
        assert_eq!(Compass::toward(-22.5), Compass::SouthSouthEast);
        assert_eq!(Compass::toward(359.0), Compass::South);
        assert_eq!(Compass::toward(720.0 + 270.0), Compass::East);
        for point in Compass::EVERY {
            assert_eq!(Compass::toward(point.degrees()), point);
        }
    }

    #[test]
    fn four_way_art_draws_a_diagonal_from_its_nearest_side() {
        let worm = NpcId::of("garden-worm").art().unwrap();
        let near = |point| worm.nearest(Motion::Attack, point).unwrap();
        assert_eq!(near(Compass::West), Compass::West);
        assert_eq!(near(Compass::SouthSouthWest), Compass::South);
        assert_eq!(near(Compass::SouthWest), Compass::West);
        assert_eq!(near(Compass::NorthEast), Compass::East);
        assert_eq!(near(Compass::NorthNorthEast), Compass::North);
    }

    /// A turntable sheet: a row a point, clockwise from south.
    fn turned(points: usize) -> Art {
        use kbve_proto::kbve::npc::v1::{SpriteAnim, SpritePlay};
        let step = 16 / points;
        let facings = (0..points)
            .map(|row| SpriteFacingCell {
                facing: match Compass::EVERY[row * step] {
                    Compass::South => ScreenFacing::South,
                    Compass::SouthSouthWest => ScreenFacing::SouthSouthWest,
                    Compass::SouthWest => ScreenFacing::SouthWest,
                    Compass::WestSouthWest => ScreenFacing::WestSouthWest,
                    Compass::West => ScreenFacing::West,
                    Compass::WestNorthWest => ScreenFacing::WestNorthWest,
                    Compass::NorthWest => ScreenFacing::NorthWest,
                    Compass::NorthNorthWest => ScreenFacing::NorthNorthWest,
                    Compass::North => ScreenFacing::North,
                    Compass::NorthNorthEast => ScreenFacing::NorthNorthEast,
                    Compass::NorthEast => ScreenFacing::NorthEast,
                    Compass::EastNorthEast => ScreenFacing::EastNorthEast,
                    Compass::East => ScreenFacing::East,
                    Compass::EastSouthEast => ScreenFacing::EastSouthEast,
                    Compass::SouthEast => ScreenFacing::SouthEast,
                    Compass::SouthSouthEast => ScreenFacing::SouthSouthEast,
                } as i32,
                row: Some(row as i32),
                ..Default::default()
            })
            .collect();
        art(&NpcSprite {
            folder: "dragon".to_string(),
            frame_width: 153,
            frame_height: 128,
            columns: 8,
            ground_row: 109.0,
            facings,
            clips: vec![NpcClip {
                motion: SpriteAnim::Walk as i32,
                file: Some("walk.png".to_string()),
                frames: 8,
                hold_secs: 0.1,
                play: SpritePlay::Loop as i32,
                ..Default::default()
            }],
            ..Default::default()
        })
        .expect("decodes")
    }

    #[test]
    fn sixteen_way_art_draws_every_point_from_its_own_row() {
        let dragon = turned(16);
        assert_eq!(dragon.faults(), Vec::<String>::new());
        assert_eq!(dragon.rows(), 16);
        for (row, point) in Compass::EVERY.into_iter().enumerate() {
            assert_eq!(dragon.nearest(Motion::Walk, point), Some(point));
            assert_eq!(dragon.placed(Motion::Walk, point).unwrap().row, row as u32);
        }
    }

    #[test]
    fn eight_way_art_draws_a_sixteenth_from_its_nearer_side() {
        let dragon = turned(8);
        assert_eq!(dragon.faults(), Vec::<String>::new());
        assert_eq!(dragon.rows(), 8);
        let near = |point| dragon.nearest(Motion::Walk, point).unwrap();
        assert_eq!(near(Compass::SouthWest), Compass::SouthWest);
        assert_eq!(near(Compass::SouthSouthWest), Compass::SouthWest);
        assert_eq!(near(Compass::NorthNorthEast), Compass::NorthEast);
        assert_eq!(near(Compass::EastSouthEast), Compass::East);
        assert_eq!(
            dragon.placed(Motion::Walk, Compass::NorthWest).unwrap().row,
            3
        );
    }

    #[test]
    fn art_cut_a_sheet_a_facing_wraps_its_runs_and_names_each_sheet() {
        let mut sprite = NpcSprite {
            folder: "dragon".to_string(),
            frame_width: 484,
            frame_height: 302,
            columns: 4,
            ground_row: 250.0,
            ..Default::default()
        };
        let facings = [
            "south",
            "south-west",
            "west",
            "north-west",
            "north",
            "north-east",
            "east",
            "south-east",
        ]
        .map(|name| SpriteFacingCell {
            facing: ScreenFacing::from_str_name(&format!(
                "SCREEN_FACING_{}",
                name.replace('-', "_").to_uppercase()
            ))
            .expect("a point") as i32,
            row: Some(0),
            file: Some(format!("walk/{name}.png")),
            ..Default::default()
        })
        .to_vec();
        sprite.clips = vec![NpcClip {
            motion: kbve_proto::kbve::npc::v1::SpriteAnim::Walk as i32,
            frames: 12,
            hold_secs: 0.14,
            play: kbve_proto::kbve::npc::v1::SpritePlay::Loop as i32,
            facings,
            ..Default::default()
        }];
        let dragon = art(&sprite).expect("decodes");
        assert_eq!(
            dragon.faults(),
            Vec::<String>::new(),
            "twelve frames wrap four across"
        );
        let walk = dragon.clip(Motion::Walk).unwrap();
        assert!(walk.sheet_a_facing());
        assert_eq!(
            dragon.path_facing(walk, Compass::NorthWest),
            "dragon/walk/north-west.png"
        );
        assert_eq!(
            dragon.frame_of(walk),
            [484, 302],
            "no cell of its own: the sprite's"
        );
        assert_eq!(dragon.foot_of(walk), 242.0, "no foot column: the middle");
    }

    #[test]
    fn a_clip_cut_to_its_own_window_says_its_own_cell_and_where_it_aims() {
        let sprite = NpcSprite {
            folder: "dragon".to_string(),
            frame_width: 484,
            frame_height: 302,
            columns: 4,
            ground_row: 250.0,
            facings: vec![SpriteFacingCell {
                facing: ScreenFacing::South as i32,
                row: Some(0),
                file: Some("attack/south.png".to_string()),
                aim_x: Some(160.0),
                aim_y: Some(120.5),
                ..Default::default()
            }],
            clips: vec![NpcClip {
                motion: kbve_proto::kbve::npc::v1::SpriteAnim::Attack as i32,
                frames: 6,
                hold_secs: 0.1,
                play: kbve_proto::kbve::npc::v1::SpritePlay::Once as i32,
                frame_width: Some(332),
                frame_height: Some(213),
                ground_row: Some(162.0),
                foot_column: Some(166.5),
                ..Default::default()
            }],
            ..Default::default()
        };
        let dragon = art(&sprite).expect("decodes");
        let attack = dragon.clip(Motion::Attack).unwrap();
        assert_eq!(dragon.frame_of(attack), [332, 213]);
        assert_eq!(dragon.ground_of(attack), 162.0);
        assert_eq!(dragon.foot_of(attack), 166.5);
        // Asked facing a point it does not draw, it aims from the nearest it does.
        assert_eq!(
            dragon.aim(Motion::Attack, Compass::SouthSouthEast),
            Some([160.0, 120.5])
        );
    }

    /// The beats the server held blows for before they were read off the art.
    #[test]
    fn a_blow_lands_on_the_beat_it_always_has() {
        let windup = |slug: &str| NpcId::of(slug).art().and_then(Art::windup);
        assert_eq!(windup("poison-slime"), Some(5.0 * 0.07));
        assert_eq!(windup("demonic-slime"), Some(5.0 * 0.07));
        assert_eq!(windup("volcanic-slime"), Some(4.0 * 0.07));
        assert_eq!(windup("box-turtle"), Some(2.0 * 0.1));
        assert_eq!(windup("garden-worm"), Some(3.0 * 0.06));
        assert_eq!(windup("blue-jay"), None);
    }
}
