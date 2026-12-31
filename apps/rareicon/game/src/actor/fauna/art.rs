//! A creature's art as this game cuts it: the [`Art`] its `docs/npcdb` row
//! describes, turned into the atlas layouts, anchors and [`Clip`]s every rig
//! plays. A rig asks this which cell is its east; it never knows.

use bevy::prelude::*;
use bevy::sprite::Anchor;
use rareicon_world::art::{Art, Compass, Motion};
use rareicon_world::sheet::NpcId;

use super::{Cells, Clip};
use crate::actor::memao::Facing;

/// The one place a screen facing becomes the compass the rows are written in.
pub fn compass(facing: Facing) -> Compass {
    match facing {
        Facing::Front => Compass::South,
        Facing::Back => Compass::North,
        Facing::Left => Compass::West,
        Facing::Right => Compass::East,
    }
}

/// Which of the sixteen points a body heading `going` on the ground is turned,
/// read through the camera: off the screen, the pitch squashes a diagonal off
/// forty-five degrees. `None` standing still.
pub fn turned(going: Vec2) -> Option<Compass> {
    bearing(going).map(Compass::toward)
}

/// [`turned`] before it is rounded to a point: degrees clockwise from south,
/// for a body drawn turned any way at all.
pub fn bearing(going: Vec2) -> Option<f32> {
    let screen = crate::iso::on_screen(going);
    let seen = Vec2::new(screen.x, screen.y / crate::iso::squash()).try_normalize()?;
    Some(-90.0 - seen.to_angle().to_degrees())
}

/// One look of one creature, as drawn.
#[derive(Clone, Copy, Debug)]
pub struct Rig {
    slug: &'static str,
    art: &'static Art,
}

impl Rig {
    /// The look the row `slug` is born with.
    ///
    /// Panics on a row with none, as `sheet::of` does on a row with no sheet:
    /// a creature spawned with no art is a typo, and drawing nothing would
    /// hide it.
    pub fn of(slug: &'static str) -> Rig {
        Rig {
            slug,
            art: NpcId::of(slug)
                .art()
                .unwrap_or_else(|| panic!("docs/npcdb/{slug} has no sprites")),
        }
    }

    /// The row's look called `form`.
    pub fn form(slug: &'static str, form: &str) -> Rig {
        Rig {
            slug,
            art: NpcId::of(slug)
                .art_as(form)
                .unwrap_or_else(|| panic!("docs/npcdb/{slug} has no {form} sprite")),
        }
    }

