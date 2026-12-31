//! Pins on the world map: what the player holds, the rest of their party, the
//! shops and stations of the places they know, where a quest's step is done,
//! and a waypoint a click or a tap sets, which the HUD then points to.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::tasks::{block_on, poll_once};
use bevy::window::PrimaryWindow;
use bevy_tasker::SpawnedTask;
use kbve_i18n::I18n;
use rareicon_world::deed::{Deed, Holding};
use rareicon_world::estate::{Rebuilt, Town};
use rareicon_world::generated::Regrown;
use rareicon_world::landmarks::{self, Errand, Landmark};
use rareicon_world::quests::{Journal, Underway};
use rareicon_world::settle::network::building_whole;

use super::known::Known;
use super::map::{Framing, MapRoot, SPAN, WorldMap};
use super::pointed::Pointed;
use super::shut::ShutBox;
use super::widget::label;
use super::{Open, Panel, Tip, Told, theme, ui_cursor};
use crate::GameSet;
use crate::actor::party::PartyMember;
use crate::actor::player::Player;
use crate::i18n::keys::map::pin as words;
use crate::input::Finger;
use crate::world::chunk::TILE_SIZE;

/// Party pins kept ready; more than this are not drawn.
const PARTY: usize = 6;

const PIN: f32 = 9.0;
const SMALL_PIN: f32 = 7.0;
const GOAL: f32 = 13.0;
const WAYPOINT: f32 = 12.0;

/// How near a press must land to a pin to be on it, in the interface's
/// pixels.
const ON_PIN: f32 = 14.0;

/// How far a press may slide and still be a click or a tap.
const STRAY: f32 = 10.0;

/// Places read in one go on the worker: a place not laid out is laid out to
/// be read, and the pins found so far should not wait on them all.
const READ_AT_ONCE: usize = 4;

/// Seconds before a place that could not be read whole is tried again.
const AGAIN_SECS: f32 = 2.0;

/// Where the player asked to go, in tiles.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct Waypoint(pub Option<Vec2>);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Goal,
    Home,
    Station,
    Shop,
}

impl Kind {
    fn drawn(self) -> (Color, f32) {
        match self {
            Kind::Goal => (theme::BRASS, GOAL),
            Kind::Home => (theme::ACCENT, PIN),
            Kind::Station => (theme::STEEL, SMALL_PIN),
            Kind::Shop => (theme::PARCHMENT, SMALL_PIN),
        }
    }
}

/// A pin that stays where it is until something changes.
#[derive(Clone, Debug, PartialEq)]
struct Spot {
    kind: Kind,
    /// In tiles.
    at: Vec2,
    /// What its row calls it, where a row does.
    name: Option<&'static str>,
}

/// What a worker is asked: everything the pins are worked out from.
struct Asked {
    /// The places to mark, nearest first.
    towns: Vec<Town>,
    read: Read,
    homes: Vec<Holding>,
    quests: Vec<Underway>,
    /// Where the player stands, in world pixels.
    from: Vec2,
}

type Read = HashMap<Town, Arc<[Landmark]>>;

struct Worked {
    read: Read,
    spots: Vec<Spot>,
    /// Places are still to be read.
    more: bool,
    /// One of them could not be read whole yet.
    wait: bool,
}

#[derive(Resource, Default)]
struct Charted {
    spots: Vec<Spot>,
}

#[derive(Resource, Default)]
struct Charting {
    read: Read,
    stale: bool,
    working: Option<SpawnedTask<Worked>>,
    /// Not before this, in seconds of the app's time.
    after: f32,
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum Pin {
    /// By its place in [`Charted`].
    Spot(usize, Kind),
    Party(usize),
    Waypoint,
}

impl Pin {
    fn side(self) -> f32 {
        match self {
            Pin::Spot(_, kind) => kind.drawn().1,
            Pin::Party(_) => PIN,
            Pin::Waypoint => WAYPOINT,
        }
    }
}

/// The tile a pin is drawn at, while it is.
#[derive(Component, Default, Clone, Copy, PartialEq, Debug)]
struct Shown(Option<Vec2>);

pub struct PinPlugin;

impl Plugin for PinPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(super::known::KnownPlugin)
            .init_resource::<Waypoint>()
            .init_resource::<Charted>()
            .init_resource::<Charting>()
            .add_systems(Update, raise.run_if(not(any_with_component::<Pin>)))
            .add_systems(Update, (mark, name).chain().in_set(GameSet::Input))
            .add_systems(
                Update,
                (notice, chart, stick, place)
                    .chain()
                    .in_set(GameSet::Present)
                    .after(super::map::Drawn),
            );
        crate::front::on_leaving(app, let_go);
    }
}

