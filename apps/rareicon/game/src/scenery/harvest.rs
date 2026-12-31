//! Focus and picking. The cursor wins when it is over something; proximity is the fallback.
//! Picked tiles live in [`Harvested`], apart from the terrain, so a server can own that set.

use crate::iso::Sprite;
use bevy::prelude::*;
use bevy::sprite::Anchor;

use crate::GameSet;
use crate::actor::attire::Wearing;
use crate::actor::fauna::Quarry;
use crate::actor::fauna::bird::Bird;
use crate::actor::fauna::slime::Slime;
use crate::actor::fauna::turtle::{self, Turtle};
use crate::actor::fauna::worm::Worm;
use crate::actor::fauna::worm::holding_the_hoe;
use crate::actor::player::{OVERLAY_Z, Player};
use crate::actor::vitals::Dead;
use crate::input::{Action, Bindings, Pointing, Touched};
use crate::scenery::canopy::Canopies;
use crate::scenery::flora::{self, FLOWERS, Flora, Growing, Harvested};
use crate::scenery::portal::Gate;
use crate::scenery::stone::{Standing, Stones};
use crate::scenery::tree::Rooted;
use rareicon_world::furnished::Deal;
use rareicon_world::seat::{self, Seat};
use rareicon_world::structures::Storey;

/// About two tiles. Bounds picking only; pointing is not limited by it.
pub const REACH: f32 = 34.0;

/// Generous: a pixel-accurate hit test on a 24px sprite is frustrating at any zoom.
const SLACK: f32 = 12.0;

/// Fraction of the plant's own height the cursor aims at; the transform sits at the foot.
const AIM: f32 = 0.8;

/// Hysteresis in world units, so the selection does not flicker between near-equal plants.
const STICK: f32 = 5.0;

/// Margin on [`What::span`]'s cull, so float error in a shape test cannot drop a hit on
/// its very edge.
const ROUNDING: f32 = 1.0;

/// Half-widths of a tree's pointing wedge at the ground and at the crown.
const TRUNK_HALF: f32 = 9.0;
const CROWN_HALF: f32 = 46.0;

/// Worst rank a cursor inside a tree can get. Must stay under [`TREE_SLACK`] so the whole
/// canopy still counts, while leaving room for a stone under the branches to win.
const CANOPY_RANK: f32 = 5.5;

/// How much forgiveness there is around that outline, and how near the player
/// has to stand to reach a tree. See [`What::slack`] and [`What::reach`].
const TREE_SLACK: f32 = 6.0;
pub const TREE_REACH: f32 = 48.0;

/// Measured from the stone's middle. Short because a stone is struck: a longer reach reads
/// as the stone breaking on its own.
pub const STONE_REACH: f32 = 20.0;

/// A line reaches past the bank.
pub const FISH_REACH: f32 = 48.0;

/// World pixels from the cursor a tree, plant or stone is looked for: past
/// where any crown stands over its foot.
const POINTED_WITHIN: f32 = 512.0;

/// Measured from the plant's own topmost pixel; a fixed canvas fraction put the marker among
/// the petals of tall plants.
const MARKER_GAP: f32 = 4.0;

/// In pixels. Anything more detailed competes with the flower.
const MARKER_WIDTH: u32 = 7;
const MARKER_HEIGHT: u32 = 4;

/// Half a person's drawn width, in world pixels.
const PERSON_HALF: f32 = 8.0;

/// How high a seat is aimed at above where its sitter's feet go: about a
/// bench's top on screen.
const SEAT_TOP: f32 = 10.0;

/// How tall a laid piece is taken to stand: a stall's awning, a little over
/// a body's head.
const PIECE_TOP: f32 = 44.0;

/// How far round the pointer laid pieces are looked for.
const PIECES_WITHIN: f32 = 2.0 * rareicon_world::TILE_SIZE as f32;

/// Half a stack lying on the ground's breadth, in world pixels: about what
/// its drawing covers.
const LYING_HALF: f32 = 0.3 * rareicon_world::TILE_SIZE as f32;

