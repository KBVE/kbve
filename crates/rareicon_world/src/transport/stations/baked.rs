//! Where the world puts its docks, worked out ahead of time: written by
//! `REBAKE_DOCKS=1 cargo test --release -p rareicon_world -- --ignored
//! the_baked_docks`, never by hand.

use bevy_math::IVec2;

use super::Baked;

pub(super) const DOCKS: &[Baked] = &[
    Baked {
        town: IVec2::new(5, -11),
        corner: IVec2::new(677, -1228),
        shape: 0,
        city: true,
    },
    Baked {
        town: IVec2::new(-5, -9),
        corner: IVec2::new(-521, -1274),
        shape: 0,
        city: false,
    },
    Baked {
        town: IVec2::new(3, -9),
        corner: IVec2::new(505, -978),
        shape: 0,
        city: true,
    },
    Baked {
        town: IVec2::new(6, -8),
        corner: IVec2::new(707, -941),
        shape: 2,
        city: false,
    },
    Baked {
        town: IVec2::new(-1, -7),
        corner: IVec2::new(58, -694),
        shape: 0,
        city: true,
    },
    Baked {
        town: IVec2::new(2, -6),
        corner: IVec2::new(432, -672),
        shape: 0,
        city: true,
    },
    Baked {
        town: IVec2::new(-8, -5),
        corner: IVec2::new(-1016, -701),
        shape: 1,
        city: true,
    },
    Baked {
        town: IVec2::new(6, -4),
        corner: IVec2::new(940, -421),
        shape: 1,
        city: false,
    },
    Baked {
        town: IVec2::new(8, -3),
        corner: IVec2::new(1120, -464),
        shape: 0,
        city: false,
    },
    Baked {
        town: IVec2::new(-10, -2),
        corner: IVec2::new(-1134, -295),
        shape: 0,
        city: true,
    },
    Baked {
        town: IVec2::new(-4, -2),
        corner: IVec2::new(-342, -176),
        shape: 1,
        city: false,
    },
    Baked {
        town: IVec2::new(2, -2),
        corner: IVec2::new(387, -94),
        shape: 0,
        city: false,
    },
    Baked {
        town: IVec2::new(5, -1),
        corner: IVec2::new(755, -186),
        shape: 0,
        city: true,
    },
    Baked {
        town: IVec2::new(-3, 1),
        corner: IVec2::new(-376, 82),
        shape: 1,
        city: false,
    },
    Baked {
        town: IVec2::new(3, 1),
        corner: IVec2::new(576, 134),
        shape: 2,
        city: true,
    },
    Baked {
        town: IVec2::new(-11, 4),
        corner: IVec2::new(-1491, 586),
        shape: 2,
        city: false,
    },
    Baked {
        town: IVec2::new(-7, 4),
        corner: IVec2::new(-783, 639),
        shape: 2,
        city: false,
    },
    Baked {
        town: IVec2::new(-2, 4),
        corner: IVec2::new(-343, 577),
        shape: 0,
        city: true,
    },
    Baked {
        town: IVec2::new(-5, 7),
        corner: IVec2::new(-487, 846),
        shape: 0,
        city: true,
    },
];
