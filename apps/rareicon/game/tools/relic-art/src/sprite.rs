use anyhow::{Context, Result, bail};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;

use crate::ramp::{DARK, INK, LIGHT, MID, Ramp};

/// The sprite, outline included: the game's grid.
pub const CELL: usize = 16;
/// The glyph inside it, leaving a pixel each side for the outline.
pub const INNER: usize = 14;
/// Each glyph pixel is a 9x9 box of the render. 126 rather than a round 128 so
/// the boxes divide evenly: a box straddling two pixels smears a thin stroke
/// across both and the threshold then drops it from each.
const BOX: usize = 9;
const RENDER: usize = INNER * BOX;

const MIN_COVER: f32 = 0.15;
const MAX_COVER: f32 = 0.70;
const MAX_PIECES: usize = 2;

pub type Mask = [[bool; INNER]; INNER];

/// The glyph painted white, so its alpha is its coverage whatever colour the
/// catalog drew it in.
pub fn whiten(svg: &str) -> String {
    svg.replace("currentColor", "#fff")
}

pub fn mask(svg: &str) -> Result<Mask> {
    let tree = usvg::Tree::from_str(&whiten(svg), &usvg::Options::default())
        .context("the SVG does not parse")?;
    let size = tree.size();
    let scale = RENDER as f32 / size.width().max(size.height());
    let (dx, dy) = (
        (RENDER as f32 - size.width() * scale) / 2.0,
        (RENDER as f32 - size.height() * scale) / 2.0,
    );
    let mut pixmap = Pixmap::new(RENDER as u32, RENDER as u32).context("no pixmap")?;
    resvg::render(
        &tree,
        Transform::from_row(scale, 0.0, 0.0, scale, dx, dy),
        &mut pixmap.as_mut(),
    );

    let alpha: Vec<u8> = pixmap.pixels().iter().map(|p| p.alpha()).collect();
    let mut mask = [[false; INNER]; INNER];
    for (y, row) in mask.iter_mut().enumerate() {
        for (x, cell) in row.iter_mut().enumerate() {
            let mut sum = 0u32;
            for by in 0..BOX {
                for bx in 0..BOX {
                    sum += u32::from(alpha[(y * BOX + by) * RENDER + x * BOX + bx]);
                }
            }
            *cell = sum as f32 / (255 * BOX * BOX) as f32 >= 0.5;
        }
    }
    Ok(mask)
}

pub fn coverage(mask: &Mask) -> f32 {
    mask.iter().flatten().filter(|&&on| on).count() as f32 / (INNER * INNER) as f32
}

/// 4-connected, so two strokes touching only at a corner count as two: at
/// this size a diagonal contact reads as a gap.
pub fn pieces(mask: &Mask) -> usize {
    let mut seen = [[false; INNER]; INNER];
    let mut count = 0;
    for y in 0..INNER {
        for x in 0..INNER {
            if !mask[y][x] || seen[y][x] {
                continue;
            }
            count += 1;
            let mut stack = vec![(x, y)];
            seen[y][x] = true;
            while let Some((x, y)) = stack.pop() {
                for (nx, ny) in around(x, y, INNER) {
                    if mask[ny][nx] && !seen[ny][nx] {
                        seen[ny][nx] = true;
                        stack.push((nx, ny));
                    }
                }
            }
        }
    }
    count
}

fn around(x: usize, y: usize, side: usize) -> impl Iterator<Item = (usize, usize)> {
    [(0, -1), (-1, 0), (1, 0), (0, 1)]
        .into_iter()
        .filter_map(move |(dx, dy): (isize, isize)| {
            let (nx, ny) = (x.checked_add_signed(dx)?, y.checked_add_signed(dy)?);
            (nx < side && ny < side).then_some((nx, ny))
        })
}

/// Why a glyph cannot be painted down as it is; it wants a hand-drawn
/// override or another variant.
pub fn gate(mask: &Mask) -> Result<()> {
    let cover = coverage(mask);
    if !(MIN_COVER..=MAX_COVER).contains(&cover) {
        bail!(
            "covers {:.0}% of the glyph, outside {:.0}-{:.0}%",
            cover * 100.0,
            MIN_COVER * 100.0,
            MAX_COVER * 100.0
        );
    }
    let n = pieces(mask);
    if n > MAX_PIECES {
        bail!("falls into {n} pieces, more than {MAX_PIECES}");
    }
    Ok(())
}

/// Which ramp entry each pixel of the 16px cell takes, `None` for clear.
///
/// The light comes from the top left, so a pixel facing it (the edge above
/// or left of it is open) is lit and one facing away is shaded. A pixel open
/// on both sides is a one-pixel stroke and stays mid: lit on one side and
/// shaded on the other would flicker along its length.
pub fn shade(mask: &Mask) -> [[Option<usize>; CELL]; CELL] {
    let on = |x: isize, y: isize| {
        (0..INNER as isize).contains(&x)
            && (0..INNER as isize).contains(&y)
            && mask[y as usize][x as usize]
    };
    let mut out = [[None; CELL]; CELL];
    for (cy, row) in out.iter_mut().enumerate() {
        for (cx, cell) in row.iter_mut().enumerate() {
            let (x, y) = (cx as isize - 1, cy as isize - 1);
            if on(x, y) {
                let lit = !on(x, y - 1) || !on(x - 1, y);
                let shaded = !on(x, y + 1) || !on(x + 1, y);
                *cell = Some(match (lit, shaded) {
                    (true, false) => LIGHT,
                    (false, true) => DARK,
                    _ => MID,
                });
            } else if on(x, y - 1) || on(x - 1, y) || on(x + 1, y) || on(x, y + 1) {
                *cell = Some(INK);
            }
        }
    }
    out
}

