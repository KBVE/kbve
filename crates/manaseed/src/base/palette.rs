//! What colour each sheet is painted in, and what else it could be.
//!
//! Upstream ships a recolour as a whole sheet: `char_a_p1_1out_pfpn_v01` and
//! `..._v03` are the same pixels in two palettes. That is 85% of the vendored
//! library -- 2092 files where 304 would do -- and it means two characters in
//! different colours share no texture at all. This table is what lets one
//! sheet be drawn in every colour upstream painted it: the shader is handed
//! the colours to look for and the colours to put in their place.
//!
//! # How it was read
//!
//! Off the art, by mapping pixel to pixel. Every variant of a garment has a
//! byte-identical alpha mask, so `v01` and `v03` can be walked together and
//! each colour of one paired with the colour that replaced it. That pairing is
//! the ramp. Nothing here was transcribed from a guide, because upstream ships
//! none for this -- their `sprites.pal` has no delimiters and is not even a
//! superset: 71 of the 258 colours in the art are missing from it.
//!
//! Ordering within a ramp is the pixel pairing, *not* brightness. A blacksmith
//! apron has nine varying colours because it is three ramps interleaved, and
//! recolouring reshuffles which is lightest, so sorting by luminance pairs the
//! wrong colours together. The slot order here is fixed by [`Palette::slots`]
//! and every ramp is written in that order.
//!
//! # What it cannot do
//!
//! Put one item's ramp on another. A four-slot skin ramp and the four slots of
//! a mace are not the same kind of thing, and an item with several ramps has
//! no marking to say where one ends. Telling them apart would need segmenting,
//! which nothing here does. So this is "any item, in any colour upstream
//! painted *that* item".
//!
//! # Where it disagrees with the art
//!
//! In twenty-two sheets of 1713, by one to four colours -- and in one case by
//! a single stray pixel. They are upstream's own
//! inconsistencies -- the sword pack's body sheets for skins 9 and 10 use a
//! slightly different skin ramp than the base pack's, and so on -- so this
//! table takes the reading that most of an item's pages agree on, and the
//! shader ends up painting one ramp everywhere. The exception is the `flat`
//! hairstyle, whose `v04` and `v11` split three pages against three with no
//! majority; those are resolved to the working pages. And `pfpn` is not a
//! palette difference at all: its `v01` sheet on page 2 carries one stray
//! opaque pixel that its other four colours do not, so painting them all from
//! that texture hands them the pixel too.
//!
//! `the_table_matches_the_art` in the game crate repaints every sheet in the
//! library through this table and asserts the disagreeing set is exactly those
//! twenty-two, so an upstream correction shows up as a test failure rather
//! than as a surprise.

/// A colour, as the art stores it. No alpha: a recolour never moves a pixel.
pub type Rgb = [u8; 3];

/// Written as `0xrrggbb`, which is how a palette is read by eye.
const fn rgb(packed: u32) -> Rgb {
    [(packed >> 16) as u8, (packed >> 8) as u8, packed as u8]
}

/// Every colour of one item that a recolour touches, and what it becomes.
pub struct Palette {
    /// The colours to look for, in the order every ramp is written in.
    ///
    /// Only the ones that change. A garment's outline and its brightest
    /// highlight are the same in every variant, so they are absent -- and a
    /// colour this does not name is left exactly as the art has it.
    pub slots: &'static [Rgb],
    /// One ramp per variant, in the order [`super::sheet::variants`] lists
    /// them. The first is the art's own colours, so `ramps[0] == slots`.
    pub ramps: &'static [&'static [Rgb]],
}

impl Palette {
    /// How many colours a recolour of this item replaces.
    pub fn width(&self) -> usize {
        self.slots.len()
    }

    /// How many colours upstream painted this item in.
    pub fn colours(&self) -> usize {
        self.ramps.len()
    }
}

const ALCH: Palette = Palette {
    slots: &[rgb(0xc8c8b8), rgb(0x8898a0), rgb(0x686878), rgb(0x503850)],
    ramps: &[
        // v01
        &[rgb(0xc8c8b8), rgb(0x8898a0), rgb(0x686878), rgb(0x503850)],
        // v02
        &[rgb(0xf8a070), rgb(0xe57162), rgb(0xc0343d), rgb(0x881828)],
        // v03
        &[rgb(0xe7e7cd), rgb(0xc7c4a2), rgb(0xa69878), rgb(0x716558)],
        // v04
        &[rgb(0xc8d8a8), rgb(0x9bbd87), rgb(0x5b8586), rgb(0x374b5b)],
        // v05
        &[rgb(0x98d8b0), rgb(0x30b8a8), rgb(0x56747e), rgb(0x4a3553)],
    ],
};

const ANGL: Palette = Palette {
    slots: &[
        rgb(0xe0c8d8),
        rgb(0xd8c888),
        rgb(0xb08898),
        rgb(0x808060),
        rgb(0x704058),
        rgb(0x505038),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xe0c8d8),
            rgb(0xd8c888),
            rgb(0xb08898),
            rgb(0x808060),
            rgb(0x704058),
            rgb(0x505038),
        ],
        // v02
        &[
            rgb(0xd8d8d8),
            rgb(0xf09850),
            rgb(0x909090),
            rgb(0xc84830),
            rgb(0x505050),
            rgb(0x702818),
        ],
        // v03
        &[
            rgb(0x70d8e8),
            rgb(0xf09848),
            rgb(0x4890b0),
            rgb(0x986038),
            rgb(0x364d6e),
            rgb(0x583828),
        ],
        // v04
        &[
            rgb(0xc7e5dc),
            rgb(0x5999bd),
            rgb(0x8aafac),
            rgb(0x3a6797),
            rgb(0x425865),
            rgb(0x193364),
        ],
        // v05
        &[
            rgb(0xa8c898),
            rgb(0xc8a0e8),
            rgb(0x5b7f6a),
            rgb(0x8058a0),
            rgb(0x364a3f),
            rgb(0x403050),
        ],
    ],
};

const AX01: Palette = Palette {
    slots: &[
        rgb(0xdcdccb),
        rgb(0xdab988),
        rgb(0xa7b5a7),
        rgb(0xb47f54),
        rgb(0x7c8989),
        rgb(0x7f4935),
        rgb(0x52525f),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xdcdccb),
            rgb(0xdab988),
            rgb(0xa7b5a7),
            rgb(0xb47f54),
            rgb(0x7c8989),
            rgb(0x7f4935),
            rgb(0x52525f),
        ],
        // v02
        &[
            rgb(0xdee1ec),
            rgb(0xc67545),
            rgb(0xada2c1),
            rgb(0xad4b21),
            rgb(0x6f659b),
            rgb(0x612716),
            rgb(0x463f5f),
        ],
        // v03
        &[
            rgb(0xb7b5af),
            rgb(0x8d6340),
            rgb(0x82807d),
            rgb(0x632e11),
            rgb(0x54504e),
            rgb(0x3d1200),
            rgb(0x332c28),
        ],
        // v04
        &[
            rgb(0xc7e7e7),
            rgb(0xd58464),
            rgb(0x8ac3d9),
            rgb(0x8a4f57),
            rgb(0x4f8eb4),
            rgb(0x452538),
            rgb(0x444d67),
        ],
        // v05
        &[
            rgb(0xe1cd4e),
            rgb(0x90a0b0),
            rgb(0xcd9217),
            rgb(0x586870),
            rgb(0x945816),
            rgb(0x304050),
            rgb(0x542600),
        ],
    ],
};

const BAND: Palette = Palette {
    slots: &[rgb(0x79a4d1), rgb(0x5371b0), rgb(0x454995), rgb(0x2c2353)],
    ramps: &[
        // v01
        &[rgb(0x79a4d1), rgb(0x5371b0), rgb(0x454995), rgb(0x2c2353)],
        // v02
        &[rgb(0xf1a19e), rgb(0xdc7077), rgb(0xa13849), rgb(0x5d202a)],
        // v03
        &[rgb(0xc8d8a8), rgb(0x9bbd87), rgb(0x5b8586), rgb(0x374b5b)],
        // v04
        &[rgb(0xe8d0b0), rgb(0xb8a080), rgb(0x786850), rgb(0x403020)],
        // v05
        &[rgb(0xb7b5af), rgb(0x82807d), rgb(0x54504e), rgb(0x332c28)],
    ],
};

