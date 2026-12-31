//! A stick and buttons for a phone. They press an action's bound key rather
//! than feed a second input path, so every `Bindings` reader works unchanged
//! and a rebinding carries over.
//!
//! Hit-tested here from `Touches` rather than through `Pointed`: the UI's
//! focus follows one pointer, and a thumb on the stick is a second one. A
//! finger on neither is the mouse, through `input::Finger`.

use std::f32::consts::FRAC_PI_4;

use crate::ui::pointed::Pressable;
use bevy::ecs::system::SystemParam;
use bevy::input::InputSystems;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::input::touch::{Touch, TouchPhase};
use bevy::picking::PickingSystems;
use bevy::prelude::*;
use bevy::ui::ComputedStackIndex;
use bevy::window::PrimaryWindow;
use kbve_i18n::I18n;

use crate::GameSet;
use crate::i18n::keys;
use crate::input::{Action, Bindings, CanSneak, Finger, Touched};
use crate::scenery::harvest::Focus;
use crate::ui::hotbar::SlotOf;
use crate::ui::hud::Offer;
use crate::ui::swipe::Swipe;
use crate::ui::widget::shadowed;
use crate::ui::{Body, Open, Panel, theme};

/// How far the knob travels, in UI units.
const REACH: f32 = 80.0;
const KNOB: f32 = 32.0;
/// Of [`REACH`]. A resting thumb is never quite still.
const DEAD: f32 = 0.25;
/// Of [`REACH`]. At the rim is a run, so running needs no second thumb.
const RUN: f32 = 0.85;
/// From the bottom-left corner, where the stick waits to be touched. Above
/// the hotbar, which reaches this far out on the narrowest phone, and right
/// of the party rows: a thumb put on the drawn knob there picked a teammate.
const HOME: Vec2 = Vec2::new(200.0, -160.0);

/// A panel is opened by its own key, so `ui::toggle_panels` stays the one
/// thing that opens one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Press {
    Act(Action),
    Open(Panel),
    Map,
    /// Escape: shuts what is open, or opens the options over the world.
    Back,
}

impl Press {
    fn key(self, bound: &Bindings) -> Option<KeyCode> {
        match self {
            Press::Act(action) => bound.key(action),
            Press::Open(panel) => panel.key(),
            Press::Map => Some(crate::ui::map::TOGGLE),
            Press::Back => Some(KeyCode::Escape),
        }
    }
}

struct Pad {
    press: Press,
    text: &'static str,
    /// The screen point `at` is measured from, as a fraction of it.
    anchor: Vec2,
    at: Vec2,
    radius: f32,
}

impl Pad {
    fn middle(&self, screen: Vec2) -> Vec2 {
        screen * self.anchor + self.at
    }
}

const BOTTOM_RIGHT: Vec2 = Vec2::ONE;
/// Nothing else is drawn there: vitals hold the left, ailments the right.
const TOP_MIDDLE: Vec2 = Vec2::new(0.5, 0.0);

/// Slash is the largest and nearest the thumb: it is pressed while being
/// bitten. Only it sits as low as the hotbar, which on a 667-wide phone ends
/// about 119 from the edge; the rest stand above it.
const PADS: [Pad; 13] = [
    Pad {
        press: Press::Act(Action::Slash),
        text: keys::touch::SLASH,
        anchor: BOTTOM_RIGHT,
        at: Vec2::new(-64.0, -64.0),
        radius: 54.0,
    },
    Pad {
        press: Press::Act(Action::Work),
        text: keys::touch::USE,
        anchor: BOTTOM_RIGHT,
        at: Vec2::new(-64.0, -184.0),
        radius: 42.0,
    },
    Pad {
        press: Press::Act(Action::Rage),
        text: keys::touch::RAGE,
        anchor: BOTTOM_RIGHT,
        at: Vec2::new(-178.0, -120.0),
        radius: 42.0,
    },
    Pad {
        press: Press::Act(Action::Ready),
        text: keys::touch::DRAW,
        anchor: BOTTOM_RIGHT,
        at: Vec2::new(-190.0, -216.0),
        radius: 38.0,
    },
    Pad {
        press: Press::Act(Action::Sit),
        text: keys::touch::SIT,
        anchor: BOTTOM_RIGHT,
        at: Vec2::new(-44.0, -266.0),
        radius: 32.0,
    },
    Pad {
        press: Press::Back,
        text: keys::touch::MENU,
        anchor: TOP_MIDDLE,
        at: Vec2::new(-120.0, 32.0),
        radius: 24.0,
    },
    Pad {
        press: Press::Open(Panel::Character),
        text: keys::touch::WEAR,
        anchor: TOP_MIDDLE,
        at: Vec2::new(-60.0, 32.0),
        radius: 24.0,
    },
    Pad {
        press: Press::Open(Panel::Bag),
        text: keys::touch::BAG,
        anchor: TOP_MIDDLE,
        at: Vec2::new(0.0, 32.0),
        radius: 24.0,
    },
    Pad {
        press: Press::Open(Panel::Help),
        text: keys::touch::HELP,
        anchor: TOP_MIDDLE,
        at: Vec2::new(60.0, 32.0),
        radius: 24.0,
    },
    Pad {
        press: Press::Open(Panel::Skills),
        text: keys::touch::SKILL,
        anchor: TOP_MIDDLE,
        at: Vec2::new(120.0, 32.0),
        radius: 24.0,
    },
    Pad {
        press: Press::Act(Action::Sneak),
        text: keys::touch::SNEAK,
        anchor: TOP_MIDDLE,
        at: Vec2::new(180.0, 32.0),
        radius: 24.0,
    },
    // The top row is full: past either end lie the vitals or the ailments.
    Pad {
        press: Press::Open(Panel::Journal),
        text: keys::touch::JOURNAL,
        anchor: BOTTOM_RIGHT,
        at: Vec2::new(-122.0, -230.0),
        radius: 24.0,
    },
    Pad {
        press: Press::Map,
        text: keys::touch::MAP,
        anchor: BOTTOM_RIGHT,
        at: Vec2::new(-136.0, -178.0),
        radius: 24.0,
    },
];

/// Every pad drawn, as its label's key and what it presses, in drawing order.
pub(crate) fn pads(can_sneak: bool) -> impl Iterator<Item = (&'static str, Press)> {
    PADS.iter()
        .filter(move |pad| offered(pad, can_sneak))
        .map(|pad| (pad.text, pad.press))
}

/// Sneak asks the server, the one in this process included: with no
/// connection at all it is neither drawn nor pressed.
fn offered(pad: &Pad, can_sneak: bool) -> bool {
    pad.press != Press::Act(Action::Sneak) || can_sneak
}

