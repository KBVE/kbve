//! A model rendered a facing at a time, layer by layer, and packed as palette
//! indices: each facing cropped to its window of the render's cell and
//! shelf-packed into sheets, with a `.wings` layout saying where each crop sits
//! in the cell and in its sheet. A layer with poses (a wing's flap, a wheel's
//! spin) holds one crop a pose in the one window, so the poses stack.

use crate::iso::Sprite;
use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use bevy::sprite::Anchor;
use serde::Deserialize;

pub struct PackedPlugin;

impl Plugin for PackedPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<Layout>()
            .init_asset_loader::<LayoutLoader>();
    }
}

/// A layer: its layout, and its sheets once the layout says how many there are.
pub struct Packed {
    base: &'static str,
    layout: Handle<Layout>,
    sheets: Vec<Handle<Image>>,
}

impl Packed {
    pub fn new(assets: &AssetServer, base: &'static str) -> Self {
        Packed {
            base,
            layout: assets.load(format!("{base}.wings")),
            sheets: Vec::new(),
        }
    }

    /// How many facings it was rendered at, once its layout has loaded.
    pub fn facings(&self, layouts: &Assets<Layout>) -> Option<u32> {
        layouts
            .get(&self.layout)
            .map(|layout| layout.facings.len() as u32)
    }

    /// Art pixels across the cell each facing was rendered in, once its
    /// layout has loaded.
    pub fn cell(&self, layouts: &Assets<Layout>) -> Option<u32> {
        layouts.get(&self.layout).map(|layout| layout.cell)
    }

    /// `facing`'s crop in the pose `pose` picks: its sheet, where in it, and
    /// the anchor that puts it where it was in the cell, `lift` up.
    pub fn cut(
        &mut self,
        assets: &AssetServer,
        layouts: &Assets<Layout>,
        facing: usize,
        pose: impl Fn(&Layout) -> usize,
        lift: f32,
    ) -> Option<(Handle<Image>, Rect, Anchor)> {
        let layout = layouts.get(&self.layout)?;
        if self.sheets.is_empty() {
            self.sheets = (0..layout.sheets.max(1))
                .map(|n| assets.load(format!("{}-{n}.idx", self.base)))
                .collect();
        }
        let crop = layout.facings.get(facing)?;
        let at = crop.at.get(pose(layout))?;
        let (x, y) = (*at.first()? as f32, *at.get(1)? as f32);
        let sheet = self.sheets.get(at.get(2).copied().unwrap_or(0) as usize)?;
        let [_, _, width, height] = crop.window.map(|v| v as f32);
        Some((
            sheet.clone(),
            Rect::new(x, y, x + width, y + height),
            perched(layout.cell, crop.window, lift),
        ))
    }

    /// [`Packed::cut`], only what of the crop lies inside `part`, a box of
    /// the cell as `[x, y, width, height]`: nothing where they miss.
    pub fn cut_within(
        &mut self,
        assets: &AssetServer,
        layouts: &Assets<Layout>,
        facing: usize,
        pose: impl Fn(&Layout) -> usize,
        lift: f32,
        part: [i32; 4],
    ) -> Option<(Handle<Image>, Rect, Anchor)> {
        let (sheet, rect, _) = self.cut(assets, layouts, facing, pose, lift)?;
        let layout = layouts.get(&self.layout)?;
        let window = layout.facings.get(facing)?.window.map(|v| v as i32);
        let [left, top] = [window[0].max(part[0]), window[1].max(part[1])];
        let right = (window[0] + window[2]).min(part[0] + part[2]);
        let bottom = (window[1] + window[3]).min(part[1] + part[3]);
        if right <= left || bottom <= top {
            return None;
        }
        let inside = [left, top, right - left, bottom - top].map(|v| v as u32);
        let from = rect.min + Vec2::new((left - window[0]) as f32, (top - window[1]) as f32);
        Some((
            sheet,
            Rect::from_corners(from, from + Vec2::new(inside[2] as f32, inside[3] as f32)),
            perched(layout.cell, inside, lift),
        ))
    }
}

