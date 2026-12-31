//! War Sim from the commander's chair: a free view over the whole field, which
//! no body carries. A click or a drag picks squads, a right click marches them,
//! number keys keep and recall groups, and stepping to a general takes that
//! general's squads and jumps the view to them.
//! The world under it hears none of this (`ui::options::hush`), which also wipes
//! what is held from `ButtonInput` every frame, so what is held here is read off
//! the input events.

use bevy::input::ButtonState;
use bevy::input::InputSystems;
use bevy::input::keyboard::{KeyboardFocusLost, KeyboardInput};
use bevy::input::mouse::MouseButtonInput;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::window::PrimaryWindow;
use kbve_i18n::I18n;
use lightyear::prelude::*;
use mmorpg_net::dim2::{
    Beat, Downed, GeneralRoll, March, RoadStop as Stop, Shape, Soldier, SquadStance, WarOrder,
    WarRoll, WarTally, WarWord,
};
use mmorpg_net::{GameChannel, Health};
use rareicon_world::array;

use crate::actor::camera::{Pan, from_screen};
use crate::actor::memao::Facing;
use crate::actor::player::Player;
use crate::front::WarSim;
use crate::i18n::keys::war;
use crate::iso::outline::{Figures, Outline, Outlines};
use crate::iso::{FOG_CELL, Fog, fog_image};
use crate::ui::map::WorldMap;
use crate::ui::options::Showing;
use crate::ui::theme;

use super::bodies::Dressed;
use super::war_marks::{Marks, Rings, WarMarksPlugin, lay};

mod badges;
mod banners;
mod beats;
mod emerge;
#[cfg(all(feature = "host", not(target_arch = "wasm32")))]
pub(super) mod glimpse;
mod glyphs;
mod hover;
mod idle;
mod kin;
mod loading;
mod minimap;
mod overview;
mod panel;
mod preview;
mod reports;

/// World pixels a second the view pans.
const PAN_SPEED: f32 = 480.0;

/// World pixels the view may leave the field's middle.
const PAN_REACH: f32 = mmorpg_net::view::FIELD_REACH;

/// A press that moved less than this, in window pixels, is a click.
const CLICK: f32 = 6.0;

/// How near a click has to land on what a body draws, in art pixels: as far
/// again as half a soldier, so it follows the zoom rather than asking for a
/// closer aim the further out the view is. Short of half the gap between two
/// squads.
const CLICK_REACH: f32 = 14.0;

/// Seconds an order's marker shows for.
const LANDS_FOR: f32 = 0.7;

/// Rolls after a word before one is sure to have been sent after it was heard.
const HEARD_AFTER: u32 = 2;

/// The key that takes every squad.
const WHOLE_ARMY: KeyCode = KeyCode::KeyE;

/// The key that steps to the side's next general.
const NEXT_GENERAL: KeyCode = KeyCode::KeyQ;

const HOLD: KeyCode = KeyCode::KeyH;

/// The key that sets squads to guard the general acted for.
const GUARD: KeyCode = KeyCode::KeyG;

/// The key that turns the next march from a line to a column and back.
const FORMATION: KeyCode = KeyCode::KeyF;

/// The key that has the chosen squads fall in with the one under the cursor.
const FALL_IN: KeyCode = KeyCode::KeyR;

/// The key that has squads leave off what they were told. Not S, which pans.
const STOP: KeyCode = KeyCode::KeyT;

/// The key that has the next click on the ground march there fighting what is
/// met. Not A, which pans: the camera's keys stay the camera's.
const CHARGE: KeyCode = KeyCode::KeyV;

const STANCES: [(KeyCode, SquadStance); 3] = [
    (KeyCode::KeyZ, SquadStance::Aggressive),
    (KeyCode::KeyX, SquadStance::Guarding),
    (KeyCode::KeyC, SquadStance::Defensive),
];

/// Seconds within which a group's key pressed again looks at the group.
const DOUBLE_TAP: f64 = 0.35;

/// World pixels from a place on the ground that an enemy still counts as what
/// was pointed at.
const FOE_REACH: f32 = 20.0;

const GROUP_KEYS: [KeyCode; 10] = [
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// One of ours as last drawn: where it stands, and what of the window it fills.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Seen {
    body: Entity,
    squad: u8,
    at: Vec2,
    figure: Rect,
}

/// What a place on the ground has squads told.
#[derive(Clone, Debug, PartialEq)]
enum Said {
    March(March),
    Word(WarOrder),
}

/// Where a squad of ours was sent on to.
/// Where a squad of ours was sent: the march under way and those queued after
/// it, as the roll tells, or as this end said it until a roll can have heard.
/// A banner walks straight from one stop to the next, and a road is drawn the
/// same.
#[derive(Clone, Debug, Default, PartialEq)]
struct Road {
    stops: Vec<Stop>,
    /// Seconds left of it, once it has got there.
    fading: Option<f32>,
}

impl Road {
    fn end(&self) -> Option<Stop> {
        let end = self.stops.last().copied();
        end.filter(|_| self.fading.is_none())
    }

    /// Whether a squad at `at` is past its first stop: at it, or nearer the
    /// next than the stop is, since a squad dealt another place in the line on
    /// the way stands a gap off the one drawn.
    fn passed_first(&self, at: Vec2, near: f32) -> bool {
        let Some(Stop::At(first)) = self.stops.first() else {
            return false;
        };
        let onward = match self.stops.get(1) {
            Some(Stop::At(next)) => at.distance(*next) < first.distance(*next) - near,
            _ => false,
        };
        at.distance(*first) <= near || onward
    }
}

/// Where an order lands, and how long its marker has left.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Landing {
    at: Vec2,
    left: f32,
}

#[derive(Resource, Debug, Default)]
struct Order {
    chosen: Vec<u8>,
    drag: Option<Vec2>,
    cursor: Option<Vec2>,
    held: HashSet<KeyCode>,
    tally: Option<WarTally>,
    /// Ours in view, as of the last frame drawn.
    seen: Vec<Seen>,
    /// The enemy in view, by number and where they stand.
    foes: Vec<(u8, Vec2)>,
    /// Each enemy squad as last seen: where its middle stood, and seconds
    /// since. Under the fog, all a commander knows of one gone out of sight.
    last_seen: HashMap<u8, (Vec2, f32)>,
    /// Enemy squads with a body lying dead in view, this frame.
    fallen: Vec<u8>,
    /// What a click would take now.
    hover: Option<u8>,
    /// The enemy whose figure is under the cursor now.
    foe_under: Option<u8>,
    /// Every squad of ours seen so far. A side's own bodies are all sent, but
    /// one only just mustered may not have arrived yet.
    ours: Vec<u8>,
    groups: [Vec<u8>; GROUP_KEYS.len()],
    landings: Vec<Landing>,
    roll: Option<WarRoll>,
    /// Whose squads an order goes to with nobody chosen. It rules nothing on
    /// the server: an order names squads, and a dead general's are refused
    /// there.
    acting: Option<u8>,
    /// The view, from the field's middle.
    view: Vec2,
    /// The last key pressed, and when.
    tapped: Option<(KeyCode, f64)>,
    /// How the next march stands.
    shape: Shape,
    /// A march pointed at and not yet let go: where on the ground, and where
    /// the cursor was. Dragged off before it is let go, it says which way the
    /// army faces once there.
    aiming: Option<(Vec2, Vec2)>,
    /// Keys pressed by a button on the panel, for `command` to carry out.
    clicked: Vec<KeyCode>,
    /// Whether the next click on the ground is a march that fights its way.
    charging: bool,
    /// Whether a left press this frame went to a line or a charge.
    spent: bool,
    roads: HashMap<u8, Road>,
    /// Rolls heard, and how many had been when each squad was last told
    /// something that moves its road.
    rolls: u32,
    said: HashMap<u8, u32>,
    /// A line being drawn for squads to walk.
    drawing: Option<beats::Drawing>,
    /// Lines sent, while their squads walk them.
    beats: Vec<beats::Drawn>,
    /// Where the enemy came over a border of ours, and seconds left marked.
    crossings: Vec<(Vec2, f32)>,
    /// The middle of each squad of ours with a body up, this frame.
    squads_at: HashMap<u8, Vec2>,
    /// Ground pointed at on the minimap, for `command` to send on.
    aimed: Vec<Vec2>,
}

impl Order {
    fn holds(&self, one: KeyCode, other: KeyCode) -> bool {
        self.held.contains(&one) || self.held.contains(&other)
    }

    fn adding(&self) -> bool {
        self.holds(KeyCode::ShiftLeft, KeyCode::ShiftRight)
    }

    fn keeping(&self) -> bool {
        self.holds(KeyCode::ControlLeft, KeyCode::ControlRight)
    }

    fn up(&self) -> impl Iterator<Item = &GeneralRoll> {
        let generals = self.roll.iter().flat_map(|roll| &roll.generals);
        generals.filter(|general| general.up)
    }

    /// Takes `nth`'s squads and looks at them: a shortcut, and no body is
    /// stepped into. A general who is gone takes nothing.
    fn lead(&mut self, nth: u8) {
        let at = self.up().find(|one| one.nth == nth).map(|one| one.at);
        let (Some(at), Some(field)) = (at, self.roll.as_ref().map(|roll| roll.field)) else {
            return;
        };
        self.acting = Some(nth);
        self.chosen = array::led_by(nth).collect();
        self.view = at - field;
    }

    fn next_general(&mut self) {
        let up: Vec<u8> = self.up().map(|general| general.nth).collect();
        let now = up.iter().position(|one| Some(*one) == self.acting);
        let next = now.map_or(0, |now| now + 1);
        if let Some(nth) = up.get(next % up.len().max(1)) {
            self.lead(*nth);
        }
    }

    /// Takes `roll` in. With the general acted for gone, the next one up is:
    /// who is chosen and where the view stands are the commander's own.
    fn heard(&mut self, roll: WarRoll) {
        self.rolls += 1;
        self.take_roads(&roll);
        self.roll = Some(roll);
        let acting = self.acting;
        let first = self.up().map(|general| general.nth).next();
        if !self.up().any(|general| Some(general.nth) == acting) {
            self.acting = first;
        }
    }

    /// Takes the road each squad walks from `roll`. The roll after a word can
    /// have left before the server heard it, so until the one after that this
    /// end's own guess is the newer. A road at a foe is kept: the roll says
    /// nothing of a fight. One the squad is some way along already is left be,
    /// or every roll would put back a stop just passed.
    fn take_roads(&mut self, roll: &WarRoll) {
        for squad in &roll.squads {
            let number = squad.squad;
            if self.rolls < self.said.get(&number).map_or(0, |said| said + HEARD_AFTER) {
                continue;
            }
            let road = self.roads.get_mut(&number);
            if squad.road.is_empty() {
                if let Some(road) = road.filter(|road| {
                    road.fading.is_none()
                        && road.stops.iter().all(|stop| matches!(stop, Stop::At(_)))
                }) {
                    road.fading = Some(LANDS_FOR);
                }
                continue;
            }
            let told = &squad.road;
            if road.is_some_and(|road| !road.stops.is_empty() && told.ends_with(&road.stops)) {
                continue;
            }
            let road = Road {
                stops: told.clone(),
                fading: None,
            };
            self.roads.insert(number, road);
        }
    }

    /// Whether our `squad` has broken and is running, as the roll last said.
    fn running(&self, squad: u8) -> bool {
        self.roll.as_ref().is_some_and(|roll| {
            roll.squads
                .iter()
                .any(|one| one.squad == squad && one.broken && one.standing > 0)
        })
    }

    /// How many of our squads have broken and are running.
    fn routed(&self) -> usize {
        self.roll.as_ref().map_or(0, |roll| {
            roll.squads
                .iter()
                .filter(|one| one.broken && one.standing > 0)
                .count()
        })
    }

    /// Who an order goes to: who is chosen, and nobody once a click lets go.
    fn named(&self) -> Vec<u8> {
        self.chosen.clone()
    }

    /// The number of the enemy nearest `to`, if any is near enough to mean.
    fn foe_at(&self, to: Vec2) -> Option<u8> {
        self.foes
            .iter()
            .map(|(number, there)| (*number, there.distance(to)))
            .filter(|(_, apart)| *apart <= FOE_REACH)
            .min_by(|one, other| one.1.total_cmp(&other.1))
            .map(|(number, _)| number)
    }

    /// What pointing at `to` on the ground tells squads: an attack on the enemy
    /// there, or a march. The one way an order comes of a place, whatever was
    /// pointed with: the field, and later the map.
    fn word_at(&self, to: Vec2, facing: Option<Vec2>, engages: bool) -> Option<Said> {
        let squads = self.named();
        if squads.is_empty() {
            return None;
        }
        Some(match self.foe_at(to) {
            Some(foe) => self.attack(squads, foe, to),
            None => self.march_to(squads, to, facing, engages),
        })
    }

