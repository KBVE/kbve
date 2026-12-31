//! The kit's frame: a box with two corners cut, drawn in code as a fill, an
//! edge and a glow, each white so a tint colours it, and 9-sliced to any size.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::{BorderRect, SliceScaleMode, TextureSlicer};

use super::motion::Tint;

pub const FILL: Handle<Image> = uuid_handle!("3c7f9a52-0e41-4b8d-9a6e-5d2b8f1c7e40");
pub const EDGE: Handle<Image> = uuid_handle!("b81e4d07-6a3c-4f25-8e19-c40a7d93f2b6");
pub const GLOW: Handle<Image> = uuid_handle!("5e2c81f4-97ab-4d36-b0e1-8c4f27a9d513");

/// Pixels of the image to one laid-out pixel, so the cut stays sharp to 2x.
const DENSITY: f32 = 2.0;
const SIZE: u32 = 96;
const CUT: f32 = 14.0 * DENSITY;
const LINE: f32 = 1.5 * DENSITY;
const SLICE: f32 = 18.0 * DENSITY;
/// Laid-out pixels a glow reaches past the frame's outline.
const HALO: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    Fill,
    Edge,
    Glow,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(PreStartup, make);
}

fn make(mut images: ResMut<Assets<Image>>) {
    for (handle, layer) in [
        (FILL, Layer::Fill),
        (EDGE, Layer::Edge),
        (GLOW, Layer::Glow),
    ] {
        if let Err(why) = images.insert(handle.id(), drawn(layer)) {
            warn!("ui: a frame is not made: {why}");
        }
    }
}

/// Signed distance from the frame's outline, negative inside.
fn distance(at: Vec2) -> f32 {
    let s = SIZE as f32;
    let diagonal = std::f32::consts::FRAC_1_SQRT_2;
    [
        -at.x,
        at.x - s,
        -at.y,
        at.y - s,
        (CUT - at.x - at.y) * diagonal,
        (at.x + at.y - (2.0 * s - CUT)) * diagonal,
    ]
    .into_iter()
    .fold(f32::MIN, f32::max)
}

/// How much of a texel is covered; the glow's image is the frame's grown by
/// its halo all round, so `at` is offset by it.
fn coverage(layer: Layer, at: Vec2) -> f32 {
    match layer {
        Layer::Fill => (0.5 - distance(at)).clamp(0.0, 1.0),
        Layer::Edge => {
            let d = distance(at);
            (LINE * 0.5 + 0.5 - (d + LINE * 0.5).abs()).clamp(0.0, 1.0)
        }
        Layer::Glow => {
            let out = distance(at - Vec2::splat(HALO * DENSITY)) / (HALO * DENSITY);
            (1.0 - out.clamp(0.0, 1.0)).powi(2)
        }
    }
}

fn drawn(layer: Layer) -> Image {
    let side = match layer {
        Layer::Glow => SIZE + (2.0 * HALO * DENSITY) as u32,
        _ => SIZE,
    };
    let format = TextureFormat::Rgba8UnormSrgb;
    let mut data = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let alpha = coverage(layer, Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
            data.extend_from_slice(&[255, 255, 255, (alpha * 255.0).round() as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        format,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// One of the frame's images tinted `colour`, its corners as large as the
/// screens are drawn.
pub fn sliced(image: Handle<Image>, colour: Color) -> ImageNode {
    sliced_at(image, colour, super::scale())
}

/// As [`sliced`], on a screen drawn `scale` times its laid-out size.
pub fn sliced_at(image: Handle<Image>, colour: Color, scale: f32) -> ImageNode {
    let border = match image == GLOW {
        true => SLICE + HALO * DENSITY,
        false => SLICE,
    };
    ImageNode {
        color: colour,
        image,
        image_mode: NodeImageMode::Sliced(TextureSlicer {
            border: BorderRect::all(border),
            center_scale_mode: SliceScaleMode::Stretch,
            sides_scale_mode: SliceScaleMode::Stretch,
            max_corner_scale: scale / DENSITY,
        }),
        ..default()
    }
}

/// How a frame is coloured: at rest, and lit with its piece when given.
#[derive(Clone, Copy, Debug)]
pub struct Framed {
    pub fill: Color,
    pub edge: Color,
    pub lit_fill: Option<Color>,
    pub lit_edge: Option<Color>,
    pub glow: Option<Color>,
}

impl Framed {
    pub fn new(fill: Color, edge: Color) -> Self {
        Self {
            fill,
            edge,
            lit_fill: None,
            lit_edge: None,
            glow: None,
        }
    }

    pub fn lit(mut self, fill: Color, edge: Color, glow: Color) -> Self {
        self.lit_fill = Some(fill);
        self.lit_edge = Some(edge);
        self.glow = Some(glow);
        self
    }
}

/// `piece` framed: a glow, fill and edge laid behind whatever it holds, so
/// its padding and layout are its own.
pub fn frame(commands: &mut Commands, piece: Entity, framed: Framed) {
    frame_at(commands, piece, framed, super::scale());
}

/// As [`frame`], on a screen drawn `scale` times its laid-out size.
pub fn frame_at(commands: &mut Commands, piece: Entity, framed: Framed, scale: f32) {
    let behind = |inset: f32, below: i32| {
        (
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(-inset),
                right: Val::Px(-inset),
                top: Val::Px(-inset),
                bottom: Val::Px(-inset),
                ..default()
            },
            ZIndex(below),
            Pickable::IGNORE,
            ChildOf(piece),
        )
    };
    if let Some(glow) = framed.glow {
        commands.spawn((
            behind(HALO * scale, -3),
            sliced_at(GLOW, Color::NONE, scale),
            Tint {
                by: piece,
                rest: Color::NONE,
                lit: glow,
            },
        ));
    }
    let mut fill = commands.spawn((behind(0.0, -2), sliced_at(FILL, framed.fill, scale)));
    if let Some(lit) = framed.lit_fill {
        fill.insert(Tint {
            by: piece,
            rest: framed.fill,
            lit,
        });
    }
    let mut edge = commands.spawn((behind(0.0, -1), sliced_at(EDGE, framed.edge, scale)));
    if let Some(lit) = framed.lit_edge {
        edge.insert(Tint {
            by: piece,
            rest: framed.edge,
            lit,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cut_corners_are_empty_and_the_middle_full() {
        let s = SIZE as f32;
        assert_eq!(coverage(Layer::Fill, Vec2::new(0.5, 0.5)), 0.0);
        assert_eq!(coverage(Layer::Fill, Vec2::new(s - 0.5, s - 0.5)), 0.0);
        assert_eq!(coverage(Layer::Fill, Vec2::new(s - 0.5, 0.5)), 1.0);
        assert_eq!(coverage(Layer::Fill, Vec2::splat(s / 2.0)), 1.0);
    }

    #[test]
    fn the_edge_is_a_line_round_the_outline_and_not_inside() {
        let s = SIZE as f32;
        assert_eq!(coverage(Layer::Edge, Vec2::splat(s / 2.0)), 0.0);
        assert!(coverage(Layer::Edge, Vec2::new(s / 2.0, 1.0)) > 0.9);
        let on_the_cut = Vec2::splat(CUT / 2.0 + 1.0);
        assert!(coverage(Layer::Edge, on_the_cut) > 0.5);
    }

    const _: () = assert!(
        CUT + LINE < SLICE,
        "the cut stays out of the stretched middle"
    );
    const _: () = assert!(2.0 * SLICE < SIZE as f32, "the slices leave a middle");
}