/// The next world has pins of its own.
fn let_go(
    mut charting: ResMut<Charting>,
    mut charted: ResMut<Charted>,
    mut waypoint: ResMut<Waypoint>,
) {
    *charting = Charting::default();
    charted.spots.clear();
    waypoint.0 = None;
}

fn dot(colour: Color, side: f32) -> impl Bundle {
    (
        Node {
            width: Val::Px(side),
            height: Val::Px(side),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(side / 2.0)),
            ..default()
        },
        BackgroundColor(colour),
        BorderColor::all(theme::SHADOW),
        Pickable::IGNORE,
    )
}

fn pin(pin: Pin, colour: Color) -> impl Bundle {
    let side = pin.side();
    (
        pin,
        Shown::default(),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Px(side),
            height: Val::Px(side),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(side / 2.0)),
            display: Display::None,
            ..default()
        },
        BackgroundColor(colour),
        BorderColor::all(theme::SHADOW),
        Pickable::IGNORE,
    )
}

fn raise(mut commands: Commands, root: Query<Entity, With<MapRoot>>, i18n: Res<I18n>) {
    let Ok(root) = root.single() else {
        return;
    };
    commands.entity(root).with_children(|map| {
        for at in 0..PARTY {
            map.spawn(pin(Pin::Party(at), theme::OURS));
        }
        map.spawn((pin(Pin::Waypoint, theme::PICKED), ZIndex(2)));
        map.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(theme::PAD),
                bottom: Val::Px(theme::PAD),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(theme::GAP),
                padding: UiRect::all(Val::Px(theme::GAP)),
                border_radius: BorderRadius::all(Val::Px(theme::RADIUS)),
                ..default()
            },
            BackgroundColor(theme::PLATE),
            ZIndex(3),
            Pickable::IGNORE,
        ))
        .with_children(|legend| {
            for (word, colour) in [
                (words::HOME, Kind::Home.drawn().0),
                (words::PARTY, theme::OURS),
                (words::STATION, Kind::Station.drawn().0),
                (words::SHOP, Kind::Shop.drawn().0),
                (words::GOAL, Kind::Goal.drawn().0),
                (words::WAYPOINT, theme::PICKED),
            ] {
                legend.spawn((
                    Node {
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(theme::ROW_GAP),
                        ..default()
                    },
                    Pickable::IGNORE,
                    children![
                        dot(colour, PIN),
                        label(i18n.get(word), theme::SMALL_TEXT, theme::INK)
                    ],
                ));
            }
        });
    });
}

/// Where the pointer is, a finger's included, and what of the interface is
/// over the map there.
#[derive(SystemParam)]
struct Pointer<'w, 's> {
    window: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    finger: Res<'w, Finger>,
    scale: Res<'w, UiScale>,
    open: Res<'w, Open>,
    panels: Query<
        'w,
        's,
        (
            &'static Panel,
            &'static ComputedNode,
            &'static UiGlobalTransform,
        ),
    >,
    boxes: Query<'w, 's, &'static Pointed, With<ShutBox>>,
}

impl Pointer<'_, '_> {
    fn at(&self) -> Option<Vec2> {
        ui_cursor(self.window.single().ok()?, &self.finger, &self.scale)
    }

    fn off_the_map(&self, at: Vec2) -> bool {
        self.boxes.iter().any(|over| *over != Pointed::None)
            || self
                .panels
                .iter()
                .any(|(panel, node, to)| self.open.is_open(*panel) && super::covers(node, to, at))
    }
}

/// The tile of the drawn pin nearest `at`, if `at` is on one.
fn under<'a>(
    framing: &Framing,
    at: Vec2,
    pins: impl Iterator<Item = (&'a Pin, &'a Shown)>,
) -> Option<(Pin, Vec2)> {
    pins.filter_map(|(pin, shown)| Some((*pin, shown.0?)))
        .map(|(pin, tile)| (framing.on_screen(tile).distance(at), pin, tile))
        .filter(|(off, ..)| *off <= ON_PIN)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, pin, tile)| (pin, tile))
}