    /// [`Self::word_at`] for a click on the field: an enemy's figure stands up
    /// off the ground it is on, so a click on it lands behind its feet.
    fn word_under(&self, to: Vec2, engages: bool) -> Option<Said> {
        let squads = self.named();
        match self.foe_under {
            Some(foe) if !squads.is_empty() => Some(self.attack(squads, foe, to)),
            _ => self.word_at(to, None, engages),
        }
    }

    /// `squads` at the enemy's `foe`, pointed at on `to`: now, or after what
    /// they are on.
    fn attack(&self, squads: Vec<u8>, foe: u8, to: Vec2) -> Said {
        match self.adding() {
            true => Said::March(March {
                squads,
                to,
                queued: true,
                shape: self.shape,
                facing: None,
                engages: false,
                foe: Some(foe),
            }),
            false => Said::Word(WarOrder {
                squads,
                word: WarWord::Attack(foe),
            }),
        }
    }

    fn march_to(&self, squads: Vec<u8>, to: Vec2, facing: Option<Vec2>, engages: bool) -> Said {
        Said::March(March {
            squads,
            to,
            queued: self.adding(),
            shape: self.shape,
            facing,
            engages,
            foe: None,
        })
    }

    /// What `key` tells squads, if it tells them anything.
    fn word_of(&self, key: KeyCode) -> Option<WarOrder> {
        let squads = self.named();
        let stance = STANCES.iter().find(|(one, _)| *one == key);
        let word = match (key, stance) {
            (_, Some((_, stance))) => WarWord::Stance(*stance),
            (HOLD, _) => WarWord::Hold,
            (GUARD, _) => WarWord::Guard(self.acting?),
            (FALL_IN, _) => WarWord::FallIn(self.hover?),
            (STOP, _) => WarWord::Stop,
            _ => return None,
        };
        let squads: Vec<u8> = match word {
            WarWord::FallIn(with) => squads.into_iter().filter(|one| *one != with).collect(),
            _ => squads,
        };
        (!squads.is_empty()).then_some(WarOrder { squads, word })
    }

    /// How the squads an order would go to stand, if all alike.
    fn stance(&self) -> Option<SquadStance> {
        let named = self.named();
        let roll = self.roll.as_ref()?;
        let mut stances = roll
            .squads
            .iter()
            .filter(|squad| named.contains(&squad.squad))
            .map(|squad| squad.stance);
        let first = stances.next()?;
        stances.all(|one| one == first).then_some(first)
    }

    /// What a key pressed once does to who is chosen.
    fn pressed(&mut self, key: KeyCode) {
        if key == WHOLE_ARMY {
            self.chosen.clone_from(&self.ours);
        }
        if key == NEXT_GENERAL {
            self.next_general();
        }
        self.charging = match key {
            CHARGE => !self.charging,
            KeyCode::Escape => false,
            _ => self.charging,
        };
        if key == FORMATION {
            self.shape = self.shape.next();
        }
        if key == idle::IDLE {
            idle::next(self);
        }
        let Some(group) = GROUP_KEYS.iter().position(|one| *one == key) else {
            return;
        };
        if self.keeping() {
            self.groups[group].clone_from(&self.chosen);
        } else if self.adding() {
            self.chosen.extend_from_slice(&self.groups[group]);
            self.chosen.sort_unstable();
            self.chosen.dedup();
        } else if !self.groups[group].is_empty() {
            self.chosen.clone_from(&self.groups[group]);
        }
    }

    /// `key` pressed at `now`, in seconds: a group's key pressed twice quickly
    /// looks at the group, where the roll says its squads stand.
    fn tapped(&mut self, key: KeyCode, now: f64) {
        let again = self
            .tapped
            .replace((key, now))
            .is_some_and(|(was, then)| was == key && now - then <= DOUBLE_TAP);
        let Some(group) = GROUP_KEYS.iter().position(|one| *one == key) else {
            return;
        };
        if !again || self.keeping() || self.adding() {
            return;
        }
        let Some(roll) = &self.roll else {
            return;
        };
        let squads = &self.groups[group];
        let points = roll
            .squads
            .iter()
            .filter(|squad| squads.contains(&squad.squad));
        if let Some(at) = middle(points.map(|squad| squad.at)) {
            self.view = at - roll.field;
            self.tapped = None;
        }
    }

    /// `rect` dragged or clicked: a plain one replaces who is chosen, so a click
    /// on nothing clears it, and shift adds or takes away.
    fn picked(&mut self, rect: Rect, reach: f32) {
        let soldiers = self.seen.iter().map(|one| (one.squad, one.figure));
        let mut taken = chosen(rect, soldiers, reach);
        let clicked = rect.size().max_element() < CLICK;
        let general = taken.iter().copied().find_map(array::general_numbered);
        taken.retain(|number| array::general_numbered(*number).is_none());
        if let Some(general) = general.filter(|_| clicked) {
            self.lead(general);
            return;
        }
        self.chosen = match self.adding() {
            true => toggled(&self.chosen, &taken),
            false => taken,
        };
    }

    fn squad_at(&self, squad: u8) -> Option<Vec2> {
        self.squads_at.get(&squad).copied().or_else(|| {
            let mine = self.seen.iter().filter(|one| one.squad == squad);
            middle(mine.map(|one| one.at))
        })
    }

    /// Where each of `from`'s squads, by number and where it stands, has its
    /// point at the end of a march to `to` in `shape`, by the same rule the
    /// server stands them by.
    fn ends(
        &self,
        from: &[(u8, Vec2)],
        to: Vec2,
        shape: Shape,
        facing: Option<Vec2>,
    ) -> Vec<(u8, Vec2)> {
        let side = self.tally.map_or(0, |tally| tally.side);
        let points: Vec<Vec2> = from.iter().map(|(_, at)| *at).collect();
        let Some(army) = middle(points.iter().copied()) else {
            return Vec::new();
        };
        let (walks, ends) = array::headings(army, to, facing, side);
        let line = array::dealt(shape, &points, walks);
        from.iter()
            .zip(line)
            .map(|((squad, _), nth)| (*squad, array::across(shape, to, ends, nth, from.len())))
            .collect()
    }

    /// What a march of who is chosen to `to` marks on the ground: where each
    /// squad's point will be.
    fn landed(&mut self, to: Vec2, facing: Option<Vec2>) {
        let from: Vec<(u8, Vec2)> = self
            .named()
            .into_iter()
            .filter_map(|squad| Some((squad, self.squad_at(squad)?)))
            .collect();
        if !self.adding() {
            self.landings.clear();
        }
        self.landings.push(Landing {
            at: to,
            left: LANDS_FOR,
        });
        if from.len() > 1 {
            let ends = self.ends(&from, to, self.shape, facing);
            self.landings
                .extend(ends.into_iter().map(|(_, at)| Landing {
                    at,
                    left: LANDS_FOR,
                }));
        }
    }

    /// Where `squad`'s road ends: a foe's end is where it was last seen.
    fn road_end(&self, squad: u8) -> Option<Vec2> {
        match self.roads.get(&squad)?.end()? {
            Stop::At(at) => Some(at),
            Stop::Foe(foe) => self.last_seen.get(&foe).map(|(at, _)| *at),
        }
    }

    /// Lays each of `march`'s squads' road on to where it ends: after the one
    /// it is on if queued, in its place if not or if it is on none, as the
    /// server hears it.
    fn sent_off(&mut self, march: &March) {
        let (after, anew): (Vec<u8>, Vec<u8>) = march.squads.iter().copied().partition(|squad| {
            march.queued
                && self
                    .roads
                    .get(squad)
                    .is_some_and(|road| road.end().is_some())
        });
        let from: Vec<(u8, Vec2)> = march
            .squads
            .iter()
            .filter_map(|squad| {
                let end = self.road_end(*squad).filter(|_| after.contains(squad));
                Some((*squad, end.or_else(|| self.squad_at(*squad))?))
            })
            .collect();
        beats::forget(self, &anew);
        let most = array::marching().queue + 1;
        let ends: Vec<(u8, Stop)> = match march.foe {
            Some(foe) => from.iter().map(|(one, _)| (*one, Stop::Foe(foe))).collect(),
            None => self
                .ends(&from, march.to, march.shape, march.facing)
                .into_iter()
                .map(|(squad, at)| (squad, Stop::At(at)))
                .collect(),
        };
        for (squad, end) in ends {
            self.said.insert(squad, self.rolls);
            let road = self.roads.entry(squad).or_default();
            if anew.contains(&squad) {
                road.stops.clear();
            }
            road.fading = None;
            if road.stops.len() < most {
                road.stops.push(end);
            }
        }
    }

    /// What `order` does to its squads' roads: a stance leaves a march alone,
    /// an attack goes at its foe, and anything else ends the march.
    fn told(&mut self, order: &WarOrder) {
        for squad in &order.squads {
            if !matches!(order.word, WarWord::Stance(_)) {
                self.said.insert(*squad, self.rolls);
            }
            match order.word {
                WarWord::Stance(_) => {}
                WarWord::Attack(foe) => {
                    let road = Road {
                        stops: vec![Stop::Foe(foe)],
                        fading: None,
                    };
                    self.roads.insert(*squad, road);
                }
                _ => {
                    self.roads.remove(squad);
                }
            }
        }
        if !matches!(order.word, WarWord::Stance(_)) {
            beats::forget(self, &order.squads);
        }
    }

    /// Takes each road on by where its squad now stands: a stop got to is
    /// passed, a foe gone from sight is let go, and a road at its end fades.
    fn walk_roads(&mut self, seconds: f32) {
        let near = array::marching().near;
        let (squads_at, last_seen) = (&self.squads_at, &self.last_seen);
        self.roads.retain(|squad, road| {
            if let Some(left) = &mut road.fading {
                *left -= seconds;
                return *left > 0.0;
            }
            while let Some(Stop::Foe(foe)) = road.stops.first()
                && !last_seen.contains_key(foe)
            {
                road.stops.remove(0);
            }
            let Some(at) = squads_at.get(squad).copied() else {
                return !road.stops.is_empty();
            };
            while road.stops.len() > 1 && road.passed_first(at, near) {
                road.stops.remove(0);
            }
            if road.stops.len() == 1 && road.passed_first(at, near) {
                road.fading = Some(LANDS_FOR);
            }
            !road.stops.is_empty()
        });
    }

    /// Whose roads are drawn: those an order would go to, and every one of
    /// ours while shift says a march is to go after the one under way.
    fn roads_shown(&self) -> Vec<u8> {
        match self.adding() {
            true => self.ours.clone(),
            false => self.named(),
        }
    }
}

/// World pixels a road is laid in pieces of, each end on the ground: one laid
/// straight from end to end went under every rise between.
const ROAD_PIECE: f32 = 32.0;

fn lay_road(marks: &mut Marks, from: Vec2, to: Vec2, share: f32) {
    let pieces = (from.distance(to) / ROAD_PIECE).ceil().max(1.0) as usize;
    let mut was = crate::iso::on_the_ground(from);
    for nth in 1..=pieces {
        let next = crate::iso::on_the_ground(from.lerp(to, nth as f32 / pieces as f32));
        marks.road(was, next, share);
        was = next;
    }
    marks.stop(was, share);
}

fn middle(points: impl Iterator<Item = Vec2>) -> Option<Vec2> {
    let (sum, count) = points.fold((Vec2::ZERO, 0.0), |(sum, count), at| {
        (sum + at, count + 1.0)
    });
    (count > 0.0).then(|| sum / count)
}

#[derive(Component)]
struct DragBox;

#[derive(Component)]
struct TallyLine;

/// How far `at` is from `rect`, and nothing inside it.
fn apart(rect: Rect, at: Vec2) -> f32 {
    at.distance(at.clamp(rect.min, rect.max))
}

/// The squad of the soldier nearest `at`, if any is within `reach`. Past the
/// edges of two figures, it goes by which one's middle is nearer.
fn under(at: Vec2, soldiers: impl Iterator<Item = (u8, Rect)>, reach: f32) -> Option<u8> {
    soldiers
        .map(|(squad, body)| (squad, apart(body, at), at.distance(body.center())))
        .filter(|(_, apart, _)| *apart <= reach)
        .min_by(|one, other| one.1.total_cmp(&other.1).then(one.2.total_cmp(&other.2)))
        .map(|(squad, ..)| squad)
}

