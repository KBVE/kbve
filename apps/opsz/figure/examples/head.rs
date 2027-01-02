//! Writes heads close by, on their bodies and going round: head <file> [times]

use std::time::Instant;

use glam::Vec2;
use opsz_figure::actor::Actor;
use opsz_figure::draw::{COLORS, Cell, PARTS, TURN};
use opsz_figure::head::{FINER, SHADES};
use opsz_figure::looks::{Build, Look, face_palette, palette};

const DT: f32 = 1.0 / 60.0;
const ACROSS: usize = 10;
const WIDE: usize = 96;
const TALL: usize = 104;

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("a file to write to");
    let times: u32 = args
        .next()
        .map_or(3, |t| t.parse().expect("a whole number of times"));
    let (body, face) = (palette(), face_palette());
    let people = [
        (Look::Operative, Build::FEMALE, 0, 0),
        (Look::Operative, Build::MALE, 0, 2),
        (Look::Operative, Build::FEMALE, 1, 1),
        (Look::Operative, Build::MALE, 2, 1),
        (Look::Zombie, Build::FEMALE, 1, 3),
        (Look::Zombie, Build::MALE, 2, 4),
        (Look::Zombie, Build::MALE, 3, 5),
    ];
    let mut cells: Vec<(Cell, usize)> = Vec::new();
    let begun = Instant::now();
    for (look, build, seed, scheme) in people {
        for i in 0..ACROSS {
            let yaw = TURN - 0.5 + i as f32 * std::f32::consts::TAU / ACROSS as f32;
            let mut actor = Actor::new(look, seed * 31);
            actor.build = build;
            actor.step(DT, Vec2::ZERO, yaw);
            cells.push((actor.draw(), scheme));
        }
    }
    println!("{:?} a person", begun.elapsed() / cells.len() as u32);
    let size = (
        (ACROSS * WIDE) as u32 * times,
        (people.len() * TALL) as u32 * times,
    );
    let picture = image::RgbaImage::from_fn(size.0, size.1, |x, y| {
        let (x, y) = ((x / times) as usize, (y / times) as usize);
        let (cell, scheme) = &cells[y / TALL * ACROSS + x / WIDE];
        let corner = cell.1.as_ref().expect("a head").corner.map(usize::from);
        let (x, y) = (x % WIDE + corner[0] - 8, y % TALL + corner[1] - 4);
        let (from, at) = match (cell.fine(x, y), cell.at(x / FINER, y / FINER) as usize) {
            (Some(fine), _) => (&face, scheme * SHADES + fine as usize),
            (None, place) if place >= COLORS => (&body, scheme * PARTS * COLORS + place),
            _ => return image::Rgba([0x6a, 0x76, 0x6c, 255]),
        };
        image::Rgba(from[at * 4..at * 4 + 4].try_into().unwrap())
    });
    picture.save(file).expect("a picture");
}
