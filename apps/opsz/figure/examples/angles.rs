//! Writes one pose from sixteen sides, the bones themselves above and what is painted below:
//! angles <file> [speed] [side]. What is on their right is orange. With a side, 0 to 15, it is a cut and
//! the one back from that side alone, a twelfth of a second to a cell.

use glam::{Vec2, Vec3};
use opsz_figure::actor::Actor;
use opsz_figure::draw::{Camera, HEIGHT, SCALE, TURN, WIDTH};
use opsz_figure::looks::{Look, palette};
use opsz_figure::rig::{Bone, Pose};

const SIDES: usize = 16;
const ACROSS: usize = 8;
const TRIM: usize = 70;
const DT: f32 = 1.0 / 60.0;

/// The bones as round rods, nearest first.
fn rods(pose: &Pose, camera: &Camera) -> Vec<[u8; 3]> {
    use Bone::*;
    let p = |b: Bone| pose[b];
    let (trunk, left, right) = ([150, 60, 90], [80, 110, 160], [235, 140, 40]);
    let sword = p(HandR) + (p(Blade) - p(HandR)).normalize() * 0.75;
    let rods: [(Vec3, Vec3, f32, [u8; 3]); 19] = [
        (p(ThighL), p(UpperarmL), 0.08, trunk),
        (p(ThighR), p(UpperarmR), 0.08, trunk),
        (p(Pelvis), p(Neck), 0.11, trunk),
        (p(UpperarmL), p(UpperarmR), 0.07, trunk),
        (p(Neck), p(Head), 0.05, [230, 190, 180]),
        (p(Head), p(Crown), 0.1, [230, 190, 180]),
        (p(Head), p(Face), 0.07, [255, 240, 230]),
        (p(UpperarmL), p(LowerarmL), 0.05, left),
        (p(LowerarmL), p(HandL), 0.04, left),
        (p(UpperarmR), p(LowerarmR), 0.05, right),
        (p(LowerarmR), p(HandR), 0.04, right),
        (p(ThighL), p(CalfL), 0.07, left),
        (p(CalfL), p(FootL), 0.05, left),
        (p(FootL), p(BallL), 0.04, left),
        (p(ThighR), p(CalfR), 0.07, right),
        (p(CalfR), p(FootR), 0.05, right),
        (p(FootR), p(BallR), 0.04, right),
        (p(HandR), sword, 0.018, [70, 200, 255]),
        (p(HandR), p(HandR) + Vec3::Y * 0.001, 0.05, [255, 210, 120]),
    ];
    let mut near = vec![f32::MIN; WIDTH * HEIGHT];
    let mut seen = vec![[0x6a, 0x76, 0x6c]; WIDTH * HEIGHT];
    for (a, b, wide, color) in rods {
        let (from, to) = (camera.see(a), camera.see(b));
        for (i, near) in near.iter_mut().enumerate() {
            let at = Vec2::new((i % WIDTH) as f32, (i / WIDTH) as f32);
            let t = ((at - from).dot(to - from) / (to - from).length_squared().max(1e-6))
                .clamp(0.0, 1.0);
            let off = at.distance(from.lerp(to, t)) / SCALE;
            if off < wide {
                let bulge = (wide * wide - off * off).sqrt();
                let depth = camera.depth(a.lerp(b, t)) + bulge;
                if depth > *near {
                    *near = depth;
                    seen[i] = color.map(|c| (c as f32 * (0.55 + 0.45 * bulge / wide)) as u8);
                }
            }
        }
    }
    seen
}

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("a file to write to");
    let speed: f32 = args.next().map_or(0.0, |t| t.parse().expect("a speed"));
    let cut: Option<usize> = args.next().map(|t| t.parse().expect("a side"));
    let palette = palette();
    let (w, h) = (WIDTH - 2 * TRIM, HEIGHT - 72);
    let mut picture = image::RgbImage::new((ACROSS * w) as u32, (SIDES / ACROSS * 2 * h) as u32);
    for side in 0..SIDES {
        let yaw = TURN + cut.unwrap_or(side) as f32 * std::f32::consts::TAU / SIDES as f32;
        let way = Vec2::new(yaw.sin(), yaw.cos());
        let mut actor = Actor::new(Look::Operative, 0);
        let long = if cut.is_some() { 63 + side * 5 } else { 70 };
        for i in 0..long {
            if cut.is_some() && (i == 60 || i == 87) {
                actor.strike();
            }
            actor.step(DT, way * speed * DT * i as f32, yaw);
        }
        let truth = rods(&actor.pose(), &actor.camera());
        let cell = actor.draw();
        for y in 0..h {
            for x in 0..w {
                let (cx, cy) = (x + TRIM, y + 48);
                let pixel = cell.at(cx, cy) as usize;
                let painted = match pixel {
                    0 => [0x6a, 0x76, 0x6c],
                    _ => palette[pixel * 4..pixel * 4 + 3].try_into().unwrap(),
                };
                let (left, top) = (side % ACROSS * w + x, side / ACROSS * 2 * h + y);
                picture.put_pixel(left as u32, top as u32, image::Rgb(truth[cy * WIDTH + cx]));
                picture.put_pixel(left as u32, (top + h) as u32, image::Rgb(painted));
            }
        }
    }
    picture.save(file).expect("a picture");
}