/// The squads a drag over `rect` touches, or a click at its corner does.
fn chosen(rect: Rect, soldiers: impl Iterator<Item = (u8, Rect)>, reach: f32) -> Vec<u8> {
    let click = rect.size().max_element() < CLICK;
    let mut squads: Vec<u8> = match click {
        true => under(rect.min, soldiers, reach).into_iter().collect(),
        false => soldiers
            .filter(|(_, body)| !rect.intersect(*body).is_empty())
            .map(|(squad, _)| squad)
            .collect(),
    };
    squads.sort_unstable();
    squads.dedup();
    squads
}

/// `was` with `taken` added, or taken away if every one of them was already in.
fn toggled(was: &[u8], taken: &[u8]) -> Vec<u8> {
    let all_in = taken.iter().all(|squad| was.contains(squad));
    let mut now: Vec<u8> = match all_in {
        true => was
            .iter()
            .filter(|one| !taken.contains(one))
            .copied()
            .collect(),
        false => was.iter().chain(taken).copied().collect(),
    };
    now.sort_unstable();
    now.dedup();
    now
}

/// Lets go of every squad with bodies here and none of them alive. One with no
/// bodies here is out of sight, which says nothing about it.
fn lose_the_dead(squads: &mut Vec<u8>, standing: &HashMap<u8, bool>) {
    squads.retain(|squad| standing.get(squad).copied().unwrap_or(true));
}

fn panned(pan: Vec2, held: &HashSet<KeyCode>, seconds: f32) -> Vec2 {
    let on = |one, other| held.contains(&one) || held.contains(&other);
    let screen = Vec2::new(
        f32::from(i8::from(on(KeyCode::KeyD, KeyCode::ArrowRight)))
            - f32::from(i8::from(on(KeyCode::KeyA, KeyCode::ArrowLeft))),
        f32::from(i8::from(on(KeyCode::KeyW, KeyCode::ArrowUp)))
            - f32::from(i8::from(on(KeyCode::KeyS, KeyCode::ArrowDown))),
    );
    let step = from_screen(screen).normalize_or_zero() * PAN_SPEED * seconds;
    (pan + step).clamp_length_max(PAN_REACH)
}

#[allow(clippy::too_many_arguments)]
fn command(
    time: Res<Time<Real>>,
    showing: Res<Showing>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut keys: MessageReader<KeyboardInput>,
    mut lost: MessageReader<KeyboardFocusLost>,
    mut buttons: MessageReader<MouseButtonInput>,
    mut senders: Query<&mut MessageSender<March>, With<Connected>>,
    mut words: Query<&mut MessageSender<WarOrder>, With<Connected>>,
    mut lines: Query<&mut MessageSender<Beat>, With<Connected>>,
    mut order: ResMut<Order>,
    mut map: ResMut<WorldMap>,
    panel: Query<&crate::ui::pointed::Pointed, With<panel::OnPanel>>,
) {
    for key in std::mem::take(&mut order.clicked) {
        if showing.0 {
            continue;
        }
        order.pressed(key);
        if let Some(word) = order.word_of(key) {
            for mut sender in &mut words {
                sender.send::<GameChannel>(word.clone());
            }
            order.told(&word);
        }
        if let Some(beat) = beats::key(&mut order, key) {
            send_beat(&mut lines, &mut order, beat);
        }
    }
    for key in keys.read() {
        match key.state {
            ButtonState::Pressed => {
                order.held.insert(key.key_code);
                if !key.repeat && !showing.0 {
                    map.heard(key.key_code);
                    order.pressed(key.key_code);
                    order.tapped(key.key_code, time.elapsed_secs_f64());
                    if let Some(word) = order.word_of(key.key_code) {
                        for mut sender in &mut words {
                            sender.send::<GameChannel>(word.clone());
                        }
                        order.told(&word);
                    }
                    if let Some(beat) = beats::key(&mut order, key.key_code) {
                        send_beat(&mut lines, &mut order, beat);
                    }
                }
            }
            ButtonState::Released => {
                order.held.remove(&key.key_code);
            }
        };
    }
    for said in order.take_aimed() {
        match said {
            Said::March(march) => {
                for mut sender in &mut senders {
                    sender.send::<GameChannel>(march.clone());
                }
            }
            Said::Word(word) => {
                for mut sender in &mut words {
                    sender.send::<GameChannel>(word.clone());
                }
            }
        }
    }
    // Its key-up goes to whichever window took the focus, and a pan held then
    // ran on for good.
    if lost.read().count() > 0 {
        order.held.clear();
    }
    let cursor = windows.single().ok().and_then(Window::cursor_position);
    if cursor.is_some() && order.cursor != cursor {
        order.cursor = cursor;
    }
    let reach = crate::iso::art_pixel().unwrap_or(1.0) * CLICK_REACH;
    order.spent = false;
    for press in buttons.read() {
        // A click on the map is not a click on the ground it covers.
        if showing.0 || map.shown() || panel::over(&panel) {
            order.drag = None;
            order.aiming = None;
            continue;
        }
        // Where it was last seen: a drag let go off the window stayed held,
        // its box following the cursor back in with no button down.
        let Some(cursor) = order.cursor else {
            continue;
        };
        match (press.button, press.state) {
            (MouseButton::Left, ButtonState::Pressed) if order.drawing.is_some() => {
                order.spent = true;
                if let Some(at) = crate::iso::from_window(cursor) {
                    beats::point(&mut order, at);
                }
            }
            (MouseButton::Right, ButtonState::Pressed) if order.drawing.is_some() => {
                if let Some(beat) = beats::finish(&mut order) {
                    send_beat(&mut lines, &mut order, beat);
                }
            }
            (MouseButton::Left, ButtonState::Pressed) if order.charging => {
                order.charging = false;
                order.spent = true;
                let Some(to) = crate::iso::from_window(cursor) else {
                    continue;
                };
                match order.word_under(to, true) {
                    Some(Said::March(march)) => {
                        for mut sender in &mut senders {
                            sender.send::<GameChannel>(march.clone());
                        }
                        order.sent_off(&march);
                    }
                    Some(Said::Word(word)) => {
                        for mut sender in &mut words {
                            sender.send::<GameChannel>(word.clone());
                        }
                        order.told(&word);
                    }
                    None => continue,
                }
                order.landed(to, None);
            }
            (MouseButton::Left, ButtonState::Pressed) => order.drag = Some(cursor),
            (MouseButton::Left, ButtonState::Released) => {
                if let Some(from) = order.drag.take() {
                    order.picked(Rect::from_corners(from, cursor), reach);
                }
            }
            (MouseButton::Right, ButtonState::Pressed) if order.charging => {
                order.charging = false;
            }
            (MouseButton::Right, ButtonState::Pressed) => {
                let Some(to) = crate::iso::from_window(cursor) else {
                    continue;
                };
                match order.word_under(to, false) {
                    Some(Said::March(march)) if march.foe.is_some() => {
                        for mut sender in &mut senders {
                            sender.send::<GameChannel>(march.clone());
                        }
                        order.sent_off(&march);
                        order.landed(to, None);
                    }
                    Some(Said::March(_)) => order.aiming = Some((to, cursor)),
                    Some(Said::Word(word)) => {
                        for mut sender in &mut words {
                            sender.send::<GameChannel>(word.clone());
                        }
                        order.told(&word);
                        order.landed(to, None);
                    }
                    None => {}
                }
            }
            (MouseButton::Right, ButtonState::Released) => {
                let Some((to, from)) = order.aiming.take() else {
                    continue;
                };
                let toward = (cursor.distance(from) > reach)
                    .then(|| crate::iso::from_window(cursor))
                    .flatten();
                let facing = toward.and_then(|toward| (toward - to).try_normalize());
                // Ground when it was pressed, whoever has walked there since.
                let squads = order.named();
                if squads.is_empty() {
                    continue;
                }
                if let Said::March(march) = order.march_to(squads, to, facing, false) {
                    for mut sender in &mut senders {
                        sender.send::<GameChannel>(march.clone());
                    }
                    order.sent_off(&march);
                    order.landed(to, facing);
                }
            }
            _ => {}
        }
    }
    if showing.0 {
        return;
    }
    let moved = panned(order.view, &order.held, time.delta_secs());
    if moved != order.view {
        order.view = moved;
    }
}

fn send_beat(
    lines: &mut Query<&mut MessageSender<Beat>, With<Connected>>,
    order: &mut Order,
    beat: Beat,
) {
    for mut sender in lines.iter_mut() {
        sender.send::<GameChannel>(beat.clone());
    }
    beats::sent(order, &beat);
}

/// Holds the view where it was put. The camera hangs off the commander's own
/// body, and that body walks with its army: left alone, the view went with it.
fn steady(order: Res<Order>, player: Query<&Transform, With<Player>>, mut pan: ResMut<Pan>) {
    let (Some(roll), Ok(player)) = (&order.roll, player.single()) else {
        return;
    };
    let held = roll.field + order.view - player.translation.truncate();
    if pan.0 != held {
        pan.0 = held;
    }
}

fn hear(
    mut tallies: Query<&mut MessageReceiver<WarTally>>,
    mut rolls: Query<&mut MessageReceiver<WarRoll>>,
    mut order: ResMut<Order>,
) {
    for mut link in &mut tallies {
        for said in link.receive() {
            order.tally = Some(said);
        }
    }
    for mut link in &mut rolls {
        for said in link.receive() {
            order.heard(said);
        }
    }
}

fn raise(mut commands: Commands) {
    commands.spawn((
        DragBox,
        Node {
            position_type: PositionType::Absolute,
            border: UiRect::all(Val::Px(1.0)),
            display: Display::None,
            ..default()
        },
        BorderColor::all(theme::ACCENT),
        GlobalZIndex(theme::MENU_LAYER - 1),
    ));
    commands.spawn((
        TallyLine,
        Text::default(),
        TextFont {
            font_size: FontSize::Px(16.0),
            ..default()
        },
        TextColor(theme::INK),
        TextShadow {
            offset: Vec2::splat(1.0),
            color: theme::SHADOW,
        },
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(banners::UNDER),
            width: Val::Percent(100.0),
            ..default()
        },
        GlobalZIndex(theme::MENU_LAYER - 1),
    ));
}

/// The war's overlay comes down with it, so the next one raises its own.
#[allow(clippy::type_complexity)]
/// Seconds an enemy squad gone out of sight is still marked where it was.
const REMEMBERED_FOR: f32 = 45.0;

/// Takes in the enemy seen this frame, `foes` by squad and where each body
/// stands: a squad in sight is where its bodies are now, and one gone out of
/// it ages where it was last seen until it is forgotten. One seen lying dead
/// with none of it up is not gone anywhere, and is forgotten at once.
fn remember(
    last_seen: &mut HashMap<u8, (Vec2, f32)>,
    foes: &[(u8, Vec2)],
    fallen: &[u8],
    seconds: f32,
) {
    let mut now: HashMap<u8, (Vec2, f32)> = HashMap::default();
    for (squad, at) in foes {
        let (sum, count) = now.entry(*squad).or_default();
        *sum += *at;
        *count += 1.0;
    }
    for (_, ago) in last_seen.values_mut() {
        *ago += seconds;
    }
    for squad in fallen {
        if !now.contains_key(squad) {
            last_seen.remove(squad);
        }
    }
    for (squad, (sum, count)) in now {
        last_seen.insert(squad, (sum / count, 0.0));
    }
    last_seen.retain(|_, (_, ago)| *ago < REMEMBERED_FOR);
}

/// Seconds between two layings of the fog.
const FOG_EVERY: f32 = 0.25;

/// Cells over which the fog's edge fades.
const FADES: f32 = 2.0;

/// How lit each cell of a grid `cells` wide, laid from `origin` a [`FOG_CELL`]
/// each, is by `eyes`, each seeing its own reach, as the fog's bytes: whole
/// well inside, fading out over the last two cells, so the edge is round and
/// not the grid's steps.
fn lit_round(
    eyes: impl Iterator<Item = (Vec2, f32)>,
    origin: Vec2,
    cells: usize,
    lit: &mut Vec<u8>,
) {
    lit.clear();
    lit.resize(cells * cells, 0);
    let wide = cells as i32;
    for (eye, reach) in eyes {
        let reach = reach / FOG_CELL;
        let ring = reach.ceil() as i32;
        let at = (eye - origin) / FOG_CELL;
        let (x0, y0) = (at.x.floor() as i32, at.y.floor() as i32);
        for y in (y0 - ring).max(0)..=(y0 + ring).min(wide - 1) {
            for x in (x0 - ring).max(0)..=(x0 + ring).min(wide - 1) {
                let middle = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let light = ((reach - middle.distance(at)) / FADES).clamp(0.0, 1.0);
                let cell = &mut lit[y as usize * cells + x as usize];
                *cell = (*cell).max((light * f32::from(u8::MAX)).round() as u8);
            }
        }
    }
}