/// A click or a tap on the settled map sets the waypoint there, or on the pin
/// it lands on, and lifts it when it lands on the waypoint. On the release: a
/// finger that slides or is joined by another is not asking for one.
fn mark(
    framing: Res<Framing>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    pointer: Pointer,
    pins: Query<(&Pin, &Shown)>,
    mut waypoint: ResMut<Waypoint>,
    mut pressed: Local<Option<Vec2>>,
) {
    if !framing.shown || !framing.settled {
        *pressed = None;
        return;
    }
    let at = pointer.at();
    if mouse.just_pressed(MouseButton::Left) {
        *pressed = at.filter(|at| !pointer.off_the_map(*at));
    } else if let (Some(from), Some(at)) = (*pressed, at)
        && from.distance(at) > STRAY
    {
        *pressed = None;
    }
    if !mouse.just_released(MouseButton::Left) {
        return;
    }
    let Some(at) = pressed.take() else {
        return;
    };
    // The mouse is let go of as a pinch begins, its fingers still down.
    if touches.iter().next().is_some() {
        return;
    }
    let lifted = waypoint
        .0
        .is_some_and(|tile| framing.on_screen(tile).distance(at) <= ON_PIN);
    waypoint.0 = match lifted {
        true => None,
        false => Some(
            under(&framing, at, pins.iter()).map_or_else(|| framing.tile_at(at), |(_, tile)| tile),
        ),
    };
}

/// What the pin under the pointer is called, by its row.
fn name(
    framing: Res<Framing>,
    pointer: Pointer,
    pins: Query<(&Pin, &Shown)>,
    charted: Res<Charted>,
    tip: Option<ResMut<Tip>>,
) {
    if !framing.shown || !framing.settled {
        return;
    }
    let (Some(mut tip), Some(at)) = (tip, pointer.at()) else {
        return;
    };
    if pointer.off_the_map(at) {
        return;
    }
    if let Some((Pin::Spot(nth, _), _)) = under(&framing, at, pins.iter())
        && let Some(name) = charted.spots.get(nth).and_then(|spot| spot.name)
    {
        tip.0 = Some(Told::of(name));
    }
}

/// Whether what the pins are worked out from has changed. Only change ticks
/// are looked at: a frame on which nothing did asks nothing.
#[allow(clippy::too_many_arguments)]
fn notice(
    mut charting: ResMut<Charting>,
    known: Res<Known>,
    me: Option<Res<crate::net::Me>>,
    map: Option<Res<WorldMap>>,
    deeds: Query<(), Changed<Deed>>,
    mut undone: RemovedComponents<Deed>,
    journals: Query<(), Changed<Journal>>,
    mut rebuilt: MessageReader<Rebuilt>,
    mut regrown: MessageReader<Regrown>,
    mut was_open: Local<bool>,
) {
    let open = map.is_some_and(|map| map.open);
    // The nearest shop is another by the time the map is looked at.
    let opened = open && !*was_open;
    if *was_open != open {
        *was_open = open;
    }
    let restood = rebuilt.read().count() > 0;
    let grown: Vec<IVec2> = regrown.read().map(|regrown| regrown.region).collect();
    let changed = opened
        || restood
        || !grown.is_empty()
        || known.is_changed()
        || me.is_some_and(|me| me.is_changed())
        || !deeds.is_empty()
        || undone.read().count() > 0
        || !journals.is_empty();
    if !changed {
        return;
    }
    charting.stale = true;
    if restood {
        charting
            .read
            .retain(|town, _| matches!(town, Town::Region(_)));
    }
    for region in grown {
        charting.read.remove(&Town::Region(region));
    }
}

/// The pins worked out again on a worker, one asking at a time.
fn chart(
    time: Res<Time>,
    mut charting: ResMut<Charting>,
    mut charted: ResMut<Charted>,
    known: Res<Known>,
    me: Option<Res<crate::net::Me>>,
    players: Query<&Transform, With<Player>>,
    deeds: Query<&Deed>,
    journals: Query<&Journal>,
) {
    if charting.working.is_none() && !charting.stale {
        return;
    }
    if let Some(task) = charting.working.as_mut() {
        let Some(worked) = block_on(poll_once(task)) else {
            return;
        };
        charting.working = None;
        // Something changed meanwhile: what was read may be of the old place.
        if !charting.stale {
            charting.read = worked.read;
        }
        charting.stale |= worked.more;
        if worked.wait {
            charting.after = time.elapsed_secs() + AGAIN_SECS;
        }
        if charted.spots != worked.spots {
            charted.spots = worked.spots;
        }
        return;
    }
    let Some(body) = players.iter().next() else {
        return;
    };
    if time.elapsed_secs() < charting.after {
        return;
    }
    charting.stale = false;
    let from = body.translation.truncate();
    let me = me.map(|me| me.0.player_id);
    let asked = Asked {
        towns: known.towns().collect(),
        read: charting.read.clone(),
        homes: deeds
            .iter()
            .filter(|deed| Some(deed.holder) == me)
            .map(|deed| deed.holding)
            .collect(),
        quests: journals
            .iter()
            .find(|journal| Some(journal.player) == me)
            .map(|journal| journal.open.clone())
            .unwrap_or_default(),
        from,
    };
    charting.working = Some(bevy_tasker::spawn(async move { work_out(asked) }));
}