const BKSM: Palette = Palette {
    slots: &[
        rgb(0xd8d8d8),
        rgb(0xf09848),
        rgb(0x90a0b0),
        rgb(0x909090),
        rgb(0x986038),
        rgb(0x586870),
        rgb(0x505050),
        rgb(0x583828),
        rgb(0x304050),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xd8d8d8),
            rgb(0xf09848),
            rgb(0x90a0b0),
            rgb(0x909090),
            rgb(0x986038),
            rgb(0x586870),
            rgb(0x505050),
            rgb(0x583828),
            rgb(0x304050),
        ],
        // v02
        &[
            rgb(0x5999bd),
            rgb(0xd8d8d8),
            rgb(0xa8c898),
            rgb(0x3a6797),
            rgb(0x909090),
            rgb(0x5b7f6a),
            rgb(0x193364),
            rgb(0x505050),
            rgb(0x364a3f),
        ],
        // v03
        &[
            rgb(0xe0c8d8),
            rgb(0x90a0b0),
            rgb(0xdab988),
            rgb(0xb08898),
            rgb(0x586870),
            rgb(0xb47f54),
            rgb(0x704058),
            rgb(0x304050),
            rgb(0x7f4935),
        ],
        // v04
        &[
            rgb(0xf8b848),
            rgb(0xc7e5dc),
            rgb(0xc0c098),
            rgb(0xa08850),
            rgb(0x8aafac),
            rgb(0x7d854c),
            rgb(0x605030),
            rgb(0x425865),
            rgb(0x4d4c24),
        ],
        // v05
        &[
            rgb(0xa8c898),
            rgb(0xe0d28e),
            rgb(0x88b0e8),
            rgb(0x5b7f6a),
            rgb(0xb29149),
            rgb(0x5068a0),
            rgb(0x364a3f),
            rgb(0x815c21),
            rgb(0x383050),
        ],
    ],
};

const BO01: Palette = Palette {
    slots: &[rgb(0xdab988), rgb(0xb47f54), rgb(0x7f4935)],
    ramps: &[
        // v01
        &[rgb(0xdab988), rgb(0xb47f54), rgb(0x7f4935)],
        // v02
        &[rgb(0xc67545), rgb(0xad4b21), rgb(0x612716)],
        // v03
        &[rgb(0x8d6340), rgb(0x632e11), rgb(0x3d1200)],
        // v04
        &[rgb(0xd58464), rgb(0x8a4f57), rgb(0x452538)],
        // v05
        &[rgb(0x90a0b0), rgb(0x586870), rgb(0x304050)],
    ],
};

const BO02: Palette = Palette {
    slots: &[rgb(0xdab988), rgb(0xb47f54), rgb(0x7f4935)],
    ramps: &[
        // v01
        &[rgb(0xdab988), rgb(0xb47f54), rgb(0x7f4935)],
        // v02
        &[rgb(0xc67545), rgb(0xad4b21), rgb(0x612716)],
        // v03
        &[rgb(0x8d6340), rgb(0x632e11), rgb(0x3d1200)],
        // v04
        &[rgb(0xd58464), rgb(0x8a4f57), rgb(0x452538)],
        // v05
        &[rgb(0x90a0b0), rgb(0x586870), rgb(0x304050)],
    ],
};

const BO03: Palette = Palette {
    slots: &[rgb(0xdab988), rgb(0xb47f54), rgb(0x7f4935)],
    ramps: &[
        // v01
        &[rgb(0xdab988), rgb(0xb47f54), rgb(0x7f4935)],
        // v02
        &[rgb(0xc67545), rgb(0xad4b21), rgb(0x612716)],
        // v03
        &[rgb(0x8d6340), rgb(0x632e11), rgb(0x3d1200)],
        // v04
        &[rgb(0xd58464), rgb(0x8a4f57), rgb(0x452538)],
        // v05
        &[rgb(0x90a0b0), rgb(0x586870), rgb(0x304050)],
    ],
};

const BOB1: Palette = Palette {
    slots: &[
        rgb(0xf8f0e0),
        rgb(0xdcdccb),
        rgb(0xa7b5a7),
        rgb(0x7c8989),
        rgb(0x52525f),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xf8f0e0),
            rgb(0xdcdccb),
            rgb(0xa7b5a7),
            rgb(0x7c8989),
            rgb(0x52525f),
        ],
        // v02
        &[
            rgb(0xf8f0e0),
            rgb(0xe8d0b0),
            rgb(0xb8a080),
            rgb(0x786850),
            rgb(0x403020),
        ],
        // v03
        &[
            rgb(0xf8f0e0),
            rgb(0xedd68f),
            rgb(0xd6ae42),
            rgb(0xa67222),
            rgb(0x613d19),
        ],
        // v04
        &[
            rgb(0xf8f0e0),
            rgb(0xffc187),
            rgb(0xd58464),
            rgb(0x8a4f57),
            rgb(0x4b2536),
        ],
        // v05
        &[
            rgb(0xf8f0e0),
            rgb(0xffb242),
            rgb(0xd66129),
            rgb(0x943818),
            rgb(0x5a2818),
        ],
        // v06
        &[
            rgb(0xf8f0e0),
            rgb(0xe9d0aa),
            rgb(0xe4917f),
            rgb(0xac5580),
            rgb(0x53386b),
        ],
        // v07
        &[
            rgb(0xe9d0aa),
            rgb(0xe098b8),
            rgb(0x8868a0),
            rgb(0x4e4878),
            rgb(0x272751),
        ],
        // v08
        &[
            rgb(0xf8f0e0),
            rgb(0x98d8b0),
            rgb(0x30b8a8),
            rgb(0x56747e),
            rgb(0x4a3553),
        ],
        // v09
        &[
            rgb(0xf8f0e0),
            rgb(0xa7d5e6),
            rgb(0x5c99c6),
            rgb(0x2d5191),
            rgb(0x1f244a),
        ],
        // v10
        &[
            rgb(0xdcdccb),
            rgb(0xb5b6b6),
            rgb(0x7e868e),
            rgb(0x4d4d5a),
            rgb(0x2b283a),
        ],
        // v11
        &[
            rgb(0xe0b880),
            rgb(0xa08154),
            rgb(0x725436),
            rgb(0x4e2b20),
            rgb(0x331616),
        ],
        // v12
        &[
            rgb(0xf8f0e0),
            rgb(0xfebbce),
            rgb(0xe37baf),
            rgb(0xae4593),
            rgb(0x5c3668),
        ],
        // v13
        &[
            rgb(0xf8f0e0),
            rgb(0xadc3cc),
            rgb(0x63778f),
            rgb(0x453f60),
            rgb(0x2c253e),
        ],
    ],
};

const BOB2: Palette = Palette {
    slots: &[
        rgb(0xf8f0e0),
        rgb(0xdcdccb),
        rgb(0xa7b5a7),
        rgb(0x7c8989),
        rgb(0x52525f),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xf8f0e0),
            rgb(0xdcdccb),
            rgb(0xa7b5a7),
            rgb(0x7c8989),
            rgb(0x52525f),
        ],
        // v02
        &[
            rgb(0xf8f0e0),
            rgb(0xe8d0b0),
            rgb(0xb8a080),
            rgb(0x786850),
            rgb(0x403020),
        ],
        // v03
        &[
            rgb(0xf8f0e0),
            rgb(0xedd68f),
            rgb(0xd6ae42),
            rgb(0xa67222),
            rgb(0x613d19),
        ],
        // v04
        &[
            rgb(0xf8f0e0),
            rgb(0xe0b880),
            rgb(0xa88058),
            rgb(0x784838),
            rgb(0x502020),
        ],
        // v05
        &[
            rgb(0xf8f0e0),
            rgb(0xffb242),
            rgb(0xd66129),
            rgb(0x943818),
            rgb(0x5a2818),
        ],
        // v06
        &[
            rgb(0xf8f0e0),
            rgb(0xe9d0aa),
            rgb(0xe4917f),
            rgb(0xac5580),
            rgb(0x53386b),
        ],
        // v07
        &[
            rgb(0xe9d0aa),
            rgb(0xe098b8),
            rgb(0x8868a0),
            rgb(0x4e4878),
            rgb(0x272751),
        ],
        // v08
        &[
            rgb(0xf8f0e0),
            rgb(0x98d8b0),
            rgb(0x30b8a8),
            rgb(0x56747e),
            rgb(0x4a3553),
        ],
        // v09
        &[
            rgb(0xf8f0e0),
            rgb(0xa7d5e6),
            rgb(0x5c99c6),
            rgb(0x2d5191),
            rgb(0x1f244a),
        ],
        // v10
        &[
            rgb(0xdcdccb),
            rgb(0xb5b6b6),
            rgb(0x7e868e),
            rgb(0x4d4d5a),
            rgb(0x2b283a),
        ],
        // v11
        &[
            rgb(0xe0b880),
            rgb(0xa08154),
            rgb(0x725436),
            rgb(0x4e2b20),
            rgb(0x331616),
        ],
        // v12
        &[
            rgb(0xf8f0e0),
            rgb(0xfebbce),
            rgb(0xe37baf),
            rgb(0xae4593),
            rgb(0x5c3668),
        ],
        // v13
        &[
            rgb(0xf8f0e0),
            rgb(0xadc3cc),
            rgb(0x63778f),
            rgb(0x453f60),
            rgb(0x2c253e),
        ],
    ],
};