/// Darkens what the commander's side cannot see: lit within docs/battledb's
/// `sight.reach` of each of ours still up, an outrider's own reach for one,
/// less after dark, as the server sends
/// the enemy: one on the ground keeps no watch there either. Laid a
/// few times a second over the whole field; ours are all sent, wherever they are.
fn fog_of_war(
    time: Res<Time<Real>>,
    clock: Option<Res<crate::world::clock::Clock>>,
    sky: Option<Res<mmorpg_net::dim2::Sky>>,
    order: Res<Order>,
    soldiers: Query<(&Soldier, &Transform, &Health), (With<Dressed>, Without<Downed>)>,
    fog: Option<ResMut<Fog>>,
    mut images: ResMut<Assets<Image>>,
    mut since: Local<f32>,
    mut lit: Local<Vec<u8>>,
) {
    *since += time.delta_secs();
    if *since < FOG_EVERY {
        return;
    }
    *since = 0.0;
    let (Some(mut fog), Some(tally), Some(roll)) = (fog, order.tally, order.roll.as_ref()) else {
        return;
    };
    let reach = mmorpg_net::view::FIELD_REACH;
    let cells = (2.0 * reach / FOG_CELL) as usize;
    let origin = roll.field - Vec2::splat(reach);
    let dusk = clock.map_or(1.0, |clock| {
        let weather = mmorpg_net::dim2::Sky::over(sky.as_deref(), clock.0);
        rareicon_world::rule::sight_share(clock.0.clock())
            * rareicon_world::weather::sight_share_at(weather, clock.0)
    });
    let eyes = soldiers
        .iter()
        .filter(|(soldier, _, health)| soldier.side == tally.side && !health.is_dead())
        .map(|(soldier, at, _)| {
            let reach = array::reach_of(soldier.squad) * dusk;
            (at.translation.truncate(), reach)
        });
    lit_round(eyes, origin, cells, &mut lit);
    let side = cells as u32;
    let fits = images
        .get(&fog.image)
        .is_some_and(|image| image.size() == UVec2::splat(side));
    if !fits {
        fog.image = images.add(fog_image(side, side, lit.clone()));
    } else if let Some(mut image) = images.get_mut(&fog.image) {
        image.data = Some(lit.clone());
    }
    if fog.origin != origin {
        fog.origin = origin;
    }
}

/// Out of a war, nothing is fogged.
fn lift_fog(fog: Option<ResMut<Fog>>, mut images: ResMut<Assets<Image>>) {
    if let Some(mut fog) = fog {
        fog.image = images.add(fog_image(1, 1, vec![u8::MAX]));
    }
}

fn fold(
    overlay: Query<
        Entity,
        Or<(
            With<DragBox>,
            With<TallyLine>,
            With<panel::Panel>,
            With<Rings>,
        )>,
    >,
    mut order: ResMut<Order>,
    mut marks: ResMut<Marks>,
    mut outlines: ResMut<Outlines>,
    mut map: ResMut<WorldMap>,
    mut pan: ResMut<Pan>,
    mut commands: Commands,
) {
    for entity in &overlay {
        commands.entity(entity).despawn();
    }
    // Only the war moves the view off the player; left, it would carry the
    // camera and every streamer into the next game.
    pan.0 = Vec2::ZERO;
    *order = Order::default();
    *marks = Marks::default();
    outlines.clear();
    map.open = false;
}

/// A soldier turned toward the enemy from the moment it is drawn: one that has
/// not walked yet has no way it was going to be turned by.
fn square_up(mut soldiers: Query<(&Soldier, &mut Facing), Added<Facing>>) {
    for (soldier, mut facing) in &mut soldiers {
        facing.set_if_neq(Facing::along(array::faces(soldier.side), *facing));
    }
}

/// Everything of a frame that goes by which of the bodies are ours: what the
/// cursor can reach, who is left of a selection, and what is marked.
fn survey(
    time: Res<Time<Real>>,
    soldiers: Query<(Entity, &Soldier, &Transform, &Health), With<Dressed>>,
    figures: Figures,
    mut order: ResMut<Order>,
    mut marks: ResMut<Marks>,
    mut outlines: ResMut<Outlines>,
    cues: Option<Res<crate::ui::options::WarCues>>,
    mut standing: Local<HashMap<u8, bool>>,
    mut middles: Local<HashMap<u8, (Vec2, f32)>>,
) {
    let order = &mut *order;
    let side = order.tally.map(|tally| tally.side);
    let art = crate::iso::art_pixel().unwrap_or(1.0);
    order.seen.clear();
    order.foes.clear();
    order.fallen.clear();
    standing.clear();
    middles.clear();
    marks.clear();
    outlines.clear();
    let reach = art * CLICK_REACH;
    let pointed = order.cursor.filter(|_| order.drag.is_none());
    let mut foes_near: Vec<(u8, Rect)> = Vec::new();
    let mut picked = [false; 256];
    for squad in order.named() {
        picked[usize::from(squad)] = true;
    }
    for (body, soldier, drawn, health) in &soldiers {
        let at = drawn.translation.truncate();
        let ours = Some(soldier.side) == side;
        let general = array::general_numbered(soldier.squad).is_some();
        if ours && !general {
            let alive = standing.entry(soldier.squad).or_default();
            *alive |= !health.is_dead();
            if !health.is_dead() {
                let (sum, count) = middles.entry(soldier.squad).or_default();
                *sum += at;
                *count += 1.0;
            }
        }
        if health.is_dead() {
            if !ours {
                order.fallen.push(soldier.squad);
            }
            continue;
        }
        let scene = crate::iso::on_the_ground(at);
        if side.is_some() {
            marks.underfoot(scene, ours, ours && order.running(soldier.squad));
        }
        if !ours {
            if side.is_some() {
                outlines.mark(body, Outline::Enemy);
                order.foes.push((soldier.squad, at));
                // Only one near the cursor is asked for its figure.
                if let Some(cursor) = pointed
                    && let Some(feet) = crate::iso::scene_to_window(scene, 0.0)
                    && feet.distance(cursor) <= hover::NEAR_FEET * art
                    && let Some(figure) = figures.drawn(body)
                {
                    foes_near.push((soldier.squad, figure));
                }
            }
            continue;
        }
        if let Some(feet) = crate::iso::scene_to_window(scene, 0.0) {
            order.seen.push(Seen {
                body,
                squad: soldier.squad,
                at,
                // A point at the feet until its card is dealt: still there to
                // be counted and clicked near.
                figure: figures
                    .drawn(body)
                    .unwrap_or(Rect::from_center_size(feet, Vec2::ZERO)),
            });
        }
        let acted_for =
            order.acting.is_some() && array::general_numbered(soldier.squad) == order.acting;
        if picked[usize::from(soldier.squad)] || acted_for {
            outlines.mark(body, Outline::Chosen);
            marks.chosen(scene);
        }
    }

    let bodies = order.seen.iter().map(|one| (one.squad, one.figure));
    let hover = pointed.and_then(|at| under(at, bodies, reach));
    order.hover = hover;
    order.foe_under = pointed.and_then(|at| under(at, foes_near.into_iter(), reach));
    let outlined = cues.is_none_or(|cues| cues.outline);
    if let Some(hover) = hover.filter(|squad| outlined && !order.chosen.contains(squad)) {
        for one in order.seen.iter().filter(|one| one.squad == hover) {
            outlines.mark(one.body, Outline::Hover);
        }
    }

    for squad in standing.keys() {
        if !order.ours.contains(squad) {
            order.ours.push(*squad);
            order.ours.sort_unstable();
        }
    }
    lose_the_dead(&mut order.chosen, &standing);
    lose_the_dead(&mut order.ours, &standing);
    for group in &mut order.groups {
        lose_the_dead(group, &standing);
    }

    let seconds = time.delta_secs();
    remember(&mut order.last_seen, &order.foes, &order.fallen, seconds);
    for (at, ago) in order.last_seen.values() {
        if *ago > 0.0 {
            marks.last_seen(crate::iso::on_the_ground(*at), 1.0 - ago / REMEMBERED_FOR);
        }
    }
    order.landings.retain_mut(|landing| {
        landing.left -= seconds;
        landing.left > 0.0
    });
    for landing in &order.landings {
        let scene = crate::iso::on_the_ground(landing.at);
        marks.lay(scene, landing.left / LANDS_FOR);
    }

    order.squads_at.clear();
    let squads = middles
        .iter()
        .map(|(squad, (sum, count))| (*squad, *sum / *count));
    order.squads_at.extend(squads);
    order.walk_roads(seconds);
    for squad in order.roads_shown() {
        let (Some(road), Some(at)) = (order.roads.get(&squad), order.squads_at.get(&squad)) else {
            continue;
        };
        let share = road.fading.map_or(1.0, |left| left / LANDS_FOR);
        let mut from = *at;
        for stop in &road.stops {
            let to = match stop {
                Stop::At(to) => *to,
                Stop::Foe(foe) => match order.last_seen.get(foe) {
                    Some((to, _)) => *to,
                    None => continue,
                },
            };
            lay_road(&mut marks, from, to, share);
            from = to;
        }
    }
}

fn set_shown(node: &mut Node, at: Option<Vec2>) {
    let display = if at.is_some() {
        Display::Flex
    } else {
        Display::None
    };
    if node.display != display {
        node.display = display;
    }
    if let Some(at) = at {
        let (left, top) = (Val::Px(at.x), Val::Px(at.y));
        if node.left != left {
            node.left = left;
        }
        if node.top != top {
            node.top = top;
        }
    }
}

fn draw(
    order: Res<Order>,
    scale: Res<UiScale>,
    map: Res<WorldMap>,
    i18n: Res<I18n>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut boxes: Query<&mut Node, With<DragBox>>,
    mut lines: Query<&mut Text, With<TallyLine>>,
) {
    let cursor = windows.single().ok().and_then(Window::cursor_position);
    for mut node in &mut boxes {
        let rect = order
            .drag
            .filter(|_| !map.shown())
            .zip(cursor)
            .map(|(from, to)| Rect::from_corners(from / scale.0, to / scale.0));
        set_shown(&mut node, rect.map(|rect| rect.min));
        if let Some(rect) = rect {
            let (width, height) = (Val::Px(rect.width()), Val::Px(rect.height()));
            if node.width != width {
                node.width = width;
            }
            if node.height != height {
                node.height = height;
            }
        }
    }

    let said = match order.tally {
        Some(WarTally {
            won: Some(true), ..
        }) => i18n.get(war::WON).to_string(),
        Some(WarTally {
            won: Some(false), ..
        }) => i18n.get(war::LOST).to_string(),
        Some(_) => {
            let general = order.up().find(|one| Some(one.nth) == order.acting);
            let led = match general {
                Some(general) => i18n.fmt(war::LEADING, &[("name", &general.name)]),
                None => i18n.get(war::NO_GENERAL).to_string(),
            };
            let shape = match order.shape {
                Shape::Line => i18n.get(war::LINE),
                Shape::Column => i18n.get(war::COLUMN),
                Shape::Wedge => i18n.get(war::WEDGE),
            };
            let shape = match (order.charging, &order.drawing) {
                (_, Some(drawing)) => {
                    let hint = match drawing.kind {
                        mmorpg_net::dim2::BeatKind::Patrol => war::DRAWING_PATROL,
                        mmorpg_net::dim2::BeatKind::Border => war::DRAWING_BORDER,
                        mmorpg_net::dim2::BeatKind::Route => war::DRAWING_ROUTE,
                    };
                    format!("{shape} / {}", i18n.get(hint))
                }
                (true, None) => format!("{shape} / {}", i18n.get(war::CHARGING)),
                (false, None) => shape.to_string(),
            };
            let led = match order.routed() {
                0 => led,
                routed => format!("{led} / {}", i18n.fmt(war::ROUTED, &[("count", &routed)])),
            };
            match order.stance() {
                Some(SquadStance::Aggressive) => {
                    format!("{led} / {shape} / {}", i18n.get(war::AGGRESSIVE))
                }
                Some(SquadStance::Guarding) => {
                    format!("{led} / {shape} / {}", i18n.get(war::GUARDING))
                }
                Some(SquadStance::Defensive) => {
                    format!("{led} / {shape} / {}", i18n.get(war::DEFENSIVE))
                }
                None => format!("{led} / {shape}"),
            }
        }
        None => String::new(),
    };
    for mut line in &mut lines {
        if line.0 != said {
            line.0.clone_from(&said);
        }
    }
}

pub struct NetWarPlugin;

