//! Writes a head going round, and then a quick turn about with the head going first: head <file> [times]

use glam::Vec2;
use opsz_figure::actor::Actor;
use opsz_figure::clips::Clip;
use opsz_figure::draw::{Cell, HEIGHT, TURN, WIDTH};
use opsz_figure::looks::{Look, Stance, dress, palette};

const DT: f32 = 1.0 / 60.0;
const ACROSS: usize = 12;
const TRIM: usize = 70;

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("a file to write to");
    let times: u32 = args
        .next()
        .map_or(1, |t| t.parse().expect("a whole number of times"));
    let palette = palette();
    let mut cells: Vec<Cell> = (0..ACROSS)
        .map(|i| {
            let yaw = TURN - i as f32 * std::f32::consts::TAU / ACROSS as f32;
            dress(&Stance::new(Look::Operative, Clip::Idle.at(0.0), yaw))
        })
        .collect();
    for (from, to) in [(-0.9, 0.9), (-0.9, 2.6)] {
        let mut actor = Actor::new(Look::Operative, 0);
        let mut at = Vec2::ZERO;
        for tick in 0..60 + ACROSS * 2 {
            let yaw = TURN + if tick < 60 { from } else { to };
            at += Vec2::new(yaw.sin(), yaw.cos()) * 3.4 * DT;
            actor.step(DT, at, yaw);
            if tick >= 60 && tick % 2 == 0 {
                cells.push(actor.draw());
            }
        }
    }
    let (w, h) = (WIDTH - 2 * TRIM, HEIGHT - TRIM);
    let size = (
        (ACROSS * w) as u32 * times,
        (cells.len() / ACROSS * h) as u32 * times,
    );
    let picture = image::RgbaImage::from_fn(size.0, size.1, |x, y| {
        let (x, y) = ((x / times) as usize, (y / times) as usize);
        let pixel = cells[y / h * ACROSS + x / w].at(x % w + TRIM, y % h + TRIM / 2) as usize;
        if pixel == 0 {
            return image::Rgba([0x6a, 0x76, 0x6c, 255]);
        }
        image::Rgba(palette[pixel * 4..pixel * 4 + 4].try_into().unwrap())
    });
    picture.save(file).expect("a picture");
}
