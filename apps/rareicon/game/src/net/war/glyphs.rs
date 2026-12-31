//! The command card's icons, drawn here as rectangles on a small grid rather
//! than shipped as art: the art pack is licensed and stays out of the tree.

use bevy::asset::RenderAssetUsages;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// Texels a side.
pub(super) const SIDE: u32 = 16;

/// What an icon shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Glyph {
    Line,
    Column,
    Wedge,
    Charge,
    Stop,
    Hold,
    Guard,
    Rejoin,
    Patrol,
    Border,
    Route,
    Aggressive,
    Guarding,
    Defensive,
    All,
    Next,
    Idle,
    March,
    Broken,
}

impl Glyph {
    pub(super) const ALL: [Glyph; 19] = [
        Glyph::Line,
        Glyph::Column,
        Glyph::Wedge,
        Glyph::Charge,
        Glyph::Stop,
        Glyph::Hold,
        Glyph::Guard,
        Glyph::Rejoin,
        Glyph::Patrol,
        Glyph::Border,
        Glyph::Route,
        Glyph::Aggressive,
        Glyph::Guarding,
        Glyph::Defensive,
        Glyph::All,
        Glyph::Next,
        Glyph::Idle,
        Glyph::March,
        Glyph::Broken,
    ];

    /// Its rectangles, as x, y, wide and high, from the top left.
    fn rects(self) -> &'static [(u8, u8, u8, u8)] {
        match self {
            Glyph::Line => &[(1, 7, 2, 2), (5, 7, 2, 2), (9, 7, 2, 2), (13, 7, 2, 2)],
            Glyph::Column => &[(7, 1, 2, 2), (7, 5, 2, 2), (7, 9, 2, 2), (7, 13, 2, 2)],
            Glyph::Wedge => &[
                (7, 2, 2, 2),
                (4, 6, 2, 2),
                (10, 6, 2, 2),
                (1, 10, 2, 2),
                (13, 10, 2, 2),
            ],
            Glyph::Charge => &[
                (2, 7, 9, 2),
                (10, 4, 2, 8),
                (12, 5, 2, 6),
                (14, 7, 2, 2),
                (0, 4, 4, 1),
                (0, 11, 4, 1),
            ],
            Glyph::Stop => &[(4, 4, 8, 8)],
            Glyph::Hold => &[(4, 1, 2, 13), (6, 2, 7, 5), (1, 14, 14, 2)],
            Glyph::Guard => &[(2, 10, 12, 3), (2, 4, 2, 6), (7, 3, 2, 7), (12, 4, 2, 6)],
            Glyph::Rejoin => &[
                (1, 5, 2, 2),
                (3, 7, 2, 2),
                (1, 9, 2, 2),
                (13, 5, 2, 2),
                (11, 7, 2, 2),
                (13, 9, 2, 2),
                (7, 7, 2, 2),
            ],
            Glyph::Patrol => &[
                (3, 3, 10, 2),
                (3, 11, 10, 2),
                (3, 3, 2, 10),
                (11, 3, 2, 10),
                (9, 1, 2, 2),
            ],
            Glyph::Border => &[
                (0, 4, 2, 8),
                (14, 4, 2, 8),
                (3, 7, 2, 2),
                (7, 7, 2, 2),
                (11, 7, 2, 2),
            ],
            Glyph::Route => &[
                (1, 13, 2, 2),
                (4, 10, 2, 2),
                (7, 8, 2, 2),
                (11, 2, 1, 11),
                (12, 2, 4, 4),
            ],
            Glyph::Aggressive => &[
                (12, 2, 2, 2),
                (10, 4, 2, 2),
                (8, 6, 2, 2),
                (6, 8, 2, 2),
                (3, 7, 2, 2),
                (7, 11, 2, 2),
                (3, 11, 2, 2),
            ],
            Glyph::Guarding => &[(5, 5, 6, 10), (4, 2, 2, 3), (7, 2, 2, 3), (10, 2, 2, 3)],
            Glyph::Defensive => &[(3, 2, 10, 7), (4, 9, 8, 2), (5, 11, 6, 2), (7, 13, 2, 2)],
            Glyph::All => &[
                (2, 2, 2, 2),
                (7, 2, 2, 2),
                (12, 2, 2, 2),
                (2, 7, 2, 2),
                (7, 7, 2, 2),
                (12, 7, 2, 2),
                (2, 12, 2, 2),
                (7, 12, 2, 2),
                (12, 12, 2, 2),
            ],
            Glyph::Next => &[(4, 3, 2, 10), (6, 5, 2, 6), (8, 7, 2, 2), (11, 3, 2, 10)],
            Glyph::Idle => &[
                (3, 3, 10, 2),
                (9, 5, 2, 2),
                (7, 7, 2, 2),
                (5, 9, 2, 2),
                (3, 11, 10, 2),
            ],
            Glyph::March => &[
                (2, 3, 2, 2),
                (4, 5, 2, 2),
                (6, 7, 2, 2),
                (4, 9, 2, 2),
                (2, 11, 2, 2),
                (8, 3, 2, 2),
                (10, 5, 2, 2),
                (12, 7, 2, 2),
                (10, 9, 2, 2),
                (8, 11, 2, 2),
            ],
            Glyph::Broken => &[
                (3, 1, 2, 6),
                (5, 1, 7, 4),
                (7, 8, 2, 6),
                (9, 11, 4, 2),
                (1, 14, 14, 2),
            ],
        }
    }

    /// Its texels, white where drawn, for a node to tint.
    fn texels(self) -> Vec<u8> {
        let side = SIDE as usize;
        let mut texels = vec![0; side * side * 4];
        for (x, y, wide, high) in self.rects() {
            for row in *y..y + high {
                for col in *x..x + wide {
                    let at = (usize::from(row) * side + usize::from(col)) * 4;
                    texels[at..at + 4].copy_from_slice(&[255; 4]);
                }
            }
        }
        texels
    }
}

/// Every glyph as an image, made once with the panel.
#[derive(Resource)]
pub(super) struct Glyphs(HashMap<Glyph, Handle<Image>>);

impl Glyphs {
    pub(super) fn made(images: &mut Assets<Image>) -> Glyphs {
        let made = Glyph::ALL.map(|glyph| {
            let image = Image::new(
                Extent3d {
                    width: SIDE,
                    height: SIDE,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                glyph.texels(),
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::RENDER_WORLD,
            );
            (glyph, images.add(image))
        });
        Glyphs(made.into_iter().collect())
    }

    pub(super) fn of(&self, glyph: Glyph) -> Handle<Image> {
        self.0.get(&glyph).cloned().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_draws_inside_its_grid_and_none_is_another() {
        let mut seen = Vec::new();
        for glyph in Glyph::ALL {
            for (x, y, wide, high) in glyph.rects() {
                assert!(
                    u32::from(x + wide) <= SIDE && u32::from(y + high) <= SIDE,
                    "{glyph:?}"
                );
            }
            let texels = glyph.texels();
            assert!(texels.iter().any(|one| *one > 0), "{glyph:?} is blank");
            assert!(!seen.contains(&texels), "{glyph:?} draws as another");
            seen.push(texels);
        }
    }
}