impl Plugin for NetWarPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(WarMarksPlugin)
            .init_resource::<Order>()
            .init_resource::<reports::Reports>()
            .add_systems(
                PreUpdate,
                // After `escape` has seen the map up, or the Escape that shuts
                // it would open the options too.
                command
                    .after(InputSystems)
                    .after(crate::ui::options::hush)
                    .run_if(resource_exists::<WarSim>),
            )
            .init_resource::<minimap::Minimap>()
            .add_systems(
                PreUpdate,
                minimap::press
                    .after(InputSystems)
                    .before(command)
                    .run_if(resource_exists::<WarSim>),
            )
            .add_systems(
                PreUpdate,
                kin::double_click
                    .after(command)
                    .run_if(resource_exists::<WarSim>),
            )
            .add_systems(
                Update,
                steady
                    .after(crate::GameSet::Movement)
                    .before(crate::GameSet::Camera)
                    .run_if(resource_exists::<WarSim>),
            )
            .add_systems(
                Update,
                (
                    (fold, lift_fog).run_if(resource_removed::<WarSim>),
                    (raise, panel::raise, banners::raise).run_if(resource_added::<WarSim>),
                    (
                        hear,
                        beats::hear,
                        square_up,
                        survey,
                        lay,
                        draw,
                        panel::press,
                        panel::show,
                        banners::show,
                    )
                        .chain()
                        .run_if(resource_exists::<WarSim>),
                    fog_of_war.run_if(resource_exists::<WarSim>),
                )
                    .chain()
                    .after(crate::GameSet::Camera),
            )
            .add_systems(
                Update,
                (
                    badges::fold.run_if(resource_removed::<WarSim>),
                    badges::raise.run_if(resource_added::<WarSim>),
                    badges::show.after(survey).run_if(resource_exists::<WarSim>),
                    hover::fold.run_if(resource_removed::<WarSim>),
                    hover::raise.run_if(resource_added::<WarSim>),
                    hover::show.after(survey).run_if(resource_exists::<WarSim>),
                    preview::show
                        .after(survey)
                        .before(lay)
                        .run_if(resource_exists::<WarSim>),
                    minimap::fold.run_if(resource_removed::<WarSim>),
                    minimap::raise.run_if(resource_added::<WarSim>),
                    (minimap::keep_baked, minimap::show.after(survey))
                        .run_if(resource_exists::<WarSim>),
                    beats::show
                        .after(survey)
                        .before(lay)
                        .run_if(resource_exists::<WarSim>),
                    reports::fold.run_if(resource_removed::<WarSim>),
                    reports::raise.run_if(resource_added::<WarSim>),
                    reports::show
                        .after(survey)
                        .before(lay)
                        .run_if(resource_exists::<WarSim>),
                )
                    .after(crate::GameSet::Camera),
            )
            .add_systems(
                Update,
                (
                    overview::fold.run_if(resource_removed::<WarSim>),
                    overview::raise.run_if(resource_added::<WarSim>),
                    overview::show
                        .after(survey)
                        .run_if(resource_exists::<WarSim>),
                    loading::fold.run_if(resource_removed::<WarSim>),
                    loading::raise.run_if(resource_added::<WarSim>),
                    loading::show
                        .after(survey)
                        .run_if(resource_exists::<loading::Readying>),
                    (emerge::mark, emerge::fade)
                        .chain()
                        .run_if(resource_exists::<WarSim>),
                ),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_squad_the_roll_says_is_running_is_known_for_one() {
        use mmorpg_net::dim2::SquadRoll;
        let squad = |squad, standing, broken| SquadRoll {
            squad,
            at: Vec2::ZERO,
            standing,
            stance: SquadStance::Aggressive,
            broken,
            doing: mmorpg_net::dim2::SquadDoing::Stand,
            road: Vec::new(),
        };
        let mut order = with_generals();
        let mut roll = order.roll.clone().unwrap();
        roll.squads = vec![squad(0, 5, false), squad(1, 3, true), squad(2, 0, true)];
        order.heard(roll);
        assert!(!order.running(0));
        assert!(order.running(1));
        assert!(
            !order.running(2),
            "a squad all down is not running anywhere"
        );
        assert_eq!(order.routed(), 1);
    }

    #[test]
    fn an_enemy_gone_out_of_sight_is_remembered_where_it_was_then_forgotten() {
        let mut last = HashMap::default();
        remember(
            &mut last,
            &[(3, Vec2::new(0.0, 0.0)), (3, Vec2::new(10.0, 0.0))],
            &[],
            0.1,
        );
        assert_eq!(last.get(&3), Some(&(Vec2::new(5.0, 0.0), 0.0)));
        remember(&mut last, &[], &[], 10.0);
        assert_eq!(last.get(&3), Some(&(Vec2::new(5.0, 0.0), 10.0)));
        remember(&mut last, &[(3, Vec2::new(90.0, 0.0))], &[], 0.1);
        assert_eq!(
            last.get(&3),
            Some(&(Vec2::new(90.0, 0.0), 0.0)),
            "seen again"
        );
        remember(&mut last, &[], &[], REMEMBERED_FOR);
        assert!(last.is_empty(), "never forgotten");
        remember(&mut last, &[(4, Vec2::ZERO)], &[], 0.1);
        remember(&mut last, &[], &[4], 0.1);
        assert!(last.is_empty(), "a squad seen dead was remembered as gone");
    }

    #[test]
    fn the_fog_is_lit_within_sight_of_ours_and_dark_past_it() {
        let reach = 96.0;
        let cells = 32;
        let mut lit = Vec::new();
        let eye = Vec2::new(16.0, 16.0) * FOG_CELL;
        lit_round(std::iter::once((eye, reach)), Vec2::ZERO, cells, &mut lit);
        let at = |cell: Vec2| lit[cell.y as usize * cells + cell.x as usize];
        let edge = reach / FOG_CELL;
        assert_eq!(at(Vec2::new(16.0, 16.0)), u8::MAX);
        assert_eq!(at(Vec2::new(16.0 + edge - FADES - 1.0, 16.0)), u8::MAX);
        let fading = at(Vec2::new(16.0 + edge - 1.0, 16.0));
        assert!(
            fading > 0 && fading < u8::MAX,
            "no fade at the edge: {fading}"
        );
        assert_eq!(at(Vec2::new(16.0 + edge + 1.0, 16.0)), 0);
        lit_round(
            std::iter::once((Vec2::splat(-1.0e6), reach)),
            Vec2::ZERO,
            cells,
            &mut lit,
        );
        assert!(
            lit.iter().all(|cell| *cell == 0),
            "an eye off the grid lit it"
        );
        let far = Vec2::new(4.0, 4.0) * FOG_CELL;
        let further = reach * 2.0;
        lit_round(
            [(eye, reach), (far, further)].into_iter(),
            Vec2::ZERO,
            cells,
            &mut lit,
        );
        let past = far / FOG_CELL + Vec2::new(edge, 0.0);
        assert_eq!(
            lit[past.y as usize * cells + past.x as usize],
            u8::MAX,
            "an eye that sees further lit no further"
        );
    }

    #[test]
    fn one_of_ours_on_the_ground_lights_no_fog() {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<Assets<Image>>()
            .add_systems(Update, fog_of_war);
        let mut order = with_generals();
        order.tally = Some(WarTally {
            side: 0,
            ours: 2,
            theirs: 0,
            won: None,
        });
        let field = order.roll.as_ref().unwrap().field;
        app.insert_resource(order).insert_resource(Fog {
            image: Handle::default(),
            origin: Vec2::ZERO,
        });
        let (down, up) = (field, field + Vec2::new(1000.0, 0.0));
        let body = |at: Vec2| {
            (
                Soldier { side: 0, squad: 0 },
                Transform::from_translation(at.extend(0.0)),
                Health::full(100),
                Dressed,
            )
        };
        app.world_mut()
            .spawn((body(down), Downed::at(Default::default())));
        app.world_mut().spawn(body(up));
        let mut time = app.world_mut().resource_mut::<Time<Real>>();
        // The first only starts the clock.
        time.update_with_duration(std::time::Duration::ZERO);
        time.update_with_duration(std::time::Duration::from_secs(1));
        app.update();

        let world = app.world();
        let fog = world.resource::<Fog>();
        let lit = world
            .resource::<Assets<Image>>()
            .get(&fog.image)
            .and_then(|image| image.data.clone())
            .expect("no fog was laid");
        let cells = (2.0 * mmorpg_net::view::FIELD_REACH / FOG_CELL) as usize;
        let at = |place: Vec2| {
            let cell = ((place - fog.origin) / FOG_CELL).floor();
            lit[cell.y as usize * cells + cell.x as usize]
        };
        assert_eq!(at(up), u8::MAX, "one of ours on their feet lit nothing");
        assert_eq!(at(down), 0, "one of ours on the ground kept watch");
    }

    #[test]
    fn the_fog_closes_in_after_dark_and_in_a_fog() {
        use rareicon_world::weather::{Sky, Weather};
        let reach = array::reach_of(0);
        // How lit the fog is `away` east of one of ours, at `days` under `weather`.
        let lit_at = |days: f64, weather: Weather, away: f32| {
            let mut app = App::new();
            app.init_resource::<Time<Real>>()
                .init_resource::<Assets<Image>>()
                .insert_resource(crate::world::clock::Clock(
                    rareicon_world::WorldTime::from_days(days),
                ))
                .insert_resource(mmorpg_net::dim2::Sky(Sky::Held(weather)))
                .add_systems(Update, fog_of_war);
            let mut order = with_generals();
            order.tally = Some(WarTally {
                side: 0,
                ours: 1,
                theirs: 0,
                won: None,
            });
            let field = order.roll.as_ref().unwrap().field;
            app.insert_resource(order).insert_resource(Fog {
                image: Handle::default(),
                origin: Vec2::ZERO,
            });
            app.world_mut().spawn((
                Soldier { side: 0, squad: 0 },
                Transform::from_translation(field.extend(0.0)),
                Health::full(100),
                Dressed,
            ));
            let mut time = app.world_mut().resource_mut::<Time<Real>>();
            time.update_with_duration(std::time::Duration::ZERO);
            time.update_with_duration(std::time::Duration::from_secs(1));
            app.update();
            let world = app.world();
            let fog = world.resource::<Fog>();
            let lit = world
                .resource::<Assets<Image>>()
                .get(&fog.image)
                .and_then(|image| image.data.clone())
                .expect("no fog was laid");
            let cells = (2.0 * mmorpg_net::view::FIELD_REACH / FOG_CELL) as usize;
            let cell = ((field + Vec2::X * away - fog.origin) / FOG_CELL).floor();
            lit[cell.y as usize * cells + cell.x as usize]
        };
        let shares = [
            (3.0, Weather::Clear, rareicon_world::rule::sight_share(0.0)),
            (
                3.5,
                Weather::Fog,
                rareicon_world::weather::sight_share_at(
                    Weather::Fog,
                    rareicon_world::WorldTime::from_days(3.5),
                ),
            ),
        ];
        for (days, weather, share) in shares {
            assert!(share < 1.0);
            let inside = reach * share - 3.0 * FOG_CELL;
            let past = reach * share + FOG_CELL;
            assert_eq!(lit_at(3.5, Weather::Clear, past), u8::MAX);
            assert_eq!(
                lit_at(days, weather, inside),
                u8::MAX,
                "{weather:?} at {days} hid what is in reach"
            );
            assert_eq!(
                lit_at(days, weather, past),
                0,
                "{weather:?} at {days} lit as far as a clear noon"
            );
        }
    }

    /// A soldier as it is drawn, in art pixels: how wide, and how tall.
    const FIGURE: Vec2 = Vec2::new(16.0, 30.0);

    fn figure(feet: Vec2, art: f32) -> Rect {
        let size = FIGURE * art;
        Rect::new(
            feet.x - size.x / 2.0,
            feet.y - size.y,
            feet.x + size.x / 2.0,
            feet.y,
        )
    }

    fn rect(from: Vec2, to: Vec2) -> Rect {
        Rect::from_corners(from, to)
    }

    fn body(squad: u8, feet: Vec2) -> (u8, Rect) {
        (squad, figure(feet, 1.0))
    }

    fn seen(squad: u8, feet: Vec2) -> Seen {
        Seen {
            body: Entity::PLACEHOLDER,
            squad,
            at: feet,
            figure: figure(feet, 1.0),
        }
    }

    const REACH: f32 = CLICK_REACH;

    #[test]
    fn a_drag_takes_every_squad_it_touches() {
        let soldiers = [
            body(2, Vec2::new(10.0, 40.0)),
            body(2, Vec2::new(20.0, 40.0)),
            body(0, Vec2::new(30.0, 40.0)),
            body(5, Vec2::new(300.0, 300.0)),
        ];
        let taken = chosen(
            rect(Vec2::ZERO, Vec2::splat(50.0)),
            soldiers.iter().copied(),
            REACH,
        );
        assert_eq!(taken, vec![0, 2]);
    }

    #[test]
    fn a_drag_over_a_soldier_s_head_catches_it() {
        let feet = Vec2::new(100.0, 100.0);
        let over_the_head = rect(Vec2::new(80.0, 60.0), Vec2::new(120.0, 80.0));
        assert!(!over_the_head.contains(feet));
        assert_eq!(
            chosen(over_the_head, [body(1, feet)].into_iter(), REACH),
            vec![1],
        );
        let past_it = rect(Vec2::new(80.0, 30.0), Vec2::new(120.0, 60.0));
        assert_eq!(
            chosen(past_it, [body(1, feet)].into_iter(), REACH),
            Vec::<u8>::new()
        );
    }

    #[test]
    fn a_click_takes_the_nearest_squad_or_none() {
        let soldiers = [
            body(1, Vec2::new(100.0, 100.0)),
            body(3, Vec2::new(130.0, 100.0)),
        ];
        let at = |spot: Vec2| chosen(rect(spot, spot), soldiers.iter().copied(), REACH);
        assert_eq!(at(Vec2::new(125.0, 90.0)), vec![3]);
        assert_eq!(at(Vec2::new(500.0, 500.0)), Vec::<u8>::new());
    }

    #[test]
    fn a_click_near_a_figure_is_forgiven_and_goes_by_the_zoom() {
        let feet = Vec2::new(100.0, 100.0);
        let beside = Vec2::new(100.0 + 8.0 + CLICK_REACH - 1.0, 90.0);
        let one = [body(4, feet)];
        assert_eq!(under(beside, one.iter().copied(), REACH), Some(4));
        let further = beside + Vec2::X * 3.0;
        assert_eq!(under(further, one.iter().copied(), REACH), None);
        let zoomed = [(4, figure(feet, 2.0))];
        let at_zoom = feet + Vec2::X * (FIGURE.x + CLICK_REACH * 2.0 - 1.0);
        assert_eq!(
            under(at_zoom, zoomed.iter().copied(), CLICK_REACH * 2.0),
            Some(4)
        );
    }

    #[test]
    fn inside_two_figures_the_nearer_middle_has_the_click() {
        let soldiers = [
            body(1, Vec2::new(100.0, 100.0)),
            body(2, Vec2::new(106.0, 100.0)),
        ];
        let at = Vec2::new(105.0, 85.0);
        assert_eq!(under(at, soldiers.iter().copied(), REACH), Some(2));
    }

    #[test]
    fn a_large_body_is_taken_anywhere_it_is_drawn() {
        let dragon = (7, Rect::new(100.0, 0.0, 300.0, 160.0));
        let soldier = body(1, Vec2::new(90.0, 160.0));
        let bodies = [dragon, soldier];
        let far_wing = Vec2::new(290.0, 20.0);
        assert_eq!(under(far_wing, bodies.iter().copied(), REACH), Some(7));
        let over_its_back = rect(Vec2::new(200.0, 10.0), Vec2::new(250.0, 40.0));
        assert_eq!(
            chosen(over_its_back, bodies.iter().copied(), REACH),
            vec![7]
        );
    }

    fn with_army() -> Order {
        Order {
            seen: vec![
                seen(0, Vec2::new(100.0, 100.0)),
                seen(1, Vec2::new(200.0, 100.0)),
                seen(2, Vec2::new(300.0, 100.0)),
            ],
            ours: vec![0, 1, 2],
            ..default()
        }
    }

    fn click(order: &mut Order, at: Vec2) {
        order.picked(rect(at, at), REACH);
    }

    #[test]
    fn a_plain_click_replaces_and_on_empty_ground_clears() {
        let mut order = with_army();
        click(&mut order, Vec2::new(100.0, 90.0));
        assert_eq!(order.chosen, vec![0]);
        click(&mut order, Vec2::new(200.0, 90.0));
        assert_eq!(order.chosen, vec![1]);
        click(&mut order, Vec2::new(150.0, 400.0));
        assert_eq!(order.chosen, Vec::<u8>::new());
    }

    #[test]
    fn shift_adds_a_squad_and_takes_it_away_again() {
        let mut order = with_army();
        click(&mut order, Vec2::new(100.0, 90.0));
        order.held.insert(KeyCode::ShiftLeft);
        click(&mut order, Vec2::new(300.0, 90.0));
        assert_eq!(order.chosen, vec![0, 2]);
        click(&mut order, Vec2::new(100.0, 90.0));
        assert_eq!(order.chosen, vec![2]);
        click(&mut order, Vec2::new(150.0, 400.0));
        assert_eq!(order.chosen, vec![2], "shift on nothing cleared it");
    }

    #[test]
    fn a_shift_drag_adds_what_is_new_and_takes_away_only_what_is_all_old() {
        assert_eq!(toggled(&[1, 2], &[2, 3]), vec![1, 2, 3]);
        assert_eq!(toggled(&[1, 2, 3], &[2, 3]), vec![1]);
    }

    #[test]
    fn the_key_for_the_whole_army_takes_every_squad_seen() {
        let mut order = with_army();
        order.pressed(WHOLE_ARMY);
        assert_eq!(order.chosen, vec![0, 1, 2]);
    }

    #[test]
    fn a_group_is_kept_and_recalled_and_an_empty_one_changes_nothing() {
        let mut order = with_army();
        order.chosen = vec![0, 2];
        order.held.insert(KeyCode::ControlLeft);
        order.pressed(KeyCode::Digit3);
        assert_eq!(order.chosen, vec![0, 2], "keeping changed the selection");
        order.held.clear();
        order.chosen = vec![1];
        order.pressed(KeyCode::Digit3);
        assert_eq!(order.chosen, vec![0, 2]);
        order.pressed(KeyCode::Digit7);
        assert_eq!(order.chosen, vec![0, 2]);
    }

    #[test]
    fn shift_and_a_digit_adds_the_group() {
        let mut order = with_army();
        order.groups[2] = vec![2];
        order.chosen = vec![0];
        order.held.insert(KeyCode::ShiftRight);
        order.pressed(KeyCode::Digit2);
        assert_eq!(order.chosen, vec![0, 2]);
    }

    #[test]
    fn a_squad_all_dead_leaves_a_selection_and_one_out_of_sight_does_not() {
        let standing: HashMap<u8, bool> = [(0, true), (1, false)].into_iter().collect();
        let mut chosen = vec![0, 1, 2];
        lose_the_dead(&mut chosen, &standing);
        assert_eq!(chosen, vec![0, 2]);
    }

    #[test]
    fn an_order_marks_where_it_lands_and_each_squad_s_place() {
        let mut order = with_army();
        order.chosen = vec![0, 1];
        let to = Vec2::new(150.0, 400.0);
        order.landed(to, None);
        assert_eq!(order.landings.len(), 3);
        assert_eq!(order.landings[0].at, to);
        let gap = order.landings[1].at.distance(order.landings[2].at);
        assert!((gap - array::lining().across).abs() < 0.01);
    }

    #[test]
    fn a_march_told_which_way_to_face_marks_its_line_across_that_way() {
        let mut order = with_army();
        order.chosen = vec![0, 1];
        order.landed(Vec2::new(150.0, 400.0), Some(Vec2::Y));
        let (one, other) = (order.landings[1].at, order.landings[2].at);
        assert!((one.y - other.y).abs() < 0.01, "{one} and {other}");
        assert!((one.x - other.x).abs() > array::lining().across - 0.01);
    }

    fn march_of(squads: Vec<u8>, to: Vec2, queued: bool) -> March {
        March {
            squads,
            to,
            queued,
            shape: Shape::Line,
            facing: None,
            engages: false,
            foe: None,
        }
    }

    fn stops(order: &Order, squad: u8) -> Vec<Stop> {
        order
            .roads
            .get(&squad)
            .map_or(Vec::new(), |road| road.stops.clone())
    }

    #[test]
    fn a_march_lays_each_squad_a_road_to_its_place_and_a_queued_one_goes_on_from_it() {
        let mut order = with_army();
        let to = Vec2::new(200.0, 600.0);
        order.sent_off(&march_of(vec![0, 1], to, false));
        let (Stop::At(one), Stop::At(other)) = (stops(&order, 0)[0], stops(&order, 1)[0]) else {
            panic!("a march laid no place");
        };
        assert!((one.distance(other) - array::lining().across).abs() < 0.01);
        assert!(
            one.distance(to) < array::lining().across
                && other.distance(to) < array::lining().across
        );
        order.sent_off(&march_of(vec![0, 1], Vec2::new(200.0, 900.0), true));
        assert_eq!(stops(&order, 0).len(), 2);
        order.sent_off(&march_of(vec![0], Vec2::new(0.0, 0.0), false));
        assert_eq!(stops(&order, 0), vec![Stop::At(Vec2::ZERO)]);
        assert_eq!(
            stops(&order, 1).len(),
            2,
            "a march for another moved this one's"
        );
    }

    #[test]
    fn a_queued_march_for_a_squad_on_none_goes_at_once() {
        let mut order = with_army();
        order.sent_off(&march_of(vec![2], Vec2::new(0.0, 500.0), true));
        assert_eq!(stops(&order, 2), vec![Stop::At(Vec2::new(0.0, 500.0))]);
    }

    #[test]
    fn a_queued_march_goes_on_from_each_road_there_is_whoever_else_is_named() {
        let mut order = with_army();
        order.sent_off(&march_of(vec![0], Vec2::new(100.0, 500.0), false));
        order.roads.insert(
            1,
            Road {
                stops: vec![Stop::Foe(4)],
                fading: None,
            },
        );
        order.sent_off(&march_of(vec![0, 1, 2], Vec2::new(200.0, 900.0), true));
        assert_eq!(stops(&order, 0).len(), 2);
        assert_eq!(stops(&order, 1)[..1], [Stop::Foe(4)]);
        assert_eq!(stops(&order, 1).len(), 2, "a foe out of sight was let go");
        assert_eq!(stops(&order, 2).len(), 1);
    }

    #[test]
    fn a_queued_march_after_a_short_one_goes_on_from_the_short_stop() {
        let mut order = with_army();
        let short = Vec2::new(100.0, 100.0 + array::marching().shortest / 2.0);
        order.sent_off(&march_of(vec![0], short, false));
        order.sent_off(&march_of(vec![0], Vec2::new(100.0, 900.0), true));
        assert_eq!(
            stops(&order, 0),
            vec![Stop::At(short), Stop::At(Vec2::new(100.0, 900.0))]
        );
    }

    #[test]
    fn a_road_holds_no_more_marches_than_the_server_does() {
        let mut order = with_army();
        for nth in 0..array::marching().queue + 4 {
            let to = Vec2::new(0.0, 100.0 * nth as f32 + 500.0);
            order.sent_off(&march_of(vec![0], to, nth > 0));
        }
        assert_eq!(stops(&order, 0).len(), array::marching().queue + 1);
    }

    #[test]
    fn a_road_passes_each_stop_got_to_and_fades_at_its_end() {
        let mut order = with_army();
        let (first, last) = (Vec2::new(100.0, 500.0), Vec2::new(100.0, 900.0));
        order.sent_off(&march_of(vec![0], first, false));
        order.sent_off(&march_of(vec![0], last, true));
        order.squads_at.insert(0, Vec2::new(100.0, 300.0));
        order.walk_roads(0.1);
        assert_eq!(stops(&order, 0).len(), 2);
        order.squads_at.insert(0, first + Vec2::new(40.0, 60.0));
        order.walk_roads(0.1);
        assert_eq!(
            stops(&order, 0),
            vec![Stop::At(last)],
            "past it and on the way"
        );
        order.squads_at.insert(0, last);
        order.walk_roads(0.1);
        assert!(order.roads[&0].fading.is_some());
        order.walk_roads(LANDS_FOR);
        assert!(
            !order.roads.contains_key(&0),
            "a road at its end never went"
        );
    }

    #[test]
    fn a_word_ends_a_road_a_stance_leaves_it_and_an_attack_goes_at_the_foe() {
        let mut order = with_army();
        order.sent_off(&march_of(vec![0, 1], Vec2::new(200.0, 600.0), false));
        let word = |squads: Vec<u8>, word| WarOrder { squads, word };
        order.told(&word(vec![0, 1], WarWord::Stance(SquadStance::Defensive)));
        assert_eq!(stops(&order, 0).len(), 1);
        order.told(&word(vec![0], WarWord::Hold));
        assert!(stops(&order, 0).is_empty());
        order.told(&word(vec![1], WarWord::Attack(4)));
        assert_eq!(stops(&order, 1), vec![Stop::Foe(4)]);
        order.last_seen.insert(4, (Vec2::ZERO, 0.0));
        order.walk_roads(0.1);
        assert_eq!(stops(&order, 1), vec![Stop::Foe(4)]);
        order.last_seen.clear();
        order.walk_roads(0.1);
        assert!(
            !order.roads.contains_key(&1),
            "a foe forgotten was still gone at"
        );
    }

    #[test]
    fn the_roads_drawn_are_the_chosen_and_every_one_under_shift() {
        let mut order = with_army();
        order.chosen = vec![1];
        assert_eq!(order.roads_shown(), vec![1]);
        order.held.insert(KeyCode::ShiftLeft);
        assert_eq!(order.roads_shown(), vec![0, 1, 2]);
    }

    #[test]
    fn a_road_is_the_rolls_once_the_roll_can_have_heard_the_word() {
        let squad = |squad, road| mmorpg_net::dim2::SquadRoll {
            squad,
            at: Vec2::ZERO,
            standing: 5,
            stance: SquadStance::Aggressive,
            broken: false,
            doing: mmorpg_net::dim2::SquadDoing::March,
            road,
        };
        let mut order = with_generals();
        let mut roll = order.roll.clone().unwrap();
        let (walked, guessed) = (Vec2::new(0.0, 700.0), Vec2::new(200.0, 600.0));
        order.sent_off(&march_of(vec![0, 1], guessed, false));
        order.told(&WarOrder {
            squads: vec![2],
            word: WarWord::Attack(4),
        });
        roll.squads = vec![
            squad(0, vec![Stop::At(walked), Stop::At(walked * 2.0)]),
            squad(1, Vec::new()),
            squad(2, Vec::new()),
        ];
        order.heard(roll.clone());
        assert_ne!(stops(&order, 0)[0], Stop::At(walked), "a stale roll won");
        order.heard(roll.clone());
        assert_eq!(
            stops(&order, 0),
            vec![Stop::At(walked), Stop::At(walked * 2.0)]
        );
        assert!(
            order.roads[&1].fading.is_some(),
            "a road the server ended stayed"
        );
        assert_eq!(stops(&order, 2), vec![Stop::Foe(4)]);

        order.squads_at.insert(0, walked);
        order.walk_roads(0.1);
        order.heard(roll);
        assert_eq!(
            stops(&order, 0),
            vec![Stop::At(walked * 2.0)],
            "a stop passed came back"
        );
    }

    #[test]
    fn a_shift_click_on_an_enemy_goes_at_it_after_the_march() {
        let mut order = with_generals();
        order.chosen = vec![0];
        let first = Vec2::new(100.0, 500.0);
        order.sent_off(&march_of(vec![0], first, false));
        order.last_seen.insert(4, (Vec2::new(100.0, 900.0), 0.0));
        order.foe_under = Some(4);
        order.held.insert(KeyCode::ShiftLeft);
        let Some(Said::March(march)) = order.word_under(Vec2::new(100.0, 880.0), false) else {
            panic!("a shift click went at the enemy at once");
        };
        assert_eq!((march.queued, march.foe), (true, Some(4)));
        order.sent_off(&march);
        let on = vec![Stop::At(first), Stop::Foe(4)];
        assert_eq!(stops(&order, 0), on);

        let last = Vec2::new(100.0, 1400.0);
        order.sent_off(&march_of(vec![0], last, true));
        assert_eq!(stops(&order, 0)[2..], [Stop::At(last)]);

        order.last_seen.clear();
        order.walk_roads(0.1);
        assert_eq!(
            stops(&order, 0).len(),
            3,
            "a foe out of sight was let go early"
        );
    }

    #[test]
    fn one_squad_s_order_is_one_marker() {
        let mut order = with_army();
        order.chosen = vec![1];
        order.landed(Vec2::new(150.0, 400.0), None);
        assert_eq!(order.landings.len(), 1);
    }

    #[test]
    fn the_two_sides_are_drawn_turned_to_each_other() {
        let turned = |side| Facing::along(array::faces(side), Facing::Front);
        assert_eq!(turned(0), Facing::Right);
        assert_eq!(turned(1), Facing::Left);
    }

    pub(super) fn with_generals() -> Order {
        let general = |nth: u8, at: Vec2| GeneralRoll {
            nth,
            at,
            up: true,
            name: String::new(),
        };
        let mut order = with_army();
        order.heard(WarRoll {
            field: Vec2::new(1000.0, 0.0),
            generals: vec![
                general(0, Vec2::new(800.0, 0.0)),
                general(1, Vec2::new(900.0, 50.0)),
                general(2, Vec2::new(950.0, 0.0)),
            ],
            squads: Vec::new(),
            outposts: Vec::new(),
        });
        order
    }

    #[test]
    fn a_click_on_an_enemy_s_figure_attacks_it_though_its_feet_are_far() {
        let mut order = with_generals();
        order.foes = vec![(4, Vec2::new(0.0, -60.0))];
        order.foe_under = Some(4);
        assert_eq!(order.word_under(Vec2::ZERO, false), None, "nobody chosen");
        order.chosen = vec![0];
        assert_eq!(
            order.word_under(Vec2::ZERO, false),
            Some(Said::Word(WarOrder {
                squads: vec![0],
                word: WarWord::Attack(4),
            }))
        );
        order.foe_under = None;
        assert!(matches!(
            order.word_under(Vec2::ZERO, false),
            Some(Said::March(_))
        ));
    }

    #[test]
    fn pointing_at_an_enemy_attacks_it_and_at_the_ground_marches() {
        let mut order = with_generals();
        order.chosen = vec![0];
        order.foes = vec![(4, Vec2::new(50.0, 0.0)), (2, Vec2::new(70.0, 0.0))];
        let attack = WarOrder {
            squads: vec![0],
            word: WarWord::Attack(2),
        };
        assert_eq!(
            order.word_at(Vec2::new(66.0, 0.0), None, false),
            Some(Said::Word(attack))
        );
        let to = Vec2::new(300.0, 0.0);
        let march = March {
            squads: vec![0],
            to,
            queued: false,
            shape: Shape::Line,
            facing: None,
            engages: false,
            foe: None,
        };
        assert_eq!(
            order.word_at(to, None, false),
            Some(Said::March(march.clone()))
        );
        order.pressed(FORMATION);
        order.held.insert(KeyCode::ShiftLeft);
        let after = March {
            queued: true,
            shape: Shape::Column,
            ..march
        };
        assert_eq!(order.word_at(to, None, false), Some(Said::March(after)));
        order.pressed(FORMATION);
        let wedge = order.word_at(to, None, false);
        assert!(matches!(
            wedge,
            Some(Said::March(March {
                shape: Shape::Wedge,
                ..
            }))
        ));
        let fighting = order.word_at(to, None, true);
        assert!(matches!(
            fighting,
            Some(Said::March(March { engages: true, .. }))
        ));
    }

    #[test]
    fn with_no_general_and_nobody_chosen_pointing_says_nothing() {
        let order = Order::default();
        assert_eq!(order.word_at(Vec2::ZERO, None, false), None);
    }

    pub(super) fn commanding() -> App {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<Showing>()
            .init_resource::<Order>()
            .init_resource::<WorldMap>()
            .add_message::<KeyboardInput>()
            .add_message::<KeyboardFocusLost>()
            .add_message::<MouseButtonInput>()
            .add_systems(Update, command);
        app
    }

    fn press(app: &mut App, key_code: KeyCode) {
        let window = app.world_mut().spawn_empty().id();
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key: bevy::input::keyboard::Key::Unidentified(
                bevy::input::keyboard::NativeKey::Unidentified,
            ),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window,
        });
        app.update();
    }

    #[test]
    fn the_map_opens_and_shuts_in_a_war_though_its_keys_are_wiped() {
        let mut app = commanding();
        press(&mut app, crate::ui::map::TOGGLE);
        assert!(app.world().resource::<WorldMap>().open);
        press(&mut app, KeyCode::Escape);
        assert!(!app.world().resource::<WorldMap>().open);
    }

    #[test]
    fn the_map_stays_shut_under_the_options() {
        let mut app = commanding();
        app.world_mut().resource_mut::<Showing>().0 = true;
        press(&mut app, crate::ui::map::TOGGLE);
        assert!(!app.world().resource::<WorldMap>().open);
    }

    #[test]
    fn a_click_on_the_map_picks_nothing_under_it() {
        let mut app = commanding();
        app.world_mut().resource_mut::<Order>().cursor = Some(Vec2::ONE);
        app.world_mut().resource_mut::<WorldMap>().through = 1.0;
        let window = app.world_mut().spawn_empty().id();
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window,
        });
        app.update();
        assert_eq!(app.world().resource::<Order>().drag, None);
    }

    #[test]
    fn a_drag_s_box_is_not_drawn_over_the_map() {
        let mut app = App::new();
        app.insert_resource(Order {
            drag: Some(Vec2::splat(10.0)),
            ..default()
        })
        .insert_resource(crate::i18n::english())
        .init_resource::<UiScale>()
        .init_resource::<WorldMap>()
        .add_systems(Startup, raise)
        .add_systems(Update, draw);
        let mut window = Window::default();
        window.set_cursor_position(Some(Vec2::splat(60.0)));
        app.world_mut().spawn((window, PrimaryWindow));
        let mut display = |through: f32| {
            app.world_mut().resource_mut::<WorldMap>().through = through;
            app.update();
            let mut boxes = app.world_mut().query_filtered::<&Node, With<DragBox>>();
            boxes.single(app.world()).expect("one box").display
        };
        assert_eq!(display(0.0), Display::Flex);
        assert_eq!(display(0.1), Display::None);
    }

    #[test]
    fn the_chosen_fall_in_with_the_squad_under_the_cursor_and_not_with_themselves() {
        let mut order = with_generals();
        order.chosen = vec![1, 3];
        order.hover = Some(3);
        let fall_in = order.word_of(FALL_IN).unwrap();
        assert_eq!(fall_in.word, WarWord::FallIn(3));
        assert_eq!(fall_in.squads, vec![1]);
        order.chosen = vec![3];
        assert_eq!(order.word_of(FALL_IN), None, "a squad fell in with itself");
    }

    #[test]
    fn keys_tell_the_named_squads_to_hold_guard_and_take_a_stance() {
        let mut order = with_generals();
        order.chosen = vec![3];
        order.acting = Some(1);
        let word = |key| order.word_of(key).map(|said| said.word);
        assert_eq!(word(HOLD), Some(WarWord::Hold));
        assert_eq!(word(STOP), Some(WarWord::Stop));
        assert_eq!(word(GUARD), Some(WarWord::Guard(1)));
        assert_eq!(
            word(KeyCode::KeyC),
            Some(WarWord::Stance(SquadStance::Defensive))
        );
        assert_eq!(word(KeyCode::KeyK), None);
        assert_eq!(
            word(FALL_IN),
            None,
            "nobody under the cursor to fall in with"
        );
        order.acting = None;
        assert_eq!(order.word_of(GUARD), None, "nobody left to guard");
    }

    #[test]
    fn the_key_for_a_march_that_fights_waits_on_a_click_and_escape_lets_it_go() {
        let mut order = with_generals();
        order.pressed(CHARGE);
        assert!(order.charging);
        order.pressed(CHARGE);
        assert!(!order.charging, "pressed again it stayed");
        order.pressed(CHARGE);
        order.pressed(KeyCode::Escape);
        assert!(!order.charging);
        for key in [STOP, CHARGE] {
            assert!(
                ![KeyCode::KeyW, KeyCode::KeyA, KeyCode::KeyS, KeyCode::KeyD].contains(&key),
                "{key:?} pans the view"
            );
        }
    }

    #[test]
    fn the_stance_shown_is_what_the_named_squads_all_have() {
        use mmorpg_net::dim2::SquadRoll;
        let squad = |squad, stance| SquadRoll {
            squad,
            at: Vec2::ZERO,
            standing: 5,
            stance,
            broken: false,
            doing: mmorpg_net::dim2::SquadDoing::Stand,
            road: Vec::new(),
        };
        let mut order = with_generals();
        let mut roll = order.roll.clone().unwrap();
        roll.squads = vec![
            squad(0, SquadStance::Defensive),
            squad(1, SquadStance::Defensive),
            squad(2, SquadStance::Aggressive),
        ];
        order.heard(roll);
        order.chosen = vec![0, 1];
        assert_eq!(order.stance(), Some(SquadStance::Defensive));
        order.chosen = vec![1, 2];
        assert_eq!(order.stance(), None);
    }

    #[test]
    fn a_group_s_key_pressed_twice_quickly_looks_at_it() {
        use mmorpg_net::dim2::SquadRoll;
        let squad = |squad, at| SquadRoll {
            squad,
            at,
            standing: 5,
            stance: SquadStance::Aggressive,
            broken: false,
            doing: mmorpg_net::dim2::SquadDoing::Stand,
            road: Vec::new(),
        };
        let mut order = with_generals();
        let mut roll = order.roll.clone().unwrap();
        roll.squads = vec![
            squad(0, roll.field + Vec2::new(100.0, 0.0)),
            squad(1, roll.field + Vec2::new(300.0, 40.0)),
        ];
        order.heard(roll);
        order.groups[2] = vec![0, 1];
        let before = order.view;
        order.tapped(KeyCode::Digit2, 1.0);
        assert_eq!(order.view, before, "one press moved the view");
        order.tapped(KeyCode::Digit2, 1.0 + DOUBLE_TAP * 2.0);
        assert_eq!(order.view, before, "a slow second press moved the view");
        order.tapped(KeyCode::Digit2, 1.1 + DOUBLE_TAP * 2.0);
        assert_eq!(order.view, Vec2::new(200.0, 20.0));
        order.view = before;
        order.tapped(KeyCode::Digit3, 5.0);
        order.tapped(KeyCode::Digit2, 5.1);
        assert_eq!(order.view, before, "two keys read as a double tap");
    }

    fn fall(order: &mut Order, nth: u8) {
        let mut roll = order.roll.clone().unwrap();
        roll.generals[usize::from(nth)].up = false;
        order.heard(roll);
    }

    #[test]
    fn stepping_to_a_general_takes_their_squads_and_jumps_the_view_to_them() {
        let mut order = with_generals();
        assert_eq!(order.acting, Some(0));
        order.pressed(NEXT_GENERAL);
        assert_eq!(order.acting, Some(1));
        assert_eq!(order.chosen, array::led_by(1).collect::<Vec<u8>>());
        assert_eq!(order.view, Vec2::new(-100.0, 50.0));
        order.pressed(NEXT_GENERAL);
        order.pressed(NEXT_GENERAL);
        assert_eq!(order.acting, Some(0), "it goes round");
    }

    #[test]
    fn a_click_on_nothing_lets_every_squad_go_and_names_nobody() {
        let mut order = with_generals();
        order.acting = Some(2);
        order.chosen = vec![0, 5];
        assert_eq!(order.named(), vec![0, 5]);
        order.picked(
            Rect::from_center_size(Vec2::splat(-9999.0), Vec2::ZERO),
            1.0,
        );
        assert!(order.chosen.is_empty());
        assert!(
            order.named().is_empty(),
            "the general's squads stayed named"
        );
        assert_eq!(order.acting, Some(2), "letting go dropped the general");
    }

    #[test]
    fn a_general_gone_hands_on_to_the_next_and_leaves_the_view_alone() {
        let mut order = with_generals();
        order.view = Vec2::new(12.0, 34.0);
        order.chosen = vec![1];
        fall(&mut order, 0);
        assert_eq!(order.acting, Some(1));
        assert_eq!(order.view, Vec2::new(12.0, 34.0));
        assert_eq!(order.chosen, vec![1]);
        order.lead(0);
        assert_eq!(order.acting, Some(1), "a dead general stepped to");
        fall(&mut order, 1);
        fall(&mut order, 2);
        assert_eq!(order.acting, None);
        assert_eq!(order.named(), vec![1]);
        order.pressed(NEXT_GENERAL);
        assert_eq!(order.acting, None);
    }

    #[test]
    fn a_click_on_a_general_steps_to_them_and_a_drag_over_one_does_not() {
        let number = array::number_of(1);
        let mut order = with_generals();
        order.seen.push(seen(number, Vec2::new(500.0, 500.0)));
        click(&mut order, Vec2::new(500.0, 490.0));
        assert_eq!(order.acting, Some(1));
        order.acting = Some(0);
        order.picked(rect(Vec2::new(90.0, 60.0), Vec2::new(510.0, 510.0)), REACH);
        assert_eq!(order.acting, Some(0));
        assert_eq!(order.chosen, vec![0, 1, 2], "a general is no squad");
    }

    #[test]
    fn the_view_stays_near_the_field() {
        let held: HashSet<KeyCode> = [KeyCode::KeyD].into_iter().collect();
        let mut pan = Vec2::ZERO;
        for _ in 0..100 {
            pan = panned(pan, &held, 0.1);
        }
        assert!((pan.length() - PAN_REACH).abs() < 0.01);
        assert_eq!(panned(pan, &HashSet::default(), 0.1), pan);
    }
}