const DAP1: Palette = Palette {
    slots: &[rgb(0xdcdccb), rgb(0xa7b5a7), rgb(0x7c8989), rgb(0x52525f)],
    ramps: &[
        // v01
        &[rgb(0xdcdccb), rgb(0xa7b5a7), rgb(0x7c8989), rgb(0x52525f)],
        // v02
        &[rgb(0xe8d0b0), rgb(0xb8a080), rgb(0x786850), rgb(0x403020)],
        // v03
        &[rgb(0xedd68f), rgb(0xd6ae42), rgb(0xa67222), rgb(0x613d19)],
        // v04
        &[rgb(0xffc187), rgb(0xd58464), rgb(0x8a4f57), rgb(0x4b2536)],
        // v05
        &[rgb(0xffb242), rgb(0xd66129), rgb(0x943818), rgb(0x5a2818)],
        // v06
        &[rgb(0xe9d0aa), rgb(0xe4917f), rgb(0xac5580), rgb(0x53386b)],
        // v07
        &[rgb(0xe098b8), rgb(0x8868a0), rgb(0x4e4878), rgb(0x272751)],
        // v08
        &[rgb(0x98d8b0), rgb(0x30b8a8), rgb(0x56747e), rgb(0x4a3553)],
        // v09
        &[rgb(0xa7d5e6), rgb(0x5c99c6), rgb(0x2d5191), rgb(0x1f244a)],
        // v10
        &[rgb(0xb5b6b6), rgb(0x7e868e), rgb(0x4d4d5a), rgb(0x2b283a)],
        // v11
        &[rgb(0xa08154), rgb(0x725436), rgb(0x4e2b20), rgb(0x331616)],
        // v12
        &[rgb(0xfebbce), rgb(0xe37baf), rgb(0xae4593), rgb(0x5c3668)],
        // v13
        &[rgb(0xadc3cc), rgb(0x63778f), rgb(0x453f60), rgb(0x2c253e)],
    ],
};

const DEMN: Palette = Palette {
    slots: &[rgb(0xe9ab99), rgb(0xc85b52), rgb(0x953535)],
    ramps: &[
        // v01
        &[rgb(0xe9ab99), rgb(0xc85b52), rgb(0x953535)],
        // v02
        &[rgb(0xbab4c0), rgb(0x7d7387), rgb(0x41324f)],
    ],
};

const FLAT: Palette = Palette {
    slots: &[rgb(0xdcdccb), rgb(0xa7b5a7), rgb(0x7c8989), rgb(0x52525f)],
    ramps: &[
        // v01
        &[rgb(0xdcdccb), rgb(0xa7b5a7), rgb(0x7c8989), rgb(0x52525f)],
        // v02
        &[rgb(0xe8d0b0), rgb(0xb8a080), rgb(0x786850), rgb(0x403020)],
        // v03
        &[rgb(0xedd68f), rgb(0xd6ae42), rgb(0xa67222), rgb(0x613d19)],
        // v04
        &[rgb(0xe0b880), rgb(0xa88058), rgb(0x784838), rgb(0x502020)],
        // v05
        &[rgb(0xffb242), rgb(0xd66129), rgb(0x943818), rgb(0x5a2818)],
        // v06
        &[rgb(0xe9d0aa), rgb(0xe4917f), rgb(0xac5580), rgb(0x53386b)],
        // v07
        &[rgb(0xe098b8), rgb(0x8868a0), rgb(0x4e4878), rgb(0x272751)],
        // v08
        &[rgb(0x98d8b0), rgb(0x30b8a8), rgb(0x56747e), rgb(0x4a3553)],
        // v09
        &[rgb(0xa7d5e6), rgb(0x5c99c6), rgb(0x2d5191), rgb(0x1f244a)],
        // v10
        &[rgb(0xb5b6b6), rgb(0x7e868e), rgb(0x4d4d5a), rgb(0x2b283a)],
        // v11
        &[rgb(0xa08154), rgb(0x725436), rgb(0x4e2b20), rgb(0x331616)],
        // v12
        &[rgb(0xfebbce), rgb(0xe37baf), rgb(0xae4593), rgb(0x5c3668)],
        // v13
        &[rgb(0xadc3cc), rgb(0x63778f), rgb(0x453f60), rgb(0x2c253e)],
    ],
};

const FRO1: Palette = Palette {
    slots: &[rgb(0xdcdccb), rgb(0xa7b5a7), rgb(0x7c8989), rgb(0x52525f)],
    ramps: &[
        // v01
        &[rgb(0xdcdccb), rgb(0xa7b5a7), rgb(0x7c8989), rgb(0x52525f)],
        // v02
        &[rgb(0xe8d0b0), rgb(0xb8a080), rgb(0x786850), rgb(0x403020)],
        // v03
        &[rgb(0xedd68f), rgb(0xd6ae42), rgb(0xa67222), rgb(0x613d19)],
        // v04
        &[rgb(0xe0b880), rgb(0xa88058), rgb(0x784838), rgb(0x502020)],
        // v05
        &[rgb(0xffb242), rgb(0xd66129), rgb(0x943818), rgb(0x5a2818)],
        // v06
        &[rgb(0xe9d0aa), rgb(0xe4917f), rgb(0xac5580), rgb(0x53386b)],
        // v07
        &[rgb(0xe098b8), rgb(0x8868a0), rgb(0x4e4878), rgb(0x272751)],
        // v08
        &[rgb(0x98d8b0), rgb(0x30b8a8), rgb(0x56747e), rgb(0x4a3553)],
        // v09
        &[rgb(0xa7d5e6), rgb(0x5c99c6), rgb(0x2d5191), rgb(0x1f244a)],
        // v10
        &[rgb(0xb5b6b6), rgb(0x7e868e), rgb(0x4d4d5a), rgb(0x2b283a)],
        // v11
        &[rgb(0xa08154), rgb(0x725436), rgb(0x4e2b20), rgb(0x331616)],
        // v12
        &[rgb(0xfebbce), rgb(0xe37baf), rgb(0xae4593), rgb(0x5c3668)],
        // v13
        &[rgb(0xadc3cc), rgb(0x63778f), rgb(0x453f60), rgb(0x2c253e)],
    ],
};

const FSTR: Palette = Palette {
    slots: &[
        rgb(0xc7c4a2),
        rgb(0xa69878),
        rgb(0xbe5667),
        rgb(0x716558),
        rgb(0x3c5575),
        rgb(0x8d2246),
        rgb(0x5b1839),
        rgb(0x1e2b41),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xc7c4a2),
            rgb(0xa69878),
            rgb(0xbe5667),
            rgb(0x716558),
            rgb(0x3c5575),
            rgb(0x8d2246),
            rgb(0x5b1839),
            rgb(0x1e2b41),
        ],
        // v02
        &[
            rgb(0xe0c8d8),
            rgb(0xb08898),
            rgb(0x5371b0),
            rgb(0x704058),
            rgb(0x623528),
            rgb(0x454995),
            rgb(0x2c2353),
            rgb(0x421c1f),
        ],
        // v03
        &[
            rgb(0xa7b5a7),
            rgb(0x7c8989),
            rgb(0x8d6340),
            rgb(0x52525f),
            rgb(0x2d836d),
            rgb(0x632e11),
            rgb(0x3d1200),
            rgb(0x2e4048),
        ],
        // v04
        &[
            rgb(0xe1cd4e),
            rgb(0xcd9217),
            rgb(0xdc6831),
            rgb(0x945816),
            rgb(0x453f60),
            rgb(0x9b3c1b),
            rgb(0x5a2818),
            rgb(0x2c253e),
        ],
        // v05
        &[
            rgb(0xa0d880),
            rgb(0x389878),
            rgb(0x63778f),
            rgb(0x205858),
            rgb(0x806838),
            rgb(0x453f60),
            rgb(0x2c253e),
            rgb(0x584020),
        ],
    ],
};