    pub fn art(&self) -> &'static Art {
        self.art
    }

    /// One cell, in pixels.
    pub fn frame(&self) -> UVec2 {
        UVec2::from_array(self.art.frame)
    }

    pub fn columns(&self) -> u32 {
        self.art.columns
    }

    pub fn rows(&self) -> u32 {
        self.art.rows()
    }

    pub fn ground_row(&self) -> f32 {
        self.art.ground_row
    }

    /// The feet, as a fraction of the cell from its middle: the body sits where
    /// the art put it in its cell, and anchoring to the cell floor would float
    /// it above the ground it sorts on.
    pub fn foot(&self) -> Anchor {
        let tall = self.frame().y as f32;
        Anchor(Vec2::new(0.0, -(self.ground_row() - tall / 2.0) / tall))
    }

    /// One copy of its clips, cell for cell.
    pub fn grid(&self) -> TextureAtlasLayout {
        TextureAtlasLayout::from_grid(self.frame(), self.columns(), self.rows(), None, None)
    }

    /// Where its block starts, on a sheet it shares with others or alone.
    pub fn cells(&self) -> Cells {
        let [across, down] = self.art.origin;
        Cells {
            columns: self.columns(),
            first: down * self.columns() + across,
        }
    }

    fn part(&self, motion: Motion) -> &'static rareicon_world::art::Clip {
        self.art
            .clip(motion)
            .unwrap_or_else(|| panic!("docs/npcdb/{} draws no {motion:?}", self.slug))
    }

    /// `motion` facing `facing`, as a row of the atlas [`Self::grid`] lays out.
    pub fn clip(&self, motion: Motion, facing: Facing) -> Clip {
        let row = self
            .art
            .placed(motion, compass(facing))
            .unwrap_or_else(|| {
                panic!(
                    "docs/npcdb/{} draws no {motion:?} facing {facing:?}",
                    self.slug
                )
            })
            .row;
        Clip {
            row,
            ..self.timed(motion)
        }
    }

    /// `motion` turned toward `compass`, from the nearest point the art draws,
    /// as a row of `motion`'s own sheet: for art turned more ways than
    /// [`Facing`] has.
    pub fn toward(&self, motion: Motion, compass: Compass) -> Clip {
        let drawn = self.drawn(motion, compass);
        let row = self
            .art
            .cell(motion, drawn)
            .expect("nearest names a point it draws")
            .row;
        Clip {
            row,
            ..self.timed(motion)
        }
    }

    /// The point `motion` is drawn from nearest `compass`.
    pub fn drawn(&self, motion: Motion, compass: Compass) -> Compass {
        self.art
            .nearest(motion, compass)
            .unwrap_or_else(|| panic!("docs/npcdb/{} draws no {motion:?}", self.slug))
    }

    /// The pixel row of `motion`'s cell the feet stand on.
    pub fn ground_of(&self, motion: Motion) -> f32 {
        self.art.ground_of(self.part(motion))
    }

    /// The pixel column of `motion`'s cell the feet stand over.
    pub fn foot_column_of(&self, motion: Motion) -> f32 {
        self.art.foot_of(self.part(motion))
    }

    /// Where `motion` turned toward `compass` aims from, in world units off
    /// the feet, if its row says.
    pub fn aim_of(&self, motion: Motion, compass: Compass) -> Option<Vec2> {
        let [x, y] = self.art.aim(motion, compass)?;
        Some(Vec2::new(
            x - self.foot_column_of(motion),
            self.ground_of(motion) - y,
        ))
    }

    /// Cells across and down `motion`'s own sheet, or each of its facings'.
    pub fn own_size(&self, motion: Motion) -> (u32, u32) {
        let part = self.part(motion);
        let run = part.column + part.frames;
        match part.sheet_a_facing() {
            true => {
                let across = self.columns().min(run);
                (across, run.div_ceil(across))
            }
            false => (run, self.art.depth(part)),
        }
    }

    /// Where `motion`'s cells start on its own sheet, for [`Playing::shift`].
    ///
    /// [`Playing::shift`]: super::Playing::shift
    pub fn own_cells(&self, motion: Motion) -> Cells {
        Cells {
            columns: self.own_size(motion).0,
            first: 0,
        }
    }

    /// `motion`'s frames and their pace, on row nought: for a rig that lays
    /// its own atlas out.
    pub fn timed(&self, motion: Motion) -> Clip {
        let part = self.part(motion);
        Clip {
            row: 0,
            column: part.column,
            frames: part.frames,
            hold: part.hold,
            play: part.play,
        }
    }

    /// Whether `motion` facing `facing` is drawn mirrored.
    pub fn flip(&self, motion: Motion, facing: Facing) -> bool {
        self.art
            .cell(motion, compass(facing))
            .is_some_and(|cell| cell.flip)
    }

    pub fn frames(&self, motion: Motion) -> u32 {
        self.part(motion).frames
    }

    /// Seconds a frame of `motion` is shown.
    pub fn hold(&self, motion: Motion) -> f32 {
        self.part(motion).hold
    }

    /// The frame of `motion` a blow lands on.
    pub fn lands(&self, motion: Motion) -> u32 {
        self.part(motion)
            .lands
            .unwrap_or_else(|| panic!("docs/npcdb/{} lands no blow with {motion:?}", self.slug))
    }

    /// What it draws, in the row's order.
    pub fn motions(&self) -> impl Iterator<Item = Motion> + 'static {
        self.art.clips.iter().map(|clip| clip.motion)
    }

    /// Asset paths of every sheet it is cut from, in [`Self::motions`] order.
    pub fn sheets(&self) -> Vec<String> {
        self.art
            .clips
            .iter()
            .map(|clip| self.art.path(clip))
            .collect()
    }

    /// The shared sheet's asset path. Panics on art cut from several.
    pub fn sheet(&self) -> String {
        self.art.path(&self.art.clips[0])
    }

    /// Rows of its own sheet `motion` takes, and where they start in the atlas.
    pub fn stacked(&self, motion: Motion) -> (u32, u32) {
        (self.art.depth(self.part(motion)), self.art.above(motion))
    }

    /// Whether `other` cuts into the same atlas cell for cell and stands on
    /// the same row of a cell, so the two can share one layout.
    pub fn laid_like(&self, other: &Rig) -> bool {
        let stack = |rig: &Rig| {
            rig.art
                .clips
                .iter()
                .map(|clip| (clip.motion, rig.art.depth(clip)))
                .collect::<Vec<_>>()
        };
        self.frame() == other.frame()
            && self.columns() == other.columns()
            && self.rows() == other.rows()
            && self.ground_row() == other.ground_row()
            && stack(self) == stack(other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACINGS: [Facing; 4] = [Facing::Front, Facing::Back, Facing::Left, Facing::Right];

    /// Every rig the game draws through [`Rig::clip`]. Not the golem, which
    /// bakes its mirror into an atlas of its own; `minion` holds that one.
    fn rigs() -> Vec<Rig> {
        let mut rigs: Vec<Rig> = rareicon_world::sheet::SLIMES
            .iter()
            .chain(&rareicon_world::sheet::BIRDS)
            .chain(&["box-turtle", "garden-worm"])
            .map(|slug| Rig::of(slug))
            .collect();
        rigs.push(Rig::form("minion", "risen"));
        rigs
    }

    #[test]
    fn every_motion_of_every_creature_facing_every_way_is_a_cell_of_its_atlas() {
        for rig in rigs() {
            let layout = rig.grid();
            let cells = rig.cells();
            for motion in rig.motions() {
                for facing in FACINGS {
                    let clip = rig.clip(motion, facing);
                    assert!(clip.frames > 0 && clip.frames <= rig.columns());
                    let first = cells.first + clip.row * cells.columns + clip.column;
                    let last = first + clip.frames - 1;
                    assert!(
                        (last as usize) < layout.textures.len(),
                        "{}'s {motion:?} facing {facing:?} runs off its atlas",
                        rig.slug
                    );
                }
            }
        }
    }

    #[test]
    fn a_heading_on_the_ground_turns_the_way_the_screen_shows_it() {
        // Screen directions, taken back to the ground they are drawn from.
        let along = |screen: Vec2| turned(Vec2::new(screen.x - screen.y, screen.x + screen.y));
        assert_eq!(along(Vec2::NEG_Y), Some(Compass::South));
        assert_eq!(along(Vec2::new(-1.0, -1.0)), Some(Compass::SouthWest));
        assert_eq!(along(Vec2::NEG_X), Some(Compass::West));
        assert_eq!(along(Vec2::Y), Some(Compass::North));
        assert_eq!(along(Vec2::X), Some(Compass::East));
        assert_eq!(turned(Vec2::ZERO), None);
    }

    #[test]
    fn the_dragon_is_turned_to_every_point_of_eight() {
        let dragon = Rig::of("dragon");
        let eight = [
            Compass::South,
            Compass::SouthWest,
            Compass::West,
            Compass::NorthWest,
            Compass::North,
            Compass::NorthEast,
            Compass::East,
            Compass::SouthEast,
        ];
        for point in eight {
            assert_eq!(dragon.drawn(Motion::Walk, point), point);
        }
        assert_eq!(
            dragon.drawn(Motion::Walk, Compass::SouthSouthWest),
            Compass::SouthWest
        );
    }

    #[test]
    fn the_feet_are_the_ground_row() {
        let slime = Rig::of("poison-slime");
        assert_eq!(slime.foot().0, Vec2::new(0.0, -(40.0 - 32.0) / 64.0));
        assert_eq!(Rig::of("crow").foot(), Anchor::BOTTOM_CENTER);
    }

    /// One test swaps for the whole binary, so no other swap lands between
    /// reading a rig and reading the table.
    #[cfg(feature = "dev")]
    #[test]
    fn every_held_rig_reads_the_swapped_art() {
        use crate::actor::fauna::{bird, dragon, slime, turtle, worm};
        use crate::actor::minion;

        let held = [
            (&minion::GOLEM, "minion", None),
            (&minion::RISEN, "minion", Some("risen")),
            (&worm::ART, "garden-worm", None),
            (&dragon::ART, "dragon", None),
            (&turtle::ART, "box-turtle", None),
            (&bird::LAID, "cardinal", None),
            (&bird::JAY, "blue-jay", None),
            (&slime::LAID, "poison-slime", None),
        ];
        let now = |slug: &str, form: Option<&str>| {
            let id = NpcId::of(slug);
            form.map_or_else(|| id.art(), |form| id.art_as(form))
                .unwrap()
        };
        let before: Vec<_> = held.iter().map(|(rig, ..)| rig.art()).collect();
        for ((rig, slug, form), before) in held.iter().zip(&before) {
            assert!(std::ptr::eq(rig.art(), now(slug, *form)), "{slug}");
            assert!(std::ptr::eq(*before, now(slug, *form)), "{slug}");
        }

        let rows = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/npcdb");
        let read = kbve_registry::npcdb::read(&rows).expect("the creature rows read");
        rareicon_world::art::swap(&read).unwrap();

        for ((rig, slug, form), before) in held.iter().zip(&before) {
            assert!(!std::ptr::eq(rig.art(), *before), "{slug} kept the old art");
            assert!(std::ptr::eq(rig.art(), now(slug, *form)), "{slug}");
        }
    }
}
