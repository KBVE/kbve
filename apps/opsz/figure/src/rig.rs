//! The bones, named and parented as on Unreal's Manny, so that a clip made for
//! those names can pose them too. Manny's twist, finger and extra spine bones are
//! left out: none of them is a pixel wide here.

use glam::Vec3;

macro_rules! bones {
    ($($bone:ident $name:literal $parent:expr;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(usize)]
        pub enum Bone { $($bone),* }

        impl Bone {
            pub const ALL: [Bone; [$(Bone::$bone),*].len()] = [$(Bone::$bone),*];

            pub fn name(self) -> &'static str {
                match self { $(Bone::$bone => $name),* }
            }

            pub fn parent(self) -> Option<Bone> {
                use Bone::*;
                match self { $($bone => $parent),* }
            }
        }
    };
}

bones! {
    Pelvis "pelvis" None;
    Spine1 "spine_01" Some(Pelvis);
    Spine3 "spine_03" Some(Spine1);
    Neck "neck_01" Some(Spine3);
    Head "head" Some(Neck);
    ClavicleL "clavicle_l" Some(Spine3);
    UpperarmL "upperarm_l" Some(ClavicleL);
    LowerarmL "lowerarm_l" Some(UpperarmL);
    HandL "hand_l" Some(LowerarmL);
    ClavicleR "clavicle_r" Some(Spine3);
    UpperarmR "upperarm_r" Some(ClavicleR);
    LowerarmR "lowerarm_r" Some(UpperarmR);
    HandR "hand_r" Some(LowerarmR);
    ThighL "thigh_l" Some(Pelvis);
    CalfL "calf_l" Some(ThighL);
    FootL "foot_l" Some(CalfL);
    BallL "ball_l" Some(FootL);
    ThighR "thigh_r" Some(Pelvis);
    CalfR "calf_r" Some(ThighR);
    FootR "foot_r" Some(CalfR);
    BallR "ball_r" Some(FootR);
    // Not bones, but points a tenth of a metre off them, to tell which way they have turned:
    // before the face, over the crown, and up a blade in the right fist.
    Face "face" Some(Head);
    Crown "crown" Some(Head);
    Blade "blade" Some(HandR);
}

pub const BONES: usize = Bone::ALL.len();

/// A side's bones from its root outward.
pub const ARMS: [[Bone; 4]; 2] = [
    [
        Bone::ClavicleL,
        Bone::UpperarmL,
        Bone::LowerarmL,
        Bone::HandL,
    ],
    [
        Bone::ClavicleR,
        Bone::UpperarmR,
        Bone::LowerarmR,
        Bone::HandR,
    ],
];
pub const LEGS: [[Bone; 4]; 2] = [
    [Bone::ThighL, Bone::CalfL, Bone::FootL, Bone::BallL],
    [Bone::ThighR, Bone::CalfR, Bone::FootR, Bone::BallR],
];

/// Where every bone starts.
#[derive(Clone, Copy, Debug)]
pub struct Pose(pub [Vec3; BONES]);

impl std::ops::Index<Bone> for Pose {
    type Output = Vec3;
    fn index(&self, bone: Bone) -> &Vec3 {
        &self.0[bone as usize]
    }
}

impl std::ops::IndexMut<Bone> for Pose {
    fn index_mut(&mut self, bone: Bone) -> &mut Vec3 {
        &mut self.0[bone as usize]
    }
}

impl Pose {
    pub fn mix(&self, other: &Pose, much: f32) -> Pose {
        Pose(std::array::from_fn(|i| self.0[i].lerp(other.0[i], much)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bone_comes_after_its_parent() {
        for (i, bone) in Bone::ALL.into_iter().enumerate() {
            assert_eq!(bone as usize, i);
            assert!(
                bone.parent().is_none_or(|p| (p as usize) < i),
                "{}",
                bone.name()
            );
        }
    }
}
