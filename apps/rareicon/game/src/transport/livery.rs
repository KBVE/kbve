//! A ship's livery: its palette repainted, so one set of indexed sheets flies
//! under more than one flag without a second render.

#![cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "worn by the military ship, which waits on its berth"
    )
)]

use bevy::prelude::*;

/// Which colours a ship flies in.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Livery {
    /// The palette as rendered.
    #[default]
    Merchant,
    /// An olive envelope, iron fins and a dark-stained hull.
    Military,
}

impl Livery {
    /// `colour` as this livery paints it. Read off the palette by kind rather
    /// than by index, since the packer is free to reorder it: the fins are the
    /// only cool tones, the envelope's burlap the only pale grey ones.
    pub fn paint(self, colour: Srgba) -> Srgba {
        if self == Livery::Merchant || colour.alpha == 0.0 {
            return colour;
        }
        let hsla = Hsla::from(colour);
        let painted = if colour.blue > colour.red + 5.0 / 255.0 {
            let up = ((hsla.lightness - 0.6) / 0.4).clamp(0.0, 1.0);
            Srgba::rgb_u8(58, 64, 72).mix(&Srgba::rgb_u8(150, 158, 168), up)
        } else if hsla.saturation < 0.3 && hsla.lightness > 0.5 {
            Hsla::new(75.0, 0.24, hsla.lightness * 0.68, 1.0).into()
        } else {
            Hsla::new(hsla.hue, hsla.saturation * 0.7, hsla.lightness * 0.6, 1.0).into()
        };
        painted.with_alpha(colour.alpha)
    }

    /// Repaints a palette's RGBA bytes in place.
    pub fn repaint(self, rgba: &mut [u8]) {
        for entry in rgba.as_chunks_mut::<4>().0 {
            *entry = self.paint(Srgba::from_u8_array(*entry)).to_u8_array();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIN: [u8; 4] = [243, 251, 255, 255];
    const BURLAP: [u8; 4] = [166, 159, 144, 255];
    const PLANK: [u8; 4] = [185, 131, 90, 255];
    const CLEAR: [u8; 4] = [0, 0, 0, 0];

    fn painted(livery: Livery, entry: [u8; 4]) -> [u8; 4] {
        let mut rgba = entry;
        livery.repaint(&mut rgba);
        rgba
    }

    #[test]
    fn a_merchant_flies_the_palette_as_rendered() {
        for entry in [FIN, BURLAP, PLANK, CLEAR] {
            assert_eq!(painted(Livery::Merchant, entry), entry);
        }
    }

    #[test]
    fn a_military_ship_is_olive_iron_and_dark_wood() {
        let envelope = Hsla::from(Srgba::from_u8_array(painted(Livery::Military, BURLAP)));
        assert!((60.0..90.0).contains(&envelope.hue), "{envelope:?}");
        let [r, g, b, _] = painted(Livery::Military, FIN);
        assert!(b >= g && g >= r, "a fin is not iron: {r} {g} {b}");
        let was = Hsla::from(Srgba::from_u8_array(PLANK));
        let plank = Hsla::from(Srgba::from_u8_array(painted(Livery::Military, PLANK)));
        assert!(plank.lightness < was.lightness * 0.7);
        assert!((plank.hue - was.hue).abs() < 2.0, "the wood changed hue");
        assert_eq!(painted(Livery::Military, CLEAR)[3], 0);
    }
}
