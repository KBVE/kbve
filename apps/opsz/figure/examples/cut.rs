//! Writes a cut and the one back, moment by moment, a row to each of eight sides: cut <file> [times]

use glam::Vec2;
use opsz_figure::actor::Actor;
use opsz_figure::draw::{HEIGHT, TURN, WIDTH};
use opsz_figure::looks::{Look, palette};

const DT: f32 = 1.0 / 60.0;
const ACROSS: usize = 12;
const WAYS: [f32; 8] = [0.0, 0.8, 1.6, 2.4, 3.1, -2.4, -1.6, -0.8];

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("a file to write to");
    let times: u32 = args
        .next()
        .map_or(1, |t| t.parse().expect("a whole number of times"));
    let palette = palette();
    let mut cells = Vec::new();
    for turn in WAYS {
        let mut actor = Actor::new(Look::Operative, 0);
        for tick in 0..110_usize {
            // The second as soon as the game lets it.
            if tick == 60 || tick == 87 {
                actor.strike();
            }
            actor.step(DT, Vec2::ZERO, TURN + turn);
            let since = if tick < 87 {
                tick.saturating_sub(60)
            } else {
                tick - 86
            };
            if tick >= 60 && since % 3 == 2 && since < 18 {
                cells.push(actor.draw());
            }
        }
    }
    let size = (
        (ACROSS * WIDTH) as u32 * times,
        (cells.len().div_ceil(ACROSS) * HEIGHT) as u32 * times,
    );
    let picture = image::RgbaImage::from_fn(size.0, size.1, |x, y| {
        let (x, y) = ((x / times) as usize, (y / times) as usize);
        let pixel = cells
            .get(y / HEIGHT * ACROSS + x / WIDTH)
            .map_or(0, |c| c.at(x % WIDTH, y % HEIGHT)) as usize;
        if pixel == 0 {
            return image::Rgba([0x6a, 0x76, 0x6c, 255]);
        }
        image::Rgba(palette[pixel * 4..pixel * 4 + 4].try_into().unwrap())
    });
    picture.save(file).expect("a picture");
}
