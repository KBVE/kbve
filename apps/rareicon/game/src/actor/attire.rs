//! Wardrobe over the memao pack's numbered layers. A garment drawn on two
//! layers (body behind the arms, sleeve in front) is one slot, paired by hand
//! in [`SHIRTS`] and [`JACKETS`]. Horns and ears belong to `memao::Kin`, not here.

use bevy::prelude::*;

use crate::actor::memao::{CLOTHS, Look, Set, Tone};
use rareicon_world::WorldTime;
use rareicon_world::wear::{Stamp, Where};

/// Dainty, average or broad: a column of [`SLEEVES`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Arm(usize);

impl Arm {
    /// Clamped: an arm the pack does not draw gets the average sleeve rather than none.
    pub fn of(pick: u16) -> Arm {
        Arm((pick.max(1) as usize - 1).min(ARMS - 1))
    }

    /// For drawing a garment on its own, in the bag and the wardrobe panel.
    pub const AVERAGE: Arm = Arm(1);
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Slot {
    Shirt,
    Jacket,
    Bottoms,
    Belt,
    Socks,
    Shoes,
    Gloves,
    /// A cloak, a backpack or a pauldron.
    Shoulders,
    Wings,
    /// Goggles, spectacles, a monocle or an eyepatch.
    Eyes,
    /// On the head, over the hair.
    Hat,
    /// Separate from [`Slot::Pick`] because the pack draws axe and pickaxe on
    /// separate layers (`ChopA/B`, `StrikeA/B`), so both can be carried.
    Axe,
    /// A pickaxe or a hoe, which share the strike layers.
    Pick,
    /// A scythe, a seed bag or a watering can.
    Farm,
    /// Battle sheets only.
    Sword,
}

/// Separate tables so a blade is never offered in a cloth dye.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dye {
    Cloth,
    Metal,
    Wood,
}

impl Dye {
    pub fn table(self) -> &'static [Tone] {
        match self {
            Dye::Cloth => &GARMENTS,
            Dye::Metal => &METALS,
            Dye::Wood => &WOODS,
        }
    }
}

/// Tan, oiled and rawhide: warmer and glossier than the cloth browns, so a
/// leather piece over a brown shirt still reads as a second material.
pub const LEATHERS: [Tone; 3] = [
    Tone {
        outline: [56, 30, 14],
        shade: [112, 62, 28],
        mid: [164, 102, 52],
        light: [208, 152, 92],
    },
    Tone {
        outline: [30, 16, 10],
        shade: [60, 32, 20],
        mid: [96, 56, 32],
        light: [138, 90, 54],
    },
    Tone {
        outline: [62, 46, 26],
        shade: [124, 94, 58],
        mid: [176, 144, 98],
        light: [218, 194, 148],
    },
];

/// Cloth first so a hue counted under `CLOTH_DYES` is never leather: the
/// starting kits pick blindly in that range.
const GARMENTS: [Tone; CLOTHS.len() + LEATHERS.len() + FORGED.len()] = {
    let mut all = [CLOTHS[0]; CLOTHS.len() + LEATHERS.len() + FORGED.len()];
    let mut at = 0;
    while at < CLOTHS.len() {
        all[at] = CLOTHS[at];
        at += 1;
    }
    while at < CLOTHS.len() + LEATHERS.len() {
        all[at] = LEATHERS[at - CLOTHS.len()];
        at += 1;
    }
    while at < all.len() {
        all[at] = FORGED[at - CLOTHS.len() - LEATHERS.len()];
        at += 1;
    }
    all
};

/// Bronze, iron, crystal and diamond, by `items::FORGED_NAMES`: what a forged
/// tool or plate is tinted, so a tier reads on the body until it has art.
const FORGED: [Tone; 4] = [
    Tone {
        outline: [58, 34, 14],
        shade: [120, 76, 32],
        mid: [178, 124, 58],
        light: [232, 186, 112],
    },
    METALS[0],
    Tone {
        outline: [28, 48, 74],
        shade: [62, 108, 150],
        mid: [116, 176, 214],
        light: [196, 232, 248],
    },
    Tone {
        outline: [58, 66, 82],
        shade: [136, 150, 172],
        mid: [204, 216, 232],
        light: [246, 250, 255],
    },
];

pub const METALS: [Tone; 2] = [
    // Iron
    Tone {
        outline: [36, 40, 46],
        shade: [72, 80, 92],
        mid: [136, 148, 162],
        light: [206, 216, 228],
    },
    // Brass
    Tone {
        outline: [46, 29, 14],
        shade: [92, 58, 28],
        mid: [158, 108, 52],
        light: [222, 172, 98],
    },
];

/// The first is measured, not chosen: it is the pack's haft ramp, so a wooden
/// head matches its haft. Its light step is extrapolated; the haft has none.
pub const WOODS: [Tone; 2 + FORGED.len()] = [
    Tone {
        outline: [48, 20, 20],
        shade: [70, 25, 10],
        mid: [78, 33, 14],
        light: [112, 58, 28],
    },
    // Pale ash
    Tone {
        outline: [66, 47, 28],
        shade: [104, 76, 45],
        mid: [148, 116, 74],
        light: [196, 166, 116],
    },
    FORGED[0],
    FORGED[1],
    FORGED[2],
    FORGED[3],
];