/// How much wider or narrower two fingers must spread to zoom one stop. The
/// stops are whole, so a smaller spread stepped on a wobble.
const PINCH_STEP: f32 = 1.25;

/// Two fingers on the world zoom by sending the wheel's notches, so the
/// camera's stops and the map's own zoom both follow without a second path.
#[derive(Resource, Default)]
struct Pinch {
    /// How far apart the fingers were at the last notch.
    apart: Option<f32>,
    /// Held until every finger is off the world, so the one left behind is
    /// not taken for a tap.
    on: bool,
}

/// How far in from the right edge the column of pads reaches, and how far
/// down the row along the top does, each with a thumb's slop.
fn pad_column() -> f32 {
    PADS.iter()
        .filter(|pad| pad.anchor == BOTTOM_RIGHT)
        .map(|pad| -pad.at.x + pad.radius + SLOP)
        .fold(0.0, f32::max)
}

fn top_row() -> f32 {
    PADS.iter()
        .filter(|pad| pad.anchor == TOP_MIDDLE)
        .map(|pad| pad.at.y + pad.radius + SLOP)
        .fold(0.0, f32::max)
}

/// Where a plate of `size` with its corner at `at` goes so it covers no pad:
/// a readout over a button hides the button and catches nothing.
pub(crate) fn clear_of_pads(at: Vec2, size: Vec2, screen: Vec2) -> Vec2 {
    let right = (screen.x - pad_column() - size.x).max(0.0);
    Vec2::new(at.x.min(right), at.y.max(top_row()))
}

/// Past the drawn rim: a thumb covers more than its centre, and a press that
/// lands just outside was still meant for the button.
const SLOP: f32 = 12.0;

/// The nearest rim wins where two slops meet.
fn pad_under(at: Vec2, screen: Vec2, can_sneak: bool) -> Option<&'static Pad> {
    PADS.iter()
        .filter(|pad| offered(pad, can_sneak))
        .map(|pad| (at.distance(pad.middle(screen)) - pad.radius, pad))
        .filter(|(off, _)| *off <= SLOP)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, pad)| pad)
}

#[derive(Resource, Default, Debug)]
struct Stick {
    thumb: Option<u64>,
    origin: Vec2,
    push: Vec2,
}

#[derive(Resource, Default, Debug)]
struct Held {
    presses: Vec<Press>,
    keys: Vec<KeyCode>,
    buttons: Vec<MouseButton>,
}

/// Snapped to eight ways because movement, and the intent sent to the server,
/// are four held keys; an analog stick would need a new wire message.
fn heading(push: Vec2) -> Vec<Action> {
    let reach = push.length() / REACH;
    if reach < DEAD {
        return Vec::new();
    }
    // Screen y grows downward.
    let sector = ((-push.y).atan2(push.x) / FRAC_PI_4)
        .round()
        .rem_euclid(8.0) as u8;
    let mut actions = match sector {
        0 => vec![Action::Right],
        1 => vec![Action::Up, Action::Right],
        2 => vec![Action::Up],
        3 => vec![Action::Up, Action::Left],
        4 => vec![Action::Left],
        5 => vec![Action::Down, Action::Left],
        6 => vec![Action::Down],
        _ => vec![Action::Down, Action::Right],
    };
    if reach >= RUN {
        actions.push(Action::Run);
    }
    actions
}

/// Pressed again every frame rather than once, so a `reset_all` (typing, lost
/// focus) cannot leave a held thumb reading as lifted.
fn hold<T>(wanted: &[T], held: &mut Vec<T>, input: &mut ButtonInput<T>)
where
    T: Copy + Eq + std::hash::Hash + Send + Sync + 'static,
{
    for button in held.iter().filter(|button| !wanted.contains(button)) {
        input.release(*button);
    }
    for button in wanted {
        if !input.pressed(*button) {
            input.press(*button);
        }
    }
    held.clear();
    held.extend_from_slice(wanted);
}

type Laid<T> = (
    &'static T,
    &'static ComputedNode,
    &'static UiGlobalTransform,
);

/// What the interface has where a finger lands, in UI units.
#[derive(SystemParam)]
struct Under<'w, 's> {
    open: Res<'w, Open>,
    panels: Query<'w, 's, (Laid<Panel>, &'static ComputedStackIndex)>,
    bodies: Query<'w, 's, (Entity, Laid<Body>)>,
    slots: Query<'w, 's, Laid<SlotOf>>,
    /// The lines under a focused thing that name its deeds: a phone has no X
    /// to open a cart with, so the line itself is the key.
    offers: Query<'w, 's, Laid<Offer>>,
    focus: Option<Res<'w, Focus>>,
    sneak: Option<Res<'w, CanSneak>>,
    /// The party rows and anything else always on screen: on the left half
    /// a tap on one was taken for the stick, so a teammate could not be picked.
    buttons: Query<
        'w,
        's,
        (
            &'static ComputedNode,
            &'static UiGlobalTransform,
            Option<&'static InheritedVisibility>,
        ),
        With<Pressable>,
    >,
    showing: Option<Res<'w, crate::ui::options::Showing>>,
    way: Option<Res<'w, State<crate::front::Way>>>,
    map: Option<Res<'w, crate::ui::map::WorldMap>>,
}

impl Under<'_, '_> {
    /// The start menu or the options are over everything, pads included.
    fn covered(&self) -> bool {
        crate::ui::options::covered(self.showing.as_deref(), self.way.as_deref())
    }

    /// The map lies over the pads, the stick and the hud's buttons.
    fn mapped(&self) -> bool {
        self.map.as_ref().is_some_and(|map| map.open)
    }

    /// Checked before the pads and the stick: a window is drawn over both.
    fn panel(&self, at: Vec2) -> bool {
        self.panels
            .iter()
            .any(|((panel, node, placed), _)| self.open.is_open(*panel) && covers(node, placed, at))
    }

    /// The body there with more rows than it shows, in the topmost panel.
    fn scrollable(&self, at: Vec2) -> Option<Entity> {
        if self.covered() {
            return None;
        }
        let ((top, ..), _) = self
            .panels
            .iter()
            .filter(|((panel, node, placed), _)| {
                self.open.is_open(**panel) && covers(node, placed, at)
            })
            .max_by_key(|(_, stacked)| stacked.0)?;
        self.bodies
            .iter()
            .find(|(_, (body, node, placed))| {
                body.0 == *top && covers(node, placed, at) && crate::ui::hidden(node) > 0.0
            })
            .map(|(entity, _)| entity)
    }

    fn slot(&self, at: Vec2) -> Option<Action> {
        self.slots
            .iter()
            .find(|(_, node, placed)| covers(node, placed, at))
            .map(|(slot, ..)| Action::Slot(slot.0 as u8))
    }

