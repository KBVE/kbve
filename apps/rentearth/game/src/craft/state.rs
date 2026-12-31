//! The starship's switches, kept as bits on its root: locked (its ramp,
//! gangway and door shut, and nobody boards), engines running, cabin lights
//! on. Its ramps are out only landed and unlocked. Sat aboard, a row of
//! buttons over the launch button throws them.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::actors::people::Player;
use crate::actors::select::Press;
use crate::craft::aboard::Ships;
use crate::craft::launch::{Launch, Rig};
use crate::craft::seat::Sitting;
use crate::places::circuit::{Circuits, Power};
use crate::ui;
use kbve_registry::fit::Misfit;

bitflags::bitflags! {
    #[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ShipState: u8 {
        const LOCKED = 1;
        const ENGINES = 1 << 1;
        const LIGHTS = 1 << 2;
    }
}

impl Default for ShipState {
    fn default() -> Self {
        ShipState::LIGHTS
    }
}

impl ShipState {
    /// Whether its ramp and gangway stand out: down, and not locked.
    pub fn ramps_out(self, landed: bool) -> bool {
        landed && !self.contains(ShipState::LOCKED)
    }
}

pub struct StatePlugin;

impl Plugin for StatePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (fit, follow, offer, throw, power)
                .chain()
                .in_set(crate::base::Phase::Launch),
        );
    }
}

/// What a switch's button says, and the bit it throws.
fn switches(state: ShipState, landed: bool) -> Vec<(&'static str, ShipState)> {
    let mut all = Vec::new();
    if landed {
        all.push((
            match state.contains(ShipState::LOCKED) {
                true => "Unlock",
                false => "Lock",
            },
            ShipState::LOCKED,
        ));
        all.push((
            match state.contains(ShipState::ENGINES) {
                true => "Engines off",
                false => "Engines on",
            },
            ShipState::ENGINES,
        ));
    }
    all.push((
        match state.contains(ShipState::LIGHTS) {
            true => "Lights off",
            false => "Lights on",
        },
        ShipState::LIGHTS,
    ));
    all
}

/// The buttons' places, in a row over the launch button.
fn laid_out(window: &Window, count: usize) -> Vec<Rect> {
    const WIDE: f32 = 150.0;
    const GAP: f32 = 12.0;
    let room = ui::room(window);
    let across = count as f32 * WIDE + (count as f32 - 1.0) * GAP;
    (0..count)
        .map(|n| {
            let x = (room.x - across) * 0.5 + n as f32 * (WIDE + GAP) + WIDE * 0.5;
            Rect::from_center_size(Vec2::new(x, room.y - 190.0), Vec2::new(WIDE, 36.0))
        })
        .collect()
}

fn fit(mut commands: Commands, rig: Option<Res<Rig>>, states: Query<(), With<ShipState>>) {
    if let Some(rig) = rig
        && !states.contains(rig.root)
    {
        commands.entity(rig.root).insert(ShipState::default());
    }
}

/// Its engines lit for a launch, and let die once it is down again.
fn follow(
    launch: Res<Launch>,
    rig: Option<Res<Rig>>,
    mut states: Query<&mut ShipState>,
    mut was: Local<f32>,
) {
    let Some(mut state) = rig.and_then(|rig| states.get_mut(rig.root).ok()) else {
        return;
    };
    if launch.way > 0.0 && !state.contains(ShipState::ENGINES) {
        state.insert(ShipState::ENGINES);
    }
    if *was < 0.0 && launch.way == 0.0 && launch.t == 0.0 {
        state.remove(ShipState::ENGINES);
    }
    *was = launch.way;
}

/// The player sat in one of the ship's chairs, and the ship not mid-launch.
fn sat_aboard(
    launch: &Launch,
    rig: &Rig,
    sat: Option<&Sitting>,
    parents: &Query<&ChildOf>,
) -> bool {
    sat.is_some_and(|sat| {
        sat.rising.is_none() && parents.get(sat.chair).is_ok_and(|p| p.parent() == rig.hull)
    }) && !launch.moving()
}

#[derive(Component)]
struct Switches;