/// A server-walked body with a name. Put on by `net::bodies`.
#[derive(Component, Clone, Copy)]
pub struct Folk(pub &'static str);

/// Folk the authority never answers when spoken to, so offered no Talk; see
/// `rareicon_world::villagers::answers`.
#[derive(Component)]
pub struct Unanswering;

impl Folk {
    fn body(self) -> Quarry {
        Quarry {
            top: crate::actor::ailment::OVER_HEAD,
            wide: PERSON_HALF,
            name: self.0,
        }
    }
}

/// Carries what the prompt needs so no second system has to query `Transform` alongside
/// the marker's mutable one.
#[derive(Resource, Default)]
pub struct Focus(pub Option<Focused>);

#[derive(Clone, Copy)]
pub enum What {
    Plant(Growing),
    Stone(Standing),
    Tree(Rooted),
    /// Stepping through is handled in `scenery::portal`.
    Gate(Gate),
    Worm(Quarry),
    Bird(Quarry),
    /// A dead bird. Separate from [`What::Bird`] so the readout never offers to hit a corpse
    /// and combat never swings at one.
    Carcass(Quarry),
    /// Ground a dead worm left, worked with a hoe.
    Grave(Quarry),
    Slime(Quarry),
    Turtle(Quarry),
    /// Friendly: named and shown in the readout, but answers no deed and no quarry.
    Minion(Quarry),
    /// A dead turtle. Separate from [`What::Turtle`] for the same reason as [`What::Carcass`].
    Shell(Quarry),
    /// Spoken to, never struck. See [`Folk`].
    Folk(Quarry),
    /// Sat on. Not an entity: a seat is a place on a laid piece, read off
    /// its `docs/itemdb` row. See `actor::seat`.
    Seat(Seat),
    /// A cart, by the ends of its shafts: taken hold of and let go by
    /// `net::cart`, which asks the server.
    Cart(crate::scenery::cart::Shafts),
    /// A trade's sign hung out of a wall: named, and only when pointed at,
    /// so walking under one never takes the work key off what is in reach.
    Sign(rareicon_world::structures::Sign),
    /// A laid piece with a `docs/itemdb` row: a market stall, a table, a
    /// barrel. Named when pointed at, as a sign is.
    Piece(rareicon_world::furnished::Piece),
    /// A town's gate shut for the night, hailed from where its warden hears:
    /// asked of the server by `net::gate`.
    Hail(Hailing),
    /// Deep water, fished from the bank. Not an entity: the tile under the
    /// pointer, or the nearest off the player's bank.
    Water,
    /// A tile of a farm's field that wants a hand, the server's to rule on.
    Furrow(Tending),
}

/// What a field wants of a hand, and of which crop.
#[derive(Clone, Copy)]
pub enum Tending {
    /// Sowing, with a hoe and a seed.
    Sow(&'static rareicon_world::crop::Crop),
    /// Reaping, ripe.
    Reap(&'static rareicon_world::crop::Crop),
}

/// A gate shut for the night, and where it is hailed from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hailing {
    /// The great door, by its index.
    pub door: u16,
    /// Where it is hailed from, in world pixels.
    pub at: Vec2,
}

impl What {
    /// How far its topmost pixel stands above its foot.
    pub fn top(self) -> f32 {
        match self {
            What::Plant(plant) => plant.top,
            What::Stone(stone) => stone.top,
            What::Tree(tree) => tree.top,
            What::Gate(gate) => gate.top,
            What::Worm(worm) => worm.top,
            What::Bird(bird) => bird.top,
            What::Carcass(bird) => bird.top,
            What::Slime(slime) => slime.top,
            What::Turtle(turtle) => turtle.top,
            What::Minion(minion) => minion.top,
            What::Folk(person) => person.top,
            What::Shell(shell) => shell.top,
            What::Grave(grave) => grave.top,
            What::Seat(_) => SEAT_TOP,
            What::Cart(shafts) => shafts.top,
            What::Sign(sign) => sign.top * rareicon_world::TILE_SIZE as f32,
            What::Piece(_) => PIECE_TOP,
            What::Hail(_) => PIECE_TOP,
            What::Water | What::Furrow(_) => 0.0,
        }
    }

    /// What it is called, in `i18n`'s words where the catalog names it.
    pub fn name(self, i18n: &kbve_i18n::I18n) -> &str {
        match self {
            What::Plant(plant) => plant.flower().name(),
            What::Stone(stone) => stone.name(),
            What::Tree(tree) => tree.name(),
            What::Gate(gate) => gate.name(),
            What::Worm(worm) => worm.name,
            What::Bird(bird) => bird.name,
            What::Carcass(bird) => bird.name,
            What::Slime(slime) => slime.name,
            What::Turtle(turtle) => turtle.name,
            What::Minion(minion) => minion.name,
            What::Folk(person) => person.name,
            What::Shell(shell) => shell.name,
            What::Grave(grave) => grave.name,
            What::Seat(seat) => seat.name,
            What::Cart(shafts) => shafts.name,
            What::Sign(sign) => sign.name,
            What::Piece(piece) => piece.name,
            What::Hail(_) => i18n.get(crate::i18n::keys::harvest::HAIL),
            What::Water => i18n.get(crate::i18n::keys::harvest::WATER),
            What::Furrow(Tending::Sow(crop) | Tending::Reap(crop)) => {
                rareicon_world::items::get(crop.plant).name.as_str()
            }
        }
    }

    /// The kind of act rather than a word, so the HUD can draw an icon and key beside it.
    pub fn deeds(self) -> [Option<Deed>; MOST_DEEDS] {
        match self {
            What::Plant(_) => [Some(Deed::Harvest), None, None],
            What::Gate(_) => [Some(Deed::Enter), None, None],
            // Climbing is out until the rig has a clip for it.
            What::Tree(_) => [Some(Deed::Chop), None, None],
            // Nothing is offered for something alive: hitting is on its own keys and needs no
            // focus (see `combat::swing`), so a prompt here would name the wrong key.
            What::Worm(_) | What::Bird(_) | What::Slime(_) | What::Turtle(_) => [None, None, None],
            What::Carcass(_) | What::Shell(_) => [Some(Deed::Collect), None, None],
            What::Grave(_) => [Some(Deed::Till), None, None],
            What::Minion(_) => [None, None, None],
            What::Folk(_) => [Some(Deed::Talk), None, None],
            What::Stone(_) => [Some(Deed::Mine), None, None],
            What::Seat(_) => [Some(Deed::Sit), None, None],
            What::Cart(shafts) => [shafts.offer, Some(Deed::Open), shafts.ride],
            // A shop's sign opens its shelf.
            What::Sign(sign) => [sign.sells().then_some(Deed::Open), None, None],
            // An open stall's counter opens as a shop's shelf does, and a
            // bank's counter the player's own vault.
            What::Piece(piece) if piece.post => [Some(Deed::Read), None, None],
            What::Piece(piece) if piece.lying.is_some() => [Some(Deed::TakeUp), None, None],
            What::Piece(piece) if let Some(deal) = piece.deal => match deal {
                Deal::Buy(_) => [Some(Deed::Buy), None, None],
                Deal::Sell(_) => [Some(Deed::Sell), None, None],
            },
            What::Piece(piece) => [
                (piece.open || piece.vessel.is_some() || piece.vault).then_some(Deed::Open),
                piece.yours.then_some(Deed::TakeUp),
                None,
            ],
            What::Hail(_) => [Some(Deed::Hail), None, None],
            What::Water => [Some(Deed::Fish), None, None],
            What::Furrow(Tending::Sow(_)) => [Some(Deed::Till), None, None],
            What::Furrow(Tending::Reap(_)) => [Some(Deed::Harvest), None, None],
        }
    }

    /// The first thing that can be done to it, which is the one on
    /// [`Action::Work`] wherever there is one.
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by tests, not read by the game")
    )]
    pub fn deed(self) -> Option<Deed> {
        self.deeds()[0]
    }

    /// What a swing can land on; never overlaps `takeable`.
    pub fn quarry(self) -> Option<Quarry> {
        match self {
            What::Worm(quarry)
            | What::Bird(quarry)
            | What::Slime(quarry)
            | What::Turtle(quarry) => Some(quarry),
            // A corpse or turned earth: the swing that killed it must not land again.
            What::Carcass(_) | What::Shell(_) | What::Grave(_) => None,
            // Otherwise holding attack while a minion walks past would kill it.
            What::Minion(_) | What::Folk(_) => None,
            What::Plant(_)
            | What::Stone(_)
            | What::Tree(_)
            | What::Gate(_)
            | What::Seat(_)
            | What::Cart(_)
            | What::Sign(_)
            | What::Piece(_)
            | What::Hail(_)
            | What::Water
            | What::Furrow(_) => None,
        }
    }

    /// Named whenever the pointer is on it, and offered nothing by being near:
    /// a sign is read, not used.
    pub fn read_by_pointing(self) -> bool {
        matches!(self, What::Sign(_) | What::Piece(_))
    }

    /// Only plants: the wind shader is theirs alone.
    fn sways(self) -> bool {
        matches!(self, What::Plant(_))
    }

    /// Distance in world units from the cursor, for ranking what is pointed at. A tree is a
    /// wedge from trunk to crown rather than a point, so its bole and roots count too.
    fn pointer_off(self, foot: Vec2, pointer: Vec2) -> f32 {
        if let What::Gate(gate) = self {
            return gate.pointer_off(foot, pointer).max(0.0);
        }
        // A region, not a point: measured from a point, a bird against a trunk lost to the
        // tree whenever the cursor was a few pixels off.
        if let Some(quarry) = self.quarry() {
            return off_a_body(foot, quarry.wide, quarry.top, pointer);
        }
        // Separate because a minion answers no quarry.
        if let What::Minion(body) | What::Folk(body) = self {
            return off_a_body(foot, body.wide, body.top, pointer);
        }
        if let What::Piece(piece) = self {
            return off_a_body(foot, piece.half, PIECE_TOP, pointer);
        }
        let What::Tree(_) = self else {
            return (foot + Vec2::new(0.0, self.top() * AIM)).distance(pointer);
        };

        let height = self.top().max(1.0);
        // Clamped so a cursor above the crown or below the roots measures to the nearer end.
        let up = (pointer.y - foot.y).clamp(0.0, height);
        let widening = up / height;
        let half = TRUNK_HALF + (CROWN_HALF - TRUNK_HALF) * widening;

        let wide = (pointer.x - foot.x).abs() - half;
        let tall = (pointer.y - foot.y) - up;
        let outside = Vec2::new(wide.max(0.0), tall).length();
        if outside > 0.0 {
            return outside;
        }

        // Inside the wedge, rank by distance from the wood: a flat zero let the canopy beat a
        // stone or flower the cursor was actually on.
        let from_wood = ((pointer.x - foot.x).abs() - TRUNK_HALF).max(0.0);
        CANOPY_RANK * (from_wood / CROWN_HALF).min(1.0)
    }

    /// Tight for a tree: [`What::pointer_off`] already measures from its outline.
    fn slack(self) -> f32 {
        match self {
            What::Tree(_) => TREE_SLACK,
            What::Gate(gate) => gate.slack(),
            _ => SLACK,
        }
    }

    /// How far from its foot [`What::pointer_off`] can still reach zero, so anything further
    /// from the cursor than this plus its slack is dismissed on one distance.
    fn span(self) -> f32 {
        match self {
            What::Tree(_) => CROWN_HALF.hypot(self.top().max(1.0)),
            // Its disc is portal's own, and there are only a handful.
            What::Gate(_) => f32::INFINITY,
            What::Minion(body) | What::Folk(body) => body.wide.abs().hypot(body.top.abs()),
            What::Piece(piece) => piece.half.hypot(PIECE_TOP),
            _ => match self.quarry() {
                Some(body) => body.wide.abs().hypot(body.top.abs()),
                None => (self.top() * AIM).abs(),
            },
        }
    }

    /// For the readout. Only a stone's yield is fixed before it breaks; a tree's depends on its
    /// size when felled (see `chop::Bulk`). What it is certain to give, by its node's action --
    /// a gem on the side is a surprise, not a promise.
    pub fn yields(self) -> Option<(&'static str, u16)> {
        let What::Stone(stone) = self else {
            return None;
        };
        let action = crate::scenery::spoils::professions().at_node(stone.node())?;
        let (key, count) = rareicon_world::yields::sure(&action.action_ref)?;
        let what = crate::scenery::spoils::Material::from_key(key)?;
        Some((what.name(), count))
    }

    /// Further for a tree: it is measured from the middle of a wide trunk.
    fn reach(self) -> f32 {
        match self {
            What::Tree(_) => TREE_REACH,
            What::Stone(_) => STONE_REACH,
            What::Gate(gate) => gate.reach(),
            What::Hail(_) => {
                rareicon_world::great_doors::HAIL_HEARD * rareicon_world::TILE_SIZE as f32
            }
            What::Water => FISH_REACH,
            _ => REACH,
        }
    }

    /// `None` for anything not picked by bending down; the prompt then names it without
    /// offering.
    fn takeable(self) -> Option<Harvest> {
        match self {
            What::Plant(plant) => Some(Harvest {
                tile: plant.tile,
                species: plant.species,
            }),
            // A tree is felled and a stone mined, each by its own deed.
            What::Stone(_) | What::Tree(_) => None,
            // Stepped through by `portal::step_through`, which reads the same focus; `None`
            // here keeps both verbs from firing on one key press.
            What::Gate(_) => None,
            What::Worm(_) | What::Bird(_) | What::Slime(_) | What::Turtle(_) => None,
            What::Minion(_) | What::Folk(_) => None,
            // Taken by `fauna::bird::collect` and `fauna::turtle::collect`: there is no tile
            // to record.
            What::Carcass(_) | What::Shell(_) => None,
            // Worked with a hoe by `fauna::worm::till`.
            What::Grave(_) => None,
            // Sat on by `actor::seat`; nothing is carried off.
            What::Seat(_) => None,
            // Taken by the shafts by `net::cart`; nothing is carried off.
            What::Cart(_) => None,
            What::Sign(_) | What::Piece(_) => None,
            // Answered by the gate's warden, by `net::gate`.
            What::Hail(_) => None,
            // Fished by `scenery::fishing`; what bites is the server's.
            What::Water => None,
            // Worked by the server off the deed `net::deeds` sends.
            What::Furrow(_) => None,
        }
    }
}

/// An act rather than a string, so each carries a word, key and picture together. See
/// `ui::hud::show_target`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Deed {
    Harvest,
    /// Picking up something that was alive. See [`What::Carcass`].
    Collect,
    /// Working the ground a dead worm left; wants a hoe in hand.
    Till,
    Chop,
    Mine,
    Enter,
    /// Speaking to somebody. See [`What::Folk`].
    Talk,
    /// Sitting down. See [`What::Seat`].
    Sit,
    /// Taking a cart by its shafts. See [`What::Cart`].
    Hitch,
    /// Letting go of them.
    LetGo,
    /// Looking in a cart's bed, to load or unload it.
    Open,
    /// Getting into a cart that seats anyone.
    Board,
    /// Getting out of it.
    Alight,
    /// Taking a vessel set down back into the bag.
    TakeUp,
    /// Reading the letters at a town's post box. See `ui::post`.
    Read,
    /// Buying a house a town keeps for sale, at its front step.
    Buy,
    /// Selling a house back to its town, at its front step.
    Sell,
    /// Calling to a gate's warden by night. See [`What::Hail`].
    Hail,
    /// Casting into deep water; wants a rod in hand. See [`What::Water`].
    Fish,
}

/// A fixed array because the readout draws these every frame: a wagon is taken by the
/// shafts, opened and got into.
pub const MOST_DEEDS: usize = 3;