pub enum Holds {
    /// One layer; `pick` is the sheet, counting from one.
    Sheets(&'static str, u16),
    /// Two layers either side of the arms, paired sheet for sheet, one name per sheet.
    Pair(&'static str, &'static str, &'static [&'static str]),
    /// One tool each; `pick` chooses which.
    Kinds(&'static [Kind]),
    /// A body and a sleeve worn together; `pick` chooses a [`Cut`]. Bodies and
    /// sleeves do not pair off by number, so the catalogue pairs them.
    Suit(&'static str, &'static str, &'static [Cut]),
}

/// One garment of a [`Holds::Suit`] slot. The sleeve is a whole arm-table row
/// because which sheet is drawn depends on the wearer's arm.
pub struct Cut {
    pub called: &'static str,
    pub body: u16,
    /// Sheets per arm, dainty to broad; `None` leaves the arms bare.
    pub sleeve: Option<[u16; ARMS]>,
}

pub struct Kind {
    pub called: &'static str,
    pub under: &'static str,
    pub over: Option<&'static str>,
    /// Sheet within those layers; `StrikeA` carries more than one tool.
    pub sheet: u16,
}

impl Holds {
    /// The highest pick; the lowest is always one.
    pub const fn last(&self) -> u16 {
        match self {
            Holds::Sheets(_, last) => *last,
            Holds::Pair(_, _, called) => called.len() as u16,
            Holds::Kinds(kinds) => kinds.len() as u16,
            Holds::Suit(_, _, cuts) => cuts.len() as u16,
        }
    }

    /// Every layer this slot can fill; [`outfit`] clears them all before dressing.
    pub fn layers(&self) -> Vec<&'static str> {
        match self {
            Holds::Sheets(one, _) => vec![*one],
            Holds::Pair(under, over, _) => vec![*under, *over],
            Holds::Kinds(kinds) => kinds
                .iter()
                .flat_map(|kind| [Some(kind.under), kind.over])
                .flatten()
                .collect(),
            Holds::Suit(under, over, _) => vec![*under, *over],
        }
    }
}

pub struct Rack {
    pub slot: Slot,
    /// Unused for [`Holds::Kinds`], whose entries name themselves.
    pub called: &'static str,
    pub holds: Holds,
    pub dye: Dye,
    pub set: Set,
}

impl Rack {
    pub fn last(&self) -> u16 {
        self.holds.last()
    }
}

/// Dainty, average, broad (`Main/Arms`); every sleeve is drawn once per arm.
pub const ARMS: usize = 3;

/// Shirt sleeve sheets per arm, transcribed from the pack README: `Top B` is ten
/// styles times three arms, in a non-obvious order.
pub const SLEEVES: [[u16; ARMS]; 10] = [
    [1, 8, 15],   // Straps
    [2, 9, 16],   // Short
    [3, 10, 17],  // Long
    [4, 11, 18],  // Rolled cuff
    [5, 12, 19],  // Long poof
    [6, 13, 20],  // Off the shoulder, small poof
    [7, 14, 21],  // Off the shoulder, large poof
    [22, 23, 24], // Long cuff
    [25, 26, 27], // Long combo, black
    [28, 29, 30], // Long combo, white
];

/// Jacket sleeve sheets per arm (`Jacket B`): three styles times three arms,
/// not a pair with the nine `Jacket A` bodies.
pub const CUFFS: [[u16; ARMS]; 3] = [
    [1, 3, 5], // Chunky
    [2, 4, 6], // Fitted
    [7, 8, 9], // Short
];

/// What goes over the shoulders.
///
pub const SHOULDERS: [&str; 3] = ["Cloak & Mantle", "Backpack", "Pauldron"];

pub const BACKS: [&str; 3] = ["Butterfly", "Lined Butterfly", "Small Angel"];

/// Bodies and sleeves paired by hand, names from the pack README. A body may
/// appear with several sleeves.
pub const SHIRTS: [Cut; 16] = [
    Cut {
        called: "Crew Tee",
        body: 1,
        sleeve: Some(SLEEVES[1]),
    },
    Cut {
        called: "Crew Shirt",
        body: 1,
        sleeve: Some(SLEEVES[2]),
    },
    Cut {
        called: "Turtleneck",
        body: 2,
        sleeve: Some(SLEEVES[2]),
    },
    Cut {
        called: "Cuffed Turtle",
        body: 2,
        sleeve: Some(SLEEVES[7]),
    },
    Cut {
        called: "Swoop Blouse",
        body: 3,
        sleeve: Some(SLEEVES[4]),
    },
    Cut {
        called: "Swoop Tee",
        body: 3,
        sleeve: Some(SLEEVES[1]),
    },
    Cut {
        called: "Collared Shirt",
        body: 4,
        sleeve: Some(SLEEVES[3]),
    },
    Cut {
        called: "Dress Shirt",
        body: 4,
        sleeve: Some(SLEEVES[2]),
    },
    Cut {
        called: "Crop Tee",
        body: 5,
        sleeve: Some(SLEEVES[1]),
    },
    Cut {
        called: "Crop Straps",
        body: 5,
        sleeve: Some(SLEEVES[0]),
    },
    // The pack draws these two bare-armed.
    Cut {
        called: "Strapless Top",
        body: 6,
        sleeve: None,
    },
    Cut {
        called: "Strapless Crop",
        body: 7,
        sleeve: None,
    },
    Cut {
        called: "Linen Wrap",
        body: 8,
        sleeve: Some(SLEEVES[5]),
    },
    Cut {
        called: "Linen Shawl",
        body: 9,
        sleeve: Some(SLEEVES[6]),
    },
    Cut {
        called: "Striped Shirt",
        body: 10,
        sleeve: Some(SLEEVES[8]),
    },
    Cut {
        called: "Tank Combo",
        body: 11,
        sleeve: Some(SLEEVES[9]),
    },
];

/// Cuffs matched to bodies by shape. Names from `Jacket A` in the README.
pub const JACKETS: [Cut; 9] = [
    Cut {
        called: "Chunky Coat",
        body: 1,
        sleeve: Some(CUFFS[0]),
    },
    Cut {
        called: "Open Chunky Coat",
        body: 2,
        sleeve: Some(CUFFS[0]),
    },
    Cut {
        called: "Fitted Coat",
        body: 3,
        sleeve: Some(CUFFS[1]),
    },
    Cut {
        called: "Open Fitted Coat",
        body: 4,
        sleeve: Some(CUFFS[1]),
    },
    Cut {
        called: "Sweater",
        body: 5,
        sleeve: Some(CUFFS[0]),
    },
    Cut {
        called: "Buttoned Jacket",
        body: 6,
        sleeve: Some(CUFFS[1]),
    },
    Cut {
        called: "Cropped Jacket",
        body: 7,
        sleeve: Some(CUFFS[2]),
    },
    Cut {
        called: "Longcoat",
        body: 8,
        sleeve: Some(CUFFS[1]),
    },
    Cut {
        called: "Closed Crop Coat",
        body: 9,
        sleeve: Some(CUFFS[2]),
    },
];

/// `ChopA` (z 32) and `ChopB` (z 1) sandwich the body so the haft passes behind it.
pub const AXES: [Kind; 1] = [Kind {
    called: "Axe",
    under: "ChopA",
    over: Some("ChopB"),
    sheet: 1,
}];

/// Pickaxe and hoe are sheets of the same layers, hence one slot.
pub const PICKS: [Kind; 3] = [
    Kind {
        called: "Pickaxe",
        under: "StrikeA",
        over: Some("StrikeB"),
        sheet: 1,
    },
    Kind {
        called: "Hoe",
        under: "StrikeA",
        over: Some("StrikeB"),
        sheet: 2,
    },
    Kind {
        called: "Fishing Rod",
        under: "StrikeA",
        over: Some("StrikeB"),
        sheet: 5,
    },
];

pub const FARM: [Kind; 3] = [
    Kind {
        called: "Scythe",
        under: "Reap",
        over: None,
        sheet: 1,
    },
    Kind {
        called: "Seed Bag",
        under: "Seed",
        over: None,
        sheet: 1,
    },
    Kind {
        called: "Watering Can",
        under: "Water",
        over: None,
        sheet: 1,
    },
];

pub use rareicon_world::items::{AXE, HOE, PICKAXE, ROD};
#[cfg(test)]
pub use rareicon_world::items::{WOODEN, WOODEN_SWORD};

/// Counts are checked against the art in the tests.
pub const RACKS: [Rack; 15] = [
    Rack {
        slot: Slot::Shirt,
        called: "Shirt",
        holds: Holds::Suit("TopA", "TopB", &SHIRTS),
        dye: Dye::Cloth,
        set: Set::Main,
    },
    Rack {
        slot: Slot::Jacket,
        called: "Jacket",
        holds: Holds::Suit("JacketA", "JacketB", &JACKETS),
        dye: Dye::Cloth,
        set: Set::Main,
    },
    Rack {
        slot: Slot::Bottoms,
        called: "Trousers",
        holds: Holds::Sheets("BottomA", 7),
        dye: Dye::Cloth,
        set: Set::Main,
    },
    Rack {
        slot: Slot::Belt,
        called: "Belt",
        holds: Holds::Sheets("BottomB", 9),
        dye: Dye::Cloth,
        set: Set::Main,
    },
    Rack {
        slot: Slot::Socks,
        called: "Socks",
        holds: Holds::Sheets("Socks", 3),
        dye: Dye::Cloth,
        set: Set::Main,
    },
    Rack {
        slot: Slot::Shoes,
        called: "Shoes",
        holds: Holds::Sheets("Shoes", 4),
        dye: Dye::Cloth,
        set: Set::Main,
    },
    Rack {
        slot: Slot::Gloves,
        called: "Gloves",
        holds: Holds::Sheets("Gloves", 1),
        dye: Dye::Cloth,
        set: Set::Main,
    },
    Rack {
        // Dyed as cloth even for the pauldron: two of the three are cloth.
        slot: Slot::Shoulders,
        called: "Shoulders",
        holds: Holds::Pair("ShoulderA", "ShoulderB", &SHOULDERS),
        dye: Dye::Cloth,
        set: Set::Main,
    },
    Rack {
        slot: Slot::Wings,
        called: "Wings",
        holds: Holds::Pair("BackA", "BackB", &BACKS),
        dye: Dye::Cloth,
        set: Set::Main,
    },
    Rack {
        slot: Slot::Eyes,
        called: "Eyewear",
        holds: Holds::Sheets("AccessoryA", 8),
        dye: Dye::Metal,
        set: Set::Main,
    },
    Rack {
        slot: Slot::Hat,
        called: "Hat",
        holds: Holds::Sheets("AccessoryB", 18),
        dye: Dye::Cloth,
        set: Set::Main,
    },
    Rack {
        slot: Slot::Axe,
        called: "Axe",
        holds: Holds::Kinds(&AXES),
        dye: Dye::Wood,
        set: Set::Main,
    },
    Rack {
        slot: Slot::Pick,
        called: "Pick",
        holds: Holds::Kinds(&PICKS),
        dye: Dye::Wood,
        set: Set::Main,
    },
    Rack {
        slot: Slot::Farm,
        called: "Tool",
        holds: Holds::Kinds(&FARM),
        dye: Dye::Wood,
        set: Set::Main,
    },
    // Battle set only, so a drawn sword shows only in fight clips. Wood rather
    // than metal: every sword today is a training sword, and a metal blade on a
    // wooden hilt would need two colours per garment.
    Rack {
        slot: Slot::Sword,
        called: "Sword",
        holds: Holds::Sheets("Sword", 3),
        dye: Dye::Wood,
        set: Set::Battle,
    },
];

pub fn rack(slot: Slot) -> &'static Rack {
    RACKS
        .iter()
        .find(|rack| rack.slot == slot)
        .expect("every slot has a rack")
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Garb {
    pub slot: Slot,
    /// From 1 up to the rack's `last`.
    pub pick: u16,
    /// Index into [`Dye::table`].
    pub hue: u8,
    /// What it had worn when the server last settled it, and when; read
    /// against the [`Clock`](crate::world::clock::Clock) by the rule both ends share.
    pub worn: Stamp,
    /// The key of the sigil row bound to it; nought for plain.
    pub mark: u16,
}

impl Garb {
    pub fn new(slot: Slot, pick: u16, hue: u8) -> Garb {
        Garb {
            slot,
            pick,
            hue,
            worn: Stamp::NEW,
            mark: 0,
        }
    }