fn work_out(asked: Asked) -> Worked {
    let tile = TILE_SIZE as f32;
    let from = asked.from / tile;
    let mut read = asked.read;
    // No further than the map's ground goes, or a well-travelled player's
    // every town would be laid out.
    let mut towns: Vec<(f32, Town)> = asked
        .towns
        .into_iter()
        .filter_map(|town| Some((landmarks::lies(town)?.distance(from), town)))
        .filter(|(off, _)| *off <= SPAN as f32)
        .collect();
    towns.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut left = READ_AT_ONCE;
    let (mut more, mut wait) = (false, false);
    for (_, town) in &towns {
        if read.contains_key(town) {
            continue;
        }
        if left == 0 {
            more = true;
            break;
        }
        left -= 1;
        match building_whole(|| landmarks::of(*town)) {
            Ok(found) => {
                read.insert(*town, found.into());
            }
            Err(_) => (more, wait) = (true, true),
        }
    }

    let marks: Vec<Landmark> = towns
        .iter()
        .filter_map(|(_, town)| read.get(town))
        .flat_map(|marks| marks.iter().cloned())
        .collect();
    let spot = |kind, at: Vec2, name| Spot {
        kind,
        at: at / tile,
        name,
    };
    let mut spots: Vec<Spot> = Vec::new();
    for open in &asked.quests {
        let Some(at) = landmarks::goal(open, asked.from, &marks) else {
            continue;
        };
        let name = marks.iter().find(|mark| mark.at == at).map(|m| m.name);
        let goal = spot(Kind::Goal, at, name);
        if !spots.contains(&goal) {
            spots.push(goal);
        }
    }
    spots.extend(
        asked
            .homes
            .iter()
            .filter_map(|holding| holding.front_step())
            .map(|step| spot(Kind::Home, step, None)),
    );
    spots.extend(marks.iter().map(|mark| {
        let kind = match mark.errand {
            Errand::Craft(_) => Kind::Station,
            Errand::Shop { .. } => Kind::Shop,
        };
        spot(kind, mark.at, Some(mark.name))
    }));
    Worked {
        read,
        spots,
        more,
        wait,
    }
}

/// A pin raised for each spot, whenever the spots are worked out anew.
fn stick(
    mut commands: Commands,
    charted: Res<Charted>,
    root: Query<Entity, With<MapRoot>>,
    pins: Query<(Entity, &Pin)>,
) {
    if !charted.is_changed() {
        return;
    }
    let Ok(root) = root.single() else {
        return;
    };
    for (entity, pin) in &pins {
        if matches!(pin, Pin::Spot(..)) {
            commands.entity(entity).despawn();
        }
    }
    commands.entity(root).with_children(|map| {
        for (nth, spot) in charted.spots.iter().enumerate() {
            let over = i32::from(matches!(spot.kind, Kind::Goal | Kind::Home));
            let (colour, _) = spot.kind.drawn();
            map.spawn((pin(Pin::Spot(nth, spot.kind), colour), ZIndex(over)));
        }
    });
}