/// Against the server's whole app, over the channels a hosted game dials.
#[cfg(all(test, feature = "host", not(target_arch = "wasm32")))]
mod link {
    use std::time::{Duration, Instant};

    use lightyear::crossbeam::CrossbeamIo;
    use rareicon_server::war::Regiment;

    use super::super::view::link::{
        commander, commander_as, has_body, run_until, server, server_of, server_set_up,
    };
    use super::*;

    fn tick() -> Duration {
        Duration::from_secs_f64(1.0 / f64::from(mmorpg_net::TICK_HZ))
    }

    #[derive(Resource, Default)]
    struct Heard {
        tally: Option<WarTally>,
        rolls: Vec<WarRoll>,
    }

    fn listen(
        mut tallies: Query<&mut MessageReceiver<WarTally>>,
        mut rolls: Query<&mut MessageReceiver<WarRoll>>,
        mut heard: ResMut<Heard>,
    ) {
        for mut link in &mut tallies {
            for said in link.receive() {
                heard.tally = Some(said);
            }
        }
        for mut link in &mut rolls {
            heard.rolls.extend(link.receive());
        }
    }

    fn listening(mut peer: App) -> App {
        peer.init_resource::<Heard>().add_systems(Update, listen);
        peer
    }

    fn heard(peer: &App) -> &Heard {
        peer.world().resource::<Heard>()
    }