    /// From 1.0 (new) to 0.0, worn on a body at `now`.
    pub fn condition(&self, now: WorldTime) -> f32 {
        rareicon_world::items::Garb::from(*self).left(Where::Worn, now)
    }

    /// Rounded up, so a garment with anything left never reads 0%.
    pub fn percent(&self, now: WorldTime) -> u8 {
        rareicon_world::items::Garb::from(*self).percent(Where::Worn, now)
    }

    /// A ruined garment stays on; a ruined tool is gone from the hand.
    pub fn ruined(&self, now: WorldTime) -> bool {
        rareicon_world::items::Garb::from(*self).ruined(Where::Worn, now)
    }

    fn settle(&mut self, at: Where, now: WorldTime) {
        let mut shared = rareicon_world::items::Garb::from(*self);
        shared.settle(at, now);
        self.worn = shared.worn;
    }

    /// Held in the sword's hand and casting rather than cutting.
    pub fn is_a_wand(&self) -> bool {
        rareicon_world::items::Garb::from(*self).casts().is_some()
    }

    /// The layers and sheets it fills; a second entry is drawn in front of the arms.
    pub fn parts(&self, arm: Arm) -> Vec<(&'static str, u16)> {
        match &rack(self.slot).holds {
            Holds::Sheets(one, _) => vec![(*one, self.pick)],
            Holds::Pair(under, over, _) => vec![(*under, self.pick), (*over, self.pick)],
            Holds::Kinds(kinds) => match kinds.get(self.pick.saturating_sub(1) as usize) {
                Some(kind) => [Some(kind.under), kind.over]
                    .into_iter()
                    .flatten()
                    .map(|folder| (folder, kind.sheet))
                    .collect(),
                None => Vec::new(),
            },
            // The arm picks which of the sleeve's three sheets is drawn.
            Holds::Suit(under, over, cuts) => {
                match cuts.get(self.pick.saturating_sub(1) as usize) {
                    Some(cut) => {
                        let mut parts = vec![(*under, cut.body)];
                        if let Some(fits) = cut.sleeve {
                            parts.push((*over, fits[arm.0]));
                        }
                        parts
                    }
                    None => Vec::new(),
                }
            }
        }
    }