impl Deed {
    /// Its word's catalog key.
    pub fn word(self) -> &'static str {
        use crate::i18n::keys::harvest::deed;
        match self {
            Deed::Harvest => deed::HARVEST,
            Deed::Collect => deed::COLLECT,
            Deed::Till => deed::TILL,
            Deed::Chop => deed::CHOP,
            Deed::Mine => deed::MINE,
            Deed::Enter => deed::ENTER,
            Deed::Talk => deed::TALK,
            Deed::Sit => deed::SIT,
            Deed::Hitch => deed::HITCH,
            Deed::LetGo => deed::LET_GO,
            Deed::Open => deed::OPEN,
            Deed::Board => deed::BOARD,
            Deed::Alight => deed::ALIGHT,
            Deed::TakeUp => deed::TAKE_UP,
            Deed::Read => deed::READ,
            Deed::Buy => deed::BUY,
            Deed::Sell => deed::SELL,
            Deed::Hail => deed::HAIL,
            Deed::Fish => deed::FISH,
        }
    }

    /// The one work key, but for opening, which is offered beside it; fighting has its own
    /// keys and needs no target.
    pub fn action(self) -> Action {
        match self {
            Deed::Open => Action::Open,
            // Sat in, on the key that sits.
            Deed::Board | Deed::Alight => Action::Sit,
            _ => Action::Work,
        }
    }

    /// In world pixels. Duplicated in `mmorpg_net` because the offline game does not link the
    /// protocol; `net::deeds` tests that the two agree.
    #[cfg_attr(
        not(all(test, feature = "net")),
        allow(dead_code, reason = "net::deeds tests that the wire's copy agrees")
    )]
    pub fn reach(self) -> f32 {
        match self {
            Deed::Chop => TREE_REACH,
            Deed::Mine => STONE_REACH,
            Deed::Fish => FISH_REACH,
            Deed::Harvest
            | Deed::Collect
            | Deed::Till
            | Deed::Enter
            | Deed::Talk
            | Deed::Sit
            | Deed::Hitch
            | Deed::LetGo
            | Deed::Open
            | Deed::Board
            | Deed::Alight
            | Deed::TakeUp
            | Deed::Read
            | Deed::Buy
            | Deed::Sell
            | Deed::Hail => REACH,
        }
    }

    /// Whether it repeats while the key is held rather than firing once per press.
    pub fn held(self) -> bool {
        matches!(self, Deed::Chop | Deed::Mine | Deed::Fish)
    }
}

/// The one place the work key is read, so every deed follows the same key rule. A server
/// must re-check reach and ownership: the focus that picked the target is the client's.
#[derive(Event, Message, Clone, Copy)]
pub struct Requested {
    pub deed: Deed,
    /// Captured at key-down so readers act on what the prompt offered, not on the current
    /// focus.
    pub found: Focused,
}

/// Readers of [`Requested`] run after this. A named set, not `.after(ask)`: a reader
/// scheduled first would read the message a frame late.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Asked;

/// Emits every deed the focused thing offers. Reach and missing tools are left to the
/// reader: a stone must be in reach, while an axe lands by where the blow falls.
///
/// On a desktop a left click does what the work key does, to whatever the
/// cursor is over. A phone's taps are `touch`'s, which already press the key.
fn ask(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    touched: Res<Touched>,
    bound: Res<Bindings>,
    focus: Res<Focus>,
    mut asked: MessageWriter<Requested>,
) {
    let Some(found) = focus.0 else {
        return;
    };
    let clicks = found.pointed && !touched.0;
    for deed in found.what.deeds().into_iter().flatten() {
        // A click is the work key's, or one press would do both of a cart's.
        let clicks = clicks && deed.action() == Action::Work;
        let wanted = match deed.held() {
            true => {
                bound.pressed(deed.action(), &keys) || (clicks && mouse.pressed(MouseButton::Left))
            }
            false => {
                bound.just_pressed(deed.action(), &keys)
                    || (clicks && mouse.just_pressed(MouseButton::Left))
            }
        };
        if wanted {
            asked.write(Requested { deed, found });
        }
    }
}

/// The thing under the cursor or underfoot.
#[derive(Clone, Copy)]
pub struct Focused {
    pub entity: Entity,
    /// Where it meets the ground.
    pub foot: Vec2,
    pub what: What,
    /// Held rather than recomputed so the prompt, its colour and the key all agree.
    pub in_reach: bool,
    /// Picked by the cursor rather than by being nearest, so a click acts only
    /// on what it was over.
    pub pointed: bool,
    /// What the player needs and lacks. Shown rather than hiding the thing, so a player
    /// learns that the ground wants a hoe, or that a vein wants a better miner.
    pub lacking: Option<Lacking>,
}

/// What stands between the player and a deed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lacking {
    /// Something to hold: its catalog key, or an item's name.
    Tool(&'static str),
    /// A level in a profession, by the profession's name.
    Level(&'static str, u32),
}

impl Lacking {
    pub fn said(self, i18n: &kbve_i18n::I18n) -> String {
        use crate::i18n::keys::harvest::lacking;
        match self {
            // An item's name is no key, and reads as itself.
            Lacking::Tool(tool) => i18n.fmt(lacking::TOOL, &[("tool", &i18n.get(tool))]),
            Lacking::Level(skill, level) => {
                i18n.fmt(lacking::LEVEL, &[("skill", &skill), ("level", &level)])
            }
        }
    }
}

/// Named by what it does, so a player holding a hoe under another name still understands.
const PLOUGH: &str = crate::i18n::keys::harvest::tool::PLOUGH;
const ROD: &str = crate::i18n::keys::harvest::tool::ROD;

/// Which plant is currently wearing its outline, so it can be put back.
#[derive(Resource, Default)]
struct Ringed(Option<Entity>);

/// A message so nothing here needs to know where a flower goes; later a server confirms it.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Harvest {
    pub tile: IVec2,
    pub species: usize,
}

impl Harvest {
    pub fn name(self) -> &'static str {
        FLOWERS[self.species].name()
    }
}

#[derive(Component)]
struct Marker;

pub struct HarvestPlugin;

impl Plugin for HarvestPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Focus>()
            .init_resource::<Ringed>()
            .add_message::<Harvest>()
            .add_message::<Requested>()
            .add_systems(Startup, build_prompt)
            .add_systems(
                Update,
                // `ask` in [`Asked`] so readers order against the set, not this chain.
                (
                    choose_focus,
                    ask.in_set(Asked),
                    show_focus,
                    ring_focus,
                    pick,
                    note_harvest,
                )
                    .chain()
                    .in_set(GameSet::Simulate),
            );
    }
}

