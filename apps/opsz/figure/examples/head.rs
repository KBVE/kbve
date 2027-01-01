//! Writes heads close by: the art's, then a woman's and a man's going round, and a
//! woman who turns about: head <file> [times]

use glam::Vec2;
use opsz_figure::actor::Actor;
use opsz_figure::draw::{Cell, FOOT, FRONT, TURN};
use opsz_figure::looks::{Build, Look, goal, palette};

const DT: f32 = 1.0 / 60.0;
const ACROSS: usize = 12;
const SIDE: usize = 64;

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("a file to write to");
    let times: u32 = args
        .next()
        .map_or(6, |t| t.parse().expect("a whole number of times"));
    let palette = palette();
    let mut cells: Vec<(Cell, usize)> = vec![(goal(&FRONT), 0)];
    cells.resize_with(ACROSS, || (Cell::default(), 0));
    for (look, build, scheme) in [
        (Look::Operative, Build::FEMALE, 0),
        (Look::Operative, Build::MALE, 0),
    ] {
        for i in 0..ACROSS {
            let yaw = TURN - 0.5 - i as f32 * std::f32::consts::TAU / ACROSS as f32;
            let mut actor = Actor::new(look, 0);
            actor.build = build;
            actor.step(DT, Vec2::ZERO, yaw);
            cells.push((actor.draw(), scheme));
        }
    }
    let mut actor = Actor::new(Look::Operative, 0);
    for tick in 0..60 + ACROSS * 3 {
        actor.step(DT, Vec2::ZERO, TURN + if tick < 60 { -1.5 } else { 1.5 });
        if tick >= 60 && tick % 3 == 0 {
            cells.push((actor.draw(), 0));
        }
    }
    let size = (
        (ACROSS * SIDE) as u32 * times,
        (cells.len() / ACROSS * SIDE) as u32 * times,
    );
    let corner = (FOOT.x as usize - SIDE / 2, FOOT.y as usize - 140);
    let picture = image::RgbaImage::from_fn(size.0, size.1, |x, y| {
        let (x, y) = ((x / times) as usize, (y / times) as usize);
        let (cell, scheme) = &cells[y / SIDE * ACROSS + x / SIDE];
        let pixel = cell.at(x % SIDE + corner.0, y % SIDE + corner.1) as usize;
        if pixel == 0 {
            return image::Rgba([0x6a, 0x76, 0x6c, 255]);
        }
        let at = (scheme * palette.len() / opsz_figure::looks::SCHEMES.len()) + pixel * 4;
        image::Rgba(palette[at..at + 4].try_into().unwrap())
    });
    picture.save(file).expect("a picture");
}