    pub fn tone(&self) -> Tone {
        let table = rack(self.slot).dye.table();
        table[self.hue as usize % table.len()]
    }

    pub fn set(&self) -> Set {
        rack(self.slot).set
    }

    pub fn name(&self) -> String {
        if let Some(spell) = rareicon_world::items::Garb::from(*self).casts() {
            return rareicon_world::items::get(rareicon_world::items::rune(spell))
                .name
                .clone();
        }
        let shared = rareicon_world::items::Garb::from(*self);
        if (shared.forged() || shared.slot == rareicon_world::items::Slot::Sword)
            && let Some(row) = rareicon_world::items::Item::Garb(shared).row()
        {
            return rareicon_world::items::get(row).name.clone();
        }
        let rack = rack(self.slot);
        match &rack.holds {
            Holds::Kinds(kinds) => kinds
                .get(self.pick.saturating_sub(1) as usize)
                .map_or_else(|| rack.called.to_string(), |kind| kind.called.to_string()),
            Holds::Suit(_, _, cuts) => cuts
                .get(self.pick.saturating_sub(1) as usize)
                .map_or_else(|| rack.called.to_string(), |cut| cut.called.to_string()),
            Holds::Pair(_, _, called) => called
                .get(self.pick.saturating_sub(1) as usize)
                .map_or_else(|| rack.called.to_string(), |name| (*name).to_string()),
            _ => format!("{} {}", rack.called, self.pick),
        }
    }
}

/// Distinct wearable things, counting colours.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by this module's tests")
)]
pub fn how_many() -> usize {
    RACKS
        .iter()
        .map(|rack| rack.last() as usize * rack.dye.table().len())
        .sum()
}

/// What one body is wearing: one garment per slot.
#[derive(Component, Default, Debug)]
pub struct Worn {
    kit: Vec<Garb>,
    /// Each garment's percentage as last shown, in `kit`'s order.
    shown: Vec<u8>,
}

impl Worn {
    pub fn get(&self, slot: Slot) -> Option<Garb> {
        self.kit.iter().copied().find(|garb| garb.slot == slot)
    }

    /// Sorted by slot, not by the order things were put on.
    pub fn iter(&self) -> impl Iterator<Item = Garb> + '_ {
        let mut all = self.kit.clone();
        all.sort_by_key(|garb| garb.slot);
        all.into_iter()
    }

    /// Returns whatever came off the slot.
    pub fn wear(&mut self, garb: Garb) -> Option<Garb> {
        let off = self.take_off(garb.slot);
        self.kit.push(garb);
        off
    }

    pub fn take_off(&mut self, slot: Slot) -> Option<Garb> {
        let at = self.kit.iter().position(|garb| garb.slot == slot)?;
        Some(self.kit.remove(at))
    }

    /// What is worn in `slot` changed over with `pack` by the server's own
    /// rule, `Pack::change`, so what this end shows at once is what it rules.
    pub fn change(
        &mut self,
        slot: Slot,
        pack: &mut rareicon_world::items::Pack<crate::ui::inventory::Stack>,
        into: Option<usize>,
        now: WorldTime,
    ) -> bool {
        use crate::ui::inventory::Stack;
        let mut worn = self.get(slot).map(|mut garb| {
            garb.settle(Where::Worn, now);
            Stack::Garb(garb)
        });
        if !pack.change(slot.into(), &mut worn, into) {
            return false;
        }
        self.take_off(slot);
        if let Some(Stack::Garb(mut garb)) = worn {
            garb.settle(Where::Open, now);
            self.wear(garb);
        }
        true
    }

    /// Whether any garment reads differently at `now` than when last shown,
    /// noting what it reads: `outfit` and the wardrobe rebuild on
    /// `Changed<Worn>`, so the clock alone must not mark it every frame.
    pub fn reads_anew(&mut self, now: WorldTime) -> bool {
        let reads = self.kit.iter().map(|garb| garb.percent(now));
        if self.shown.iter().copied().eq(reads.clone()) {
            return false;
        }
        self.shown = reads.collect();
        true
    }
}

impl Garb {
    /// The layer that stands for the garment in an icon: the body, not the sleeve.
    pub fn face(&self) -> Option<(&'static str, u16)> {
        self.parts(Arm::AVERAGE).first().copied()
    }
}

pub fn icon(
    assets: &AssetServer,
    art: &crate::actor::memao::MemaoArt,
    painted: &crate::actor::memao::Painted,
    garb: Garb,
    size: f32,
) -> Option<impl Bundle> {
    let (folder, pick) = garb.face()?;
    Some(crate::actor::memao::icon(
        assets,
        art,
        painted,
        garb.set(),
        folder,
        pick,
        crate::actor::memao::Paint::of(garb.tone()),
        // Every garment is on every frame, so the first cell will do.
        0,
        size,
    ))
}

/// What the driven player is wearing; the twin of `inventory::Carried` and `inventory::Dressed`.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Wearing<'w, 's> {
    kit: Query<'w, 's, (Entity, &'static mut Worn), With<crate::actor::player::Player>>,
}

impl Wearing<'_, '_> {
    pub fn who(&self) -> Option<Entity> {
        self.kit.single().ok().map(|(who, _)| who)
    }

    pub fn get(&self) -> Option<&Worn> {
        self.kit.single().ok().map(|(_, worn)| worn)
    }

    pub fn get_mut(&mut self) -> Option<Mut<'_, Worn>> {
        self.kit.single_mut().ok().map(|(_, worn)| worn)
    }

    pub fn changed(&mut self) -> bool {
        self.kit
            .single_mut()
            .is_ok_and(|(_, worn)| worn.is_changed())
    }
}

impl Worn {
    /// The world crate's starting outfit for body number `who`, which the
    /// server dresses the same body in.
    pub fn nth(who: usize) -> Self {
        let mut worn = Worn::default();
        for garb in rareicon_world::items::kit_worn(who) {
            worn.wear(garb.into());
        }
        worn
    }
}

impl From<rareicon_world::items::Slot> for Slot {
    fn from(slot: rareicon_world::items::Slot) -> Slot {
        use rareicon_world::items::Slot as Shared;
        match slot {
            Shared::Shirt => Slot::Shirt,
            Shared::Jacket => Slot::Jacket,
            Shared::Bottoms => Slot::Bottoms,
            Shared::Belt => Slot::Belt,
            Shared::Socks => Slot::Socks,
            Shared::Shoes => Slot::Shoes,
            Shared::Gloves => Slot::Gloves,
            Shared::Shoulders => Slot::Shoulders,
            Shared::Wings => Slot::Wings,
            Shared::Eyes => Slot::Eyes,
            Shared::Hat => Slot::Hat,
            Shared::Axe => Slot::Axe,
            Shared::Pick => Slot::Pick,
            Shared::Farm => Slot::Farm,
            Shared::Sword => Slot::Sword,
        }
    }
}