const GOGL: Palette = Palette {
    slots: &[rgb(0x8d6340), rgb(0x632e11), rgb(0x3d1200)],
    ramps: &[
        // v01
        &[rgb(0x8d6340), rgb(0x632e11), rgb(0x3d1200)],
        // v02
        &[rgb(0xdc6831), rgb(0x9b3c1b), rgb(0x5a2818)],
        // v03
        &[rgb(0xcd9217), rgb(0x945816), rgb(0x542600)],
        // v04
        &[rgb(0x63778f), rgb(0x453f60), rgb(0x2c253e)],
        // v05
        &[rgb(0x6293ad), rgb(0x3c5575), rgb(0x1e2b41)],
    ],
};

const HB01: Palette = Palette {
    slots: &[
        rgb(0xdcdccb),
        rgb(0xdab988),
        rgb(0xa7b5a7),
        rgb(0xb47f54),
        rgb(0x7c8989),
        rgb(0x7f4935),
        rgb(0x52525f),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xdcdccb),
            rgb(0xdab988),
            rgb(0xa7b5a7),
            rgb(0xb47f54),
            rgb(0x7c8989),
            rgb(0x7f4935),
            rgb(0x52525f),
        ],
        // v02
        &[
            rgb(0xdee1ec),
            rgb(0xc67545),
            rgb(0xada2c1),
            rgb(0xad4b21),
            rgb(0x6f659b),
            rgb(0x612716),
            rgb(0x463f5f),
        ],
        // v03
        &[
            rgb(0xb7b5af),
            rgb(0x8d6340),
            rgb(0x82807d),
            rgb(0x632e11),
            rgb(0x54504e),
            rgb(0x3d1200),
            rgb(0x332c28),
        ],
        // v04
        &[
            rgb(0xc7e7e7),
            rgb(0xd58464),
            rgb(0x8ac3d9),
            rgb(0x8a4f57),
            rgb(0x4f8eb4),
            rgb(0x452538),
            rgb(0x444d67),
        ],
        // v05
        &[
            rgb(0xe1cd4e),
            rgb(0x90a0b0),
            rgb(0xcd9217),
            rgb(0x586870),
            rgb(0x945816),
            rgb(0x304050),
            rgb(0x542600),
        ],
    ],
};

const HDDN: Palette = Palette {
    slots: &[rgb(0xd8d8d8), rgb(0x909090), rgb(0x505050)],
    ramps: &[
        // v01
        &[rgb(0xd8d8d8), rgb(0x909090), rgb(0x505050)],
        // v02
        &[rgb(0xb0b0b8), rgb(0x707078), rgb(0x404048)],
        // v03
        &[rgb(0x70a8e0), rgb(0x3060b0), rgb(0x183870)],
        // v04
        &[rgb(0x70d8e8), rgb(0x4890b0), rgb(0x304868)],
        // v05
        &[rgb(0xa8c898), rgb(0x587868), rgb(0x384830)],
        // v06
        &[rgb(0xf8b848), rgb(0xa08850), rgb(0x605030)],
        // v07
        &[rgb(0xf09848), rgb(0x986038), rgb(0x583828)],
        // v08
        &[rgb(0xf8a070), rgb(0xd84848), rgb(0x881828)],
        // v09
        &[rgb(0xf8b0b0), rgb(0xc85078), rgb(0x802050)],
        // v10
        &[rgb(0xc8a0e8), rgb(0x8058a0), rgb(0x403050)],
    ],
};

const HDPL: Palette = Palette {
    slots: &[rgb(0xd8d8d8), rgb(0x909090), rgb(0x505050)],
    ramps: &[
        // v01
        &[rgb(0xd8d8d8), rgb(0x909090), rgb(0x505050)],
        // v02
        &[rgb(0xb0b0b8), rgb(0x707078), rgb(0x404048)],
        // v03
        &[rgb(0x70a8e0), rgb(0x3060b0), rgb(0x183870)],
        // v04
        &[rgb(0x70d8e8), rgb(0x4890b0), rgb(0x304868)],
        // v05
        &[rgb(0xa8c898), rgb(0x587868), rgb(0x384830)],
        // v06
        &[rgb(0xf8b848), rgb(0xa08850), rgb(0x605030)],
        // v07
        &[rgb(0xf09848), rgb(0x986038), rgb(0x583828)],
        // v08
        &[rgb(0xf8a070), rgb(0xd84848), rgb(0x881828)],
        // v09
        &[rgb(0xf8b0b0), rgb(0xc85078), rgb(0x802050)],
        // v10
        &[rgb(0xc8a0e8), rgb(0x8058a0), rgb(0x403050)],
    ],
};

const HUMN: Palette = Palette {
    slots: &[rgb(0xf8d098), rgb(0xd08860), rgb(0x885038)],
    ramps: &[
        // v01
        &[rgb(0xf8d098), rgb(0xd08860), rgb(0x885038)],
        // v02
        &[rgb(0xf8c0b0), rgb(0xd08070), rgb(0x9b4326)],
        // v03
        &[rgb(0xffc784), rgb(0xde864b), rgb(0x8c4131)],
        // v04
        &[rgb(0xf0c080), rgb(0xc88028), rgb(0x804828)],
        // v05
        &[rgb(0xf7a273), rgb(0xb56131), rgb(0x633416)],
        // v06
        &[rgb(0xe09060), rgb(0xab5544), rgb(0x772a1b)],
        // v07
        &[rgb(0xbc6633), rgb(0x8e321e), rgb(0x502018)],
        // v08
        &[rgb(0xd5aa72), rgb(0xa56d51), rgb(0x58331b)],
        // v09
        &[rgb(0xdea05b), rgb(0xa36039), rgb(0x6b3112)],
        // v10
        &[rgb(0xb28246), rgb(0x7c5834), rgb(0x4b2d26)],
    ],
};

const LNPL: Palette = Palette {
    slots: &[rgb(0xd8d8d8), rgb(0x909090), rgb(0x505050)],
    ramps: &[
        // v01
        &[rgb(0xd8d8d8), rgb(0x909090), rgb(0x505050)],
        // v02
        &[rgb(0xb0b0b8), rgb(0x707078), rgb(0x404048)],
        // v03
        &[rgb(0x70a8e0), rgb(0x3060b0), rgb(0x183870)],
        // v04
        &[rgb(0x70d8e8), rgb(0x4890b0), rgb(0x304868)],
        // v05
        &[rgb(0xa8c898), rgb(0x587868), rgb(0x384830)],
        // v06
        &[rgb(0xf8b848), rgb(0xa08850), rgb(0x605030)],
        // v07
        &[rgb(0xf09848), rgb(0x986038), rgb(0x583828)],
        // v08
        &[rgb(0xf8a070), rgb(0xd84848), rgb(0x881828)],
        // v09
        &[rgb(0xf8b0b0), rgb(0xc85078), rgb(0x802050)],
        // v10
        &[rgb(0xc8a0e8), rgb(0x8058a0), rgb(0x403050)],
    ],
};

const MC01: Palette = Palette {
    slots: &[rgb(0xdcdccb), rgb(0xa7b5a7), rgb(0x7c8989), rgb(0x52525f)],
    ramps: &[
        // v01
        &[rgb(0xdcdccb), rgb(0xa7b5a7), rgb(0x7c8989), rgb(0x52525f)],
        // v02
        &[rgb(0xdee1ec), rgb(0xada2c1), rgb(0x6f659b), rgb(0x463f5f)],
        // v03
        &[rgb(0xb7b5af), rgb(0x82807d), rgb(0x54504e), rgb(0x332c28)],
        // v04
        &[rgb(0xc7e7e7), rgb(0x8ac3d9), rgb(0x4f8eb4), rgb(0x444d67)],
        // v05
        &[rgb(0xe1cd4e), rgb(0xcd9217), rgb(0x945816), rgb(0x542600)],
    ],
};

