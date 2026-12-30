//! The Farmer Sprite System: one 1024x1024 sheet per garment, sixteen layers.
//!
//! Superseded by [`crate::base`] for this game and kept because it answers a
//! different question. The Farmer base is a farming-life system -- tilling,
//! fishing, milking -- with no combat at all in its free sample, and it draws
//! three directions and mirrors the fourth. The Character Base draws four,
//! splits its animations across pages, and ships sword-and-shield combat.
//!
//! Nothing in the game wires this up any more. It stays because the layout
//! table here was transcribed by eye from a picture and that work is not
//! cheaply redone, and because a farming page of the Character Base would
//! reuse most of the shape of it.

pub mod layout;
pub mod sheet;