impl From<Slot> for rareicon_world::items::Slot {
    fn from(slot: Slot) -> Self {
        use rareicon_world::items::Slot as Shared;
        match slot {
            Slot::Shirt => Shared::Shirt,
            Slot::Jacket => Shared::Jacket,
            Slot::Bottoms => Shared::Bottoms,
            Slot::Belt => Shared::Belt,
            Slot::Socks => Shared::Socks,
            Slot::Shoes => Shared::Shoes,
            Slot::Gloves => Shared::Gloves,
            Slot::Shoulders => Shared::Shoulders,
            Slot::Wings => Shared::Wings,
            Slot::Eyes => Shared::Eyes,
            Slot::Hat => Shared::Hat,
            Slot::Axe => Shared::Axe,
            Slot::Pick => Shared::Pick,
            Slot::Farm => Shared::Farm,
            Slot::Sword => Shared::Sword,
        }
    }
}

impl From<rareicon_world::items::Garb> for Garb {
    fn from(garb: rareicon_world::items::Garb) -> Garb {
        Garb {
            slot: garb.slot.into(),
            pick: garb.pick,
            hue: garb.hue,
            worn: garb.worn,
            mark: garb.mark,
        }
    }
}

impl From<Garb> for rareicon_world::items::Garb {
    fn from(garb: Garb) -> Self {
        rareicon_world::items::Garb {
            slot: garb.slot.into(),
            pick: garb.pick,
            hue: garb.hue,
            worn: garb.worn,
            mark: garb.mark,
        }
    }
}

/// Writes the worn garments into the [`Look`], which `memao::refit` redraws from.
/// Every rack layer is cleared first, or a garment taken off would keep showing.
fn outfit(mut bodies: Query<(&Worn, &mut Look), Changed<Worn>>) {
    for (worn, mut look) in &mut bodies {
        let mut fresh = look.clone();
        for rack in &RACKS {
            for folder in rack.holds.layers() {
                fresh = fresh.bared(folder);
            }
        }
        // Read off the look, since that is what says which arm is drawn.
        let arm = Arm::of(look.showing("Arms").unwrap_or(1));
        for garb in worn.iter() {
            let tone = garb.tone();
            for (folder, pick) in garb.parts(arm) {
                fresh = fresh.wearing(folder, pick).dyed(folder, tone);
            }
        }
        *look = fresh;
    }
}

/// What the driven body wears, read against the clock: nothing is aged here,
/// the server settles wear and this only notices when a percentage it shows
/// has moved.
fn read_wear(
    clock: Res<crate::world::clock::Clock>,
    mut bodies: Query<&mut Worn, With<crate::actor::player::Player>>,
) {
    for mut worn in &mut bodies {
        if worn.bypass_change_detection().reads_anew(clock.0) {
            worn.set_changed();
        }
    }
}

pub struct AttirePlugin;

/// Keeps `combat::Armed` in step with the sword slot, so combat need not know about garments.
fn take_up_arms(
    mut commands: Commands,
    bodies: Query<(Entity, &Worn, Option<&crate::actor::combat::Armed>), Changed<Worn>>,
) {
    for (who, worn, marked) in &bodies {
        let sword = worn.get(Slot::Sword).is_some_and(|held| !held.is_a_wand());
        match (sword, marked.is_some()) {
            (true, false) => {
                commands.entity(who).try_insert(crate::actor::combat::Armed);
            }
            (false, true) => {
                commands
                    .entity(who)
                    .try_remove::<crate::actor::combat::Armed>();
            }
            _ => {}
        }
    }
}

impl Plugin for AttirePlugin {
    fn build(&self, app: &mut App) {
        // Before refit, so a garment put on this frame is drawn this frame.
        app.add_systems(
            Update,
            (
                read_wear.in_set(crate::GameSet::Simulate),
                outfit.in_set(crate::GameSet::Present),
            )
                .chain()
                .before(crate::actor::memao::refit),
        )
        // Before the swing, so a sword put on this frame counts for this frame's blow.
        .add_systems(
            Update,
            take_up_arms
                .in_set(crate::GameSet::Input)
                .before(crate::actor::combat::swing),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::actor::memao::sheet_path;

    fn folder(set: Set, name: &str) -> Option<std::path::PathBuf> {
        let at = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join(sheet_path(set, name, 1));
        at.parent().filter(|at| at.is_dir()).map(Into::into)
    }

    fn drawn(at: &std::path::Path) -> Vec<u16> {
        let mut found: Vec<u16> = std::fs::read_dir(at)
            .expect("the folder is there")
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let at = name.rfind('_')?;
                name.strip_suffix(".png")?[at + 1..].parse().ok()
            })
            .collect();
        found.sort_unstable();
        found
    }

    /// Every other art test skips when the pack is absent; this one fails instead,
    /// so run it with `--ignored` where the art is.
    #[test]
    #[ignore = "needs the memao pack, which is not committed"]
    fn the_checkout_has_the_pack_to_check_against() {
        assert!(
            folder(Set::Main, "TopA").is_some(),
            "the pack is not in the checkout, so nothing else here is checking anything"
        );
    }

    #[test]
    fn every_rack_counts_what_the_pack_actually_holds() {
        for rack in &RACKS {
            // Kinds and suits are counted by the tables, so only presence is checked.
            let wanted: Vec<(&str, u16)> = match &rack.holds {
                Holds::Sheets(one, last) => vec![(*one, *last)],
                Holds::Pair(under, over, called) => {
                    let last = called.len() as u16;
                    vec![(*under, last), (*over, last)]
                }
                Holds::Kinds(kinds) => kinds
                    .iter()
                    .flat_map(|kind| {
                        [Some(kind.under), kind.over]
                            .into_iter()
                            .flatten()
                            .map(|folder| (folder, kind.sheet))
                            .collect::<Vec<_>>()
                    })
                    .collect(),
                Holds::Suit(under, over, cuts) => cuts
                    .iter()
                    .flat_map(|cut| {
                        let mut want = vec![(*under, cut.body)];
                        want.extend(cut.sleeve.iter().flatten().map(|pick| (*over, *pick)));
                        want
                    })
                    .collect(),
            };
            for (name, last) in wanted {
                let Some(at) = folder(rack.set, name) else {
                    continue;
                };
                let sheets = drawn(&at);
                for pick in 1..=last {
                    assert!(
                        sheets.contains(&pick),
                        "{name} has no sheet {pick}, so one garment is a gap"
                    );
                }
                if matches!(rack.holds, Holds::Kinds(_) | Holds::Suit(_, _, _)) {
                    continue;
                }
                let highest = sheets.last().copied().unwrap_or(0);
                assert_eq!(
                    highest, last,
                    "{name} draws up to {highest} and the rack offers {last}"
                );
            }
        }
    }