/// Where each facing of a layer sits, as `pack_indexed.py` writes it.
#[derive(Asset, TypePath, Deserialize)]
pub struct Layout {
    pub cell: u32,
    /// How many sheets the crops are packed into.
    #[serde(default)]
    pub sheets: u32,
    pub poses: Vec<String>,
    pub facings: Vec<Facing>,
}

#[derive(Deserialize)]
pub struct Facing {
    /// In the cell, pixels from its top left: x, y, width, height.
    pub window: [u32; 4],
    /// Each pose's top left in its sheet, and which sheet.
    pub at: Vec<Vec<u32>>,
}

#[derive(Debug, thiserror::Error)]
pub enum LayoutLoadError {
    #[error("reading asset: {0}")]
    Io(#[from] std::io::Error),
    #[error("parsing the wings layout: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Default, TypePath)]
struct LayoutLoader;

impl AssetLoader for LayoutLoader {
    type Asset = Layout;
    type Settings = ();
    type Error = LayoutLoadError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _context: &mut LoadContext<'_>,
    ) -> Result<Layout, LayoutLoadError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    fn extensions(&self) -> &[&str] {
        &["wings"]
    }
}

/// `sheet`'s `rect` on the sprite, drawn `density` art pixels to a world
/// pixel and raised by `raised`, touching each only when it changes.
pub fn show(
    sprite: &mut Mut<Sprite>,
    anchor: &mut Mut<Anchor>,
    sheet: Handle<Image>,
    rect: Rect,
    raised: Anchor,
    density: f32,
) {
    if sprite.image != sheet {
        sprite.image = sheet;
    }
    if sprite.rect != Some(rect) {
        sprite.rect = Some(rect);
        sprite.custom_size = Some(rect.size() / density);
    }
    anchor.set_if_neq(raised);
}

/// The anchor that puts `window`, a crop of the cell, where it was in that
/// cell: its middle from the cell's, up the screen, plus the cell's middle
/// from the ground, `lift` pixels of art up.
pub fn perched(cell: u32, window: [u32; 4], lift: f32) -> Anchor {
    let [left, top, width, height] = window.map(|v| v as f32);
    let half = cell as f32 / 2.0;
    let from_middle = Vec2::new(left + width / 2.0 - half, half - (top + height / 2.0));
    let raised = Vec2::new(0.0, half + lift) + from_middle;
    Anchor(-raised / Vec2::new(width, height).max(Vec2::ONE))
}

/// Of `facings` renders, rendered toward the camera first and turning
/// clockwise seen from above, the one pointing along `heading`, a direction on
/// the ground. Taken from the ground direction as the camera sees it rather
/// than from the screen, where the pitch squashes a diagonal off forty-five
/// degrees.
pub fn facing(heading: Vec2, facings: u32) -> usize {
    (turned(heading, facings).round() as i32).rem_euclid(facings as i32) as usize
}

/// The heading on the ground that `facing` of `facings` is drawn along: the
/// middle of the turn it is shown for.
pub fn heading(facing: usize, facings: u32) -> Vec2 {
    let n = facings.max(1) as f32;
    let off = |heading: Vec2| {
        let off = (turned(heading, facings) - facing as f32).rem_euclid(n);
        off.min(n - off)
    };
    (0..3600)
        .map(|tenth| Vec2::from_angle((tenth as f32 / 10.0).to_radians()))
        .min_by(|a, b| off(*a).total_cmp(&off(*b)))
        .unwrap_or(Vec2::NEG_Y)
}

/// Of a facing, how far past the line halfway to the next a heading must
/// turn before that next is shown.
const HELD_PAST: f32 = 0.2;

/// [`facing`], but `was` kept until the heading has turned [`HELD_PAST`] of a
/// facing beyond the line between them: a cart pulled along that line showed
/// one and then the other, frame by frame.
pub fn facing_held(heading: Vec2, facings: u32, was: usize) -> usize {
    let n = facings as f32;
    let off = (turned(heading, facings) - was as f32 + n / 2.0).rem_euclid(n) - n / 2.0;
    match off.abs() <= 0.5 + HELD_PAST {
        true => was,
        false => facing(heading, facings),
    }
}

/// `heading` in facings turned from the first, unrounded.
fn turned(heading: Vec2, facings: u32) -> f32 {
    (-90.0 - seen(heading).to_angle().to_degrees()) / (360.0 / facings as f32)
}

/// A direction on the ground as the camera faces it, unsquashed: x across the
/// screen, y away from the camera.
fn seen(heading: Vec2) -> Vec2 {
    let screen = super::on_screen(heading);
    Vec2::new(screen.x, screen.y / super::squash()).normalize_or_zero()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELL: u32 = 1280;
    const LIFT: f32 = 192.0;

    #[test]
    fn the_whole_cell_sits_its_lift_off_the_ground() {
        assert_eq!(
            perched(CELL, [0, 0, CELL, CELL], 0.0),
            Anchor::BOTTOM_CENTER
        );
        assert_eq!(
            perched(CELL, [0, 0, CELL, CELL], LIFT),
            Anchor(Vec2::new(0.0, -0.5 - LIFT / CELL as f32))
        );
    }

    #[test]
    fn a_window_low_in_the_cell_is_raised_less() {
        let low = perched(CELL, [0, CELL / 2, CELL, CELL / 2], LIFT).0.y * (CELL / 2) as f32;
        let high = perched(CELL, [0, 0, CELL, CELL / 2], LIFT).0.y * (CELL / 2) as f32;
        assert_eq!(high - low, -((CELL / 2) as f32));
    }

    #[test]
    fn a_heading_on_the_line_between_two_facings_keeps_the_one_it_had() {
        let step = std::f32::consts::TAU / 32.0;
        let first = facing(Vec2::from_angle(0.3), 32);
        let edge = (0..64)
            .map(|n| Vec2::from_angle(0.3 + step * n as f32 / 16.0))
            .find(|heading| facing(*heading, 32) != first)
            .unwrap();
        assert_eq!(facing_held(edge, 32, first), first);
        let past = (0..64)
            .map(|n| Vec2::from_angle(0.3 + step * n as f32 / 16.0))
            .find(|heading| facing_held(*heading, 32, first) != first)
            .unwrap();
        assert_ne!(facing_held(past, 32, first), first);
    }

    #[test]
    fn every_facing_is_drawn_along_its_own_heading() {
        for facings in [16, 32] {
            for n in 0..facings as usize {
                let along = heading(n, facings);
                assert_eq!(facing(along, facings), n, "{n} of {facings}");
                assert_eq!(facing_held(along, facings, (n + 1) % facings as usize), n);
            }
        }
    }

    #[test]
    fn the_front_follows_the_heading_round_the_screen() {
        let along = |screen: Vec2, facings| {
            let ground = Vec2::new(screen.x - screen.y, screen.x + screen.y);
            facing(ground, facings)
        };
        assert_eq!(along(Vec2::NEG_Y, 32), 0);
        assert_eq!(
            along(Vec2::from_angle(-1.25 * std::f32::consts::FRAC_PI_2), 32),
            2
        );
        assert_eq!(along(Vec2::new(-1.0, -1.0), 32), 4);
        assert_eq!(along(Vec2::NEG_X, 32), 8);
        assert_eq!(along(Vec2::Y, 32), 16);
        assert_eq!(along(Vec2::X, 32), 24);
        assert_eq!(along(Vec2::new(1.0, -1.0), 32), 28);
        assert_eq!(along(Vec2::NEG_X, 16), 4);
        assert_eq!(along(Vec2::X, 16), 12);
    }
}
