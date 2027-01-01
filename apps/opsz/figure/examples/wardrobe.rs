//! Writes the operative with more and more on, from four sides and on the move: wardrobe <file> [times]

use glam::Vec2;
use opsz_figure::actor::Actor;
use opsz_figure::draw::{HEIGHT, TURN, WIDTH};
use opsz_figure::looks::{Look, Wear, palette};

const DT: f32 = 1.0 / 60.0;
const TRIM: usize = 56;
/// Which way they face, and metres a second.
const WAYS: [(f32, f32); 6] = [
    (-0.5, 0.0),
    (-1.57, 0.0),
    (2.6, 0.0),
    (0.9, 0.0),
    (-1.2, 3.4),
    (0.9, 6.0),
];

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("a file to write to");
    let times: u32 = args
        .next()
        .map_or(1, |t| t.parse().expect("a whole number of times"));
    let palette = palette();
    let legs = Wear {
        trousers: true,
        boots: true,
        ..Wear::NONE
    };
    let coat = Wear {
        coat: true,
        ..Wear::NONE
    };
    let rows = [Wear::NONE, legs, coat, Wear::ALL];
    let mut cells = Vec::new();
    for wear in rows {
        for (turn, speed) in WAYS {
            let yaw = TURN + turn;
            let step = Vec2::new(yaw.sin(), yaw.cos()) * speed * DT;
            let mut actor = Actor::new(Look::Operative, 0);
            actor.wear = wear;
            for tick in 0..100 {
                actor.step(DT, step * tick as f32, yaw);
            }
            cells.push(actor.draw());
        }
    }
    let (w, h) = (WIDTH - 2 * TRIM, HEIGHT - TRIM);
    let size = (
        (WAYS.len() * w) as u32 * times,
        (rows.len() * h) as u32 * times,
    );
    let picture = image::RgbaImage::from_fn(size.0, size.1, |x, y| {
        let (x, y) = ((x / times) as usize, (y / times) as usize);
        let pixel = cells[y / h * WAYS.len() + x / w].at(x % w + TRIM, y % h + TRIM / 2) as usize;
        if pixel == 0 {
            return image::Rgba([0x6a, 0x76, 0x6c, 255]);
        }
        image::Rgba(palette[pixel * 4..pixel * 4 + 4].try_into().unwrap())
    });
    picture.save(file).expect("a picture");
}
