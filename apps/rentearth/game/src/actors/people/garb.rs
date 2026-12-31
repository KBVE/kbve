//! What tells the crowd apart, near and far alike: each of [`LOOKS`] is a
//! body and what of the outfit it wears, and one's own tint dyes its cloth,
//! hair and skin. A figure is dyed by its materials, a baked body by the same
//! shades in its own (`baked.wesl`).

use std::collections::HashMap;

use bevy::gltf::GltfMaterialName;
use bevy::prelude::*;

use super::Wander;
use crate::actors::model::{Cast, Covered, Joints, Worn};
use crate::items::gear::{Clothed, Slot, Wears, WornPiece};

/// One of the crowd's outfits.
pub(super) struct Look {
    /// Another character than the default, to be it.
    cast: Option<&'static str>,
    wears: &'static str,
    /// Without the outfit's pouches, straps and plates, which leave clothes.
    plain: bool,
    shaven: bool,
    bald: bool,
}

const LUCKY: Option<&str> = Some("rentearth-lucky");
const CLOTHES: &str = "torso=soldier_v1,legs=soldier_v1,feet=soldier_v1";
const GLOVED: &str = "torso=soldier_v1,legs=soldier_v1,feet=soldier_v1,hands=soldier_v1";
const PACKED: &str =
    "torso=soldier_v1,legs=soldier_v1,feet=soldier_v1,hands=soldier_v1,back=soldier_v1";
const HELMED: &str =
    "torso=soldier_v1,legs=soldier_v1,feet=soldier_v1,hands=soldier_v1,head=soldier_v1";

const fn look(cast: Option<&'static str>, wears: &'static str, plain: bool) -> Look {
    Look {
        cast,
        wears,
        plain,
        shaven: false,
        bald: false,
    }
}

const fn shaven(look: Look, bald: bool) -> Look {
    Look {
        shaven: true,
        bald,
        ..look
    }
}

pub(super) const LOOKS: [Look; 8] = [
    look(None, CLOTHES, true),
    look(LUCKY, CLOTHES, true),
    shaven(look(None, GLOVED, true), true),
    look(LUCKY, PACKED, true),
    shaven(look(None, PACKED, true), false),
    look(LUCKY, GLOVED, false),
    shaven(look(None, HELMED, true), true),
    look(None, HELMED, false),
];

/// Which of them one is, by its seed.
pub(super) fn which(seed: u32) -> usize {
    seed as usize % LOOKS.len()
}

impl Look {
    pub(super) fn wears(&self) -> Wears {
        Wears::parse(self.wears)
    }

    /// Who it is, where the default is not it and the files are in.
    pub(super) fn cast(&self) -> Option<Cast> {
        let cast = self.cast?;
        crate::actors::model::exported_as(cast).then(|| Cast(cast.to_owned()))
    }

    pub(super) fn leaves_out(&self, part: Stuff, material: &str) -> bool {
        match part {
            Stuff::Cloth(Cloth::Pouch | Cloth::Plate, slot) => self.plain && slot != Slot::Back,
            Stuff::Hair => {
                self.shaven && (material.contains("beard") || material.contains("mustache"))
                    || self.bald && material == "hair_hair"
            }
            _ => false,
        }
    }
}

/// What a part is made of, which says how it is dyed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Stuff {
    Skin,
    Hair,
    /// Eyes, teeth and lashes.
    Undyed,
    Cloth(Cloth, Slot),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Cloth {
    Jacket,
    Vest,
    Trousers,
    Boots,
    Helmet,
    Pouch,
    Plate,
}

impl Stuff {
    /// By its material's name, and the piece of gear it is of.
    pub(super) fn of(slot: Option<Slot>, material: &str) -> Self {
        let Some(slot) = slot else {
            return match material {
                "hair_eyelashes" => Stuff::Undyed,
                _ if material.starts_with("hair_") => Stuff::Hair,
                _ if material.starts_with("eye") || material.starts_with("teeth") => Stuff::Undyed,
                _ => Stuff::Skin,
            };
        };
        let set = (material.split_once("Texture_set_")).and_then(|(_, set)| set.chars().next());
        let cloth = match set {
            Some('1') => Cloth::Boots,
            Some('2') => Cloth::Trousers,
            Some('3') => Cloth::Jacket,
            Some('4') => Cloth::Vest,
            Some('6') => Cloth::Pouch,
            Some(_) => Cloth::Plate,
            None => Cloth::Helmet,
        };
        Stuff::Cloth(cloth, slot)
    }

    /// Where in a tint its shade is, and the bits of it.
    pub(super) fn bits(self) -> (u32, u32) {
        match self {
            Stuff::Skin => (0, 7),
            Stuff::Cloth(..) => (3, 7),
            Stuff::Hair => (6, 3),
            Stuff::Undyed => (0, 0),
        }
    }