    #[test]
    fn what_is_on_the_shoulders_is_called_what_it_is() {
        let named = |slot, pick| Garb::new(slot, pick, 0).name();
        assert_eq!(named(Slot::Shoulders, 1), "Cloak & Mantle");
        assert_eq!(named(Slot::Shoulders, 2), "Backpack");
        assert_eq!(named(Slot::Shoulders, 3), "Pauldron");
        assert_eq!(named(Slot::Wings, 2), "Lined Butterfly");
    }

    #[test]
    fn a_paired_rack_is_paired_all_the_way_up() {
        for rack in &RACKS {
            let Holds::Pair(under, over, _) = rack.holds else {
                continue;
            };
            let (Some(a), Some(b)) = (folder(rack.set, under), folder(rack.set, over)) else {
                continue;
            };
            assert_eq!(
                drawn(&a).last(),
                drawn(&b).last(),
                "{under} and {over} are not two halves of the same garment"
            );
        }
    }

    #[test]
    fn the_waist_is_its_own_slot_for_a_reason() {
        // `Bottom B` is a waist that combines with `Bottom A`, not its other half.
        let count = |slot| rack(slot).last();
        assert_ne!(
            count(Slot::Bottoms),
            count(Slot::Belt),
            "trousers and belts pair off now, so they should be one garment"
        );
    }

    #[test]
    fn a_shirt_is_one_thing_to_wear() {
        let shirt = Garb {
            slot: Slot::Shirt,
            pick: 1,
            hue: 0,
            worn: Stamp::NEW,
            mark: 0,
        };
        assert_eq!(
            shirt.parts(Arm::AVERAGE),
            [
                ("TopA", SHIRTS[0].body),
                ("TopB", SHIRTS[0].sleeve.unwrap()[1])
            ],
            "a shirt came with no sleeves on it"
        );
        assert_eq!(shirt.name(), "Crew Tee", "a named garment lost its name");
    }

    #[test]
    fn a_bare_armed_shirt_draws_no_sleeve() {
        let at = SHIRTS
            .iter()
            .position(|cut| cut.sleeve.is_none())
            .expect("the pack draws bare-armed tops");
        let (mut app, who) = wardrobe();
        app.world_mut().get_mut::<Worn>(who).unwrap().wear(Garb {
            slot: Slot::Shirt,
            pick: at as u16 + 1,
            hue: 0,
            worn: Stamp::NEW,
            mark: 0,
        });
        app.update();
        assert!(showing(&app, who, "TopA").is_some());
        assert_eq!(showing(&app, who, "TopB"), None, "bare arms grew a sleeve");
    }

    #[test]
    fn one_body_in_two_sleeves_is_two_shirts() {
        let mut spread = std::collections::HashMap::new();
        for cut in &SHIRTS {
            *spread.entry(cut.body).or_insert(0) += 1;
        }
        assert!(
            spread.values().any(|seen| *seen > 1),
            "every body is worn exactly one way, so the table bought nothing"
        );
        assert!(
            SHIRTS.len() > 11,
            "only {} shirts out of eleven bodies",
            SHIRTS.len()
        );
    }

    fn wardrobe() -> (App, Entity) {
        let mut app = App::new();
        app.add_systems(Update, outfit);
        let who = app
            .world_mut()
            .spawn((
                crate::actor::player::Character,
                Look::plain(),
                Worn::default(),
            ))
            .id();
        (app, who)
    }

    fn showing(app: &App, who: Entity, folder: &str) -> Option<u16> {
        let look = app.world().entity(who).get::<Look>().unwrap();
        look.showing(folder)
    }

    /// Regression: `Look::nth` and the wardrobe both chose clothes, and `outfit`
    /// cleared them on the first frame, leaving everyone naked.
    #[test]
    fn somebody_raised_from_a_seed_is_wearing_clothes() {
        for seed in [0, 1, 4, 17] {
            let mut app = App::new();
            app.add_systems(Update, outfit);
            let who = app
                .world_mut()
                .spawn((
                    crate::actor::player::Character,
                    Look::nth(seed),
                    Worn::nth(seed),
                ))
                .id();
            app.update();

            for part in ["TopA", "BottomA", "Shoes"] {
                assert!(
                    showing(&app, who, part).is_some(),
                    "seed {seed} came out of the ground with no {part}"
                );
            }
            assert!(showing(&app, who, "Body").is_some());
            assert!(showing(&app, who, "HairA").is_some());
        }
    }

    #[test]
    fn two_seeds_are_dressed_differently() {
        // Weak by design: neighbouring seeds may share a garment.
        let outfits: Vec<Vec<Garb>> = (0..8)
            .map(|seed| Worn::nth(seed).iter().collect())
            .collect();
        let same = outfits.iter().filter(|kit| **kit == outfits[0]).count();
        assert_eq!(same, 1, "{same} of eight people are dressed identically");
    }

    #[test]
    fn every_rack_draws_on_a_layer_the_rig_has() {
        // Regression: the sword rack named a layer missing from `memao::LAYERS`,
        // so a worn sword was never drawn and nothing complained.
        for rack in &RACKS {
            for folder in rack.holds.layers() {
                assert!(
                    crate::actor::memao::LAYERS
                        .iter()
                        .any(|layer| layer.folder == folder),
                    "{:?} draws on {folder:?}, which the rig has no layer for",
                    rack.slot
                );
            }
        }
    }

    #[test]
    fn everybody_starts_able_to_fight() {
        for seed in [0, 1, 4, 17] {
            let worn = Worn::nth(seed);
            let sword = worn.get(Slot::Sword).expect("no sword");
            assert_eq!(sword.pick, WOODEN_SWORD);
            assert_eq!(
                sword.tone(),
                WOODS[WOODEN as usize],
                "a starting blade in steel"
            );
        }
    }

    #[test]
    fn a_starting_outfit_leaves_room_to_find_things() {
        let worn = Worn::nth(3);
        for slot in [Slot::Jacket, Slot::Wings, Slot::Shoulders] {
            assert!(
                worn.get(slot).is_none(),
                "{slot:?} is filled at the start, so finding one is not a change"
            );
        }
    }

