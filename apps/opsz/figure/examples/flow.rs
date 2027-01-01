//! Writes someone in motion, a moment to a cell and a row to each thing they do: flow <file> [times]

use glam::Vec2;
use opsz_figure::actor::Actor;
use opsz_figure::draw::{HEIGHT, TURN, WIDTH};
use opsz_figure::looks::{Look, palette};

const DT: f32 = 1.0 / 60.0;
const ACROSS: usize = 12;
const TRIM: usize = 76;

/// How fast they go at a tick, which way, and what befalls them at it.
type Scene = fn(usize) -> (f32, f32, Act);

#[derive(PartialEq)]
enum Act {
    None,
    Strike,
    Hit,
}
use Act::{Hit, None, Strike};

const WALK: f32 = 3.4;
const RUN: f32 = 6.6;

const SCENES: [Scene; 9] = [
    |_| (0.0, -0.6, None),
    |_| (WALK, -1.2, None),
    |_| (RUN, -1.2, None),
    |_| (RUN, 0.9, None),
    |_| (RUN, 2.6, None),
    |t| (if t < 68 { RUN } else { 0.0 }, -1.2, None),
    |t| (WALK, if t < 70 { -1.2 } else { 1.9 }, None),
    |t| (WALK, -1.2, if t == 64 { Strike } else { None }),
    |t| (0.0, 1.0, if t == 64 { Hit } else { None }),
];

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("a file to write to");
    let times: u32 = args
        .next()
        .map_or(1, |t| t.parse().expect("a whole number of times"));
    let palette = palette();
    let mut cells = Vec::new();
    for scene in SCENES {
        let mut actor = Actor::new(Look::Operative, 0);
        let mut at = Vec2::ZERO;
        for tick in 0..60 + ACROSS * 4 {
            let (speed, turn, act) = scene(tick);
            let yaw = TURN + turn;
            at += Vec2::new(yaw.sin(), yaw.cos()) * speed * DT;
            match act {
                Strike => actor.strike(),
                Hit => actor.hit(-Vec2::new(yaw.sin(), yaw.cos())),
                None => {}
            }
            actor.step(DT, at, yaw);
            if tick >= 60 && tick % 4 == 0 {
                cells.push(actor.draw());
            }
        }
    }
    let (w, h) = (WIDTH - 2 * TRIM, HEIGHT - 72);
    let size = (
        (ACROSS * w) as u32 * times,
        (cells.len() / ACROSS * h) as u32 * times,
    );
    let picture = image::RgbaImage::from_fn(size.0, size.1, |x, y| {
        let (x, y) = ((x / times) as usize, (y / times) as usize);
        let pixel = cells[y / h * ACROSS + x / w].at(x % w + TRIM, y % h + 48) as usize;
        if pixel == 0 {
            return image::Rgba([0x6a, 0x76, 0x6c, 255]);
        }
        image::Rgba(palette[pixel * 4..pixel * 4 + 4].try_into().unwrap())
    });
    picture.save(file).expect("a picture");
}