    fn can_sneak(&self) -> bool {
        self.sneak.as_ref().is_some_and(|can| can.0)
    }

    fn deed(&self, at: Vec2) -> Option<Action> {
        let (offer, ..) = self
            .offers
            .iter()
            .find(|(_, node, placed)| covers(node, placed, at))?;
        let focused = self.focus.as_ref()?.0?;
        let deed = focused.what.deeds().get(offer.0).copied().flatten()?;
        Some(deed.action())
    }

    fn button(&self, at: Vec2) -> bool {
        self.buttons.iter().any(|(node, placed, seen)| {
            seen.is_none_or(|seen| seen.get()) && covers(node, placed, at)
        })
    }
}

fn covers(node: &ComputedNode, placed: &UiGlobalTransform, at: Vec2) -> bool {
    let half = node.size() * node.inverse_scale_factor() / 2.0;
    let middle = placed.translation * node.inverse_scale_factor();
    (at - middle).abs().cmple(half).all()
}

enum Claim {
    Press(Press),
    Stick,
    /// Stands in for the mouse: aims, targets, and works the windows.
    Mouse,
}

/// Decided by where a finger first landed, so sliding off a button does not
/// turn it into a walk.
fn claim(start: Vec2, screen: Vec2, under: &Under) -> Claim {
    if under.covered() || under.panel(start) || under.mapped() {
        return Claim::Mouse;
    }
    if let Some(pad) = pad_under(start, screen, under.can_sneak()) {
        return Claim::Press(pad.press);
    }
    if let Some(slot) = under.slot(start) {
        return Claim::Press(Press::Act(slot));
    }
    if let Some(deed) = under.deed(start) {
        return Claim::Press(Press::Act(deed));
    }
    if under.button(start) {
        return Claim::Mouse;
    }
    if start.x < screen.x / 2.0 {
        return Claim::Stick;
    }
    Claim::Mouse
}

/// After `InputSystems`, whose clear would otherwise eat this frame's presses.
#[allow(clippy::too_many_arguments)]
fn steer(
    touches: Res<Touches>,
    window: Query<(Entity, &Window), With<PrimaryWindow>>,
    scale: Res<UiScale>,
    bound: Res<Bindings>,
    under: Under,
    mut stick: ResMut<Stick>,
    mut held: ResMut<Held>,
    mut touched: ResMut<Touched>,
    mut finger: ResMut<Finger>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut pinch: ResMut<Pinch>,
    mut swipe: ResMut<Swipe>,
    mut hushed: Local<Vec<u64>>,
    mut wheel: MessageWriter<MouseWheel>,
) {
    let Ok((entity, window)) = window.single() else {
        return;
    };
    // Nothing is drawn until a finger lands, so a desktop never sees any of it.
    if touches.any_just_pressed() && !touched.0 {
        touched.0 = true;
    }
    let screen = window.size() / scale.0;
    let ui = |at: Vec2| at / scale.0;

    if stick
        .thumb
        .is_some_and(|id| touches.get_pressed(id).is_none())
    {
        *stick = Stick::default();
    }

    // A press lasts a frame past its finger, which is no finger in the way.
    let mouse_taken = finger.0.is_some() && !matches!(*swipe, Swipe::Press(_));
    hushed.retain(|id| touches.get_pressed(*id).is_some());
    let swiped = swipe.next(&touches, &scale);
    swipe.set_if_neq(swiped);

    // Oldest first, so the finger that is the mouse does not change hands
    // when a second one lands.
    let mut down: Vec<&Touch> = touches.iter().collect();
    down.sort_by_key(|touch| touch.id());
    // A tap that began and ended between two frames still lands, for one.
    let tapped = touches
        .iter_just_released()
        .filter(|touch| touches.just_pressed(touch.id()));

    let mut presses = Vec::new();
    let mut pointer = None;
    let mut resting = false;
    let mut world = Vec::new();
    for touch in down.into_iter().chain(tapped) {
        let lifted = touches.get_pressed(touch.id()).is_none();
        if stick.thumb == Some(touch.id()) {
            stick.push = (ui(touch.position()) - stick.origin).clamp_length_max(REACH);
            // A thumb resting on the stick can be half of a pinch: the left
            // half of a phone is the stick's, and the right is mostly pads.
            if stick.push.length() < DEAD * REACH {
                world.push(ui(touch.position()));
            }
            continue;
        }
        match claim(ui(touch.start_position()), screen, &under) {
            Claim::Press(press) => presses.push(press),
            Claim::Stick if pinch.on => {
                if !lifted {
                    world.push(ui(touch.position()));
                }
            }
            Claim::Stick if stick.thumb.is_none() && !lifted => {
                stick.thumb = Some(touch.id());
                stick.origin = ui(touch.start_position());
                stick.push = (ui(touch.position()) - stick.origin).clamp_length_max(REACH);
            }
            Claim::Stick => {}
            Claim::Mouse => {
                let start = ui(touch.start_position());
                let landed = touches.just_pressed(touch.id());
                // Not the mouse even once the swipe is over, or it would
                // press whatever it happened to rest on.
                if landed && swipe.waits() && under.panel(start) {
                    hushed.push(touch.id());
                }
                if swipe.scrolls(touch.id()) || hushed.contains(&touch.id()) {
                    continue;
                }
                if *swipe == Swipe::Idle
                    && !mouse_taken
                    && !lifted
                    && landed
                    && let Some(body) = under.scrollable(start)
                {
                    *swipe = Swipe::Resting {
                        touch: touch.id(),
                        body,
                    };
                }
                if pointer.is_none() {
                    pointer = Some(touch.position());
                    resting = swipe.rests(touch.id());
                }
                if !lifted && !under.panel(start) && (under.mapped() || !under.button(start)) {
                    world.push(ui(touch.position()));
                }
            }
        }
    }
    if let Swipe::Press(at) = *swipe {
        pointer = Some(at);
        resting = false;
    }
    if let [first, second, ..] = world[..] {
        let apart = first.distance(second);
        let was = *pinch.apart.get_or_insert(apart);
        let notch = if apart > was * PINCH_STEP {
            1.0
        } else if apart * PINCH_STEP < was {
            -1.0
        } else {
            0.0
        };
        // Two fingers are not a pinch until they spread or close: a thumb
        // resting on the stick and a tap on the world is still a tap.
        if notch != 0.0 {
            pinch.on = true;
            pinch.apart = Some(apart);
            wheel.write(MouseWheel {
                unit: MouseScrollUnit::Line,
                x: 0.0,
                y: notch,
                window: entity,
                phase: TouchPhase::Moved,
            });
        }
    } else {
        pinch.apart = None;
        pinch.on &= !world.is_empty();
    }
    if pinch.on {
        pointer = None;
        *stick = Stick::default();
    }
    presses.extend(heading(stick.push).into_iter().map(Press::Act));
    presses.dedup();

    let wanted: Vec<KeyCode> = presses.iter().filter_map(|p| p.key(&bound)).collect();
    hold(&wanted, &mut held.keys, &mut keys);
    held.presses = presses;

    let clicking: &[MouseButton] = match pointer {
        Some(_) if !resting => &[MouseButton::Left],
        _ => &[],
    };
    hold(clicking, &mut held.buttons, &mut mouse);
    finger.set_if_neq(Finger(pointer));
}

#[derive(Component)]
struct Layer;

#[derive(Component)]
struct Base;

#[derive(Component)]
struct Knob;

#[derive(Component)]
struct PadOf(Press);

const RIM: Color = Color::srgba(0.84, 0.86, 0.82, 0.35);
const FACE: Color = Color::srgba(0.0, 0.0, 0.0, 0.35);
const PRESSED: Color = Color::srgba(0.72, 0.64, 0.36, 0.55);

fn disc(radius: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: Val::Px(radius * 2.0),
        height: Val::Px(radius * 2.0),
        border: UiRect::all(Val::Px(2.0)),
        border_radius: BorderRadius::all(Val::Percent(50.0)),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    }
}