    #[test]
    fn putting_something_on_changes_the_figure() {
        let (mut app, who) = wardrobe();
        app.world_mut().get_mut::<Worn>(who).unwrap().wear(Garb {
            slot: Slot::Jacket,
            pick: 3,
            hue: 2,
            worn: Stamp::NEW,
            mark: 0,
        });
        app.update();

        // A plain look has the first arm, and the cuff follows it.
        let arm = Arm::of(showing(&app, who, "Arms").unwrap_or(1));
        assert_eq!(showing(&app, who, "JacketA"), Some(JACKETS[2].body));
        assert_eq!(
            showing(&app, who, "JacketB"),
            Some(JACKETS[2].sleeve.unwrap()[arm.0]),
            "a jacket turned up without its cuffs"
        );
    }

    #[test]
    fn a_sleeve_is_cut_for_the_arm_it_goes_over() {
        // Regression: sleeves were one pick of thirty (ten styles times three
        // arms), so most characters wore a sleeve cut for another arm.
        let at = SHIRTS
            .iter()
            .position(|cut| cut.sleeve == Some(SLEEVES[0]))
            .expect("something in the catalogue wears straps");
        let straps = Garb {
            slot: Slot::Shirt,
            pick: at as u16 + 1,
            hue: 0,
            worn: Stamp::NEW,
            mark: 0,
        };
        let mut seen = Vec::new();
        for arm in 1..=ARMS as u16 {
            let parts = straps.parts(Arm::of(arm));
            assert_eq!(parts.len(), 2, "a shirt is a body and a sleeve");
            seen.push(parts[1].1);
        }
        assert_eq!(seen, SLEEVES[0], "one style, three arms, three sheets");

        for arm in 1..=ARMS as u16 {
            let mut app = App::new();
            app.add_systems(Update, outfit);
            let who = app
                .world_mut()
                .spawn((
                    crate::actor::player::Character,
                    Look::plain().wearing("Arms", arm),
                    Worn::default(),
                ))
                .id();
            app.world_mut().get_mut::<Worn>(who).unwrap().wear(straps);
            app.update();
            assert_eq!(
                showing(&app, who, "TopB"),
                Some(SLEEVES[0][arm as usize - 1]),
                "arm {arm} got somebody else's sleeve"
            );
        }
    }

    #[test]
    fn an_arm_the_pack_does_not_draw_still_gets_a_sleeve() {
        assert_eq!(Arm::of(0), Arm::of(1));
        assert_eq!(Arm::of(99), Arm::of(ARMS as u16));
    }

    #[test]
    fn taking_something_off_takes_it_off_the_figure() {
        let (mut app, who) = wardrobe();
        let boots = Garb {
            slot: Slot::Shoes,
            pick: 2,
            hue: 0,
            worn: Stamp::NEW,
            mark: 0,
        };
        app.world_mut().get_mut::<Worn>(who).unwrap().wear(boots);
        app.update();
        assert_eq!(showing(&app, who, "Shoes"), Some(2));

        app.world_mut()
            .get_mut::<Worn>(who)
            .unwrap()
            .take_off(Slot::Shoes);
        app.update();
        assert_eq!(
            showing(&app, who, "Shoes"),
            None,
            "the boots came off and the figure is still in them"
        );
    }

    #[test]
    fn one_slot_holds_one_garment() {
        let mut worn = Worn::default();
        let first = Garb {
            slot: Slot::Shirt,
            pick: 1,
            hue: 0,
            worn: Stamp::NEW,
            mark: 0,
        };
        let second = Garb {
            slot: Slot::Shirt,
            pick: 5,
            hue: 3,
            worn: Stamp::NEW,
            mark: 0,
        };
        assert_eq!(worn.wear(first), None);
        assert_eq!(worn.wear(second), Some(first), "the first shirt vanished");
        assert_eq!(worn.get(Slot::Shirt), Some(second));
        assert_eq!(worn.iter().count(), 1, "it is wearing two shirts");
    }

    #[test]
    fn getting_dressed_leaves_the_body_alone() {
        // `outfit` clears every rack layer; the body's own layers must not be among them.
        let (mut app, who) = wardrobe();
        app.world_mut().get_mut::<Worn>(who).unwrap().wear(Garb {
            slot: Slot::Shirt,
            pick: 1,
            hue: 0,
            worn: Stamp::NEW,
            mark: 0,
        });
        app.update();

        for part in ["Body", "Head", "Eyes", "HairA", "Ears"] {
            assert!(
                showing(&app, who, part).is_some(),
                "getting dressed took the character's {part} off"
            );
        }
    }

    #[test]
    fn what_a_character_is_is_not_a_slot() {
        // Were a rack to claim these, `outfit` would clear them on the first frame.
        let claimed: Vec<&str> = RACKS.iter().flat_map(|rack| rack.holds.layers()).collect();
        for part in ["Horns", "Ears"] {
            assert!(
                !claimed.contains(&part),
                "{part} is a garment again, so a character can take it off"
            );
        }

        let horned = crate::actor::memao::KINS
            .iter()
            .position(|kin| kin.horns.is_some())
            .expect("something has horns");
        let mut app = App::new();
        app.add_systems(Update, outfit);
        let who = app
            .world_mut()
            .spawn((
                crate::actor::player::Character,
                Look::plain().born(horned),
                Worn::nth(1),
            ))
            .id();
        app.update();
        assert!(
            showing(&app, who, "Horns").is_some(),
            "getting dressed took the character's horns off"
        );
    }

    #[test]
    fn a_garment_knows_which_layers_it_fills() {
        let jacket = Garb {
            slot: Slot::Jacket,
            pick: 4,
            hue: 0,
            worn: Stamp::NEW,
            mark: 0,
        };
        assert_eq!(
            jacket.parts(Arm::AVERAGE),
            [
                ("JacketA", JACKETS[3].body),
                ("JacketB", JACKETS[3].sleeve.unwrap()[1])
            ]
        );

        let boots = Garb {
            slot: Slot::Shoes,
            pick: 2,
            hue: 0,
            worn: Stamp::NEW,
            mark: 0,
        };
        assert_eq!(boots.parts(Arm::AVERAGE), [("Shoes", 2)]);
    }

    #[test]
    fn a_blade_is_wood_for_now_and_a_shirt_is_not() {
        assert_eq!(rack(Slot::Sword).dye, Dye::Wood);
        assert_eq!(rack(Slot::Shirt).dye, Dye::Cloth);
        assert_eq!(rack(Slot::Axe).dye, Dye::Wood);
        assert_eq!(METALS.len(), 2, "iron and bronze, and nothing else yet");
    }