    /// Its shades in a look, that a tint is one of: what its own colour is
    /// times.
    pub(super) fn shades(self, look: usize) -> [Vec3; 8] {
        std::array::from_fn(|n| match self {
            Stuff::Undyed => Vec3::ONE,
            Stuff::Skin => Vec3::from_array(SKINS[n]),
            Stuff::Hair => Vec3::from_array(HAIRS[n % HAIRS.len()]),
            Stuff::Cloth(cloth, _) => dyed(cloth, &DRESS[(n + look * 5) % DRESS.len()]),
        })
    }

    pub(super) fn shade(self, look: usize, tint: u8) -> Vec3 {
        let (at, bits) = self.bits();
        self.shades(look)[((tint as u32 >> at) & bits) as usize]
    }
}

const SKINS: [[f32; 3]; 8] = [
    [1.0, 1.0, 1.0],
    [0.96, 0.9, 0.86],
    [0.88, 0.78, 0.7],
    [0.78, 0.64, 0.55],
    [0.66, 0.5, 0.41],
    [0.54, 0.4, 0.32],
    [0.44, 0.32, 0.26],
    [1.04, 0.95, 0.9],
];
const HAIRS: [[f32; 3]; 4] = [
    [1.0, 1.0, 1.0],
    [2.4, 1.1, 0.55],
    [4.2, 3.1, 1.6],
    [3.2, 3.2, 3.3],
];

/// Jacket, vest and trousers worn together, each in sRGB.
type Dress = [[u8; 3]; 3];
const DRESS: [Dress; 12] = [
    [[196, 186, 164], [146, 72, 48], [58, 68, 92]],
    [[52, 112, 116], [62, 64, 70], [104, 106, 110]],
    [[178, 134, 52], [86, 62, 46], [74, 76, 58]],
    [[206, 208, 210], [124, 146, 166], [176, 180, 184]],
    [[112, 42, 46], [54, 52, 56], [142, 122, 94]],
    [[96, 140, 178], [44, 58, 92], [96, 98, 104]],
    [[98, 104, 70], [150, 132, 100], [86, 68, 54]],
    [[196, 92, 40], [72, 80, 92], [66, 72, 84]],
    [[146, 128, 168], [92, 60, 108], [62, 60, 66]],
    [[70, 72, 78], [46, 120, 124], [58, 60, 66]],
    [[176, 152, 116], [196, 194, 186], [62, 66, 110]],
    [[70, 118, 78], [188, 180, 156], [70, 66, 62]],
];

/// A colour as this cloth's shade: over what its texture comes to.
fn dyed(cloth: Cloth, [jacket, vest, trousers]: &Dress) -> Vec3 {
    let linear = |[r, g, b]: [u8; 3]| Color::srgb_u8(r, g, b).to_linear().to_vec3();
    let (jacket, vest, trousers) = (linear(*jacket), linear(*vest), linear(*trousers));
    match cloth {
        Cloth::Jacket => jacket / 0.021,
        Cloth::Vest => vest / 0.016,
        Cloth::Trousers => trousers / 0.045,
        Cloth::Helmet => jacket / 0.07,
        Cloth::Pouch => vest * 0.4 / 0.016,
        Cloth::Boots => (trousers * 0.35 + 0.01) / 0.012,
        Cloth::Plate => Vec3::splat(2.0),
    }
}

/// How tall and broad one is, by what it is.
pub(super) fn build(own: u32) -> Vec3 {
    let share = |salt: u32| ((own ^ salt).wrapping_mul(0x9e37_79b1) >> 20) as f32 / 4095.0;
    let tall = 0.93 + 0.12 * share(0x51ed);
    let broad = tall * (0.96 + 0.1 * share(0xa7c3));
    Vec3::new(broad, tall, broad)
}

/// Someone of a name dressed as one of the crowd is, by a look and a tint.
#[derive(Component)]
pub(super) struct Garb {
    look: usize,
    tint: u8,
    /// Only below the waist: their portrait has the rest as it is.
    below: bool,
}

/// The broker, bald in ochre, and the ally, bareheaded with pale legs.
pub(super) const BROKER: Garb = Garb {
    look: 2,
    tint: 0b00_100_100,
    below: false,
};
pub(super) const ALLY: Garb = Garb {
    look: 5,
    tint: 0b00_010_000,
    below: true,
};

impl Garb {
    pub(super) fn wears(&self) -> Wears {
        LOOKS[self.look].wears()
    }

    fn leaves_be(&self, stuff: Stuff) -> bool {
        self.below
            && !matches!(
                stuff,
                Stuff::Cloth(_, Slot::Legs | Slot::Feet | Slot::Hands)
            )
    }
}