#[allow(clippy::too_many_arguments)]
fn offer(
    mut commands: Commands,
    launch: Res<Launch>,
    rig: Option<Res<Rig>>,
    sat: Query<&Sitting, With<Player>>,
    parents: Query<&ChildOf>,
    states: Query<&ShipState>,
    window: Query<&Window, With<PrimaryWindow>>,
    shown: Query<Entity, With<Switches>>,
    mut was: Local<Option<(Vec<&'static str>, Vec2)>>,
) {
    let Ok(window) = window.single() else {
        return;
    };
    let now = rig.as_deref().and_then(|rig| {
        let state = states.get(rig.root).ok()?;
        sat_aboard(&launch, rig, sat.single().ok(), &parents).then(|| {
            let words = switches(*state, launch.t == 0.0)
                .into_iter()
                .map(|(w, _)| w)
                .collect::<Vec<_>>();
            (words, ui::room(window))
        })
    });
    if *was == now {
        return;
    }
    for e in &shown {
        commands.entity(e).despawn();
    }
    *was = now;
    let Some((words, _)) = was.as_ref() else {
        return;
    };
    ui::fit(window);
    let root = commands
        .spawn((
            Switches,
            Name::new("ship switches"),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ))
        .id();
    for (rect, said) in laid_out(window, words.len()).into_iter().zip(words) {
        ui::button(&mut commands, root, rect, said, ui::FAINT);
    }
}

#[allow(clippy::too_many_arguments)]
fn throw(
    press: Res<Press>,
    launch: Res<Launch>,
    rig: Option<Res<Rig>>,
    sat: Query<&Sitting, With<Player>>,
    parents: Query<&ChildOf>,
    mut states: Query<&mut ShipState>,
    window: Query<&Window, With<PrimaryWindow>>,
) {
    let (true, Some(rig), Ok(window)) = (press.clicked, rig, window.single()) else {
        return;
    };
    if !sat_aboard(&launch, &rig, sat.single().ok(), &parents) {
        return;
    }
    let (Ok(mut state), Some(pointer)) = (
        states.get_mut(rig.root),
        window.cursor_position().map(ui::laid),
    ) else {
        return;
    };
    let all = switches(*state, launch.t == 0.0);
    if let Some((_, bit)) = laid_out(window, all.len())
        .into_iter()
        .zip(&all)
        .find(|(rect, _)| rect.contains(pointer))
        .map(|(_, s)| *s)
    {
        state.toggle(bit);
    }
}

/// Metres off the hull's rooms a body is boarding.
const BOARDING: f32 = 4.0;

/// Its power from where it is and who is near: running flown or with its
/// engines on, standing by with someone aboard or boarding, else off; and
/// starved while it draws more than its reactor gives. Its light switch
/// throws its circuits.
fn power(
    launch: Res<Launch>,
    rig: Option<Res<Rig>>,
    ships: Option<Res<Ships>>,
    player: Query<&GlobalTransform, With<Player>>,
    mut roots: Query<(&ShipState, &mut Circuits, &mut Power)>,
    mut starved: Local<bool>,
) {
    let Some(rig) = rig else {
        return;
    };
    let Ok((state, mut circuits, mut power)) = roots.get_mut(rig.root) else {
        return;
    };
    if let Some(ships) = ships.filter(|ships| ships.is_changed()) {
        *starved = matches!(ships.flight(), Err(Misfit::Underpowered { .. }));
    }
    let lit = state.contains(ShipState::LIGHTS);
    if circuits.on != lit {
        circuits.on = lit;
    }
    let running = launch.t != 0.0 || launch.moving() || state.contains(ShipState::ENGINES);
    let aboard = player
        .single()
        .is_ok_and(|p| circuits.near(p.translation(), BOARDING));
    let now = match (running, aboard) {
        (false, false) => Power::Off,
        _ if *starved => Power::Underpowered,
        (true, _) => Power::Running,
        (false, true) => Power::Standby,
    };
    if *power != now {
        info!("starship: power {now:?}");
        *power = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Down, it offers the lock, the engines and the lights; up, only the
    /// lights; each says what it would do.
    #[test]
    fn its_switches_are_offered_as_it_stands() {
        let landed = switches(ShipState::default(), true);
        assert_eq!(
            landed.iter().map(|s| s.0).collect::<Vec<_>>(),
            ["Lock", "Engines on", "Lights off"]
        );
        let up = switches(ShipState::LOCKED | ShipState::ENGINES, false);
        assert_eq!(up.iter().map(|s| s.0).collect::<Vec<_>>(), ["Lights on"]);
        assert!(ShipState::default().ramps_out(true));
        assert!(!ShipState::LOCKED.ramps_out(true));
        assert!(!ShipState::default().ramps_out(false));
    }
}