    fn rolled_whole(peer: &App) -> bool {
        heard(peer).tally.is_some()
            && heard(peer)
                .rolls
                .last()
                .is_some_and(|roll| roll.squads.len() == usize::from(array::squads()))
    }

    /// Where the server has each of `side`'s squads, by number.
    fn regiments(server: &mut App, side: u8) -> Vec<(u8, Vec2)> {
        let world = server.world_mut();
        let mut all: Vec<(u8, Vec2)> = world
            .query::<&Regiment>()
            .iter(world)
            .filter(|regiment| regiment.side == side)
            .map(|regiment| (regiment.squad, regiment.point))
            .collect();
        all.sort_by_key(|(squad, _)| *squad);
        all
    }

    /// The squads of `side` the peer has been sent a body of, as `survey`
    /// counts ours.
    fn sent_squads(peer: &mut App, side: u8) -> Vec<u8> {
        let world = peer.world_mut();
        let mut squads: Vec<u8> = world
            .query::<&Soldier>()
            .iter(world)
            .filter(|soldier| {
                soldier.side == side && array::general_numbered(soldier.squad).is_none()
            })
            .map(|soldier| soldier.squad)
            .collect();
        squads.sort_unstable();
        squads.dedup();
        squads
    }

    #[test]
    fn each_commander_is_rolled_their_own_side_and_never_the_other() {
        let (first, first_end) = CrossbeamIo::new_pair();
        let (second, second_end) = CrossbeamIo::new_pair();
        let mut server = server_of(vec![first_end, second_end], true);
        let mut peers = [
            listening(commander_as(first, 1)),
            listening(commander_as(second, 2)),
        ];
        let deadline = Instant::now() + Duration::from_secs(150);
        while !peers.iter().all(rolled_whole) {
            assert!(Instant::now() < deadline, "never: both commanders rolled");
            server.update();
            for peer in &mut peers {
                peer.update();
            }
            std::thread::sleep(tick());
        }
        let sides = peers.each_ref().map(|peer| heard(peer).tally.unwrap().side);
        assert_ne!(sides[0], sides[1], "both commanders lead one side");
        for (peer, side) in peers.iter().zip(sides) {
            let own = regiments(&mut server, side);
            let other = regiments(&mut server, 1 - side);
            let at = |of: &[(u8, Vec2)], squad: u8| {
                of.iter()
                    .find(|(one, _)| *one == squad)
                    .map(|(_, at)| *at)
                    .unwrap()
            };
            for roll in &heard(peer).rolls {
                for squad in &roll.squads {
                    let (mine, theirs) = (at(&own, squad.squad), at(&other, squad.squad));
                    assert!(
                        squad.at.distance(mine) < squad.at.distance(theirs),
                        "side {side} was rolled the other side's squad {}",
                        squad.squad
                    );
                }
            }
        }
    }

