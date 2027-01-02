//! Writes film strips of each look on the move, enlarged: strip <folder> [times]

use glam::Vec2;
use opsz_figure::actor::Actor;
use opsz_figure::draw::{COLORS, HEIGHT, PARTS, WIDTH};
use opsz_figure::looks::{Look, palette};

const FRAMES: usize = 8;
const DT: f32 = 1.0 / 60.0;

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = args.next().expect("a folder to write to");
    let times: u32 = args
        .next()
        .map_or(1, |t| t.parse().expect("a whole number of times"));
    let palette = palette();
    let quarter = std::f32::consts::FRAC_PI_4;
    for (look, scheme, fast) in [
        (Look::Operative, 0, 6.6),
        (Look::Zombie, 3, 2.5),
        (Look::Skeleton, 3, 2.5),
    ] {
        // What they do, its speed, its facing, and how many sixtieths from one picture to the next.
        let rows: [(&str, f32, f32, usize); 9] = [
            ("idle", 0.0, 0.0, 9),
            ("walk", 1.0, quarter, 5),
            ("go", if fast > 3.0 { 3.4 } else { 1.5 }, 3.0 * quarter, 4),
            ("go", if fast > 3.0 { 3.4 } else { 1.5 }, 0.0, 4),
            ("fast", fast, 2.0 * quarter, 3),
            ("blow", 0.0, 0.0, 3),
            ("blow", 3.4, 2.0 * quarter, 3),
            ("hit", 0.0, 0.0, 3),
            ("fall", 0.0, 2.0 * quarter, 9),
        ];
        let (w, h) = (FRAMES * WIDTH, rows.len() * HEIGHT);
        let mut mask = vec![0; w * h];
        for (row, (what, speed, yaw, every)) in rows.into_iter().enumerate() {
            let mut actor = Actor::new(look, 0);
            let way = Vec2::new(yaw.sin(), yaw.cos());
            for i in 0..60 + FRAMES * every {
                if i == 60 && what == "blow" {
                    actor.strike();
                }
                if i == 60 && what == "hit" {
                    actor.hit(-Vec2::Y);
                }
                if i == 60 && what == "fall" {
                    actor.fall();
                }
                actor.step(DT, way * speed * DT * i as f32, yaw);
                if i >= 60 && (i - 60) % every == 0 {
                    let left = (i - 60) / every * WIDTH;
                    for (y, line) in actor.draw().0.chunks(WIDTH).enumerate() {
                        let at = (row * HEIGHT + y) * w + left;
                        mask[at..at + WIDTH].copy_from_slice(line);
                    }
                }
            }
        }
        let picture = image::RgbaImage::from_fn(w as u32 * times, h as u32 * times, |x, y| {
            let pixel = (mask[(y / times) as usize * w + (x / times) as usize] & 127) as usize;
            if pixel == 0 {
                return image::Rgba([0x6a, 0x76, 0x6c, 255]);
            }
            let at = (scheme * PARTS * COLORS + pixel) * 4;
            image::Rgba(palette[at..at + 4].try_into().unwrap())
        });
        picture
            .save(format!(
                "{folder}/{}.png",
                format!("{look:?}").to_lowercase()
            ))
            .expect("a picture");
    }
    for look in Look::ALL {
        let (start, actor) = (std::time::Instant::now(), Actor::new(look, 0));
        for _ in 0..1000 {
            std::hint::black_box(actor.draw());
        }
        println!("{:?} to draw one {look:?}", start.elapsed() / 1000);
    }
}