/// Each pin put where the map draws its tile, when the map or the pin moved.
/// Of shops and stations that would lie on each other the first is drawn, by
/// cells of the ground, so none winks as the map slides under a walker.
fn place(
    framing: Res<Framing>,
    charted: Res<Charted>,
    waypoint: Res<Waypoint>,
    party: Query<Ref<Transform>, (With<PartyMember>, Without<Player>)>,
    raised: Query<(), Added<Pin>>,
    mut gone: RemovedComponents<PartyMember>,
    mut pins: Query<(&Pin, &mut Node, &mut Shown)>,
) {
    let left = gone.read().count() > 0;
    if !framing.shown {
        return;
    }
    let moved = framing.is_changed()
        || charted.is_changed()
        || waypoint.is_changed()
        || left
        || !raised.is_empty()
        || party.iter().any(|body| body.is_changed());
    if !moved {
        return;
    }
    let party: Vec<Vec2> = party
        .iter()
        .take(PARTY)
        .map(|body| body.translation.truncate() / TILE_SIZE as f32)
        .collect();
    let cell = framing.tiles_across(SMALL_PIN).max(f32::EPSILON);
    let mut taken: HashSet<IVec2> = HashSet::new();
    let mut clear: HashSet<usize> = HashSet::new();
    for (nth, spot) in charted.spots.iter().enumerate() {
        let small = matches!(spot.kind, Kind::Station | Kind::Shop);
        if !small || taken.insert((spot.at / cell).floor().as_ivec2()) {
            clear.insert(nth);
        }
    }
    for (pin, mut node, mut shown) in &mut pins {
        let tile = match pin {
            Pin::Spot(nth, _) => charted
                .spots
                .get(*nth)
                .filter(|_| clear.contains(nth))
                .map(|spot| spot.at),
            Pin::Party(nth) => party.get(*nth).copied(),
            Pin::Waypoint => waypoint.0,
        }
        .filter(|tile| framing.inside(framing.on_screen(*tile)));
        shown.set_if_neq(Shown(tile));
        let display = match tile {
            Some(_) => Display::Flex,
            None => Display::None,
        };
        if node.display != display {
            node.display = display;
        }
        if let Some(tile) = tile {
            let corner = framing.on_screen(tile) - pin.side() / 2.0;
            let (left, top) = (Val::Px(corner.x), Val::Px(corner.y));
            if node.left != left || node.top != top {
                node.left = left;
                node.top = top;
            }
        }
    }
}