const MNPL: Palette = Palette {
    slots: &[rgb(0xd8d8d8), rgb(0x909090), rgb(0x505050)],
    ramps: &[
        // v01
        &[rgb(0xd8d8d8), rgb(0x909090), rgb(0x505050)],
        // v02
        &[rgb(0xb0b0b8), rgb(0x707078), rgb(0x404048)],
        // v03
        &[rgb(0x70a8e0), rgb(0x3060b0), rgb(0x183870)],
        // v04
        &[rgb(0x70d8e8), rgb(0x4890b0), rgb(0x304868)],
        // v05
        &[rgb(0xa8c898), rgb(0x587868), rgb(0x384830)],
        // v06
        &[rgb(0xf8b848), rgb(0xa08850), rgb(0x605030)],
        // v07
        &[rgb(0xf09848), rgb(0x986038), rgb(0x583828)],
        // v08
        &[rgb(0xf8a070), rgb(0xd84848), rgb(0x881828)],
        // v09
        &[rgb(0xf8b0b0), rgb(0xc85078), rgb(0x802050)],
        // v10
        &[rgb(0xc8a0e8), rgb(0x8058a0), rgb(0x403050)],
    ],
};

const PFBN: Palette = Palette {
    slots: &[rgb(0xd8db97), rgb(0x97ae79), rgb(0x51795c), rgb(0x2d4245)],
    ramps: &[
        // v01
        &[rgb(0xd8db97), rgb(0x97ae79), rgb(0x51795c), rgb(0x2d4245)],
        // v02
        &[rgb(0xe7e7cd), rgb(0xc7c4a2), rgb(0xa69878), rgb(0x716558)],
        // v03
        &[rgb(0x99d6e3), rgb(0x6293ad), rgb(0x3c5575), rgb(0x1e2b41)],
        // v04
        &[rgb(0xf8d880), rgb(0xb8a058), rgb(0x806838), rgb(0x584020)],
        // v05
        &[rgb(0xe8d2af), rgb(0xd2a1bd), rgb(0xa86888), rgb(0x683d4a)],
    ],
};

const PFDR: Palette = Palette {
    slots: &[
        rgb(0xc7e5dc),
        rgb(0xdab988),
        rgb(0x8aafac),
        rgb(0xb47f54),
        rgb(0x7f4935),
        rgb(0x425865),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xc7e5dc),
            rgb(0xdab988),
            rgb(0x8aafac),
            rgb(0xb47f54),
            rgb(0x7f4935),
            rgb(0x425865),
        ],
        // v02
        &[
            rgb(0x54b4e2),
            rgb(0xf09850),
            rgb(0x216aca),
            rgb(0xc84830),
            rgb(0x702818),
            rgb(0x303871),
        ],
        // v03
        &[
            rgb(0xd8d8d8),
            rgb(0xf09848),
            rgb(0x909090),
            rgb(0x986038),
            rgb(0x583828),
            rgb(0x505050),
        ],
        // v04
        &[
            rgb(0xa0d880),
            rgb(0xe0c8d8),
            rgb(0x389878),
            rgb(0xb08898),
            rgb(0x704058),
            rgb(0x205858),
        ],
        // v05
        &[
            rgb(0xf8b848),
            rgb(0xc7e5dc),
            rgb(0xa08850),
            rgb(0x8aafac),
            rgb(0x425865),
            rgb(0x605030),
        ],
    ],
};

const PFHT: Palette = Palette {
    slots: &[rgb(0xfcb099), rgb(0xea7268), rgb(0xa9494c), rgb(0x6b3235)],
    ramps: &[
        // v01
        &[rgb(0xfcb099), rgb(0xea7268), rgb(0xa9494c), rgb(0x6b3235)],
        // v02
        &[rgb(0xe7e7cd), rgb(0xc7c4a2), rgb(0xa69878), rgb(0x716558)],
        // v03
        &[rgb(0xb7b5af), rgb(0x82807d), rgb(0x54504e), rgb(0x332c28)],
        // v04
        &[rgb(0xcca874), rgb(0x916944), rgb(0x623528), rgb(0x421c1f)],
        // v05
        &[rgb(0xd8db97), rgb(0x97ae79), rgb(0x51795c), rgb(0x2d4245)],
    ],
};

const PFPN: Palette = Palette {
    slots: &[
        rgb(0xe0d28e),
        rgb(0xb29149),
        rgb(0x5999bd),
        rgb(0x815c21),
        rgb(0x3a6797),
        rgb(0x193364),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xe0d28e),
            rgb(0xb29149),
            rgb(0x5999bd),
            rgb(0x815c21),
            rgb(0x3a6797),
            rgb(0x193364),
        ],
        // v02
        &[
            rgb(0xa8c898),
            rgb(0x5b7f6a),
            rgb(0xf09848),
            rgb(0x364a3f),
            rgb(0x986038),
            rgb(0x583828),
        ],
        // v03
        &[
            rgb(0xe0c8d8),
            rgb(0xb08898),
            rgb(0x90a0b0),
            rgb(0x704058),
            rgb(0x586870),
            rgb(0x304050),
        ],
        // v04
        &[
            rgb(0xf09850),
            rgb(0xc84830),
            rgb(0x78d8e8),
            rgb(0x702818),
            rgb(0x389088),
            rgb(0x204858),
        ],
        // v05
        &[
            rgb(0xdab988),
            rgb(0xb47f54),
            rgb(0xc7e5dc),
            rgb(0x7f4935),
            rgb(0x8aafac),
            rgb(0x425865),
        ],
    ],
};

const PNTY: Palette = Palette {
    slots: &[
        rgb(0x99d6e3),
        rgb(0x6293ad),
        rgb(0xbe5667),
        rgb(0x3c5575),
        rgb(0x8d2246),
        rgb(0x5b1839),
        rgb(0x1e2b41),
    ],
    ramps: &[
        // v01
        &[
            rgb(0x99d6e3),
            rgb(0x6293ad),
            rgb(0xbe5667),
            rgb(0x3c5575),
            rgb(0x8d2246),
            rgb(0x5b1839),
            rgb(0x1e2b41),
        ],
        // v02
        &[
            rgb(0xcca874),
            rgb(0x916944),
            rgb(0x5371b0),
            rgb(0x623528),
            rgb(0x454995),
            rgb(0x2c2353),
            rgb(0x421c1f),
        ],
        // v03
        &[
            rgb(0xa4eaa9),
            rgb(0x4cc180),
            rgb(0x8d6340),
            rgb(0x2d836d),
            rgb(0x632e11),
            rgb(0x3d1200),
            rgb(0x2e4048),
        ],
        // v04
        &[
            rgb(0xadc3cc),
            rgb(0x63778f),
            rgb(0xdc6831),
            rgb(0x453f60),
            rgb(0x9b3c1b),
            rgb(0x5a2818),
            rgb(0x2c253e),
        ],
        // v05
        &[
            rgb(0xf8d880),
            rgb(0xb8a058),
            rgb(0x63778f),
            rgb(0x806838),
            rgb(0x453f60),
            rgb(0x2c253e),
            rgb(0x584020),
        ],
    ],
};