/// Builds the marker, hidden until something is focused.
fn build_prompt(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

    // Rows run top-down, so the wide row comes first.
    let mut data = Vec::with_capacity((MARKER_WIDTH * MARKER_HEIGHT * 4) as usize);
    for row in 0..MARKER_HEIGHT {
        for column in 0..MARKER_WIDTH {
            let middle = MARKER_WIDTH as i32 / 2;
            let spread = (MARKER_HEIGHT - 1 - row) as i32;
            let inside = (column as i32 - middle).abs() <= spread;
            data.extend_from_slice(if inside {
                &[255, 246, 214, 255]
            } else {
                &[0, 0, 0, 0]
            });
        }
    }

    let marker = images.add(Image::new(
        Extent3d {
            width: MARKER_WIDTH,
            height: MARKER_HEIGHT,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ));

    commands.spawn((
        Marker,
        Sprite::from_image(marker),
        Anchor::BOTTOM_CENTER,
        // Above the player so it is never hidden by what it points at.
        Transform::from_translation(Vec3::new(0.0, 0.0, OVERLAY_Z + 1.0)),
        Visibility::Hidden,
    ));
}

/// Zero on the body's box and distance from its edge otherwise, matching the tree's wedge so
/// the two compare. A bird's lift is already in `top`.
fn off_a_body(foot: Vec2, half: f32, top: f32, pointer: Vec2) -> f32 {
    let wide = (pointer.x - foot.x).abs() - half;
    let tall = match pointer.y - foot.y {
        up if up < 0.0 => -up,
        up if up > top => up - top,
        _ => 0.0,
    };
    Vec2::new(wide.max(0.0), tall).length()
}

/// The ground the cursor is over when it points at the feet of a body on
/// `storey` at `foot`: up a tower or aboard, they are drawn well up the screen
/// from the ground under them, and the cursor is read off the ground.
fn seen_on(foot: Vec2, storey: Storey) -> Option<Vec2> {
    // Every body in the loaded spread is asked this a frame, nearly all of
    // them on the storey the ground there is: one look at where it stands.
    let under = rareicon_world::structures::storey_at(foot);
    let ground = crate::iso::standing_on(foot, under);
    let raised = match storey == under {
        true => Vec3::ZERO,
        false => crate::iso::standing_on(foot, storey) - ground,
    };
    let lift = raised.dot(crate::iso::view() * Vec3::Y) * crate::iso::K;
    crate::iso::from_window(crate::iso::scene_to_window(ground, lift)?)
}

pub(crate) fn choose_focus(
    mut focus: ResMut<Focus>,
    pointing: Res<Pointing>,
    player: Query<(&Transform, Option<&Storey>), With<Player>>,
    // Paired: a system takes sixteen parameters at most.
    (seated, carts, mut hung, mut laid, set_down, me, homes, lying): (
        Query<&crate::actor::seat::Seated>,
        Query<(&crate::scenery::cart::Cart, &Transform)>,
        // The signs about the tile the pointer is on, asked again only when
        // it moves to another.
        Local<Option<(IVec2, Vec<rareicon_world::structures::Sign>)>>,
        // And the laid pieces round it, by the same rule.
        Local<Option<(IVec2, Vec<rareicon_world::furnished::Piece>)>>,
        // And every vessel a player set down, which no row lays.
        Query<&rareicon_world::vessel::Laid>,
        // Whose this end is, for which of those it can take back up.
        Option<Res<crate::net::Me>>,
        // And the deeds to those already bought.
        Query<&rareicon_world::deed::Deed>,
        // Every stack lying on the ground.
        Query<&rareicon_world::lying::Lying>,
    ),
    plants: Query<(Entity, &Transform, &Growing)>,
    stones: Query<(Entity, &Transform, &Standing)>,
    trees: Query<(Entity, &GlobalTransform, &Rooted)>,
    gates: Query<(Entity, &GlobalTransform, &Gate)>,
    worms: Query<(Entity, &GlobalTransform, &Worm, Option<&Dead>)>,
    birds: Query<(Entity, &GlobalTransform, &Bird)>,
    slimes: Query<(Entity, &GlobalTransform, &Slime)>,
    turtles: Query<(
        Entity,
        &GlobalTransform,
        &Turtle,
        &crate::actor::fauna::Playing,
        Option<&Dead>,
    )>,
    minions: Query<(Entity, &GlobalTransform, &crate::actor::minion::Minion)>,
    // Paired for the same reason: who is somebody, and which floor they are on.
    (folk, storeys): (
        Query<(Entity, &GlobalTransform, &Folk), Without<Unanswering>>,
        Query<&Storey>,
    ),
    // What the player holds, for a grave's hoe and a vein's pick, and what they have
    // learned, for the level a vein asks.
    wearing: Wearing,
    // And the fields, what is sown in them, what they last wanted, and the
    // bag a seed would come from.
    (experience, cells, mut near, mut banks, fields, sown, mut furrows, carried): (
        Res<crate::scenery::spoils::Experience>,
        Res<crate::scenery::cells::Cells>,
        Local<bevy::platform::collections::HashSet<Entity>>,
        Local<Banks>,
        Query<&rareicon_world::farming::Field>,
        Query<&rareicon_world::farming::Sown>,
        Local<Furrows>,
        crate::ui::inventory::Carried,
    ),
) {
    let Ok((player, storey)) = player.single() else {
        focus.0 = None;
        return;
    };
    let standing = player.translation.truncate();
    let storey = storey.copied().unwrap_or_default();

    let holding = focus.0.map(|found| found.entity);

    // Shared with the skillshot aim via [`Pointing`]; `None` when off the world.
    let pointer = pointing.0;

    let mut nearest_cursor: Option<(f32, Focused)> = None;
    let mut nearest_player: Option<(f32, Focused)> = None;

    // The standing scenery only near the player or the cursor: there is far
    // more of it loaded than anything else here.
    near.clear();
    near.extend(cells.near(standing, TREE_REACH.max(STONE_REACH).max(REACH)));
    if let Some(pointer) = pointer {
        near.extend(cells.near(pointer, POINTED_WITHIN));
    }
    let found_plants = near
        .iter()
        .filter_map(|entity| plants.get(*entity).ok())
        .map(|(entity, at, growing)| (entity, at, What::Plant(*growing)));
    let found_stones = near
        .iter()
        .filter_map(|entity| stones.get(*entity).ok())
        .map(|(entity, at, standing)| (entity, at.translation.truncate(), What::Stone(*standing)));
    // Trees hang off their chunk's parent, so use the global transform; the parent being at
    // the origin today is not something to rely on.
    let found_trees = near
        .iter()
        .filter_map(|entity| trees.get(*entity).ok())
        .map(|(entity, at, rooted)| (entity, at.translation().truncate(), What::Tree(*rooted)));

    let found_plants =
        found_plants.map(|(entity, at, what)| (entity, flora::grows_at(at.translation), what));
    let found_gates = gates
        .iter()
        .map(|(entity, at, gate)| (entity, at.translation().truncate(), What::Gate(*gate)));
    // Worms that are up, or the run a dead worm left.
    let hoed = wearing.get().is_some_and(holding_the_hoe);
    let found_worms = worms.iter().filter_map(move |(entity, at, worm, dead)| {
        let what = match worm.quarry() {
            Some(quarry) => What::Worm(quarry),
            None => What::Grave(worm.grave(dead.is_some())?),
        };
        Some((entity, at.translation().truncate(), what))
    });

    // The foot is the ground it is sorted on; a flying bird's lift is in the quarry's `top`.
    let found_birds = birds.iter().filter_map(|(entity, at, bird)| {
        let quarry = bird.quarry()?;
        Some((
            entity,
            at.translation().truncate(),
            match bird.corpse() {
                true => What::Carcass(quarry),
                false => What::Bird(quarry),
            },
        ))
    });

    // A slime coming apart answers nothing -- see [`Slime::quarry`].
    let found_slimes = slimes.iter().filter_map(|(entity, at, slime)| {
        Some((
            entity,
            at.translation().truncate(),
            What::Slime(slime.quarry()?),
        ))
    });

    // A dead turtle is a shell only once it has finished tucking in -- see [`Turtle::shell`].
    let found_turtles = turtles
        .iter()
        .filter_map(|(entity, at, turtle, playing, dead)| {
            let dead = dead.is_some();
            let what = match turtle.quarry(dead) {
                Some(quarry) => What::Turtle(quarry),
                None => What::Shell(turtle.shell(dead, turtle::tucked_in(turtle, playing))?),
            };
            Some((entity, at.translation().truncate(), what))
        });

    // A minion's drawn size is its growth, so the scale is read off the transform.
    let found_minions = minions.iter().map(|(entity, at, minion)| {
        let (scale, _, _) = at.to_scale_rotation_translation();
        (
            entity,
            at.translation().truncate(),
            What::Minion(minion.body(scale.truncate())),
        )
    });

    let found_folk = folk.iter().map(|(entity, at, person)| {
        (
            entity,
            at.translation().truncate(),
            What::Folk(person.body()),
        )
    });

    // The seat under the cursor and the one nearest the player, which may be
    // the same; a seat somebody is on offers nothing.
    let free = |at: Vec2| !crate::actor::seat::taken(&seated, at);
    let found_seats = pointer
        .and_then(|pointer| seat::near(pointer, storey, |at| !free(at)))
        .into_iter()
        .chain(seat::near(standing, storey, |at| !free(at)))
        .map(|seat| (Entity::PLACEHOLDER, seat.at, What::Seat(seat)));

    // A cart is marked over the middle of it, and taken from beside any of
    // it: reach is to the point of it nearest the player.
    let found_carts = carts.iter().map(|(cart, at)| {
        let (middle, shafts) = cart.shafts(at.translation.truncate(), standing);
        (Entity::PLACEHOLDER, middle, What::Cart(shafts))
    });

    if let Some(pointer) = pointer {
        let tile = rareicon_world::world_to_tile(pointer);
        if hung.as_ref().is_none_or(|(asked, _)| *asked != tile) {
            *hung = Some((tile, rareicon_world::structures::signs_near(pointer)));
        }
    }
    let found_signs = pointer
        .and(hung.as_ref())
        .into_iter()
        .flat_map(|(_, signs)| signs.iter())
        .map(|sign| (Entity::PLACEHOLDER, sign.at, What::Sign(*sign)));

    if let Some(pointer) = pointer {
        let tile = rareicon_world::world_to_tile(pointer);
        if laid.as_ref().is_none_or(|(asked, _)| *asked != tile) {
            *laid = Some((
                tile,
                rareicon_world::furnished::pieces_near(
                    pointer,
                    storey,
                    PIECES_WITHIN,
                    crate::iso::now(),
                ),
            ));
        }
    }
    let found_lying = lying
        .iter()
        .filter(|there| there.storey == storey)
        .filter(|there| pointer.is_some_and(|pointer| pointer.distance(there.at) <= PIECES_WITHIN))
        .filter_map(|there| {
            let key = there.stack.item.key()?;
            let piece = rareicon_world::furnished::Piece {
                at: there.at,
                name: rareicon_world::items::get(key).name.as_str(),
                half: LYING_HALF,
                shop: false,
                open: false,
                vessel: None,
                vault: false,
                yours: false,
                post: false,
                deal: None,
                lying: Some(there.id),
                sells: &[],
            };
            Some((Entity::PLACEHOLDER, there.at, What::Piece(piece)))
        });
    let found_pieces = pointer
        .and(laid.as_ref())
        .into_iter()
        .flat_map(|(_, pieces)| pieces.iter())
        .map(|piece| (Entity::PLACEHOLDER, piece.at, What::Piece(*piece)))
        .chain(set_down.iter().filter_map(|laid| {
            let half = rareicon_world::items::footprint_of(laid.piece()?)
                .map_or(0.5, |(low, high)| (high - low).max_element() / 2.0);
            let piece = rareicon_world::furnished::Piece {
                at: laid.vessel.middle(),
                name: rareicon_world::items::get(laid.item).name.as_str(),
                half: half * rareicon_world::TILE_SIZE as f32,
                shop: false,
                open: false,
                vessel: Some(laid.vessel),
                vault: false,
                post: false,
                deal: None,
                lying: None,
                sells: &[],
                yours: me.as_ref().is_some_and(|me| me.0.player_id == laid.owner),
            };
            Some((Entity::PLACEHOLDER, piece.at, What::Piece(piece)))
        }))
        .chain(
            rareicon_world::deed::offers_found()
                .iter()
                .filter(|offer| {
                    storey == Storey::GROUND
                        && pointer
                            .is_some_and(|pointer| pointer.distance(offer.at) <= PIECES_WITHIN)
                })
                .filter_map(|offer| {
                    let (holding, at) = (offer.holding, offer.at);
                    let (offered, held) = (offer.offered.as_str(), offer.held.as_str());
                    let holder = homes
                        .iter()
                        .find(|deed| deed.holding == holding)
                        .map(|deed| deed.holder);
                    let mine = me.as_ref().map(|me| me.0.player_id);
                    let (deal, name) = match holder {
                        None => (Deal::Buy(holding), offered),
                        Some(holder) if Some(holder) == mine => (Deal::Sell(holding), held),
                        Some(_) => return None,
                    };
                    let piece = rareicon_world::furnished::Piece {
                        at,
                        name,
                        half: rareicon_world::TILE_SIZE as f32 / 2.0,
                        shop: false,
                        open: false,
                        vessel: None,
                        vault: false,
                        yours: false,
                        post: false,
                        deal: Some(deal),
                        lying: None,
                        sells: &[],
                    };
                    Some((Entity::PLACEHOLDER, at, What::Piece(piece)))
                }),
        );

    // A gate shut for the night offers a hail from where its warden hears.
    let now = crate::iso::now();
    let heard = rareicon_world::great_doors::HAIL_HEARD * rareicon_world::TILE_SIZE as f32;
    let found_hails = rareicon_world::great_doors::hails_found()
        .iter()
        .filter(move |(door, _)| {
            storey == Storey::GROUND
                && now.is_night()
                && !rareicon_world::great_doors::is_open(usize::from(*door))
        })
        .flat_map(|(door, spots)| spots.iter().map(move |at| (*door, *at)))
        .filter(move |(_, at)| at.distance(standing) <= heard)
        .map(|(door, at)| (Entity::PLACEHOLDER, at, What::Hail(Hailing { door, at })));

    let found_water = (storey == Storey::GROUND)
        .then(|| banks.water(standing, pointer))
        .into_iter()
        .flatten()
        .map(|at| (Entity::PLACEHOLDER, at, What::Water));

    let found_furrows = (storey == Storey::GROUND)
        .then(|| furrows.tended(standing, pointer, now, &fields, &sown))
        .into_iter()
        .flatten()
        .map(|(at, tending)| (Entity::PLACEHOLDER, at, What::Furrow(tending)));

    let found = found_plants
        .chain(found_stones)
        .chain(found_trees)
        .chain(found_gates)
        .chain(found_worms)
        .chain(found_birds)
        .chain(found_slimes)
        .chain(found_turtles)
        .chain(found_minions)
        .chain(found_folk)
        .chain(found_seats)
        .chain(found_carts)
        .chain(found_signs)
        .chain(found_pieces)
        .chain(found_lying)
        .chain(found_hails)
        .chain(found_water)
        .chain(found_furrows);
    let now = crate::iso::now();
    let standing_on = rareicon_world::structures::storey_at(standing);
    for (entity, foot, what) in found {
        // With height, as the server measures it: nothing on the ground is in
        // reach of somebody up a tower over it. A body that keeps its own
        // storey is measured on it, since aboard is no floor `storey_at` knows.
        let theirs = storeys.get(entity).ok().copied();
        let seen = theirs.and_then(|on| seen_on(foot, on)).unwrap_or(foot);
        // The whole loaded spread is walked every frame, so what is out of reach and well
        // clear of the cursor stops here, before its shape is measured.
        let pointed = pointer.filter(|pointer| {
            seen.distance(*pointer) <= what.span() + what.slack() + STICK + ROUNDING
        });
        // Reached at the point of it nearest the player, which for a cart
        // is not the middle it is marked over.
        let reached = match what {
            What::Cart(shafts) => shafts.near,
            _ => foot,
        };
        // `apart` is never nearer than the ground between, and asks the buildings
        // for both storeys, so the ground decides first.
        if pointed.is_none() && standing.distance(reached) > what.reach() {
            continue;
        }
        let away = match theirs {
            Some(on) => rareicon_world::structures::apart_on(standing, storey, reached, on, now),
            None => rareicon_world::structures::apart_on(
                standing,
                standing_on,
                reached,
                rareicon_world::structures::storey_at(reached),
                now,
            ),
        };
        if away > what.reach() && pointed.is_none() {
            continue;
        }

        let found = Focused {
            entity,
            foot,
            what,
            in_reach: away <= what.reach(),
            pointed: false,
            lacking: match what {
                What::Grave(_) if !hoed => Some(Lacking::Tool(PLOUGH)),
                What::Water if !wearing.get().is_some_and(holding_the_rod) => {
                    Some(Lacking::Tool(ROD))
                }
                What::Stone(stone) => {
                    crate::scenery::spoils::lacks_for_stone(stone.tile, &experience, wearing.get())
                }
                What::Tree(rooted) => {
                    crate::scenery::spoils::lacks_level_for(rooted.node(), &experience)
                }
                What::Plant(plant) => {
                    crate::scenery::spoils::lacks_for_flower(plant.species, &experience)
                }
                What::Furrow(Tending::Sow(_)) if !hoed => Some(Lacking::Tool(PLOUGH)),
                What::Furrow(Tending::Sow(crop)) if !holds_seed(&carried, crop) => Some(
                    Lacking::Tool(rareicon_world::items::get(crop.seed).name.as_str()),
                ),
                _ => None,
            },
        };
        let stick = if Some(entity) == holding { STICK } else { 0.0 };

        // Proximity only offers what is in reach.
        if found.in_reach
            && !what.read_by_pointing()
            && nearest_player.is_none_or(|(best, _)| away - stick < best)
        {
            nearest_player = Some((away - stick, found));
        }

        // Deliberately not bounded by reach -- see [`REACH`].
        if let Some(pointer) = pointed {
            let off = what.pointer_off(seen, pointer) - stick;
            // A tie goes to the living thing, so a bird against a trunk beats the tree.
            let beats = |(best, other): (f32, Focused)| {
                off < best
                    || (off <= best && what.quarry().is_some() && other.what.quarry().is_none())
            };
            if off <= what.slack() && nearest_cursor.is_none_or(beats) {
                nearest_cursor = Some((
                    off,
                    Focused {
                        pointed: true,
                        ..found
                    },
                ));
            }
        }
    }

    let next = nearest_cursor.or(nearest_player).map(|(_, found)| found);
    let key = |found: &Focused| {
        (
            found.entity,
            std::mem::discriminant(&found.what),
            found.in_reach,
            found.pointed,
            found.lacking,
        )
    };
    let other = focus.0.as_ref().map(key) != next.as_ref().map(key);
    focus.bypass_change_detection().0 = next;
    if other {
        focus.set_changed();
    }
}

/// The water under the pointer and the nearest off the player's bank, each
/// asked again only when the tile it is read from changes.
#[derive(Default)]
pub(crate) struct Banks {
    pointed: Option<(IVec2, Option<Vec2>)>,
    near: Option<(IVec2, Option<Vec2>)>,
}

impl Banks {
    fn water(&mut self, standing: Vec2, pointer: Option<Vec2>) -> Vec<Vec2> {
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * TILE;
        let mut found = Vec::with_capacity(2);
        if let Some(pointer) = pointer {
            let tile = rareicon_world::world_to_tile(pointer);
            if self.pointed.is_none_or(|(asked, _)| asked != tile) {
                let wet = rareicon_world::bridge::wet(tile).then(|| middle(tile));
                self.pointed = Some((tile, wet));
            }
            found.extend(self.pointed.and_then(|(_, at)| at));
        }
        let tile = rareicon_world::world_to_tile(standing);
        if self.near.is_none_or(|(asked, _)| asked != tile) {
            let look = (FISH_REACH / TILE).ceil() as i32;
            let nearest = (-look..=look)
                .flat_map(|y| (-look..=look).map(move |x| tile + IVec2::new(x, y)))
                .filter(|at| rareicon_world::bridge::wet(*at))
                .map(middle)
                .min_by(|a, b| a.distance(standing).total_cmp(&b.distance(standing)));
            self.near = Some((tile, nearest));
        }
        found.extend(self.near.and_then(|(_, at)| at));
        found
    }
}

/// What a field last wanted, by its south-west tile, asked again only when
/// what is sown there or the hour changes: the farm's crops are a walk of the
/// villagers.
#[derive(Default)]
pub(crate) struct Furrows(
    bevy::platform::collections::HashMap<
        IVec2,
        (Option<rareicon_world::farming::Sown>, u64, Option<Tending>),
    >,
);

impl Furrows {
    /// The tile under the pointer and the nearest to the player, of any
    /// field that wants a hand there, with what it wants.
    fn tended(
        &mut self,
        standing: Vec2,
        pointer: Option<Vec2>,
        now: rareicon_world::WorldTime,
        fields: &Query<&rareicon_world::farming::Field>,
        sown: &Query<&rareicon_world::farming::Sown>,
    ) -> Vec<(Vec2, Tending)> {
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * TILE;
        let under = pointer.map(rareicon_world::world_to_tile);
        let foot = rareicon_world::world_to_tile(standing);
        let hour = (now.days() * 24.0) as u64;
        let mut found = Vec::with_capacity(2);
        for field in fields {
            let near = field.nearest(foot);
            let tiles = under
                .filter(|tile| field.holds(*tile))
                .into_iter()
                .chain((middle(near).distance(standing) <= REACH).then_some(near));
            for tile in tiles {
                let last = sown
                    .iter()
                    .find(|sowing| sowing.field == field.low)
                    .copied();
                let kept = self.0.get(&field.low).copied();
                let tending = match kept {
                    Some((was, at, tending)) if was == last && at == hour => tending,
                    _ => {
                        let tending = wanted_of(field, last.as_ref(), now);
                        self.0.insert(field.low, (last, hour, tending));
                        tending
                    }
                };
                found.extend(tending.map(|tending| (middle(tile), tending)));
            }
        }
        found
    }
}

/// What `field`, last sown as `sown`, wants of a hand at `now`.
fn wanted_of(
    field: &rareicon_world::farming::Field,
    sown: Option<&rareicon_world::farming::Sown>,
    now: rareicon_world::WorldTime,
) -> Option<Tending> {
    use rareicon_world::farming::{Wants, to_sow, wants};
    let farm = field.farmhouse()?;
    match wants(&farm, field, sown, now) {
        Wants::Sow { .. } => to_sow(&farm, field, sown, now).map(|(crop, _)| Tending::Sow(crop)),
        Wants::Reap { .. } => sown
            .and_then(|sowing| rareicon_world::crop::of(sowing.plant))
            .map(Tending::Reap),
        Wants::Nothing => None,
    }
}

/// Whether the bag holds a seed of `crop`, for a sowing's prompt.
fn holds_seed(carried: &crate::ui::inventory::Carried, crop: &rareicon_world::crop::Crop) -> bool {
    carried.get().is_some_and(|bag| {
        bag.0
            .slots
            .iter()
            .flatten()
            .any(|stack| rareicon_world::items::Stack::from(*stack).item.key() == Some(crop.seed))
    })
}

const TILE: f32 = rareicon_world::TILE_SIZE as f32;

/// Whether a rod is in hand, for the water's prompt.
fn holding_the_rod(worn: &crate::actor::attire::Worn) -> bool {
    worn.get(crate::actor::attire::Slot::Pick)
        .is_some_and(|tool| tool.pick == crate::actor::attire::ROD)
}

/// The caret alone; names and offers are drawn by `ui::hud::show_target`.
fn show_focus(
    focus: Res<Focus>,
    time: Res<Time>,
    mut marker: Query<(&mut Transform, &mut Anchor, &mut Visibility), With<Marker>>,
) {
    let Ok((mut marker_at, mut anchor, mut marker_seen)) = marker.single_mut() else {
        return;
    };

    let Some(found) = focus.0 else {
        *marker_seen = Visibility::Hidden;
        return;
    };

    // The bend is in the vertex shader, so recompute it here or the marker stays put while
    // the flower leans away.
    let leaning = if found.what.sways() {
        flora::sway(found.foot.x, time.elapsed_secs_wrapped(), 1.0)
    } else {
        0.0
    };
    // Raised by its anchor rather than moved up: placed at the foot, it stands
    // where the plant does in a view that tells up the screen from back along
    // the ground.
    let placed = (found.foot + Vec2::X * leaning).extend(OVERLAY_Z + 1.0);
    if marker_at.translation != placed {
        marker_at.translation = placed;
    }
    let raised = Anchor(Vec2::new(
        0.0,
        -0.5 - (found.what.top() + MARKER_GAP) / MARKER_HEIGHT as f32,
    ));
    if *anchor != raised {
        *anchor = raised;
    }
    marker_seen.set_if_neq(Visibility::Visible);
}

/// A mesh swap rather than a tint or shader flag: every plant shares one material to batch,
/// and the outlined copy is another cell of the same atlas.
fn ring_focus(
    focus: Res<Focus>,
    flora: Res<Flora>,
    stones: Res<Stones>,
    canopies: Res<Canopies>,
    mut ringed: ResMut<Ringed>,
    mut plants: Query<(&Growing, &mut Mesh3d)>,
    mut rocks: Query<(&Standing, &mut Sprite), Without<Rooted>>,
    mut wood: Query<(&Rooted, &mut crate::scenery::canopy::Form), Without<Growing>>,
) {
    let wanted = focus.0.map(|found| found.entity);
    if wanted == ringed.0 {
        return;
    }

    // The old one may already be picked or streamed out with its chunk.
    if let Some(previous) = ringed.0 {
        if let Ok((growing, mut mesh)) = plants.get_mut(previous) {
            mesh.0 = flora.drawings[growing.drawing].plain.clone();
        }
        // Stones are sprites, so ringing picks another cell of their shared atlas.
        if let Ok((standing, mut sprite)) = rocks.get_mut(previous)
            && let Some(atlas) = sprite.texture_atlas.as_mut()
        {
            atlas.index = stones.cells[standing.drawing].plain;
        }
        if let Ok((rooted, mut mesh)) = wood.get_mut(previous)
            && let Some(held) = canopies.get(rooted.drawing)
        {
            mesh.0 = held.plain.clone();
        }
    }

    if let Some(entity) = wanted {
        if let Ok((growing, mut mesh)) = plants.get_mut(entity) {
            mesh.0 = flora.drawings[growing.drawing].outlined.clone();
        }
        if let Ok((standing, mut sprite)) = rocks.get_mut(entity)
            && let Some(atlas) = sprite.texture_atlas.as_mut()
        {
            atlas.index = stones.cells[standing.drawing].ringed;
        }
        if let Ok((rooted, mut mesh)) = wood.get_mut(entity)
            && let Some(held) = canopies.get(rooted.drawing)
        {
            mesh.0 = held.ringed.clone();
        }
    }

    ringed.0 = wanted;
}

fn pick(
    mut commands: Commands,
    mut asked: MessageReader<Requested>,
    mut focus: ResMut<Focus>,
    mut harvested: ResMut<Harvested>,
    clock: Res<crate::world::clock::Clock>,
    mut picked: MessageWriter<Harvest>,
    // So the figure can be shown bending; see `memao::Working::gathering`.
    taker: Query<
        (Entity, &Transform, &crate::actor::memao::Facing),
        With<crate::actor::player::Player>,
    >,
    // Optional because a test world has no plants.
    flora: Option<Res<crate::scenery::flora::Flora>>,
) {
    let taking = asked
        .read()
        .find_map(|asked| match asked.deed {
            Deed::Harvest | Deed::Collect | Deed::Till => Some(asked.found),
            _ => None,
        })
        .filter(|found| found.in_reach && !matches!(found.lacking, Some(Lacking::Level(..))))
        // A stone can be named, but the key must not despawn it.
        .and_then(|found| found.what.takeable().map(|taken| (found, taken)));
    let Some((found, taken)) = taking else {
        return;
    };
    focus.0 = None;

    // Recorded before despawn so a chunk streaming straight back in cannot regrow it.
    harvested.0.insert(taken.tile, clock.0.day());
    commands.entity(found.entity).despawn();

    // Only after the pick succeeded, so a failed one never leaves the figure stooping.
    if let Ok((who, at, facing)) = taker.single() {
        let toward =
            crate::actor::memao::Facing::toward(found.foot - at.translation.truncate(), *facing);
        commands
            .entity(who)
            .insert(crate::actor::memao::Working::gathering(toward));

        // The plant is already despawned, so a copy of its drawing flies to the bag.
        if let (Some(flora), What::Plant(growing)) = (flora.as_deref(), found.what) {
            crate::scenery::pocket::pocket(&mut commands, flora, growing.drawing, found.foot, who);
        }
    }

    picked.write(taken);
}

/// Placeholder until an inventory reads [`Harvest`]; keeps the message visible in the log.
fn note_harvest(mut picked: MessageReader<Harvest>) {
    for harvest in picked.read() {
        info!("harvested {} at {}", harvest.name(), harvest.tile);
    }
}

#[cfg(test)]
mod tests {

    /// Where the cursor reads a body's feet, asked once of the ground under
    /// it, is where it was read asking twice.
    #[test]
    fn a_body_is_seen_where_its_feet_are_drawn() {
        use super::*;
        let view = (Vec3::new(40.0, 6.0, -30.0), 3.0, Vec2::new(640.0, 360.0));
        crate::iso::look_here(Some(view));
        for foot in [
            Vec2::new(640.0, 480.0),
            Vec2::new(655.5, 470.25),
            Vec2::ZERO,
        ] {
            for storey in [Storey::GROUND, Storey::DECK, Storey::ABOARD] {
                let raised = crate::iso::standing_on(foot, storey) - crate::iso::standing(foot);
                let lift = raised.dot(crate::iso::view() * Vec3::Y) * crate::iso::K;
                let twice = crate::iso::from_window(crate::iso::to_window(foot, lift).unwrap());
                assert_eq!(seen_on(foot, storey), twice, "{foot} on {storey:?}");
            }
        }
        crate::iso::look_here(None);
    }

    /// A furrow offers what its field wants, and a field that wants nothing
    /// of a hand offers nothing.
    #[test]
    fn a_furrow_offers_what_its_field_wants() {
        use rareicon_world::farming::{Field, Sown};
        let crop = rareicon_world::crop::of(rareicon_world::items::item::WHEAT).expect("wheat");
        assert_eq!(What::Furrow(Tending::Sow(crop)).deed(), Some(Deed::Till));
        assert_eq!(
            What::Furrow(Tending::Reap(crop)).deed(),
            Some(Deed::Harvest)
        );

        let farm = rareicon_world::structures::houses()
            .find(|house| !rareicon_world::farming::fields_of(house).is_empty())
            .expect("a farm with a field");
        let ground = rareicon_world::farming::fields_of(&farm)[0].clone();
        let field = Field {
            farm: farm.id,
            low: ground.low,
            size: ground.size,
            nth: 0,
        };
        let spring = rareicon_world::WorldTime::from_days(f64::from(crop.sown_from) + 0.4);
        let sown = Sown {
            field: field.low,
            plant: crop.plant,
            at: spring,
            tiles: 3,
            left: 0,
            reaped: false,
        };
        let summer = rareicon_world::WorldTime::from_days(spring.days() + 7.0);
        assert!(matches!(
            wanted_of(&field, Some(&sown), summer),
            Some(Tending::Reap(_))
        ));
        let reaped = Sown {
            reaped: true,
            ..sown
        };
        assert!(wanted_of(&field, Some(&reaped), summer).is_none());
    }

    fn tree_over_a_stone() -> (What, Vec2, What, Vec2) {
        let tree = What::Tree(Rooted {
            cell: IVec2::new(0, 0),
            drawing: 0,
            planted: false,
            top: 96.0,
            wide: 44.0,
        });
        let trunk = Vec2::new(0.0, 0.0);
        let stone = What::Stone(Standing {
            tile: IVec2::new(2, 0),
            drawing: 0,
            top: 9.0,
        });
        // Under the canopy, well clear of the bole.
        let sits = Vec2::new(26.0, -6.0);
        (tree, trunk, stone, sits)
    }

    #[test]
    fn a_stone_under_a_tree_can_be_pointed_at() {
        let (tree, trunk, stone, sits) = tree_over_a_stone();
        let cursor = sits + Vec2::new(0.0, stone.top() * AIM);

        let on_tree = tree.pointer_off(trunk, cursor);
        let on_stone = stone.pointer_off(sits, cursor);
        assert!(
            on_stone < on_tree,
            "the tree ({on_tree}) beat the stone ({on_stone}) the cursor was on"
        );
    }

    #[test]
    fn the_trunk_still_beats_a_stone_beside_it() {
        let (tree, trunk, stone, sits) = tree_over_a_stone();
        let cursor = trunk + Vec2::new(0.0, 30.0);

        let on_tree = tree.pointer_off(trunk, cursor);
        let on_stone = stone.pointer_off(sits, cursor);
        assert!(
            on_tree < on_stone,
            "the stone ({on_stone}) beat the trunk ({on_tree}) the cursor was on"
        );
    }

    #[test]
    fn anywhere_inside_a_tree_still_counts_as_pointing_at_it() {
        let (tree, trunk, _, _) = tree_over_a_stone();
        let height = tree.top();
        for up in [1.0, height * 0.25, height * 0.5, height * 0.9] {
            for across in [0.0, 8.0, 20.0, CROWN_HALF - 1.0] {
                let cursor = trunk + Vec2::new(across, up);
                let off = tree.pointer_off(trunk, cursor);
                let half = TRUNK_HALF + (CROWN_HALF - TRUNK_HALF) * (up / height);
                if across > half {
                    continue;
                }
                assert!(
                    off <= tree.slack(),
                    "({across}, {up}) in the canopy ranked {off}, past the {} it is allowed",
                    tree.slack()
                );
            }
        }
    }

    #[test]
    fn a_cursor_off_the_tree_is_still_measured_from_its_outline() {
        let (tree, trunk, _, _) = tree_over_a_stone();
        let past = trunk + Vec2::new(CROWN_HALF + 20.0, tree.top());
        assert!(
            tree.pointer_off(trunk, past) > tree.slack(),
            "a cursor twenty units past the crown is still on the tree"
        );
    }

    #[test]
    fn a_tree_is_pointed_at_anywhere_up_its_trunk() {
        // Regression: aimed at a single point, a tree was only selectable in its crown.
        let tree = What::Tree(Rooted {
            cell: IVec2::new(2, 5),
            drawing: 12,
            planted: false,
            top: 120.0,
            wide: 54.0,
        });
        let foot = Vec2::new(40.0, -16.0);
        let slack = tree.slack();

        for up in [0.0, 6.0, 40.0, 80.0, 118.0] {
            let at = foot + Vec2::new(0.0, up);
            assert!(
                tree.pointer_off(foot, at) <= slack,
                "pointing {up} above the foot missed the tree"
            );
        }

        assert!(
            tree.pointer_off(foot, foot + Vec2::new(38.0, 108.0)) <= slack,
            "pointing at a branch missed the tree"
        );

        // A wedge, not a box: the same offset at the roots is open grass.
        assert!(
            tree.pointer_off(foot, foot + Vec2::new(38.0, 2.0)) > slack,
            "pointing at the grass beside the roots hit the tree"
        );

        for off in [
            Vec2::new(90.0, 60.0),
            Vec2::new(-90.0, 60.0),
            Vec2::new(0.0, -40.0),
            Vec2::new(0.0, 190.0),
        ] {
            assert!(
                tree.pointer_off(foot, foot + off) > slack,
                "pointing at {off} hit a tree that is not there"
            );
        }
    }

    #[test]
    fn a_tree_can_be_pointed_at_and_not_taken() {
        let tree = What::Tree(Rooted {
            cell: IVec2::ZERO,
            drawing: 3,
            planted: false,
            top: 90.0,
            wide: 42.0,
        });
        assert!(tree.takeable().is_none(), "a tree was offered for picking");
        assert!(!tree.sways(), "a tree leaned with the wind");
        assert!(
            !tree.name(&crate::i18n::english()).is_empty(),
            "a tree has no name"
        );
    }

    #[test]
    fn a_stone_can_be_pointed_at_and_not_taken() {
        let stone = What::Stone(Standing {
            tile: IVec2::new(3, -4),
            drawing: 0,
            top: 6.0,
        });
        assert!(stone.takeable().is_none());
        assert_eq!(stone.deed(), Some(Deed::Mine));
        assert!(Deed::Mine.held(), "a boulder comes apart in one press");

        let plant = What::Plant(Growing {
            tile: IVec2::new(1, 1),
            species: 0,
            drawing: 0,
            top: 9.0,
        });
        assert!(plant.takeable().is_some());
    }

    #[test]
    fn only_a_plant_leans_with_the_wind() {
        let stone = What::Stone(Standing {
            tile: IVec2::ZERO,
            drawing: 0,
            top: 6.0,
        });
        assert!(!stone.sways());
    }
    use super::*;

    #[test]
    fn a_plant_can_be_reached_from_further_than_it_can_be_pointed_at() {
        const {
            assert!(SLACK < REACH);
        }
    }

    #[test]
    fn holding_a_selection_is_not_the_same_as_never_letting_go() {
        // Otherwise the first selection would hold until it left range.
        const {
            assert!(STICK > 0.0);
            assert!(STICK < REACH);
            assert!(STICK < SLACK);
        }
    }

    #[test]
    fn the_cursor_aims_at_the_flower_rather_than_the_roots() {
        const {
            assert!(AIM > 0.5);
            assert!(AIM <= 1.0);
        }
    }

    #[test]
    fn the_marker_clears_every_plant_it_points_at() {
        const {
            assert!(MARKER_GAP > 0.0);
        }
        for (species, flower) in crate::scenery::flora::FLOWERS.iter().enumerate() {
            for variant in 0..crate::scenery::flora::VARIANTS {
                let top = crate::scenery::flora::drawn_height(*flower, variant);
                assert!(
                    top + MARKER_GAP > top,
                    "kind {species} drawing {variant} would be covered"
                );
                assert!(
                    MARKER_GAP < top,
                    "kind {species} drawing {variant} marker floats a whole plant above it"
                );
            }
        }
    }

    #[test]
    fn every_deed_is_on_a_key_and_says_which() {
        let bound = Bindings::default();
        let english = crate::i18n::english();
        for deed in [
            Deed::Harvest,
            Deed::Collect,
            Deed::Chop,
            Deed::Mine,
            Deed::Till,
            Deed::Enter,
        ] {
            assert!(
                !english.get(deed.word()).is_empty(),
                "{deed:?} has no word for it"
            );
            assert_ne!(
                bound.label(deed.action()),
                "--",
                "{deed:?} is offered on a key bound to nothing"
            );
        }

        for deed in [
            Deed::Harvest,
            Deed::Collect,
            Deed::Till,
            Deed::Enter,
            Deed::Chop,
            Deed::Mine,
        ] {
            assert_eq!(
                deed.action(),
                Action::Work,
                "{deed:?} is off on a key of its own"
            );
        }

        // Hitting is on its own keys and needs no focus, so no deed may offer it.
        for deed in [
            Deed::Harvest,
            Deed::Collect,
            Deed::Till,
            Deed::Enter,
            Deed::Chop,
            Deed::Mine,
        ] {
            assert_ne!(
                english.get(deed.word()),
                "Attack",
                "the fight is back on a prompt"
            );
        }

        assert!(Deed::Chop.held());
        assert!(Deed::Mine.held());
        assert!(!Deed::Harvest.held());
        assert!(
            !Deed::Collect.held(),
            "picking up a bird takes a dozen presses"
        );
    }

    #[test]
    fn a_stone_says_what_breaking_it_is_worth() {
        let stone = What::Stone(Standing {
            tile: IVec2::ZERO,
            drawing: 0,
            top: 8.0,
        });
        let (what, many) = stone.yields().expect("a stone gives stone");
        assert_eq!(what, "Stone");
        assert!(many > 0, "a stone breaks into nothing");

        assert!(
            What::Tree(Rooted {
                cell: IVec2::ZERO,
                drawing: 0,
                planted: false,
                top: 96.0,
                wide: 44.0,
            })
            .yields()
            .is_none(),
            "a tree promises a yield the fall has not settled yet"
        );
    }

    #[test]
    fn a_stone_is_struck_from_closer_than_a_flower_is_picked() {
        assert!(
            STONE_REACH < REACH,
            "a stone is struck from {STONE_REACH} and a flower picked from {REACH}"
        );
        assert!(TREE_REACH > REACH);
    }

    #[test]
    fn a_live_worm_offers_nothing_and_the_ground_it_leaves_offers_a_hoe() {
        let quarry = Quarry {
            top: 6.0,
            wide: 10.0,
            name: "Earthworm",
        };
        let live = What::Worm(quarry);
        let run = What::Grave(quarry);

        assert_eq!(
            live.deed(),
            None,
            "a live worm names a key, and the keys that hit it are not that one"
        );
        assert!(live.quarry().is_some(), "a live worm cannot be hit at all");
        assert_eq!(run.deed(), Some(Deed::Till));
        assert!(run.quarry().is_none(), "turned earth can be swung at");
    }

    #[test]
    fn a_corpse_is_picked_up_and_a_bird_is_not() {
        let quarry = Quarry {
            top: 11.0,
            wide: 6.0,
            name: "Chickadee",
        };
        let live = What::Bird(quarry);
        let dead = What::Carcass(quarry);

        assert_eq!(dead.deed(), Some(Deed::Collect));
        assert_eq!(
            live.deed(),
            None,
            "a live bird offers a key, and the key it would name is the wrong one"
        );
        assert!(dead.quarry().is_none(), "a corpse can still be swung at");
        assert!(live.quarry().is_some());

        // A corpse is taken by its own system, so `pick` must leave it alone.
        assert!(dead.takeable().is_none());
        assert!(live.takeable().is_none());

        assert_eq!(
            dead.name(&crate::i18n::english()),
            live.name(&crate::i18n::english())
        );
        assert_eq!(dead.top(), live.top());
    }

    /// Gate and harvest share a key, so a gate answering `takeable` would despawn on entry.
    #[test]
    fn a_gate_is_stepped_through_rather_than_picked() {
        use crate::scenery::portal::Gate;

        let gate = What::Gate(Gate {
            goes_to: Vec2::new(100.0, 200.0),
            named: "the Meadow",
            top: 74.5,
        });

        assert!(gate.takeable().is_none(), "a gate is not picked up");
        assert_eq!(gate.deed(), Some(Deed::Enter));
        assert_eq!(
            gate.deed()
                .map(|deed| crate::i18n::english().get(deed.word()).to_string()),
            Some("Step through".to_string())
        );

        // Pointed at through the hole, not the rock.
        let foot = Vec2::new(0.0, 72.0);
        assert_eq!(gate.pointer_off(foot, foot + Vec2::new(0.0, 49.0)), 0.0);
        assert!(gate.pointer_off(foot, foot + Vec2::new(90.0, 0.0)) > gate.slack());
    }

    #[test]
    fn what_is_lacking_reads_as_it_did_before_the_catalog() {
        let english = crate::i18n::english();
        assert_eq!(
            Lacking::Tool(PLOUGH).said(&english),
            "missing a plowing tool"
        );
        assert_eq!(
            Lacking::Level("Mining", 15).said(&english),
            "needs Mining 15"
        );
        assert_eq!(
            Lacking::Tool("Carrot Seed").said(&english),
            "missing Carrot Seed"
        );
        assert_eq!(english.get(Deed::TakeUp.word()), "Pick up");
    }

    #[test]
    fn what_is_lacking_follows_a_switched_locale() {
        let mut i18n = crate::i18n::english();
        let chosen = kbve_i18n::Catalog::from_json(
            r#"{"harvest": {"lacking": {"tool": "falta {{tool}}"}, "tool": {"plough": "un arado"}}}"#,
        );
        i18n.switch("xx", chosen.unwrap());
        assert_eq!(Lacking::Tool(PLOUGH).said(&i18n), "falta un arado");
    }

    #[test]
    fn every_flower_has_a_name_worth_showing() {
        // A blank would ship as a visibly broken prompt line.
        for flower in crate::scenery::flora::FLOWERS {
            assert!(!flower.name().is_empty(), "a flower with no name");
            assert!(
                flower.name().chars().next().is_some_and(char::is_uppercase),
                "{} is not written as a name",
                flower.name()
            );
        }
    }

    #[test]
    fn no_two_flowers_share_a_name() {
        let mut names: Vec<_> = crate::scenery::flora::FLOWERS
            .iter()
            .map(|f| f.name())
            .collect();
        names.sort_unstable();
        let total = names.len();
        names.dedup();
        assert_eq!(names.len(), total, "two flowers share a name");
    }

    fn asking(what: What) -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<Touched>()
            .init_resource::<Bindings>()
            .init_resource::<Focus>()
            .add_message::<Requested>()
            .add_systems(Update, ask);
        app.world_mut().resource_mut::<Focus>().0 = Some(Focused {
            entity: Entity::PLACEHOLDER,
            foot: Vec2::ZERO,
            what,
            in_reach: true,
            pointed: true,
            lacking: None,
        });
        app
    }

    /// What was asked for on the frame that just ran, and only that frame.
    fn deeds_asked(app: &mut App) -> Vec<Deed> {
        app.world()
            .resource::<Messages<Requested>>()
            .iter_current_update_messages()
            .map(|asked| asked.deed)
            .collect()
    }

    fn hold(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
    }

    /// `clear` mimics `InputPlugin`'s per-frame reset; without it a bare `App` reports the
    /// same press as new forever.
    fn keep_holding(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.update();
    }

    /// A villager is spoken to, once a press, and never struck or picked up.
    #[test]
    fn a_villager_is_spoken_to_rather_than_struck() {
        let person = What::Folk(Folk("Baker").body());
        assert_eq!(person.name(&crate::i18n::english()), "Baker");
        assert_eq!(person.deed(), Some(Deed::Talk));
        assert!(person.quarry().is_none(), "a villager can be struck");
        assert!(person.takeable().is_none());
        assert!(!Deed::Talk.held(), "one press says one thing");
        let mut app = asking(person);
        hold(&mut app, KeyCode::KeyF);
        assert_eq!(deeds_asked(&mut app), vec![Deed::Talk]);
        keep_holding(&mut app);
        assert!(deeds_asked(&mut app).is_empty(), "held, it went on talking");
    }

    fn bench() -> What {
        What::Seat(Seat {
            at: Vec2::ZERO,
            storey: Storey::GROUND,
            faces: Vec2::NEG_Y,
            ways: &[Vec2::Y, Vec2::NEG_Y],
            name: "Bench",
        })
    }

    fn click(app: &mut App) {
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.release(MouseButton::Left);
        mouse.clear();
        mouse.press(MouseButton::Left);
        app.update();
    }

    #[test]
    fn a_click_on_a_seat_asks_to_sit() {
        let seat = bench();
        assert_eq!(seat.name(&crate::i18n::english()), "Bench");
        assert_eq!(seat.deed(), Some(Deed::Sit));
        assert!(seat.quarry().is_none() && seat.takeable().is_none());
        let mut app = asking(seat);
        click(&mut app);
        assert_eq!(deeds_asked(&mut app), vec![Deed::Sit]);
    }

    #[test]
    fn a_click_only_acts_on_what_the_cursor_is_over() {
        let mut app = asking(bench());
        if let Some(found) = app.world_mut().resource_mut::<Focus>().0.as_mut() {
            found.pointed = false;
        }
        click(&mut app);
        assert!(
            deeds_asked(&mut app).is_empty(),
            "the seat nearest was sat on unasked"
        );
    }

    #[test]
    fn a_phone_is_left_to_its_own_taps() {
        let mut app = asking(bench());
        app.world_mut().resource_mut::<Touched>().0 = true;
        click(&mut app);
        assert!(
            deeds_asked(&mut app).is_empty(),
            "a tap was read as a click"
        );
    }

    #[test]
    fn the_key_asks_for_whatever_is_in_focus() {
        let gate = What::Gate(Gate {
            goes_to: Vec2::new(100.0, 200.0),
            named: "the Meadow",
            top: 74.5,
        });
        let mut app = asking(gate);
        hold(&mut app, KeyCode::KeyF);
        assert_eq!(deeds_asked(&mut app), vec![Deed::Enter]);
    }

    /// Regression: a gate was on `KeyE`, the rage swing, while the prompt offered `F`.
    #[test]
    fn nothing_else_steps_through_a_gate() {
        let gate = What::Gate(Gate {
            goes_to: Vec2::new(100.0, 200.0),
            named: "the Meadow",
            top: 74.5,
        });
        for key in [KeyCode::KeyE, KeyCode::KeyQ, KeyCode::KeyR] {
            let mut app = asking(gate);
            hold(&mut app, key);
            assert!(
                deeds_asked(&mut app).is_empty(),
                "{key:?} asked to step through a gate"
            );
        }
    }

    #[test]
    fn held_deeds_keep_asking_and_pressed_ones_do_not() {
        let (tree, _, _, _) = tree_over_a_stone();
        let mut app = asking(tree);
        hold(&mut app, KeyCode::KeyF);
        assert_eq!(deeds_asked(&mut app), vec![Deed::Chop]);
        keep_holding(&mut app);
        assert_eq!(
            deeds_asked(&mut app),
            vec![Deed::Chop],
            "the axe stopped asking while the key was still down"
        );

        let plant = What::Plant(Growing {
            tile: IVec2::ZERO,
            species: 0,
            drawing: 0,
            top: 8.0,
        });
        let mut app = asking(plant);
        hold(&mut app, KeyCode::KeyF);
        assert_eq!(deeds_asked(&mut app), vec![Deed::Harvest]);
        keep_holding(&mut app);
        assert!(
            deeds_asked(&mut app).is_empty(),
            "a pressed deed asked twice for one press"
        );
    }

    #[test]
    fn an_empty_focus_asks_for_nothing() {
        let (tree, _, _, _) = tree_over_a_stone();
        let mut app = asking(tree);
        app.world_mut().resource_mut::<Focus>().0 = None;
        hold(&mut app, KeyCode::KeyF);
        assert!(deeds_asked(&mut app).is_empty());
    }

    #[test]
    fn nothing_the_cursor_could_land_on_is_culled() {
        let body = Quarry {
            top: 30.0,
            wide: 7.0,
            name: "body",
        };
        let (tree, _, stone, _) = tree_over_a_stone();
        let tall = What::Tree(Rooted {
            top: 240.0,
            ..match tree {
                What::Tree(rooted) => rooted,
                _ => unreachable!(),
            }
        });
        let plant = What::Plant(Growing {
            tile: IVec2::ZERO,
            species: 0,
            drawing: 0,
            top: 20.0,
        });
        let kinds = [
            tree,
            tall,
            stone,
            plant,
            What::Bird(body),
            What::Carcass(body),
            What::Grave(body),
            What::Minion(body),
        ];
        let foot = Vec2::new(3.0, -2.0);
        for what in kinds {
            for y in -200..=320 {
                for x in -200..=200 {
                    let pointer = foot + Vec2::new(x as f32, y as f32) * 1.5;
                    if what.pointer_off(foot, pointer) - STICK > what.slack() {
                        continue;
                    }
                    assert!(
                        foot.distance(pointer) <= what.span() + what.slack() + STICK + ROUNDING,
                        "{} was culled at {pointer} though the cursor is on it",
                        what.name(&crate::i18n::english())
                    );
                }
            }
        }
    }

    fn focusing(player: Vec2, pointer: Option<Vec2>) -> App {
        let mut app = App::new();
        app.add_plugins((
            bevy::transform::TransformPlugin,
            crate::scenery::cells::CellsPlugin,
        ))
        .init_resource::<Focus>()
        .init_resource::<crate::scenery::spoils::Experience>()
        .insert_resource(Pointing(pointer))
        .add_systems(Update, choose_focus);
        app.world_mut()
            .spawn((Player, Transform::from_translation(player.extend(0.0))));
        app
    }

    fn plant_at(app: &mut App, at: Vec2) -> Entity {
        let growing = Growing {
            tile: at.as_ivec2(),
            species: 0,
            drawing: 0,
            top: 20.0,
        };
        app.world_mut()
            .spawn((
                growing,
                Transform::from_translation(crate::iso::scene(
                    at / crate::world::chunk::TILE_SIZE as f32,
                    0.0,
                )),
            ))
            .id()
    }

    fn stone_at(app: &mut App, at: Vec2) -> Entity {
        let standing = Standing {
            tile: at.as_ivec2(),
            drawing: 0,
            top: 9.0,
        };
        app.world_mut()
            .spawn((standing, Transform::from_translation(at.extend(0.0))))
            .id()
    }

    fn tree_at(app: &mut App, at: Vec2, top: f32) -> Entity {
        let rooted = Rooted {
            cell: at.as_ivec2(),
            drawing: 0,
            planted: false,
            top,
            wide: 44.0,
        };
        app.world_mut()
            .spawn((rooted, GlobalTransform::from_translation(at.extend(0.0))))
            .id()
    }

    /// Every kind, scattered well away from both the player and the cursor.
    fn decoys(app: &mut App, player: Vec2, cursor: Vec2) {
        for step in 0..600 {
            let turn = step as f32 * 0.61;
            let out = 300.0 + (step % 40) as f32 * 45.0;
            let at = cursor + Vec2::from_angle(turn) * out;
            if at.distance(player) < 300.0 {
                continue;
            }
            match step % 3 {
                0 => plant_at(app, at),
                1 => stone_at(app, at),
                _ => tree_at(app, at, 60.0 + (step % 7) as f32 * 20.0),
            };
        }
    }

    fn focused(app: &App) -> Option<Entity> {
        app.world().resource::<Focus>().0.map(|found| found.entity)
    }

    #[test]
    fn a_crown_is_pointed_at_from_far_above_its_foot_among_far_decoys() {
        let foot = Vec2::new(400.0, 0.0);
        let cursor = foot + Vec2::new(20.0, 200.0);
        let mut app = focusing(Vec2::ZERO, Some(cursor));
        let tall = tree_at(&mut app, foot, 240.0);
        // Just past its slack, so it is measured and loses rather than being dropped.
        let beside = plant_at(&mut app, cursor + Vec2::new(-(SLACK + 2.0), -20.0 * AIM));
        decoys(&mut app, Vec2::ZERO, cursor);
        // The cells hear of what stands a frame after it is placed.
        app.update();
        app.update();
        assert_eq!(focused(&app), Some(tall), "the crown under the cursor lost");

        app.world_mut().entity_mut(tall).despawn();
        app.update();
        assert_eq!(
            focused(&app),
            None,
            "something past its slack was chosen: {beside:?}"
        );
    }

    #[test]
    fn what_is_underfoot_is_found_among_far_decoys() {
        let mut app = focusing(Vec2::ZERO, None);
        let near = stone_at(&mut app, Vec2::new(STONE_REACH - 1.0, 0.0));
        let nearer = plant_at(&mut app, Vec2::new(0.0, REACH - 2.0));
        decoys(&mut app, Vec2::ZERO, Vec2::ZERO);
        app.update();
        app.update();
        assert_eq!(focused(&app), Some(near));

        app.world_mut().entity_mut(near).despawn();
        app.update();
        assert_eq!(focused(&app), Some(nearer));

        // Held with its stick; a far pointer adds nothing to beat it.
        app.insert_resource(Pointing(Some(Vec2::new(5_000.0, 5_000.0))));
        app.update();
        assert_eq!(focused(&app), Some(nearer));
    }
}
