//! Motion from Quaternius's Universal Animation Libraries (CC0), as `bake/clips.py` leaves it.

use std::sync::LazyLock;

use glam::Vec3;

use crate::rig::{BONES, Pose};

/// In the order they are baked in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clip {
    Idle,
    Walk,
    Jog,
    Sprint,
    Slash,
    Fall,
    DeadIdle,
    DeadWalk,
    DeadScratch,
}

impl Clip {
    pub const ALL: [Clip; 9] = [
        Clip::Idle,
        Clip::Walk,
        Clip::Jog,
        Clip::Sprint,
        Clip::Slash,
        Clip::Fall,
        Clip::DeadIdle,
        Clip::DeadWalk,
        Clip::DeadScratch,
    ];

    fn loops(self) -> bool {
        !matches!(self, Clip::Slash | Clip::Fall | Clip::DeadScratch)
    }

    pub fn seconds(self) -> f32 {
        MOTION[self as usize].seconds
    }

    /// The ground a cycle of steps covers.
    pub fn stride(self) -> f32 {
        MOTION[self as usize].stride
    }

    /// The pose `through` of the way along it.
    pub fn at(self, through: f32) -> Pose {
        let frames = &MOTION[self as usize].frames;
        let many = frames.len();
        if self.loops() {
            let t = through.rem_euclid(1.0) * many as f32;
            frames[t as usize % many].mix(&frames[(t as usize + 1) % many], t.fract())
        } else {
            let t = through.clamp(0.0, 1.0) * (many - 1) as f32;
            frames[t as usize].mix(&frames[(t as usize + 1).min(many - 1)], t.fract())
        }
    }
}

struct Motion {
    seconds: f32,
    stride: f32,
    frames: Vec<Pose>,
}

static MOTION: LazyLock<Vec<Motion>> = LazyLock::new(|| {
    let mut rest: &[u8] = include_bytes!("clips.bin");
    let mut motion = Vec::new();
    while !rest.is_empty() {
        let frames = u16::from_le_bytes(take(&mut rest));
        motion.push(Motion {
            seconds: f32::from_le_bytes(take(&mut rest)),
            stride: f32::from_le_bytes(take(&mut rest)),
            frames: (0..frames)
                .map(|_| {
                    let mut point = || f32::from(i16::from_le_bytes(take(&mut rest))) / 10_000.0;
                    let mut pose = Pose([Vec3::ZERO; BONES]);
                    for at in &mut pose.0 {
                        *at = Vec3::new(point(), point(), point());
                    }
                    pose
                })
                .collect(),
        });
    }
    motion
});

fn take<const N: usize>(from: &mut &[u8]) -> [u8; N] {
    let (head, tail) = from.split_first_chunk().expect("clips.bin is cut short");
    *from = tail;
    *head
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::{ARMS, Bone, LEGS};

    #[test]
    fn every_clip_is_there_and_shows_a_body() {
        assert_eq!(MOTION.len(), Clip::ALL.len());
        for clip in Clip::ALL {
            for i in 0..=40 {
                let p = clip.at(i as f32 / 40.0);
                for [_, a, b, c] in ARMS {
                    for long in [p[a].distance(p[b]), p[b].distance(p[c])] {
                        assert!((0.16..0.32).contains(&long), "{clip:?} arm {long}");
                    }
                }
                for [a, b, c, _] in LEGS {
                    for long in [p[a].distance(p[b]), p[b].distance(p[c])] {
                        assert!((0.34..0.5).contains(&long), "{clip:?} leg {long}");
                    }
                }
                let left = p[Bone::ThighL] - p[Bone::ThighR];
                assert!(
                    matches!(clip, Clip::Fall | Clip::Slash) || left.x > 0.05,
                    "{clip:?} faces +z"
                );
            }
        }
    }

    #[test]
    fn loops_join_up() {
        for clip in Clip::ALL.into_iter().filter(|c| c.loops()) {
            let (a, b) = (clip.at(0.0), clip.at(0.999));
            for bone in Bone::ALL {
                assert!(a[bone].distance(b[bone]) < 0.02, "{clip:?} {}", bone.name());
            }
        }
    }

    #[test]
    fn steps_begin_with_the_left_foot_ahead() {
        for clip in [Clip::Walk, Clip::Jog, Clip::Sprint, Clip::DeadWalk] {
            assert!(clip.stride() > 1.0);
            let p = clip.at(0.0);
            assert!(p[Bone::BallL].z > p[Bone::BallR].z + 0.3, "{clip:?}");
        }
    }
}