const PON1: Palette = Palette {
    slots: &[
        rgb(0xdcdccb),
        rgb(0xdab988),
        rgb(0xa7b5a7),
        rgb(0xb47f54),
        rgb(0x7c8989),
        rgb(0x7f4935),
        rgb(0x52525f),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xdcdccb),
            rgb(0xdab988),
            rgb(0xa7b5a7),
            rgb(0xb47f54),
            rgb(0x7c8989),
            rgb(0x7f4935),
            rgb(0x52525f),
        ],
        // v02
        &[
            rgb(0xe8d0b0),
            rgb(0xf8b0b0),
            rgb(0xb8a080),
            rgb(0xc85078),
            rgb(0x786850),
            rgb(0x802050),
            rgb(0x403020),
        ],
        // v03
        &[
            rgb(0xedd68f),
            rgb(0x70d8e8),
            rgb(0xd6ae42),
            rgb(0x4890b0),
            rgb(0xa67222),
            rgb(0x364d6e),
            rgb(0x613d19),
        ],
        // v04
        &[
            rgb(0xe0b880),
            rgb(0x58e0a0),
            rgb(0xa88058),
            rgb(0x289860),
            rgb(0x784838),
            rgb(0x205040),
            rgb(0x502020),
        ],
        // v05
        &[
            rgb(0xffb242),
            rgb(0x78d8e8),
            rgb(0xd66129),
            rgb(0x389088),
            rgb(0x943818),
            rgb(0x204858),
            rgb(0x5a2818),
        ],
        // v06
        &[
            rgb(0xe9d0aa),
            rgb(0x70d8e8),
            rgb(0xe4917f),
            rgb(0x4890b0),
            rgb(0xac5580),
            rgb(0x364d6e),
            rgb(0x53386b),
        ],
        // v07
        &[
            rgb(0xe098b8),
            rgb(0xede57f),
            rgb(0x8868a0),
            rgb(0xd1a630),
            rgb(0x4e4878),
            rgb(0x905d03),
            rgb(0x272751),
        ],
        // v08
        &[
            rgb(0x98d8b0),
            rgb(0xf09850),
            rgb(0x30b8a8),
            rgb(0xc84830),
            rgb(0x56747e),
            rgb(0x702818),
            rgb(0x4a3553),
        ],
        // v09
        &[
            rgb(0xa7d5e6),
            rgb(0xede57f),
            rgb(0x5c99c6),
            rgb(0xd1a630),
            rgb(0x2d5191),
            rgb(0x905d03),
            rgb(0x1f244a),
        ],
        // v10
        &[
            rgb(0xb5b6b6),
            rgb(0xa0d880),
            rgb(0x7e868e),
            rgb(0x389878),
            rgb(0x4d4d5a),
            rgb(0x205858),
            rgb(0x2b283a),
        ],
        // v12
        &[
            rgb(0xfebbce),
            rgb(0x78d8e8),
            rgb(0xe37baf),
            rgb(0x389088),
            rgb(0xae4593),
            rgb(0x204858),
            rgb(0x5c3668),
        ],
        // v13
        &[
            rgb(0xadc3cc),
            rgb(0x19b05c),
            rgb(0x63778f),
            rgb(0x10743d),
            rgb(0x453f60),
            rgb(0x08381e),
            rgb(0x2c253e),
        ],
    ],
};

const QV01: Palette = Palette {
    slots: &[
        rgb(0xdab988),
        rgb(0xc0c098),
        rgb(0xb47f54),
        rgb(0x7d854c),
        rgb(0x7f4935),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xdab988),
            rgb(0xc0c098),
            rgb(0xb47f54),
            rgb(0x7d854c),
            rgb(0x7f4935),
        ],
        // v02
        &[
            rgb(0xcca874),
            rgb(0x19b05c),
            rgb(0x916944),
            rgb(0x10743d),
            rgb(0x623528),
        ],
        // v03
        &[
            rgb(0xc67545),
            rgb(0xd84848),
            rgb(0xad4b21),
            rgb(0x942132),
            rgb(0x612716),
        ],
        // v04
        &[
            rgb(0xf09848),
            rgb(0x216aca),
            rgb(0x986038),
            rgb(0x303871),
            rgb(0x583828),
        ],
        // v05
        &[
            rgb(0x90a0b0),
            rgb(0x3a6797),
            rgb(0x586870),
            rgb(0x193364),
            rgb(0x304050),
        ],
        // v06
        &[
            rgb(0xe55b5b),
            rgb(0xf09850),
            rgb(0xb42831),
            rgb(0xc84830),
            rgb(0x641a25),
        ],
        // v07
        &[
            rgb(0x70d8e8),
            rgb(0x78d8e8),
            rgb(0x4890b0),
            rgb(0x389088),
            rgb(0x364d6e),
        ],
        // v08
        &[
            rgb(0xd8c888),
            rgb(0xe0d28e),
            rgb(0x8b916d),
            rgb(0xb29149),
            rgb(0x485142),
        ],
    ],
};

const RNHT: Palette = Palette {
    slots: &[rgb(0xf8d880), rgb(0xb8a058), rgb(0x806838), rgb(0x584020)],
    ramps: &[
        // v01
        &[rgb(0xf8d880), rgb(0xb8a058), rgb(0x806838), rgb(0x584020)],
        // v02
        &[rgb(0xd8db97), rgb(0x97ae79), rgb(0x51795c), rgb(0x2d4245)],
        // v03
        &[rgb(0xffc187), rgb(0xd58464), rgb(0x8a4f57), rgb(0x452538)],
        // v04
        &[rgb(0xb7b5af), rgb(0x82807d), rgb(0x54504e), rgb(0x332c28)],
        // v05
        &[rgb(0xa8c0e8), rgb(0x7890c0), rgb(0x586890), rgb(0x484068)],
    ],
};

const SH01: Palette = Palette {
    slots: &[
        rgb(0xdcdccb),
        rgb(0xdab988),
        rgb(0xa7b5a7),
        rgb(0xb47f54),
        rgb(0x7c8989),
        rgb(0x7f4935),
        rgb(0x52525f),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xdcdccb),
            rgb(0xdab988),
            rgb(0xa7b5a7),
            rgb(0xb47f54),
            rgb(0x7c8989),
            rgb(0x7f4935),
            rgb(0x52525f),
        ],
        // v02
        &[
            rgb(0xdee1ec),
            rgb(0xc67545),
            rgb(0xada2c1),
            rgb(0xad4b21),
            rgb(0x6f659b),
            rgb(0x612716),
            rgb(0x463f5f),
        ],
        // v03
        &[
            rgb(0xb7b5af),
            rgb(0x8d6340),
            rgb(0x82807d),
            rgb(0x632e11),
            rgb(0x54504e),
            rgb(0x3d1200),
            rgb(0x332c28),
        ],
        // v04
        &[
            rgb(0xc7e7e7),
            rgb(0xd58464),
            rgb(0x8ac3d9),
            rgb(0x8a4f57),
            rgb(0x4f8eb4),
            rgb(0x452538),
            rgb(0x444d67),
        ],
        // v05
        &[
            rgb(0xe1cd4e),
            rgb(0x90a0b0),
            rgb(0xcd9217),
            rgb(0x586870),
            rgb(0x945816),
            rgb(0x304050),
            rgb(0x542600),
        ],
    ],
};

const SH02: Palette = Palette {
    slots: &[rgb(0xdcdccb), rgb(0xa7b5a7), rgb(0x7c8989), rgb(0x52525f)],
    ramps: &[
        // v01
        &[rgb(0xdcdccb), rgb(0xa7b5a7), rgb(0x7c8989), rgb(0x52525f)],
        // v02
        &[rgb(0xdee1ec), rgb(0xada2c1), rgb(0x6f659b), rgb(0x463f5f)],
        // v03
        &[rgb(0xb7b5af), rgb(0x82807d), rgb(0x54504e), rgb(0x332c28)],
        // v04
        &[rgb(0xc7e7e7), rgb(0x8ac3d9), rgb(0x4f8eb4), rgb(0x444d67)],
        // v05
        &[rgb(0xe1cd4e), rgb(0xcd9217), rgb(0x945816), rgb(0x542600)],
    ],
};

const SH03: Palette = Palette {
    slots: &[
        rgb(0xdcdccb),
        rgb(0xe8d0b0),
        rgb(0xa7b5a7),
        rgb(0xb8a080),
        rgb(0x7c8989),
        rgb(0x786850),
        rgb(0x52525f),
        rgb(0x403020),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xdcdccb),
            rgb(0xe8d0b0),
            rgb(0xa7b5a7),
            rgb(0xb8a080),
            rgb(0x7c8989),
            rgb(0x786850),
            rgb(0x52525f),
            rgb(0x403020),
        ],
        // v02
        &[
            rgb(0xe1cd4e),
            rgb(0x82e4d2),
            rgb(0xcd9217),
            rgb(0x1bbbbd),
            rgb(0x945816),
            rgb(0x15809d),
            rgb(0x542600),
            rgb(0x15405f),
        ],
        // v03
        &[
            rgb(0xfcb099),
            rgb(0xa4eaa9),
            rgb(0xea7268),
            rgb(0x4cc180),
            rgb(0xa9494c),
            rgb(0x2d836d),
            rgb(0x6b3235),
            rgb(0x2e4048),
        ],
        // v04
        &[
            rgb(0xc3eae4),
            rgb(0xf4bde6),
            rgb(0x8bcfcf),
            rgb(0xd381e4),
            rgb(0x728f7b),
            rgb(0x8d5abc),
            rgb(0x465e55),
            rgb(0x442e5b),
        ],
        // v05
        &[
            rgb(0xfcb54f),
            rgb(0xadc3cc),
            rgb(0xdc6831),
            rgb(0x63778f),
            rgb(0x9b3c1b),
            rgb(0x453f60),
            rgb(0x5a2818),
            rgb(0x2c253e),
        ],
    ],
};