/// Which of eight ways `to` lies from `from`, north up: nought is north, and
/// on round clockwise.
pub fn eighth(from: Vec2, to: Vec2) -> usize {
    let off = to - from;
    let clockwise_from_north = off.x.atan2(off.y).to_degrees().rem_euclid(360.0);
    ((clockwise_from_north + 22.5) / 45.0) as usize % 8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_is_named_by_the_eighth_it_falls_in() {
        let here = Vec2::new(10.0, 10.0);
        assert_eq!(eighth(here, here + Vec2::Y), 0);
        assert_eq!(eighth(here, here + Vec2::new(1.0, 1.0)), 1);
        assert_eq!(eighth(here, here + Vec2::X), 2);
        assert_eq!(eighth(here, here - Vec2::Y), 4);
        assert_eq!(eighth(here, here - Vec2::X), 6);
        assert_eq!(eighth(here, here + Vec2::new(-1.0, 1.0)), 7);
    }

    use bevy::input::ButtonState;
    use bevy::input::mouse::MouseButtonInput;
    use bevy::input::touch::{TouchInput, TouchPhase};
    use mmorpg_net::JoinAccepted;
    use rareicon_world::quests::FIRST;
    use rareicon_world::settlement::{RowId, settlements};

    use crate::net::Me;

    const SCREEN: Vec2 = Vec2::new(800.0, 400.0);

    fn rareford() -> (Town, Vec2) {
        let row = settlements()
            .iter()
            .find(|row| row.slug == "rareford")
            .expect("a row for rareford");
        let middle = row.origin.as_vec2() + row.extent.as_vec2() / 2.0;
        (Town::Row(RowId::of("rareford")), middle)
    }

    /// The map settled over Rareford, a phone and a mouse to press it with,
    /// and player 7 standing in the middle of it.
    fn game() -> App {
        let (_, middle) = rareford();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin))
            .add_plugins(crate::touch::TouchPlugin)
            .init_resource::<UiScale>()
            .init_resource::<crate::input::Bindings>()
            .init_resource::<Open>()
            .init_resource::<Known>()
            .init_resource::<Waypoint>()
            .init_resource::<Charted>()
            .init_resource::<Charting>()
            .add_message::<Rebuilt>()
            .add_message::<Regrown>()
            .insert_resource(crate::i18n::english())
            .insert_resource(Framing::settled_over(middle, SCREEN))
            .init_resource::<WorldMap>()
            .insert_resource(Me(JoinAccepted {
                player_id: 7,
                name: "guest".into(),
                guest: true,
            }))
            .add_systems(
                Update,
                (
                    raise.run_if(not(any_with_component::<Pin>)),
                    mark,
                    notice,
                    chart,
                    stick,
                    place,
                )
                    .chain(),
            );
        app.world_mut().resource_mut::<WorldMap>().open = true;
        let mut window = Window::default();
        window.resolution.set(SCREEN.x, SCREEN.y);
        app.world_mut().spawn((window, PrimaryWindow));
        app.world_mut().spawn((MapRoot, Node::default()));
        let at = middle * TILE_SIZE as f32;
        app.world_mut()
            .spawn((Player, Transform::from_translation(at.extend(0.0))));
        app.world_mut().run_schedule(Startup);
        app
    }

    /// Runs until the worker has nothing left to say.
    fn settle(app: &mut App) {
        for _ in 0..2000 {
            app.update();
            let charting = app.world().resource::<Charting>();
            if charting.working.is_none() && !charting.stale {
                app.update();
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the pins were never worked out");
    }

    fn shown(app: &mut App, of: impl Fn(&Pin) -> bool) -> Vec<Vec2> {
        let world = app.world_mut();
        world
            .query::<(&Pin, &Shown, &Node)>()
            .iter(world)
            .filter(|(pin, ..)| of(pin))
            .filter_map(|(_, shown, node)| {
                assert_eq!(shown.0.is_some(), node.display == Display::Flex);
                shown.0
            })
            .collect()
    }

    fn spots(app: &mut App, kind: Kind) -> Vec<Vec2> {
        shown(app, |pin| matches!(pin, Pin::Spot(_, of) if *of == kind))
    }

    #[test]
    fn buying_a_house_adds_a_pin_at_its_door_and_selling_it_takes_it_away() {
        let mut app = game();
        settle(&mut app);
        assert!(spots(&mut app, Kind::Home).is_empty());

        let (town, _) = rareford();
        let house = rareicon_world::settlement::standing()
            .find(|stood| stood.lot.for_sale && stood.at.town == town)
            .expect("a house for sale in rareford");
        let holding = Holding::House(house.house);
        let door = holding.front_step().unwrap() / TILE_SIZE as f32;
        let theirs = Deed { holding, holder: 8 };
        let deed = app.world_mut().spawn(theirs).id();
        settle(&mut app);
        assert!(spots(&mut app, Kind::Home).is_empty(), "somebody else's");

        app.world_mut()
            .entity_mut(deed)
            .insert(Deed { holding, holder: 7 });
        settle(&mut app);
        assert_eq!(spots(&mut app, Kind::Home), [door]);

        app.world_mut().despawn(deed);
        settle(&mut app);
        assert!(spots(&mut app, Kind::Home).is_empty(), "a house sold");
    }

    #[test]
    fn shops_and_stations_are_pinned_in_a_known_place_alone() {
        let mut app = game();
        settle(&mut app);
        assert!(spots(&mut app, Kind::Shop).is_empty());
        assert!(spots(&mut app, Kind::Station).is_empty());

        let (town, _) = rareford();
        app.insert_resource(Known::of([town]));
        settle(&mut app);
        assert!(!spots(&mut app, Kind::Shop).is_empty());
        assert!(!spots(&mut app, Kind::Station).is_empty());
    }

    #[test]
    fn a_quests_goal_is_pinned_and_moves_with_its_step() {
        let mut app = game();
        let (town, _) = rareford();
        app.insert_resource(Known::of([town]));
        let on = |step| Journal {
            player: 7,
            open: vec![Underway {
                quest: FIRST.into(),
                step,
                counts: vec![0],
            }],
            done: Vec::new(),
        };
        let body = app.world_mut().spawn(on(0)).id();
        settle(&mut app);
        assert!(spots(&mut app, Kind::Goal).is_empty(), "a flower anywhere");

        app.world_mut().entity_mut(body).insert(on(2));
        settle(&mut app);
        let making = spots(&mut app, Kind::Goal);
        assert_eq!(making.len(), 1);
        app.world_mut().entity_mut(body).insert(on(3));
        settle(&mut app);
        let selling = spots(&mut app, Kind::Goal);
        assert_eq!(selling.len(), 1);
        assert_ne!(making, selling);
    }

    #[test]
    fn nothing_is_asked_of_a_worker_while_nothing_changes() {
        let mut app = game();
        settle(&mut app);
        for _ in 0..5 {
            app.update();
            let charting = app.world().resource::<Charting>();
            assert!(charting.working.is_none() && !charting.stale);
        }
    }

    fn window(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(world)
            .unwrap()
    }

    fn button(app: &mut App, state: ButtonState, at: Vec2) {
        let window = window(app);
        let world = app.world_mut();
        let mut seen = world.get_mut::<Window>(window).unwrap();
        seen.set_cursor_position(Some(at));
        world.write_message(MouseButtonInput {
            button: MouseButton::Left,
            state,
            window,
        });
        app.update();
    }

    fn click(app: &mut App, at: Vec2) {
        button(app, ButtonState::Pressed, at);
        button(app, ButtonState::Released, at);
    }

    fn finger(app: &mut App, id: u64, phase: TouchPhase, at: Vec2) {
        let window = window(app);
        app.world_mut().write_message(TouchInput {
            phase,
            position: at,
            window,
            force: None,
            id,
        });
    }

    fn tap(app: &mut App, at: Vec2) {
        finger(app, 1, TouchPhase::Started, at);
        app.update();
        finger(app, 1, TouchPhase::Ended, at);
        app.update();
    }

    fn waypoint(app: &App) -> Option<Vec2> {
        app.world().resource::<Waypoint>().0
    }

    #[test]
    fn a_click_sets_the_waypoint_and_a_click_on_it_lifts_it() {
        let mut app = game();
        let at = Vec2::new(600.0, 120.0);
        click(&mut app, at);
        let tile = app.world().resource::<Framing>().tile_at(at);
        assert_eq!(waypoint(&app), Some(tile));
        assert_eq!(shown(&mut app, |pin| *pin == Pin::Waypoint), [tile]);
        click(&mut app, at + Vec2::new(3.0, 0.0));
        assert_eq!(waypoint(&app), None);
        assert!(shown(&mut app, |pin| *pin == Pin::Waypoint).is_empty());
    }

    /// On either half: the left is the stick's while the map is shut.
    #[test]
    fn a_tap_sets_the_waypoint_and_a_tap_on_it_lifts_it() {
        for at in [Vec2::new(600.0, 120.0), Vec2::new(120.0, 300.0)] {
            let mut app = game();
            tap(&mut app, at);
            let tile = app.world().resource::<Framing>().tile_at(at);
            assert_eq!(waypoint(&app), Some(tile), "tapped at {at}");
            tap(&mut app, at);
            assert_eq!(waypoint(&app), None, "tapped again at {at}");
        }
    }

    #[test]
    fn a_pinch_or_a_slide_sets_no_waypoint() {
        let mut app = game();
        let (one, two) = (Vec2::new(300.0, 200.0), Vec2::new(500.0, 200.0));
        finger(&mut app, 1, TouchPhase::Started, one);
        app.update();
        finger(&mut app, 2, TouchPhase::Started, two);
        app.update();
        finger(&mut app, 2, TouchPhase::Moved, two + Vec2::X * 200.0);
        app.update();
        app.update();
        finger(&mut app, 1, TouchPhase::Ended, one);
        app.update();
        finger(&mut app, 2, TouchPhase::Ended, two);
        app.update();
        app.update();
        assert_eq!(waypoint(&app), None, "a pinch");

        finger(&mut app, 3, TouchPhase::Started, one);
        app.update();
        finger(&mut app, 3, TouchPhase::Moved, one + Vec2::X * 60.0);
        app.update();
        finger(&mut app, 3, TouchPhase::Ended, one + Vec2::X * 60.0);
        app.update();
        assert_eq!(waypoint(&app), None, "a slide");
    }

    #[test]
    fn a_press_on_a_pin_sets_the_waypoint_on_it_and_one_on_the_close_box_none() {
        let mut app = game();
        let (town, _) = rareford();
        app.insert_resource(Known::of([town]));
        settle(&mut app);
        let shop = spots(&mut app, Kind::Shop)[0];
        let at = app.world().resource::<Framing>().on_screen(shop);
        click(&mut app, at);
        assert_eq!(waypoint(&app), Some(shop));

        app.world_mut().resource_mut::<Waypoint>().0 = None;
        app.world_mut()
            .spawn((ShutBox::on(Entity::PLACEHOLDER), Pointed::Hovered));
        click(&mut app, at);
        assert_eq!(waypoint(&app), None, "a press on the close box");
    }
}
