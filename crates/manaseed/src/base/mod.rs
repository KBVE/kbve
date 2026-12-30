//! The Character Base: four drawn directions, pages of animations, and a
//! weapon and an off-hand as paper-doll layers like any other.
//!
//! This is the one the game draws. Where the Farmer base is a farming-life
//! system whose free sample has no combat at all, the free demo of this one
//! carries a complete sword-and-shield kit -- draw, parry, evade, two slashes,
//! a thrust, a shield bash, knockdown -- on top of the movement.
//!
//! Two pieces, and neither is inferable from a png:
//!
//! * [`layout`] -- which page, which half and which columns each animation
//!   draws, and how long each frame holds. Upstream documents this as *text*,
//!   so it is transcribed from prose rather than from a picture.
//! * [`sheet`] -- the filename convention, and the per-frame tables saying
//!   whether a held weapon draws in front of the character or behind them.
//!   Those tables are colour-coded pictures upstream, and were read out of the
//!   images by sampling rather than by eye.
//! * [`palette`] -- which colours each garment is painted in, and the other
//!   colours upstream painted it. Read off the art by pairing pixel to pixel
//!   between two variants of the same sheet.
//!
//! # Credit
//!
//! Mana Seed Character Base by Seliel the Shaper --
//! <https://seliel-the-shaper.itch.io/character-base>, with the sword, bow and
//! spear combat packs and nine outfit and hair add-ons. Bought, not demoed --
//! see `assets/manaseed/CREDITS.txt`, which says what that means for this
//! repository.

pub mod layout;
pub mod palette;
pub mod sheet;