const SP01: Palette = Palette {
    slots: &[
        rgb(0xdcdccb),
        rgb(0xdab988),
        rgb(0xa7b5a7),
        rgb(0xb47f54),
        rgb(0x7c8989),
        rgb(0x7f4935),
        rgb(0x52525f),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xdcdccb),
            rgb(0xdab988),
            rgb(0xa7b5a7),
            rgb(0xb47f54),
            rgb(0x7c8989),
            rgb(0x7f4935),
            rgb(0x52525f),
        ],
        // v02
        &[
            rgb(0xdee1ec),
            rgb(0xc67545),
            rgb(0xada2c1),
            rgb(0xad4b21),
            rgb(0x6f659b),
            rgb(0x612716),
            rgb(0x463f5f),
        ],
        // v03
        &[
            rgb(0xb7b5af),
            rgb(0x8d6340),
            rgb(0x82807d),
            rgb(0x632e11),
            rgb(0x54504e),
            rgb(0x3d1200),
            rgb(0x332c28),
        ],
        // v04
        &[
            rgb(0xc7e7e7),
            rgb(0xd58464),
            rgb(0x8ac3d9),
            rgb(0x8a4f57),
            rgb(0x4f8eb4),
            rgb(0x452538),
            rgb(0x444d67),
        ],
        // v05
        &[
            rgb(0xe1cd4e),
            rgb(0x90a0b0),
            rgb(0xcd9217),
            rgb(0x586870),
            rgb(0x945816),
            rgb(0x304050),
            rgb(0x542600),
        ],
    ],
};

const SP02: Palette = Palette {
    slots: &[
        rgb(0xdcdccb),
        rgb(0xdab988),
        rgb(0xa7b5a7),
        rgb(0xb47f54),
        rgb(0x7c8989),
        rgb(0x7f4935),
        rgb(0x52525f),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xdcdccb),
            rgb(0xdab988),
            rgb(0xa7b5a7),
            rgb(0xb47f54),
            rgb(0x7c8989),
            rgb(0x7f4935),
            rgb(0x52525f),
        ],
        // v02
        &[
            rgb(0xdee1ec),
            rgb(0xc67545),
            rgb(0xada2c1),
            rgb(0xad4b21),
            rgb(0x6f659b),
            rgb(0x612716),
            rgb(0x463f5f),
        ],
        // v03
        &[
            rgb(0xb7b5af),
            rgb(0x8d6340),
            rgb(0x82807d),
            rgb(0x632e11),
            rgb(0x54504e),
            rgb(0x3d1200),
            rgb(0x332c28),
        ],
        // v04
        &[
            rgb(0xc7e7e7),
            rgb(0xd58464),
            rgb(0x8ac3d9),
            rgb(0x8a4f57),
            rgb(0x4f8eb4),
            rgb(0x452538),
            rgb(0x444d67),
        ],
        // v05
        &[
            rgb(0xe1cd4e),
            rgb(0x90a0b0),
            rgb(0xcd9217),
            rgb(0x586870),
            rgb(0x945816),
            rgb(0x304050),
            rgb(0x542600),
        ],
    ],
};

const SPK2: Palette = Palette {
    slots: &[
        rgb(0xf8f0e0),
        rgb(0xdcdccb),
        rgb(0xa7b5a7),
        rgb(0x7c8989),
        rgb(0x52525f),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xf8f0e0),
            rgb(0xdcdccb),
            rgb(0xa7b5a7),
            rgb(0x7c8989),
            rgb(0x52525f),
        ],
        // v02
        &[
            rgb(0xf8f0e0),
            rgb(0xe8d0b0),
            rgb(0xb8a080),
            rgb(0x786850),
            rgb(0x403020),
        ],
        // v03
        &[
            rgb(0xf8f0e0),
            rgb(0xedd68f),
            rgb(0xd6ae42),
            rgb(0xa67222),
            rgb(0x613d19),
        ],
        // v04
        &[
            rgb(0xf8f0e0),
            rgb(0xe0b880),
            rgb(0xa88058),
            rgb(0x784838),
            rgb(0x502020),
        ],
        // v05
        &[
            rgb(0xf8f0e0),
            rgb(0xffb242),
            rgb(0xd66129),
            rgb(0x943818),
            rgb(0x5a2818),
        ],
        // v06
        &[
            rgb(0xf8f0e0),
            rgb(0xe9d0aa),
            rgb(0xe4917f),
            rgb(0xac5580),
            rgb(0x53386b),
        ],
        // v07
        &[
            rgb(0xe9d0aa),
            rgb(0xe098b8),
            rgb(0x8868a0),
            rgb(0x4e4878),
            rgb(0x272751),
        ],
        // v08
        &[
            rgb(0xf8f0e0),
            rgb(0x98d8b0),
            rgb(0x30b8a8),
            rgb(0x56747e),
            rgb(0x4a3553),
        ],
        // v09
        &[
            rgb(0xf8f0e0),
            rgb(0xa7d5e6),
            rgb(0x5c99c6),
            rgb(0x2d5191),
            rgb(0x1f244a),
        ],
        // v10
        &[
            rgb(0xdcdccb),
            rgb(0xb5b6b6),
            rgb(0x7e868e),
            rgb(0x4d4d5a),
            rgb(0x2b283a),
        ],
        // v11
        &[
            rgb(0xe0b880),
            rgb(0xa08154),
            rgb(0x725436),
            rgb(0x4e2b20),
            rgb(0x331616),
        ],
        // v12
        &[
            rgb(0xf8f0e0),
            rgb(0xfebbce),
            rgb(0xe37baf),
            rgb(0xae4593),
            rgb(0x5c3668),
        ],
        // v13
        &[
            rgb(0xf8f0e0),
            rgb(0xadc3cc),
            rgb(0x63778f),
            rgb(0x453f60),
            rgb(0x2c253e),
        ],
    ],
};

const SW01: Palette = Palette {
    slots: &[
        rgb(0xdcdccb),
        rgb(0xdab988),
        rgb(0xa7b5a7),
        rgb(0xb47f54),
        rgb(0x7c8989),
        rgb(0x7f4935),
        rgb(0x52525f),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xdcdccb),
            rgb(0xdab988),
            rgb(0xa7b5a7),
            rgb(0xb47f54),
            rgb(0x7c8989),
            rgb(0x7f4935),
            rgb(0x52525f),
        ],
        // v02
        &[
            rgb(0xdee1ec),
            rgb(0xc67545),
            rgb(0xada2c1),
            rgb(0xad4b21),
            rgb(0x6f659b),
            rgb(0x612716),
            rgb(0x463f5f),
        ],
        // v03
        &[
            rgb(0xb7b5af),
            rgb(0x8d6340),
            rgb(0x82807d),
            rgb(0x632e11),
            rgb(0x54504e),
            rgb(0x3d1200),
            rgb(0x332c28),
        ],
        // v04
        &[
            rgb(0xc7e7e7),
            rgb(0xd58464),
            rgb(0x8ac3d9),
            rgb(0x8a4f57),
            rgb(0x4f8eb4),
            rgb(0x452538),
            rgb(0x444d67),
        ],
        // v05
        &[
            rgb(0xe1cd4e),
            rgb(0x90a0b0),
            rgb(0xcd9217),
            rgb(0x586870),
            rgb(0x945816),
            rgb(0x304050),
            rgb(0x542600),
        ],
    ],
};