pub fn paint(mask: &Mask, ramp: &Ramp) -> Result<Pixmap> {
    let mut pixmap = Pixmap::new(CELL as u32, CELL as u32).context("no pixmap")?;
    let data = pixmap.data_mut();
    for (y, row) in shade(mask).iter().enumerate() {
        for (x, tone) in row.iter().enumerate() {
            if let Some(tone) = tone {
                let [r, g, b] = ramp[*tone];
                let i = (y * CELL + x) * 4;
                data[i..i + 4].copy_from_slice(&[r, g, b, 0xFF]);
            }
        }
    }
    Ok(pixmap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ramp;

    /// One unit a glyph pixel, so a shape on whole units masks exactly.
    fn svg(body: &str) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 14 14" fill="currentColor">{body}</svg>"#
        )
    }

    fn square() -> Mask {
        mask(&svg(r#"<rect x="3" y="3" width="7" height="7"/>"#)).unwrap()
    }

    #[test]
    fn current_color_is_painted_white() {
        assert_eq!(whiten(r#"fill="currentColor""#), r##"fill="#fff""##);
        // Unwhitened, currentColor resolves to black and the alpha is the
        // same, so the real check is that a stroke-only glyph still shows.
        let m = mask(&svg(
            r#"<path d="M2 7h10" stroke="currentColor" stroke-width="2" fill="none"/>"#,
        ))
        .unwrap();
        assert!(coverage(&m) > 0.0);
    }

    #[test]
    fn a_square_masks_to_a_square() {
        let m = square();
        assert_eq!(coverage(&m), 49.0 / 196.0);
        assert_eq!(pieces(&m), 1);
        for (y, row) in m.iter().enumerate() {
            for (x, &on) in row.iter().enumerate() {
                assert_eq!(on, (3..10).contains(&x) && (3..10).contains(&y), "{x},{y}");
            }
        }
        gate(&m).unwrap();
    }

    #[test]
    fn a_square_is_lit_from_the_top_left() {
        let s = shade(&square());
        // The glyph's 3..10 is the cell's 4..11.
        assert_eq!(s[4][6], Some(LIGHT), "top edge");
        assert_eq!(s[6][4], Some(LIGHT), "left edge");
        assert_eq!(s[10][6], Some(DARK), "bottom edge");
        assert_eq!(s[6][10], Some(DARK), "right edge");
        assert_eq!(s[7][7], Some(MID), "inside");
        // Lit on one side and shaded on the other.
        assert_eq!(s[4][10], Some(MID), "top right corner");
        assert_eq!(s[10][4], Some(MID), "bottom left corner");
        assert_eq!(s[3][6], Some(INK), "outline above");
        assert_eq!(s[11][6], Some(INK), "outline below");
        // 4-connected outline: the diagonal corner stays clear.
        assert_eq!(s[3][3], None);
        assert_eq!(s[0][0], None);
    }

    #[test]
    fn a_circle_passes_and_keeps_its_outline_inside_the_cell() {
        let m = mask(&svg(r#"<circle cx="7" cy="7" r="5"/>"#)).unwrap();
        gate(&m).unwrap();
        assert_eq!(pieces(&m), 1);
        let s = shade(&m);
        assert!(s.iter().flatten().any(|t| *t == Some(LIGHT)));
        assert!(s.iter().flatten().any(|t| *t == Some(DARK)));
        assert!(s.iter().flatten().any(|t| *t == Some(MID)));
        // Light gathers top left, shade bottom right.
        let mean_y = |tone| {
            let ys: Vec<usize> = s
                .iter()
                .enumerate()
                .flat_map(|(y, row)| {
                    row.iter()
                        .filter(move |t| **t == Some(tone))
                        .map(move |_| y)
                })
                .collect();
            ys.iter().sum::<usize>() as f32 / ys.len() as f32
        };
        assert!(mean_y(LIGHT) < mean_y(DARK));
        let p = paint(&m, ramp::named("ruby").unwrap()).unwrap();
        assert_eq!((p.width(), p.height()), (16, 16));
    }

    #[test]
    fn a_full_glyph_covers_too_much() {
        let m = mask(&svg(r#"<rect width="14" height="14"/>"#)).unwrap();
        assert!(gate(&m).unwrap_err().to_string().contains("covers 100%"));
    }

    #[test]
    fn a_speck_covers_too_little() {
        let m = mask(&svg(r#"<rect x="6" y="6" width="2" height="2"/>"#)).unwrap();
        assert!(gate(&m).unwrap_err().to_string().contains("covers"));
    }

    #[test]
    fn three_islands_are_too_many() {
        let m = mask(&svg(
            r#"<rect x="0" y="0" width="3" height="14"/><rect x="5" y="0" width="3" height="14"/><rect x="10" y="0" width="3" height="14"/>"#,
        ))
        .unwrap();
        assert_eq!(pieces(&m), 3);
        assert!(gate(&m).unwrap_err().to_string().contains("3 pieces"));
    }

    #[test]
    fn every_ramp_runs_light_to_ink() {
        let luma =
            |[r, g, b]: [u8; 3]| 299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b);
        for (name, r) in ramp::RAMPS {
            assert!(
                luma(r[LIGHT]) > luma(r[MID])
                    && luma(r[MID]) > luma(r[DARK])
                    && luma(r[DARK]) > luma(r[INK]),
                "{name}"
            );
            // Darker than the bag cell (#292B33) it is drawn over.
            assert!(luma(r[INK]) < luma([0x29, 0x2B, 0x33]), "{name}");
        }
    }
}
