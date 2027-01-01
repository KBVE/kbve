//! Writes the operative turning all the way round, as the game has them stand, walk, run and,
//! at two moments, strike: turn <file> [times]

use glam::Vec2;
use opsz_figure::actor::Actor;
use opsz_figure::draw::{HEIGHT, TURN, WIDTH};
use opsz_figure::looks::{Look, palette};

const DT: f32 = 1.0 / 60.0;
const WAYS: usize = 12;
const TRIM: usize = 48;
/// Metres a second, and how many ticks into a blow.
const ROWS: [(f32, usize); 5] = [(0.0, 0), (1.0, 0), (5.0, 0), (0.0, 12), (0.0, 18)];

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("a file to write to");
    let times: u32 = args
        .next()
        .map_or(1, |t| t.parse().expect("a whole number of times"));
    let palette = palette();
    let mut cells = Vec::new();
    for (speed, blow) in ROWS {
        for i in 0..WAYS {
            let yaw = TURN - i as f32 * std::f32::consts::TAU / WAYS as f32;
            let step = Vec2::new(yaw.sin(), yaw.cos()) * speed * DT;
            let mut actor = Actor::new(Look::Operative, 0);
            for tick in 0..100 {
                actor.step(DT, step * tick as f32, yaw);
            }
            if blow > 0 {
                actor.strike();
            }
            for _ in 0..blow {
                actor.step(DT, step * 99.0, yaw);
            }
            cells.push(actor.draw());
        }
    }
    let (w, h) = (WIDTH - 2 * TRIM, HEIGHT - TRIM);
    let size = ((WAYS * w) as u32 * times, (ROWS.len() * h) as u32 * times);
    let picture = image::RgbaImage::from_fn(size.0, size.1, |x, y| {
        let (x, y) = ((x / times) as usize, (y / times) as usize);
        let pixel = cells[y / h * WAYS + x / w].at(x % w + TRIM, y % h + TRIM / 2) as usize;
        if pixel == 0 {
            return image::Rgba([0x6a, 0x76, 0x6c, 255]);
        }
        image::Rgba(palette[pixel * 4..pixel * 4 + 4].try_into().unwrap())
    });
    picture.save(file).expect("a picture");
}