const SW02: Palette = Palette {
    slots: &[
        rgb(0xdcdccb),
        rgb(0xdab988),
        rgb(0xa7b5a7),
        rgb(0xb47f54),
        rgb(0x7c8989),
        rgb(0x7f4935),
        rgb(0x52525f),
    ],
    ramps: &[
        // v01
        &[
            rgb(0xdcdccb),
            rgb(0xdab988),
            rgb(0xa7b5a7),
            rgb(0xb47f54),
            rgb(0x7c8989),
            rgb(0x7f4935),
            rgb(0x52525f),
        ],
        // v02
        &[
            rgb(0xeec3e3),
            rgb(0x90a0b0),
            rgb(0xcc8cd9),
            rgb(0x586870),
            rgb(0x8c65b1),
            rgb(0x304050),
            rgb(0x443356),
        ],
        // v03
        &[
            rgb(0x82e4d2),
            rgb(0x82807d),
            rgb(0x1bbbbd),
            rgb(0x54504e),
            rgb(0x15809d),
            rgb(0x332c28),
            rgb(0x15405f),
        ],
        // v04
        &[
            rgb(0xf1ccac),
            rgb(0x8ac3d9),
            rgb(0xfc957f),
            rgb(0x4f8eb4),
            rgb(0xf0595f),
            rgb(0x444d67),
            rgb(0x7d3c4f),
        ],
        // v05
        &[
            rgb(0xa4eaa9),
            rgb(0xcd9217),
            rgb(0x4cc180),
            rgb(0x945816),
            rgb(0x2d836d),
            rgb(0x542600),
            rgb(0x2e4048),
        ],
    ],
};

/// The palette of an item, or `None` if upstream painted it one way only.
///
/// Underclothes, tools and the goblin body have a single sheet apiece, so
/// there is nothing to swap and no reason to carry a table for them.
pub fn palette(item: &str) -> Option<&'static Palette> {
    Some(match item {
        "alch" => &ALCH,
        "angl" => &ANGL,
        "ax01" => &AX01,
        "band" => &BAND,
        "bksm" => &BKSM,
        "bo01" => &BO01,
        "bo02" => &BO02,
        "bo03" => &BO03,
        "bob1" => &BOB1,
        "bob2" => &BOB2,
        "dap1" => &DAP1,
        "demn" => &DEMN,
        "flat" => &FLAT,
        "fro1" => &FRO1,
        "fstr" => &FSTR,
        "gogl" => &GOGL,
        "hb01" => &HB01,
        "hddn" => &HDDN,
        "hdpl" => &HDPL,
        "humn" => &HUMN,
        "lnpl" => &LNPL,
        "mc01" => &MC01,
        "mnpl" => &MNPL,
        "pfbn" => &PFBN,
        "pfdr" => &PFDR,
        "pfht" => &PFHT,
        "pfpn" => &PFPN,
        "pnty" => &PNTY,
        "pon1" => &PON1,
        "qv01" => &QV01,
        "rnht" => &RNHT,
        "sh01" => &SH01,
        "sh02" => &SH02,
        "sh03" => &SH03,
        "sp01" => &SP01,
        "sp02" => &SP02,
        "spk2" => &SPK2,
        "sw01" => &SW01,
        "sw02" => &SW02,
        _ => return None,
    })
}

/// Every item upstream painted more than one way.
///
/// The list a character-creation screen walks to find what can be recoloured.
pub const ITEMS: [&str; 39] = [
    "alch", "angl", "ax01", "band", "bksm", "bo01", "bo02", "bo03", "bob1", "bob2", "dap1", "demn",
    "flat", "fro1", "fstr", "gogl", "hb01", "hddn", "hdpl", "humn", "lnpl", "mc01", "mnpl", "pfbn",
    "pfdr", "pfht", "pfpn", "pnty", "pon1", "qv01", "rnht", "sh01", "sh02", "sh03", "sp01", "sp02",
    "spk2", "sw01", "sw02",
];

/// Every item upstream painted exactly one way.
#[cfg(test)]
const SINGLES: [&str; 9] = [
    "bnet", "boxr", "farm", "gbln", "mine", "roda", "smth", "undi", "wood",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base::sheet::{pages_for, variants};

    /// Every item the art recolours has a palette, and every palette belongs
    /// to an item the art recolours. A mismatch means the table and
    /// [`variants`] were generated from different trees.
    #[test]
    fn a_palette_exists_exactly_where_a_recolour_does() {
        for item in ITEMS {
            let colours = variants(item).len();
            assert!(
                colours > 1,
                "{item} has a palette but only {colours} sheet(s)"
            );
            assert!(!pages_for(item).is_empty(), "{item} is drawn nowhere");
        }
        // And nothing recolourable was left out. The single-sheet items are
        // the underclothes, the tools and the goblin, which have no second
        // colour to swap to.
        for item in SINGLES {
            assert_eq!(variants(item).len(), 1, "{item} is recolourable");
            assert!(
                palette(item).is_none(),
                "{item} has a palette it cannot use"
            );
        }
    }

    /// One ramp per colour upstream painted, in the same order, or picking
    /// "variant 3" would hand the shader someone else's ramp.
    #[test]
    fn a_ramp_lines_up_with_every_variant() {
        for item in ITEMS {
            let palette = palette(item).unwrap();
            assert_eq!(
                palette.colours(),
                variants(item).len(),
                "{item} has {} ramps for {} variants",
                palette.colours(),
                variants(item).len()
            );
        }
    }

    /// The first ramp is the art's own colours, which is what makes slot `i`
    /// of every ramp mean the same pixel.
    #[test]
    fn the_first_ramp_is_the_sheet_as_drawn() {
        for item in ITEMS {
            let palette = palette(item).unwrap();
            assert_eq!(palette.ramps[0], palette.slots, "{item}");
        }
    }

    /// Every ramp is as wide as the slots it fills. A short one would leave a
    /// colour unreplaced and a long one would be read past its end.
    #[test]
    fn every_ramp_fills_every_slot() {
        for item in ITEMS {
            let palette = palette(item).unwrap();
            assert!(palette.width() > 0, "{item} recolours nothing");
            for (at, ramp) in palette.ramps.iter().enumerate() {
                assert_eq!(
                    ramp.len(),
                    palette.width(),
                    "{item} ramp {at} has {} of {} slots",
                    ramp.len(),
                    palette.width()
                );
            }
        }
    }

    /// A colour may appear once among the slots and no more.
    ///
    /// This is the property the whole approach rests on: the shader finds a
    /// slot by matching the colour it sampled, so two slots sharing a colour
    /// would be indistinguishable and one of them would be painted wrong.
    #[test]
    fn no_two_slots_share_a_colour() {
        for item in ITEMS {
            let slots = palette(item).unwrap().slots;
            for (at, colour) in slots.iter().enumerate() {
                assert!(
                    !slots[..at].contains(colour),
                    "{item} names {colour:02x?} twice"
                );
            }
        }
    }

    /// The outline is never a slot.
    ///
    /// Every sheet in the system is drawn over the same near-black outline,
    /// and it does not move when a garment is recoloured. If it turned up as
    /// a slot, recolouring would drag the outline along with the cloth and
    /// the figure would lose its edges.
    ///
    /// The off-white highlight beside it is *not* fixed, and that surprised
    /// this test into existence: three hairstyles recolour it, because a
    /// shine on black hair is not the shine on blonde. So it is recorded
    /// rather than asserted against.
    #[test]
    fn the_shared_outline_is_left_alone() {
        const OUTLINE: Rgb = rgb(0x181818);
        const HIGHLIGHT: Rgb = rgb(0xf8f0e0);
        let mut shines = Vec::new();
        for item in ITEMS {
            let slots = palette(item).unwrap().slots;
            assert!(!slots.contains(&OUTLINE), "{item} recolours the outline");
            if slots.contains(&HIGHLIGHT) {
                shines.push(item);
            }
        }
        assert_eq!(
            shines,
            ["bob1", "bob2", "spk2"],
            "a different set of items recolours the highlight than the hair"
        );
    }

    /// A ramp that repeats a colour is allowed -- upstream has a few, where
    /// two stops of a ramp land on the same shade -- but a ramp that is
    /// entirely one colour would flatten the shading, and that would be a
    /// mistake in the table rather than in the art.
    #[test]
    fn no_ramp_is_flat() {
        for item in ITEMS {
            let palette = palette(item).unwrap();
            if palette.width() < 2 {
                continue;
            }
            for (at, ramp) in palette.ramps.iter().enumerate() {
                assert!(
                    ramp.iter().any(|c| c != &ramp[0]),
                    "{item} ramp {at} is one colour"
                );
            }
        }
    }
}