    #[test]
    fn leather_is_worn_only_when_asked_for() {
        use rareicon_world::items::{LEATHER, LEATHER_DYES, kit_worn};

        for (at, leather) in LEATHERS.iter().enumerate() {
            let boots = Garb {
                slot: Slot::Shoes,
                pick: 3,
                hue: LEATHER + at as u8,
                worn: Stamp::NEW,
                mark: 0,
            };
            assert_eq!(boots.tone(), *leather);
        }
        assert_eq!(usize::from(LEATHER_DYES), LEATHERS.len());
        for who in 0..64 {
            for garb in kit_worn(who) {
                assert!(garb.hue < LEATHER, "body {who} starts in leather");
            }
        }
    }

    #[test]
    fn everybody_starts_able_to_work() {
        for seed in [0, 1, 4, 17] {
            let worn = Worn::nth(seed);
            let axe = worn.get(Slot::Axe).expect("no axe");
            let pick = worn.get(Slot::Pick).expect("no pickaxe");
            assert_eq!(axe.pick, AXE);
            assert_eq!(pick.pick, PICKAXE);
            for tool in [axe, pick] {
                assert_eq!(
                    tool.tone(),
                    WOODS[WOODEN as usize],
                    "a starting tool in steel"
                );
                assert_eq!(tool.percent(WorldTime::default()), 100, "a second-hand axe");
            }
        }
    }

    #[test]
    fn an_axe_and_a_pickaxe_are_carried_at_once() {
        let worn = Worn::nth(0);
        let axe = worn.get(Slot::Axe).expect("no axe").parts(Arm::AVERAGE);
        let pick = worn.get(Slot::Pick).expect("no pick").parts(Arm::AVERAGE);
        for (folder, _) in &axe {
            assert!(
                !pick.iter().any(|(other, _)| other == folder),
                "the axe and the pickaxe both want {folder}"
            );
        }
    }

    #[test]
    fn a_pickaxe_and_a_hoe_cannot_both_be_held() {
        assert_eq!(
            rack(Slot::Pick).holds.layers(),
            rack(Slot::Pick).holds.layers()
        );
        let mut worn = Worn::default();
        worn.wear(Garb::new(Slot::Pick, PICKAXE, WOODEN));
        let off = worn.wear(Garb::new(Slot::Pick, HOE, WOODEN));
        assert!(
            off.is_some_and(|had| had.pick == PICKAXE),
            "two heads on one haft"
        );
    }

    #[test]
    fn a_colour_out_of_range_is_still_a_colour() {
        let wild = Garb::new(Slot::Sword, 1, 200);
        assert!(WOODS.contains(&wild.tone()));
    }

    #[test]
    fn a_garment_off_the_rack_is_as_good_as_new() {
        let fresh = Garb::new(Slot::Shirt, 1, 0);
        let now = WorldTime::from_days(50.0);
        assert_eq!(fresh.percent(now), 100);
        assert!(!fresh.ruined(now));
        assert_eq!(fresh.condition(now), 1.0);
    }

    #[test]
    fn a_sigil_survives_the_trip_through_this_end() {
        let bound = rareicon_world::items::Garb {
            mark: rareicon_world::items::item::SIGIL_OF_THE_EDGE.0,
            ..rareicon_world::items::Garb::new(rareicon_world::items::Slot::Sword, 1, 0)
        };
        assert_eq!(rareicon_world::items::Garb::from(Garb::from(bound)), bound);
    }

    /// A garment as the server stamped it reads here what the server reads,
    /// off the same rule, by the clock alone.
    #[test]
    fn a_stamped_garment_reads_as_the_server_reads_it() {
        let mut shared = rareicon_world::items::Garb::new(rareicon_world::items::Slot::Shirt, 1, 0);
        let mut body = rareicon_world::items::Wardrobe::of(vec![shared]);
        body.stamp(WorldTime::from_days(3.0));
        shared = body.kit[0];
        let mine = Garb::from(shared);
        for days in [3.0, 3.5, 4.0, 5.0, 5.5, 9.0] {
            let now = WorldTime::from_days(days);
            assert_eq!(
                mine.percent(now),
                shared.percent(Where::Worn, now),
                "{days} days"
            );
        }
        let wear = shared.wear();
        let through = f64::from(wear.life / wear.worn_per_day);
        assert!(!mine.ruined(WorldTime::from_days(3.0 + through * 0.99)));
        assert!(mine.ruined(WorldTime::from_days(3.0 + through * 1.01)));
    }

    /// Frames pass and nothing worn changes here: the clock is read, not
    /// counted, and what is worn is noticed only when a reading moves.
    #[test]
    fn the_client_ages_nothing_and_notices_each_reading_once() {
        #[derive(Resource, Default)]
        struct Noticed(usize);
        fn notice(read: Query<(), Changed<Worn>>, mut noticed: ResMut<Noticed>) {
            noticed.0 += read.iter().count();
        }
        let (mut app, who) = wardrobe();
        app.init_resource::<crate::world::clock::Clock>()
            .init_resource::<Noticed>()
            .add_systems(Update, (read_wear, notice).chain());
        app.world_mut()
            .entity_mut(who)
            .insert(crate::actor::player::Player);
        let mut stamped = Garb::new(Slot::Shirt, 1, 0);
        stamped.worn = Stamp {
            milli: 0,
            since: 3 * rareicon_world::clock::DAY_SECONDS as u32,
        };
        app.world_mut().get_mut::<Worn>(who).unwrap().wear(stamped);
        app.world_mut()
            .resource_mut::<crate::world::clock::Clock>()
            .0 = WorldTime::from_days(3.0);
        app.update();
        app.world_mut().resource_mut::<Noticed>().0 = 0;
        for step in 1..=400 {
            app.world_mut()
                .resource_mut::<crate::world::clock::Clock>()
                .0 = WorldTime::from_days(3.0 + f64::from(step) * 0.01);
            app.update();
            let worn = app.world().get::<Worn>(who).unwrap();
            assert_eq!(worn.get(Slot::Shirt), Some(stamped), "aged on this end");
        }
        let said = app.world().resource::<Noticed>().0;
        assert!(
            (90..=101).contains(&said),
            "a garment's whole life was noticed {said} times, and it has a hundred readings"
        );
    }

    #[test]
    fn an_empty_wardrobe_reads_nothing_new() {
        let mut worn = Worn::default();
        let now = WorldTime::from_days(10.0);
        assert!(!worn.reads_anew(now), "somebody's bare skin wore out");
    }

    #[test]
    fn there_is_a_great_deal_to_wear() {
        // Not a target, just a floor.
        assert!(
            how_many() > 400,
            "only {} things to wear, which is a catalogue again",
            how_many()
        );
    }
}