fn lay_out(mut commands: Commands, i18n: Res<I18n>) {
    commands
        .spawn((
            Layer,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                display: Display::None,
                ..default()
            },
            GlobalZIndex(theme::TOUCH_LAYER),
        ))
        .with_children(|layer| {
            layer
                .spawn((
                    Base,
                    disc(REACH),
                    BackgroundColor(FACE),
                    BorderColor::all(RIM),
                    // Under the HUD: at rest it lies across the party rows,
                    // and those have to stay readable to be picked.
                    GlobalZIndex(-1),
                ))
                .with_child((
                    Knob,
                    disc(KNOB),
                    BackgroundColor(RIM),
                    BorderColor::all(RIM),
                ));
            for pad in &PADS {
                layer
                    .spawn((
                        PadOf(pad.press),
                        disc(pad.radius),
                        BackgroundColor(FACE),
                        BorderColor::all(RIM),
                    ))
                    .with_child(shadowed(i18n.get(pad.text), theme::TITLE_TEXT, theme::INK));
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn draw(
    touched: Res<Touched>,
    can_sneak: Option<Res<CanSneak>>,
    stick: Res<Stick>,
    held: Res<Held>,
    window: Query<&Window, With<PrimaryWindow>>,
    scale: Res<UiScale>,
    mut layer: Query<&mut Node, (With<Layer>, Without<Base>, Without<Knob>)>,
    mut base: Query<&mut Node, (With<Base>, Without<Knob>)>,
    mut knob: Query<&mut Node, (With<Knob>, Without<Base>)>,
    mut pads: Query<
        (&PadOf, &mut Node, &mut BackgroundColor),
        (Without<Base>, Without<Knob>, Without<Layer>),
    >,
) {
    let Ok(mut layer) = layer.single_mut() else {
        return;
    };
    let shown = if touched.0 {
        Display::Flex
    } else {
        Display::None
    };
    if layer.display != shown {
        layer.display = shown;
    }
    if !touched.0 {
        return;
    }
    let Ok(window) = window.single() else {
        return;
    };
    let screen = window.size() / scale.0;
    let middle = match stick.thumb {
        Some(_) => stick.origin,
        None => Vec2::new(HOME.x, screen.y + HOME.y),
    };
    if let Ok(mut base) = base.single_mut() {
        place(&mut base, middle - REACH);
    }
    if let Ok(mut knob) = knob.single_mut() {
        // Inside the base's border, which offsets its children.
        place(&mut knob, Vec2::splat(REACH - KNOB - 2.0) + stick.push);
    }
    let can_sneak = can_sneak.is_some_and(|can| can.0);
    for (pad, mut node, mut colour) in &mut pads {
        if let Some(drawn) = PADS.iter().find(|drawn| drawn.press == pad.0) {
            place(&mut node, drawn.middle(screen) - drawn.radius);
            let display = match offered(drawn, can_sneak) {
                true => Display::Flex,
                false => Display::None,
            };
            if node.display != display {
                node.display = display;
            }
        }
        let wanted = match held.presses.contains(&pad.0) {
            true => PRESSED,
            false => FACE,
        };
        colour.set_if_neq(BackgroundColor(wanted));
    }
}

/// A phone the page has already recognised gets its stick before the first
/// touch: a new player shown no controls does not know to touch the world.
#[cfg(target_arch = "wasm32")]
fn told(mut touched: ResMut<Touched>) {
    if crate::page::tagged("rareicon:touch") {
        touched.0 = true;
    }
}

/// Only on a change: a written `Node` is laid out again.
fn place(node: &mut Mut<Node>, corner: Vec2) {
    let (left, top) = (Val::Px(corner.x), Val::Px(corner.y));
    if node.left != left || node.top != top {
        node.left = left;
        node.top = top;
    }
}

pub struct TouchPlugin;

impl Plugin for TouchPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Stick>()
            .init_resource::<Held>()
            .init_resource::<Touched>()
            .init_resource::<Finger>()
            .init_resource::<Pinch>()
            .init_resource::<Swipe>()
            .add_systems(Startup, lay_out)
            // Before the options and the menu release the keys, or a thumb
            // already on the stick walks on under them.
            .add_systems(
                PreUpdate,
                // Before `escape`, or the menu pad's Escape lands a frame
                // after it looked and is cleared unseen.
                steer
                    .after(InputSystems)
                    .before(PickingSystems::Last)
                    .before(crate::ui::options::escape)
                    .before(crate::ui::options::hush),
            )
            .add_systems(Update, draw.in_set(GameSet::Present));
        #[cfg(target_arch = "wasm32")]
        app.add_systems(Startup, told);
    }
}

#[cfg(test)]
mod tests {
    use bevy::input::touch::{TouchInput, TouchPhase};

    use super::*;

    const SCREEN: Vec2 = Vec2::new(800.0, 400.0);

    fn phone() -> (App, Entity) {
        phone_reading(crate::i18n::english())
    }

    fn phone_reading(i18n: I18n) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin))
            .init_resource::<UiScale>()
            .init_resource::<Bindings>()
            .init_resource::<Open>()
            .insert_resource(i18n)
            .add_plugins(TouchPlugin);
        let mut window = Window::default();
        window.resolution.set(SCREEN.x, SCREEN.y);
        let window = app.world_mut().spawn((window, PrimaryWindow)).id();
        app.update();
        (app, window)
    }

    fn finger(app: &mut App, window: Entity, id: u64, phase: TouchPhase, at: Vec2) {
        app.world_mut().write_message(TouchInput {
            phase,
            position: at,
            window,
            force: None,
            id,
        });
    }

    fn held(app: &App, action: Action) -> bool {
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        app.world().resource::<Bindings>().pressed(action, keys)
    }

    #[test]
    fn every_pad_is_labelled_in_the_catalog() {
        let i18n = crate::i18n::english();
        for pad in &PADS {
            let label = i18n.get(pad.text);
            assert!(!label.is_empty(), "{}", pad.text);
            assert_ne!(label, pad.text, "{} is not in the catalog", pad.text);
        }
    }

    #[test]
    fn the_pads_are_drawn_in_the_chosen_locale() {
        let mut other = kbve_i18n::Catalog::default();
        for pad in &PADS {
            other.insert(pad.text, format!("xx {}", pad.text)).unwrap();
        }
        let mut i18n = crate::i18n::english();
        i18n.switch("xx", other);
        let (mut app, _) = phone_reading(i18n);

        let world = app.world_mut();
        let mut drawn: Vec<String> = world
            .query::<(&Text, &ChildOf)>()
            .iter(world)
            .filter(|(_, child)| world.get::<PadOf>(child.parent()).is_some())
            .map(|(text, _)| text.0.clone())
            .collect();
        let mut wanted: Vec<String> = PADS.iter().map(|pad| format!("xx {}", pad.text)).collect();
        drawn.sort();
        wanted.sort();
        assert_eq!(drawn, wanted);
    }

    #[test]
    fn a_resting_thumb_does_not_creep() {
        assert!(heading(Vec2::new(REACH * DEAD * 0.9, 0.0)).is_empty());
    }

    #[test]
    fn up_the_screen_is_up_in_the_world() {
        assert_eq!(heading(Vec2::new(0.0, -REACH * 0.5)), vec![Action::Up]);
        assert_eq!(
            heading(Vec2::new(REACH * 0.4, -REACH * 0.4)),
            vec![Action::Up, Action::Right]
        );
    }

    #[test]
    fn the_rim_runs_and_short_of_it_walks() {
        assert!(heading(Vec2::new(-REACH, 0.0)).contains(&Action::Run));
        assert!(!heading(Vec2::new(-REACH * 0.6, 0.0)).contains(&Action::Run));
    }

    #[test]
    fn a_reset_does_not_strand_a_held_thumb() {
        let mut keys = ButtonInput::default();
        let mut held = Vec::new();
        hold(&[KeyCode::KeyW], &mut held, &mut keys);
        keys.reset_all();
        hold(&[KeyCode::KeyW], &mut held, &mut keys);
        assert!(keys.pressed(KeyCode::KeyW));
    }

    #[test]
    fn a_thumb_on_the_stick_walks_and_lifting_it_stops() {
        let (mut app, window) = phone();
        let start = Vec2::new(120.0, 300.0);
        finger(&mut app, window, 1, TouchPhase::Started, start);
        app.update();
        finger(
            &mut app,
            window,
            1,
            TouchPhase::Moved,
            start + Vec2::new(0.0, -40.0),
        );
        app.update();
        assert!(held(&app, Action::Up), "pushing up did not walk up");
        assert!(!held(&app, Action::Down));

        finger(
            &mut app,
            window,
            1,
            TouchPhase::Ended,
            start + Vec2::new(0.0, -40.0),
        );
        app.update();
        assert!(!held(&app, Action::Up), "a lifted thumb kept walking");
    }

    #[test]
    fn a_second_thumb_swings_while_the_first_walks() {
        let (mut app, window) = phone();
        let start = Vec2::new(120.0, 300.0);
        finger(&mut app, window, 1, TouchPhase::Started, start);
        app.update();
        finger(
            &mut app,
            window,
            1,
            TouchPhase::Moved,
            start + Vec2::new(40.0, 0.0),
        );
        finger(
            &mut app,
            window,
            2,
            TouchPhase::Started,
            PADS[0].middle(SCREEN),
        );
        app.update();
        assert!(held(&app, Action::Right));
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(
            app.world()
                .resource::<Bindings>()
                .just_pressed(Action::Slash, keys),
            "the swing did not land on the frame it was pressed"
        );
    }

    #[test]
    fn a_tap_inside_one_frame_still_lands() {
        let (mut app, window) = phone();
        let at = PADS[1].middle(SCREEN);
        finger(&mut app, window, 3, TouchPhase::Started, at);
        finger(&mut app, window, 3, TouchPhase::Ended, at);
        app.update();
        assert!(held(&app, Action::Work));
        app.update();
        assert!(!held(&app, Action::Work), "a tap was held past its frame");
    }

    fn clicking(app: &App) -> bool {
        app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    }

    fn finger_at(app: &App) -> Option<Vec2> {
        app.world().resource::<Finger>().0
    }

    #[test]
    fn a_finger_on_the_world_is_the_mouse_until_it_lifts() {
        let (mut app, window) = phone();
        let at = Vec2::new(600.0, 100.0);
        finger(&mut app, window, 1, TouchPhase::Started, at);
        app.update();
        assert_eq!(finger_at(&app), Some(at));
        assert!(clicking(&app));

        finger(&mut app, window, 1, TouchPhase::Ended, at);
        app.update();
        assert_eq!(finger_at(&app), None, "a lifted finger kept aiming");
        assert!(!clicking(&app));
    }

    #[test]
    fn the_stick_thumb_is_never_the_mouse() {
        let (mut app, window) = phone();
        finger(
            &mut app,
            window,
            1,
            TouchPhase::Started,
            Vec2::new(120.0, 300.0),
        );
        app.update();
        assert_eq!(finger_at(&app), None);
        assert!(!clicking(&app));
    }

    fn slot(app: &mut App, index: usize, middle: Vec2) {
        app.world_mut().spawn((
            SlotOf(index),
            ComputedNode {
                size: Vec2::splat(theme::CELL_SIZE),
                inverse_scale_factor: 1.0,
                ..default()
            },
            UiGlobalTransform::from_translation(middle),
        ));
    }

    #[test]
    fn a_tap_on_a_slot_casts_it_even_while_walking() {
        let (mut app, window) = phone();
        let middle = Vec2::new(300.0, 370.0);
        slot(&mut app, 2, middle);
        let start = Vec2::new(120.0, 300.0);
        finger(&mut app, window, 1, TouchPhase::Started, start);
        app.update();
        finger(
            &mut app,
            window,
            1,
            TouchPhase::Moved,
            start + Vec2::new(40.0, 0.0),
        );
        finger(&mut app, window, 2, TouchPhase::Started, middle);
        app.update();
        assert!(held(&app, Action::Slot(2)), "the slot was not pressed");
        assert!(held(&app, Action::Right), "the walk stopped for the cast");
        assert_eq!(finger_at(&app), None, "a slot tap was taken for aim");
    }

    #[test]
    fn a_thumb_on_an_open_window_works_the_window_not_the_stick() {
        let (mut app, window) = phone();
        let middle = Vec2::new(150.0, 150.0);
        app.world_mut().spawn((
            Panel::Bag,
            ComputedNode {
                size: Vec2::splat(200.0),
                inverse_scale_factor: 1.0,
                ..default()
            },
            UiGlobalTransform::from_translation(middle),
        ));
        app.world_mut().resource_mut::<Open>().toggle(Panel::Bag);
        finger(&mut app, window, 1, TouchPhase::Started, middle);
        app.update();
        finger(
            &mut app,
            window,
            1,
            TouchPhase::Moved,
            middle + Vec2::new(0.0, -40.0),
        );
        app.update();
        assert!(!held(&app, Action::Up), "a drag in the bag walked");
        assert_eq!(finger_at(&app), Some(middle + Vec2::new(0.0, -40.0)));
        assert!(clicking(&app));
    }

    /// At y 30, its rows from 70 to 230 with 240 more past the end.
    fn tall_bag(app: &mut App) -> Entity {
        let laid = |size, content_size, middle| {
            (
                ComputedNode {
                    size,
                    content_size,
                    inverse_scale_factor: 1.0,
                    ..default()
                },
                UiGlobalTransform::from_translation(middle),
            )
        };
        let (panel, body) = (Vec2::splat(200.0), Vec2::new(200.0, 160.0));
        app.add_systems(Update, crate::ui::scroll_bodies);
        app.world_mut()
            .spawn((Panel::Bag, laid(panel, panel, Vec2::new(150.0, 130.0))));
        app.world_mut().resource_mut::<Open>().toggle(Panel::Bag);
        app.world_mut()
            .spawn((
                Body(Panel::Bag),
                laid(body, Vec2::new(200.0, 400.0), Vec2::new(150.0, 150.0)),
                ScrollPosition::DEFAULT,
            ))
            .id()
    }

    fn scrolled(app: &App, body: Entity) -> f32 {
        app.world().get::<ScrollPosition>(body).unwrap().0.y
    }

    #[test]
    fn a_finger_drawn_up_a_tall_panel_scrolls_it_and_touches_nothing_else() {
        let (mut app, window) = phone();
        let body = tall_bag(&mut app);
        let x = 100.0;
        let start = Vec2::new(x, 200.0);
        finger(&mut app, window, 1, TouchPhase::Started, start);
        app.update();
        // Out of the panel by 20, and past its last row at the end.
        for (y, wanted) in [(140.0, 60.0), (140.0, 60.0), (20.0, 180.0), (-90.0, 240.0)] {
            finger(&mut app, window, 1, TouchPhase::Moved, Vec2::new(x, y));
            app.update();
            assert_eq!(scrolled(&app, body), wanted, "with the finger at {y}");
            assert!(!clicking(&app), "the scroll pressed at {y}");
            assert_eq!(finger_at(&app), None, "the scroll aimed at {y}");
            assert!(!held(&app, Action::Up), "the scroll walked at {y}");
        }
        assert!(notches(&mut app).is_empty(), "the scroll zoomed");

        let end = Vec2::new(x, -90.0);
        finger(&mut app, window, 1, TouchPhase::Ended, end);
        for _ in 0..2 {
            app.update();
            assert!(!clicking(&app), "the end of a scroll pressed");
            assert_eq!(scrolled(&app, body), 240.0);
        }
    }

    #[test]
    fn a_short_press_on_a_tall_panel_is_still_a_tap() {
        let (mut app, window) = phone();
        let body = tall_bag(&mut app);
        let at = Vec2::new(100.0, 200.0);
        let wobble = at + Vec2::new(0.0, -3.0);
        finger(&mut app, window, 1, TouchPhase::Started, at);
        app.update();
        assert!(!clicking(&app), "pressed before it could be a scroll");
        finger(&mut app, window, 1, TouchPhase::Moved, wobble);
        app.update();
        finger(&mut app, window, 1, TouchPhase::Ended, wobble);
        app.update();
        assert!(clicking(&app), "the tap was swallowed");
        assert_eq!(finger_at(&app), Some(at));
        app.update();
        assert!(!clicking(&app), "a tap was held past its frame");
        assert_eq!(scrolled(&app, body), 0.0);
    }

    #[test]
    fn a_finger_drawn_across_a_tall_panel_carries_as_the_mouse_does() {
        let (mut app, window) = phone();
        let body = tall_bag(&mut app);
        let at = Vec2::new(100.0, 200.0);
        let aside = at + Vec2::new(30.0, 5.0);
        finger(&mut app, window, 1, TouchPhase::Started, at);
        app.update();
        finger(&mut app, window, 1, TouchPhase::Moved, aside);
        app.update();
        assert!(clicking(&app));
        assert_eq!(finger_at(&app), Some(at), "not held where it landed");
        app.update();
        assert!(clicking(&app), "let go of mid-carry");
        assert_eq!(finger_at(&app), Some(aside));
        assert_eq!(scrolled(&app, body), 0.0);
    }

    #[test]
    fn a_second_finger_neither_scrolls_nor_drops_what_the_first_carries() {
        let (mut app, window) = phone();
        let body = tall_bag(&mut app);
        let aside = Vec2::new(130.0, 200.0);
        let start = Vec2::new(100.0, 200.0);
        finger(&mut app, window, 1, TouchPhase::Started, start);
        app.update();
        finger(&mut app, window, 1, TouchPhase::Moved, aside);
        app.update();
        app.update();
        let second = Vec2::new(200.0, 200.0);
        let up = second - Vec2::new(0.0, 60.0);
        for (phase, at) in [
            (TouchPhase::Started, second),
            (TouchPhase::Moved, up),
            (TouchPhase::Ended, up),
        ] {
            finger(&mut app, window, 2, phase, at);
            app.update();
            assert!(clicking(&app), "the second finger's {phase:?} dropped it");
            assert_eq!(finger_at(&app), Some(aside));
        }
        assert_eq!(scrolled(&app, body), 0.0);
    }

    #[test]
    fn a_second_finger_on_a_scrolling_panel_never_presses() {
        let (mut app, window) = phone();
        tall_bag(&mut app);
        let (first, second) = (Vec2::new(100.0, 200.0), Vec2::new(200.0, 200.0));
        let up = first - Vec2::new(0.0, 60.0);
        finger(&mut app, window, 1, TouchPhase::Started, first);
        app.update();
        finger(&mut app, window, 1, TouchPhase::Moved, up);
        app.update();
        finger(&mut app, window, 2, TouchPhase::Started, second);
        app.update();
        for id in [1, 2] {
            finger(&mut app, window, id, TouchPhase::Ended, second);
            for _ in 0..2 {
                app.update();
                assert!(!clicking(&app), "pressed as finger {id} lifted");
            }
        }
    }

    #[test]
    fn a_cancelled_finger_on_a_tall_panel_presses_nothing() {
        for moved in [0.0, 60.0] {
            let (mut app, window) = phone();
            tall_bag(&mut app);
            let at = Vec2::new(100.0, 200.0);
            finger(&mut app, window, 1, TouchPhase::Started, at);
            app.update();
            let to = at - Vec2::new(0.0, moved);
            finger(&mut app, window, 1, TouchPhase::Moved, to);
            app.update();
            finger(&mut app, window, 1, TouchPhase::Canceled, to);
            for _ in 0..2 {
                app.update();
                assert!(!clicking(&app), "cancelled after {moved} and pressed");
            }
        }
    }

    #[test]
    fn a_tall_panels_title_bar_is_pressed_at_once() {
        let (mut app, window) = phone();
        let body = tall_bag(&mut app);
        let bar = Vec2::new(100.0, 50.0);
        finger(&mut app, window, 1, TouchPhase::Started, bar);
        app.update();
        assert!(clicking(&app), "the bar was not taken hold of");
        let down = bar + Vec2::new(0.0, 60.0);
        finger(&mut app, window, 1, TouchPhase::Moved, down);
        app.update();
        assert!(clicking(&app));
        assert_eq!(finger_at(&app), Some(down));
        assert_eq!(scrolled(&app, body), 0.0, "a drag on the bar scrolled");
    }

    fn notches(app: &mut App) -> Vec<f32> {
        app.world_mut()
            .resource_mut::<Messages<MouseWheel>>()
            .drain()
            .map(|notch| notch.y)
            .collect()
    }

    #[test]
    fn two_fingers_spreading_on_the_world_zoom_in_and_click_nothing() {
        let (mut app, window) = phone();
        let (left, right) = (Vec2::new(400.0, 200.0), Vec2::new(500.0, 200.0));
        finger(&mut app, window, 1, TouchPhase::Started, left);
        finger(&mut app, window, 2, TouchPhase::Started, right);
        app.update();
        assert!(notches(&mut app).is_empty(), "two fingers landing zoomed");

        finger(
            &mut app,
            window,
            2,
            TouchPhase::Moved,
            right + Vec2::new(40.0, 0.0),
        );
        app.update();
        assert_eq!(notches(&mut app), [1.0]);
        assert!(!clicking(&app), "a pinch clicked");

        finger(&mut app, window, 2, TouchPhase::Ended, right);
        app.update();
        assert!(
            !clicking(&app),
            "the finger left behind was taken for a tap"
        );
    }

    #[test]
    fn a_thumb_resting_on_the_stick_can_pinch() {
        let (mut app, window) = phone();
        let (thumb, other) = (Vec2::new(150.0, 250.0), Vec2::new(420.0, 200.0));
        finger(&mut app, window, 1, TouchPhase::Started, thumb);
        app.update();
        finger(&mut app, window, 2, TouchPhase::Started, other);
        app.update();
        finger(
            &mut app,
            window,
            2,
            TouchPhase::Moved,
            other + Vec2::new(120.0, 0.0),
        );
        app.update();
        assert_eq!(notches(&mut app), [1.0]);
        assert!(!clicking(&app), "a pinch clicked");

        finger(
            &mut app,
            window,
            1,
            TouchPhase::Moved,
            thumb + Vec2::new(60.0, 0.0),
        );
        app.update();
        assert!(!held(&app, Action::Right), "the pinch walked");
    }

    #[test]
    fn a_thumb_resting_on_the_stick_and_a_tap_still_taps() {
        let (mut app, window) = phone();
        finger(
            &mut app,
            window,
            1,
            TouchPhase::Started,
            Vec2::new(150.0, 250.0),
        );
        app.update();
        finger(
            &mut app,
            window,
            2,
            TouchPhase::Started,
            Vec2::new(420.0, 200.0),
        );
        app.update();
        assert!(clicking(&app), "the tap was swallowed");
        assert!(notches(&mut app).is_empty());
    }

    #[test]
    fn two_fingers_closing_zoom_out() {
        let (mut app, window) = phone();
        let (left, right) = (Vec2::new(400.0, 200.0), Vec2::new(560.0, 200.0));
        finger(&mut app, window, 1, TouchPhase::Started, left);
        finger(&mut app, window, 2, TouchPhase::Started, right);
        app.update();
        finger(
            &mut app,
            window,
            2,
            TouchPhase::Moved,
            right - Vec2::new(60.0, 0.0),
        );
        app.update();
        assert_eq!(notches(&mut app), [-1.0]);
    }

    #[test]
    fn a_tap_on_a_deed_line_presses_its_key() {
        use crate::scenery::cart::Shafts;
        use crate::scenery::harvest::{Focused, What};

        let (mut app, window) = phone();
        app.world_mut().insert_resource(Focus(Some(Focused {
            entity: Entity::PLACEHOLDER,
            foot: Vec2::ZERO,
            what: What::Cart(Shafts {
                cart: rareicon_world::transport::cart::CartId(0),
                name: "Hand cart",
                offer: None,
                ride: None,
                near: Vec2::ZERO,
                top: 0.0,
            }),
            in_reach: true,
            pointed: false,
            lacking: None,
        })));
        let line = Vec2::new(330.0, 120.0);
        app.world_mut().spawn((
            Offer(1),
            ComputedNode {
                size: Vec2::new(90.0, 20.0),
                inverse_scale_factor: 1.0,
                ..default()
            },
            UiGlobalTransform::from_translation(line),
        ));
        finger(&mut app, window, 1, TouchPhase::Started, line);
        app.update();
        assert!(held(&app, Action::Open), "the Open line was not pressed");
        assert!(!held(&app, Action::Right), "a tap on the line walked");
        assert!(!clicking(&app), "a tap on the line clicked the world");
    }

    fn sneak_pad() -> Vec2 {
        let pad = PADS
            .iter()
            .find(|pad| pad.press == Press::Act(Action::Sneak))
            .unwrap();
        pad.middle(SCREEN)
    }

    #[test]
    fn offline_there_is_no_sneak_to_press() {
        let (mut app, window) = phone();
        finger(&mut app, window, 1, TouchPhase::Started, sneak_pad());
        app.update();
        assert!(!held(&app, Action::Sneak), "an offline phone pressed Sneak");
    }

    #[test]
    fn a_connected_phone_sneaks_from_its_pad() {
        let (mut app, window) = phone();
        app.insert_resource(CanSneak(true));
        finger(&mut app, window, 1, TouchPhase::Started, sneak_pad());
        app.update();
        assert!(held(&app, Action::Sneak), "the Sneak pad was not pressed");
    }

    #[test]
    fn a_plate_moved_clear_of_the_pads_covers_none() {
        let plate = Vec2::new(160.0, 120.0);
        for screen in [Vec2::new(667.0, 375.0), Vec2::new(750.0, 342.0), SCREEN] {
            for x in (0..screen.x as i32).step_by(25) {
                for y in (0..screen.y as i32).step_by(25) {
                    let at = clear_of_pads(Vec2::new(x as f32, y as f32), plate, screen);
                    let (low, high) = (at, at + plate);
                    for pad in &PADS {
                        let middle = pad.middle(screen);
                        let nearest = middle.clamp(low, high);
                        assert!(
                            nearest.distance(middle) > pad.radius,
                            "a plate at {at} covers {} on {screen}",
                            pad.text
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_resting_knob_is_clear_of_the_party_rows() {
        let rows_end = crate::ui::party::MARGIN + crate::ui::party::WIDTH;
        assert!(HOME.x - KNOB > rows_end, "the knob rests on the party rows");
    }

    #[test]
    fn a_tap_on_a_teammate_picks_them_rather_than_walking() {
        let (mut app, window) = phone();
        let row = Vec2::new(100.0, 160.0);
        app.world_mut().spawn((
            Pressable,
            ComputedNode {
                size: Vec2::new(150.0, 30.0),
                inverse_scale_factor: 1.0,
                ..default()
            },
            UiGlobalTransform::from_translation(row),
            InheritedVisibility::VISIBLE,
        ));
        finger(&mut app, window, 1, TouchPhase::Started, row);
        app.update();
        finger(
            &mut app,
            window,
            1,
            TouchPhase::Moved,
            row + Vec2::new(30.0, 0.0),
        );
        app.update();
        assert!(!held(&app, Action::Right), "a tap on the row walked");
        assert!(clicking(&app), "the row was not pressed");
    }

    #[test]
    fn nothing_is_drawn_over_the_hotbar_on_a_small_phone() {
        let screen = Vec2::new(667.0, 375.0);
        let bar = 9.0 * theme::CELL_SIZE + 8.0 * theme::GAP;
        let clear_of_it = (screen.x - bar) / 2.0;
        let above_it = theme::CELL_SIZE + 20.0;
        for pad in PADS.iter().filter(|pad| pad.anchor == BOTTOM_RIGHT) {
            let beside = -pad.at.x + pad.radius <= clear_of_it;
            let over = -pad.at.y - pad.radius >= above_it;
            assert!(beside || over, "{} covers the hotbar", pad.text);
        }
        let stick_beside = HOME.x + REACH <= clear_of_it;
        let stick_over = -HOME.y - REACH >= above_it;
        assert!(
            stick_beside || stick_over,
            "the resting stick covers the hotbar"
        );
    }

    #[test]
    fn a_tap_on_bag_opens_the_bag_by_its_key() {
        let (mut app, window) = phone();
        let bag = PADS
            .iter()
            .find(|pad| pad.press == Press::Open(Panel::Bag))
            .expect("a bag button");
        finger(&mut app, window, 4, TouchPhase::Started, bag.middle(SCREEN));
        app.update();
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(Panel::Bag.key().is_some_and(|key| keys.just_pressed(key)));
    }

    #[test]
    fn a_tap_on_menu_presses_escape_for_the_options() {
        let (mut app, window) = phone();
        let menu = PADS
            .iter()
            .find(|pad| pad.press == Press::Back)
            .expect("a menu button");
        finger(
            &mut app,
            window,
            4,
            TouchPhase::Started,
            menu.middle(SCREEN),
        );
        app.update();
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(keys.just_pressed(KeyCode::Escape));
    }

    #[test]
    fn a_press_just_off_the_rim_still_lands() {
        let slash = &PADS[0];
        let off = slash.middle(SCREEN) + Vec2::new(0.0, slash.radius + SLOP * 0.5);
        assert_eq!(
            pad_under(off, SCREEN, true).map(|pad| pad.press),
            Some(slash.press)
        );
    }

    #[test]
    fn every_panel_with_a_key_has_a_pad() {
        for panel in Panel::ALL.iter().filter(|panel| panel.key().is_some()) {
            assert!(
                PADS.iter().any(|pad| pad.press == Press::Open(*panel)),
                "{panel:?} cannot be opened by thumb"
            );
        }
    }

    #[test]
    fn a_tap_on_the_map_pad_opens_the_map_and_the_pads_under_it_are_dead() {
        let (mut app, window) = phone();
        app.init_resource::<crate::ui::map::WorldMap>()
            .add_systems(Update, crate::ui::map::toggle);
        let map = PADS.iter().find(|pad| pad.press == Press::Map).unwrap();
        let at = map.middle(SCREEN);
        finger(&mut app, window, 1, TouchPhase::Started, at);
        app.update();
        finger(&mut app, window, 1, TouchPhase::Ended, at);
        app.update();
        assert!(app.world().resource::<crate::ui::map::WorldMap>().open);

        let slash = PADS[0].middle(SCREEN);
        for at in [slash, Vec2::new(120.0, 300.0)] {
            finger(&mut app, window, 2, TouchPhase::Started, at);
            app.update();
            assert!(!held(&app, Action::Slash), "a pad under the map swung");
            assert_eq!(finger_at(&app), Some(at), "the map was not pressed");
            finger(&mut app, window, 2, TouchPhase::Ended, at);
            app.update();
        }
    }

    /// Every width, since the two anchors slide past each other with it. 568
    /// by 320 is the smallest phone held on its side.
    #[test]
    fn pads_do_not_overlap() {
        for (wide, high) in (568..=960).flat_map(|wide| [320, 342, 375].map(|high| (wide, high))) {
            let phone = Vec2::new(wide as f32, high as f32);
            for (i, a) in PADS.iter().enumerate() {
                let (low, far) = (a.middle(phone) - a.radius, a.middle(phone) + a.radius);
                assert!(
                    low.min_element() >= 0.0 && far.cmple(phone).all(),
                    "{} hangs off {phone}",
                    a.text
                );
                for b in &PADS[i + 1..] {
                    assert!(
                        a.middle(phone).distance(b.middle(phone)) > a.radius + b.radius,
                        "{} and {} overlap on {phone}",
                        a.text,
                        b.text
                    );
                }
            }
        }
    }
}