/// On a figure that is dyed: the model that has been dyed.
#[derive(Component)]
pub(super) struct Dyed(pub(super) Entity);

/// The materials dyed so far, by what was dyed and its shade.
#[derive(Resource, Default)]
pub(super) struct Vats(HashMap<(AssetId<StandardMaterial>, [u32; 3]), Handle<StandardMaterial>>);

type Undyed<'a> = (Entity, &'a Worn, Option<&'a Dyed>, Option<&'a Garb>);
type Clad = (Or<(With<Wander>, With<Garb>)>, With<Clothed>);

/// A figure of the crowd, its model and all it wears in, is given its own
/// shades and build, and goes without what its look does.
#[allow(clippy::too_many_arguments)]
pub(super) fn dye(
    mut commands: Commands,
    mut vats: ResMut<Vats>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    crowd: Query<Undyed, Clad>,
    loaded: Query<(), With<Joints>>,
    children: Query<&Children>,
    pieces: Query<&WornPiece>,
    parts: Query<(&GltfMaterialName, &MeshMaterial3d<StandardMaterial>)>,
    mut models: Query<&mut Transform, Without<Wander>>,
) {
    for (entity, worn, was, garb) in &crowd {
        if was.is_some_and(|was| was.0 == worn.model) || !loaded.contains(worn.model) {
            continue;
        }
        commands.entity(entity).insert(Dyed(worn.model));
        let own = super::crowd::own(entity);
        let (at, tint) = match garb {
            Some(garb) => (garb.look, garb.tint),
            None => (which(own >> 8), own.to_le_bytes()[3]),
        };
        if garb.is_none()
            && let Ok(mut model) = models.get_mut(worn.model)
        {
            model.scale = build(own);
        }
        let mut stack = vec![(worn.model, None)];
        while let Some((part, slot)) = stack.pop() {
            let slot = pieces.get(part).map_or(slot, |piece| Some(piece.slot));
            stack.extend(children.get(part).into_iter().flatten().map(|c| (*c, slot)));
            let Ok((name, material)) = parts.get(part) else {
                continue;
            };
            let stuff = Stuff::of(slot, &name.0);
            if garb.is_some_and(|garb| garb.leaves_be(stuff)) {
                continue;
            }
            if LOOKS[at].leaves_out(stuff, &name.0) {
                commands.entity(part).insert((Covered, Visibility::Hidden));
                continue;
            }
            let shade = stuff.shade(at, tint);
            if shade == Vec3::ONE {
                continue;
            }
            let key = (material.0.id(), shade.to_array().map(f32::to_bits));
            let dyed = match vats.0.get(&key) {
                Some(dyed) => dyed.clone(),
                None => {
                    let Some(mut dyed) = materials.get(&material.0).cloned() else {
                        continue;
                    };
                    let base = dyed.base_color.to_linear();
                    dyed.base_color = LinearRgba::rgb(
                        base.red * shade.x,
                        base.green * shade.y,
                        base.blue * shade.z,
                    )
                    .with_alpha(base.alpha)
                    .into();
                    let dyed = materials.add(dyed);
                    vats.0.insert(key, dyed.clone());
                    dyed
                }
            };
            commands.entity(part).insert(MeshMaterial3d(dyed));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_in_the_crowd_goes_undressed() {
        for look in &LOOKS {
            let worn = look.wears();
            for slot in [Slot::Torso, Slot::Legs, Slot::Feet] {
                assert!(
                    worn.0.contains_key(&slot),
                    "{}: no {}",
                    look.wears,
                    slot.name()
                );
            }
        }
    }

    #[test]
    fn clothes_are_kept_when_the_webbing_is_left_out() {
        let of = |set: &str| format!("outfit_Soldier_Outfit_v1_Texture_set_{set}");
        for (set, kept) in [
            ("2_001", true),
            ("3", true),
            ("4", true),
            ("6", false),
            ("7_004", false),
        ] {
            let stuff = Stuff::of(Some(Slot::Torso), &of(set));
            assert_eq!(LOOKS[0].leaves_out(stuff, &of(set)), !kept, "{set}");
        }
        assert_eq!(Stuff::of(None, "head_LOD1_shader"), Stuff::Skin);
        assert_eq!(Stuff::of(None, "hair_eyelashes"), Stuff::Undyed);
    }

    #[test]
    fn a_look_comes_in_many_clothes() {
        let jacket = Stuff::Cloth(Cloth::Jacket, Slot::Torso);
        let mut seen: Vec<[u32; 3]> = (0..LOOKS.len())
            .flat_map(|look| (0..=255).map(move |tint| jacket.shade(look, tint)))
            .map(|shade| shade.to_array().map(f32::to_bits))
            .collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), DRESS.len());
    }
}