    #[test]
    fn the_whole_army_key_marches_every_squad() {
        let (ours, theirs) = CrossbeamIo::new_pair();
        let mut server = server(theirs, true);
        let mut peer = listening(commander(ours));
        let count = usize::from(array::squads());
        run_until(&mut server, &mut peer, "the whole army sent", |peer| {
            has_body(peer)
                && rolled_whole(peer)
                && sent_squads(peer, heard(peer).tally.unwrap().side).len() == count
        });
        let side = heard(&peer).tally.unwrap().side;
        let mut order = Order {
            tally: heard(&peer).tally,
            ours: sent_squads(&mut peer, side),
            ..default()
        };
        order.heard(heard(&peer).rolls.last().unwrap().clone());
        order.pressed(WHOLE_ARMY);
        let to = array::open_near(rareicon_server::war::field() + Vec2::new(0.0, 160.0));
        let Some(Said::March(march)) = order.word_at(to, None, false) else {
            panic!("the whole army was told nothing");
        };
        assert_eq!(march.squads, (0..array::squads()).collect::<Vec<u8>>());
        let before = regiments(&mut server, side);
        {
            let world = peer.world_mut();
            let mut senders = world.query_filtered::<&mut MessageSender<March>, With<Connected>>();
            for mut sender in senders.iter_mut(world) {
                sender.send::<GameChannel>(march.clone());
            }
        }
        let tile = rareicon_world::TILE_SIZE as f32;
        let deadline = Instant::now() + Duration::from_secs(150);
        loop {
            let now = regiments(&mut server, side);
            let went = before
                .iter()
                .zip(&now)
                .all(|((_, was), (_, is))| is.distance(to) < was.distance(to) - tile);
            if went {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "not every squad marched: {now:?}"
            );
            server.update();
            peer.update();
            std::thread::sleep(tick());
        }
    }

    #[derive(Resource, Default)]
    struct Told(Vec<mmorpg_net::dim2::Hour>);

    fn told(
        mut links: Query<&mut MessageReceiver<mmorpg_net::dim2::Hour>>,
        mut hours: ResMut<Told>,
    ) {
        for mut link in &mut links {
            hours.0.extend(link.receive());
        }
    }

    /// Told twice, so the hour that corrects drift says the same as the one
    /// a commander arrived to; and reckoned ten spells of the forecast on, as
    /// a client reckons every frame, still fog at midnight.
    #[test]
    fn every_commander_fights_in_the_fog_at_midnight_the_war_was_set_up_in() {
        use mmorpg_net::dim2::{Now, Sky as NetSky};
        use rareicon_world::WorldTime;
        use rareicon_world::weather::{Sky, Weather, spell};

        let fog = Sky::Held(Weather::Fog);
        let midnight = WorldTime::on_day(WorldTime::default().day(), 0.0);
        let (first, first_end) = CrossbeamIo::new_pair();
        let (second, second_end) = CrossbeamIo::new_pair();
        let mut server = server_set_up(vec![first_end, second_end], Some((fog, Some(0.0))));
        let mut peers = [commander_as(first, 1), commander_as(second, 2)].map(|mut peer| {
            peer.init_resource::<Told>().add_systems(Update, told);
            peer
        });
        let deadline = Instant::now() + Duration::from_secs(150);
        while !peers
            .iter()
            .all(|peer| peer.world().resource::<Told>().0.len() >= 2)
        {
            assert!(
                Instant::now() < deadline,
                "never: every commander told twice"
            );
            server.update();
            for peer in &mut peers {
                peer.update();
            }
            std::thread::sleep(tick());
        }
        assert_eq!(server.world().resource::<Now>().0, midnight);
        assert_eq!(*server.world().resource::<NetSky>(), NetSky(fog));

        let step = tick().as_secs_f64();
        let later = (10.0 * spell() / step) as u32;
        for peer in &peers {
            for hour in &peer.world().resource::<Told>().0 {
                assert_eq!(hour.sky, fog);
                assert!(hour.held, "told a clock that runs");
                let reckoned = hour.at(hour.tick.wrapping_add(later), step, 0.0);
                assert_eq!(reckoned, midnight);
                assert_eq!(
                    NetSky::over(Some(&NetSky(hour.sky)), reckoned),
                    Weather::Fog
                );
            }
        }
    }
}
