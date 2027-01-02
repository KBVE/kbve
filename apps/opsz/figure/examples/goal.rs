//! Writes the art put together as painted, beside how it stands in the game from each way: goal <file> [times]

use opsz_figure::clips::Clip;
use opsz_figure::draw::{BACK, COLORS, FRONT, HEIGHT, PARTS, SIDE, TURN, WIDTH};
use opsz_figure::looks::{Look, Stance, Wear, dress, goal, palette};

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("a file to write to");
    let times: u32 = args
        .next()
        .map_or(1, |t| t.parse().expect("a whole number of times"));
    let palette = palette();
    let mut cells: Vec<_> = [&FRONT, &SIDE, &BACK].map(|t| (goal(t), 0)).into();
    for eighth in [-1, -2, -3, 4, 0] {
        let yaw = TURN + eighth as f32 * std::f32::consts::FRAC_PI_4;
        cells.push((
            dress(&Stance {
                wear: Wear::ALL,
                ..Stance::new(Look::Operative, Clip::Idle.at(0.0), yaw)
            }),
            0,
        ));
    }
    for (scheme, eighth) in [(1, -1), (2, 1)] {
        let yaw = TURN + eighth as f32 * std::f32::consts::FRAC_PI_4;
        cells.push((
            dress(&Stance {
                wear: Wear::ALL,
                ..Stance::new(Look::Operative, Clip::Idle.at(0.0), yaw)
            }),
            scheme,
        ));
    }
    for eighth in 0..8 {
        let yaw = TURN + eighth as f32 * std::f32::consts::FRAC_PI_4;
        let pose = Clip::DeadWalk.at(eighth as f32 / 8.0);
        cells.push((dress(&Stance::new(Look::Zombie, pose, yaw)), 3 + eighth % 3));
    }
    for eighth in 0..8 {
        let yaw = TURN + eighth as f32 * std::f32::consts::FRAC_PI_4;
        let clip = if eighth < 4 { Clip::Idle } else { Clip::Jog };
        let stance = Stance {
            wear: Wear::ALL,
            ..Stance::new(Look::Skeleton, clip.at(eighth as f32 / 8.0), yaw)
        };
        cells.push((dress(&stance), 3 + eighth % 3));
    }
    const ACROSS: usize = 6;
    const TRIM: usize = 40;
    let (w, h) = (WIDTH - 2 * TRIM, HEIGHT - TRIM);
    let size = (
        (ACROSS * w) as u32 * times,
        (cells.len().div_ceil(ACROSS) * h) as u32 * times,
    );
    let picture = image::RgbaImage::from_fn(size.0, size.1, |x, y| {
        let (x, y) = ((x / times) as usize, (y / times) as usize);
        let Some((cell, scheme)) = cells.get(y / h * ACROSS + x / w) else {
            return image::Rgba([0x6a, 0x76, 0x6c, 255]);
        };
        let pixel = cell.at(x % w + TRIM, y % h + TRIM / 2) as usize;
        if pixel == 0 {
            return image::Rgba([0x6a, 0x76, 0x6c, 255]);
        }
        let at = (scheme * PARTS * COLORS + pixel) * 4;
        image::Rgba(palette[at..at + 4].try_into().unwrap())
    });
    picture.save(file).expect("a picture");
}
