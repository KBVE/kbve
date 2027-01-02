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
    DeadRun,
    DeadBite,
    Collapse,
    HitChest,
    HitHead,
    HitStomach,
    HitLeft,
    HitRight,
    Cut,
    CutBack,
    /// From here on they are in `gaits.bin`, which not everyone has: see `Clip::gaits`.
    Stroll,
    Trot,
    Run,
    Dash,
}

impl Clip {
    pub const ALL: [Clip; 19] = [
        Clip::Idle,
        Clip::Walk,
        Clip::Jog,
        Clip::Sprint,
        Clip::Slash,
        Clip::Fall,
        Clip::DeadIdle,
        Clip::DeadWalk,
        Clip::DeadScratch,
        Clip::DeadRun,
        Clip::DeadBite,
        Clip::Collapse,
        Clip::HitChest,
        Clip::HitHead,
        Clip::HitStomach,
        Clip::HitLeft,
        Clip::HitRight,
        Clip::Cut,
        Clip::CutBack,
    ];

    fn loops(self) -> bool {
        matches!(
            self,
            Clip::Idle
                | Clip::Walk
                | Clip::Jog
                | Clip::Sprint
                | Clip::DeadIdle
                | Clip::DeadWalk
                | Clip::DeadRun
                | Clip::Stroll
                | Clip::Trot
                | Clip::Run
                | Clip::Dash
        )
    }

    /// How a person goes along, from the slowest to the fastest. Who has not got `gaits.bin` sees
    /// them make do with others, sped up or slowed down.
    pub fn gaits() -> &'static [Clip] {
        if MOTION.len() > Clip::ALL.len() {
            &[Clip::Stroll, Clip::Trot, Clip::Run, Clip::Dash]
        } else {
            &[Clip::Walk, Clip::Jog, Clip::Sprint]
        }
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

/// Licensed, and not in a copy of the repository made without access to it: there, this is a few
/// lines of text that say where it is kept.
const GAITS: &[u8] = include_bytes!("gaits.bin");
const POINTER: &[u8] = b"version https://git-lfs";

static MOTION: LazyLock<Vec<Motion>> = LazyLock::new(|| {
    let mut motion = read(include_bytes!("clips.bin"));
    if !GAITS.starts_with(POINTER) {
        motion.extend(read(GAITS));
    }
    motion
});

fn read(mut rest: &[u8]) -> Vec<Motion> {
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
}

fn take<const N: usize>(from: &mut &[u8]) -> [u8; N] {
    let (head, tail) = from.split_first_chunk().expect("the motion is cut short");
    *from = tail;
    *head
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::{ARMS, Bone, LEGS};

    #[test]
    fn necks_and_chests_are_as_long_as_mannys_in_every_clip() {
        use crate::rig::Bone::*;
        for (i, motion) in MOTION.iter().enumerate() {
            for pose in &motion.frames {
                let long = |a, b| pose[a].distance(pose[b]);
                let (neck, chest) = (long(Neck, Head), long(Spine5, Neck));
                assert!((0.065..0.11).contains(&neck), "neck {neck} in clip {i}");
                assert!((0.1..0.18).contains(&chest), "chest {chest} in clip {i}");
            }
        }
    }

    #[test]
    fn every_clip_is_there_and_shows_a_body() {
        for clip in Clip::ALL.into_iter().chain(Clip::gaits().iter().copied()) {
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
                    matches!(
                        clip,
                        Clip::Fall | Clip::Collapse | Clip::Slash | Clip::Cut | Clip::CutBack
                    ) || left.x > 0.05,
                    "{clip:?} faces +z"
                );
            }
        }
    }

    #[test]
    fn loops_join_up() {
        let gaits = Clip::gaits().iter().copied();
        for clip in Clip::ALL.into_iter().chain(gaits).filter(|c| c.loops()) {
            let (a, b) = (clip.at(0.0), clip.at(0.999));
            for bone in Bone::ALL {
                assert!(a[bone].distance(b[bone]) < 0.02, "{clip:?} {}", bone.name());
            }
        }
    }

    #[test]
    fn steps_begin_with_the_left_foot_ahead() {
        for clip in [
            Clip::Walk,
            Clip::Jog,
            Clip::Sprint,
            Clip::DeadWalk,
            Clip::DeadRun,
        ]
        .iter()
        .chain(Clip::gaits())
        {
            assert!(clip.stride() > 1.0);
            let p = clip.at(0.0);
            assert!(p[Bone::BallL].z > p[Bone::BallR].z + 0.3, "{clip:?}");
        }
    }
}
