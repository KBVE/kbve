//! Sends which keys are down, not a velocity: the server owns where the
//! character ends up.

use bevy::prelude::*;
use lightyear::input::native::prelude::{ActionState, InputMarker};
use lightyear::prelude::input::client::InputSystems;
use lightyear::prelude::*;
use mmorpg_net::dim2::{self, MoveIntent, PlayerInput};

use crate::input::{Action, Bindings};
use crate::net::ground::Footing;

pub struct IntentPlugin;

impl Plugin for IntentPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(claim)
            .init_resource::<dim2::Now>()
            .init_resource::<Ticked>()
            .add_systems(FixedFirst, keep_now)
            // The set matters: lightyear buffers the `ActionState` in
            // `BufferClientInputs`, and a writer unordered with it buffers
            // the previous tick's `Idle` in the browser.
            .add_systems(
                FixedPreUpdate,
                read_keys.in_set(InputSystems::WriteClientInputs),
            )
            // The server's own walk and swing, run locally. `Driven` and not
            // every predicted body: a companion is walked from `companions`,
            // and predicted here its velocity would be zeroed by an input
            // nobody fills.
            .add_systems(
                FixedUpdate,
                (
                    dim2::walk::<(With<Predicted>, With<dim2::Driven>), Footing<'static, 'static>>,
                    carry,
                    dim2::swing::<With<Predicted>>,
                )
                    .chain()
                    // A host-client's bodies are the server's own, already
                    // walked by it; predicting them too moves them twice.
                    .run_if(is_client),
            )
            .add_systems(Update, lean);
    }
}

/// The keys' way onto our own body, for the rig to turn it by when the walk
/// rule lets it go nowhere: `Velocity` is what a step came to, so pressing
/// a wall from a standstill otherwise left the figure facing away from it.
fn lean(
    mut commands: Commands,
    mut ours: Query<
        (
            Entity,
            &ActionState<PlayerInput>,
            Option<&mut crate::actor::player::Leaning>,
        ),
        With<InputMarker<PlayerInput>>,
    >,
) {
    for (body, state, leaning) in &mut ours {
        let way = match state.0 {
            PlayerInput::Move(intent) => intent.to_world_dir(),
            _ => Vec2::ZERO,
        };
        match leaning {
            Some(mut leaning) => {
                if leaning.0 != way {
                    leaning.0 = way;
                }
            }
            None => {
                commands
                    .entity(body)
                    .try_insert(crate::actor::player::Leaning(way));
            }
        }
    }
}

/// [`FrameInterpolate`] draws a body between ticks, and blends a rollback's
/// correction. The input marker is not handed out here, where every body of a
/// party would get it: `net::party::keys` does, by
/// [`Driven`](mmorpg_net::dim2::Driven).
fn claim(
    trigger: On<Add<Predicted>>,
    controlled: Query<(), With<Controlled>>,
    mut commands: Commands,
) {
    if controlled.get(trigger.entity).is_ok() {
        commands
            .entity(trigger.entity)
            .insert((FrameInterpolate, CorrectionPolicy::new(0.5, SETTLE_HALF)));
    }
}

/// How long our own body takes to give up half of a correction. lightyear's
/// 200ms eases the tick or two a late release costs over most of a second,
/// which a player sees as the body gliding on after they stopped.
const SETTLE_HALF: std::time::Duration = std::time::Duration::from_millis(40);

/// The client's clock as of this tick, slewed to the server's, where the walk
/// rule reads the lifts' timetable and a ship carries a body. Each tick its
/// own hour: a frame runs no tick or two, and the deck would shake.
fn keep_now(
    clock: Res<crate::world::clock::TickHour>,
    set_at: Res<crate::world::clock::ClockSetAt>,
    fixed: Res<Time<Fixed>>,
    mut now: ResMut<dim2::Now>,
    mut ticked: ResMut<Ticked>,
) {
    let at = tick_time(clock.0, set_at.0, fixed.elapsed_secs_f64());
    ticked.was = ticked.now;
    ticked.now = at;
    now.0 = at;
}

/// The hour of a tick whose fixed time is `fixed` seconds, from a clock that
/// read `clock` at virtual second `set_at`.
fn tick_time(
    clock: rareicon_world::WorldTime,
    set_at: f64,
    fixed: f64,
) -> rareicon_world::WorldTime {
    rareicon_world::WorldTime {
        elapsed: clock.elapsed + (fixed - set_at),
    }
}

/// The hours of the last two ticks, which a body drawn between them is
/// drawn between too.
#[derive(Resource, Default)]
pub(crate) struct Ticked {
    pub was: rareicon_world::WorldTime,
    pub now: rareicon_world::WorldTime,
}

/// Carries a body this client does not steer forward by the velocity the
/// server sent it: `heel` and `labour` settle one before they move anything.
/// A correction has the last word.
fn carry(
    time: Res<Time<Fixed>>,
    timeline: Option<Res<LocalTimeline>>,
    now: Option<Res<dim2::Now>>,
    footing: Footing,
    mut bodies: Query<Carried, (With<Predicted>, Without<dim2::Driven>)>,
) {
    let step = time.delta_secs();
    let tick = dim2::tick_of(timeline.as_deref(), &time);
    let now = now.map_or_else(rareicon_world::WorldTime::default, |now| now.0);
    for (mut at, velocity, errand, energy, breath, storey) in bodies.iter_mut() {
        // What it has left goes on as the server's does, by the same velocity,
        // rather than standing still until a correction arrives a point late.
        if let (Some(mut energy), Some(mut breath)) = (energy, breath) {
            let mut pool = *energy;
            dim2::breathe_at(&mut pool, &mut breath, velocity.0, tick, step);
            energy.set_if_neq(pool);
        }
        let on = storey
            .as_deref()
            .copied()
            .unwrap_or_else(|| rareicon_world::structures::storey_at(at.0));
        // Aboard as the server walks one: carried, then stepped by the ship's
        // rule alone, with nothing of the ground under it in the way.
        if on == rareicon_world::structures::Storey::ABOARD {
            let then = rareicon_world::WorldTime {
                elapsed: now.elapsed - f64::from(step),
            };
            let carried = rareicon_world::structures::ride(at.0, on, then, now);
            let (to, stood) = rareicon_world::structures::step_on(
                carried,
                carried + velocity.0 * step,
                on,
                dim2::FEET,
                now,
            );
            at.0 = to;
            if let Some(mut storey) = storey {
                storey.set_if_neq(stood);
            }
            continue;
        }
        if velocity.0 == Vec2::ZERO {
            continue;
        }
        // Along a cliff rather than into it, as the server now walks them, so
        // what is carried forward is where the server will say they went.
        // Stopped at its work where the server stops it, or the round trip
        // the prediction runs ahead is walked on into the stone.
        let by = velocity.0 * step;
        let from = at.0;
        let by = errand.map_or(by, |errand| errand.stride(at.0, by));
        at.0 = rareicon_world::height::slide(at.0, by, dim2::FEET);
        // The mound, stone and trunk the server keeps them out of, so carrying
        // one forward cannot be what puts it in the rock.
        at.0 = rareicon_world::gates::clear_of_mounds(at.0, dim2::FEET, crate::actor::camera::VIEW);
        // By the lift as the server walks it: a companion in the line rides,
        // one off at work keeps to the ground.
        at.0 = match errand {
            None => {
                let was = storey
                    .as_deref()
                    .copied()
                    .unwrap_or_else(|| rareicon_world::structures::storey_at(from));
                let (to, on) =
                    rareicon_world::structures::step_on(from, at.0, was, dim2::FEET, now);
                if let Some(mut storey) = storey {
                    storey.set_if_neq(on);
                }
                to
            }
            // Off a raised leaf as well, as the server steps it at `now`.
            Some(_) => rareicon_world::bridge::clear(
                rareicon_world::structures::clear_of_structures(at.0, dim2::FEET, None),
                dim2::FEET,
                Some(now),
            ),
        };
        at.0 = rareicon_world::props::clear_of_props(at.0, dim2::FEET, &footing);
    }
}

/// A body carried forward, and the pool it spends as it goes.
type Carried = (
    &'static mut dim2::Position,
    &'static dim2::Velocity,
    Option<&'static dim2::Errand>,
    Option<&'static mut mmorpg_net::Energy>,
    Option<&'static mut dim2::Breath>,
    Option<&'static mut dim2::Storey>,
);

/// Not `Update`: a press there could be missed by the tick or counted twice.
fn read_keys(
    keys: Res<ButtonInput<KeyCode>>,
    bound: Res<Bindings>,
    mut aiming: ResMut<super::strike::Aiming>,
    mut controlled: Query<&mut ActionState<PlayerInput>, With<InputMarker<PlayerInput>>>,
) {
    let Ok(mut state) = controlled.single_mut() else {
        return;
    };

    let intent = MoveIntent {
        up: bound.walking(Action::Up, &keys),
        down: bound.walking(Action::Down, &keys),
        left: bound.walking(Action::Left, &keys),
        right: bound.walking(Action::Right, &keys),
        run: bound.pressed(Action::Run, &keys),
        // Taken so one press is one swing. Casting is not on the wire yet.
        strike: aiming.take(),
        view: crate::actor::camera::VIEW,
    };

    // `Idle` lets the server tell a stopped client from a silent one.
    let wanted = if intent == MoveIntent::default() {
        PlayerInput::Idle
    } else {
        PlayerInput::Move(intent)
    };

    if state.0 != wanted {
        state.0 = wanted;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two ticks run in one frame read the frame's one clock, and are still a
    /// tick apart in their hours, as a ship carrying a body has them.
    #[test]
    fn two_ticks_in_one_frame_are_a_tick_apart() {
        let clock = rareicon_world::WorldTime { elapsed: 100.0 };
        let step = 1.0 / f64::from(mmorpg_net::TICK_HZ);
        let first = tick_time(clock, 10.0, 10.0 + step);
        let second = tick_time(clock, 10.0, 10.0 + 2.0 * step);
        assert!((second.elapsed - first.elapsed - step).abs() < 1e-9);
        assert!((first.elapsed - (100.0 + step)).abs() < 1e-9);
    }

    /// An ally is carried by the velocity the server sent, so it keeps moving
    /// between updates instead of sitting still and jumping on the next one.
    #[test]
    fn an_ally_is_carried_by_the_velocity_the_server_sent() {
        use mmorpg_net::dim2::{Driven, Position, Velocity};

        let mut app = App::new();
        app.init_resource::<Time<Fixed>>()
            .init_resource::<crate::scenery::mine::Mined>()
            .init_resource::<crate::scenery::tree::Felled>()
            .init_resource::<crate::scenery::tree::Fed>()
            .init_resource::<crate::world::clock::Clock>()
            .add_systems(Update, carry);

        let ally = app
            .world_mut()
            .spawn((
                Predicted,
                Position(Vec2::new(8.0, 8.0)),
                Velocity(Vec2::new(30.0, 0.0)),
            ))
            .id();
        // The body we steer is walked by its own input; carrying it too would
        // move it twice on every tick.
        let ours = app
            .world_mut()
            .spawn((
                Predicted,
                Driven,
                Position(Vec2::new(8.0, 8.0)),
                Velocity(Vec2::new(30.0, 0.0)),
            ))
            .id();

        let step = 1.0 / 30.0;
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(step));
        app.update();

        assert_eq!(
            app.world().get::<Position>(ally).expect("an ally").0.x,
            8.0 + 30.0 * step,
            "an ally was not carried by the server's velocity"
        );
        assert_eq!(
            app.world().get::<Position>(ours).expect("our body").0.x,
            8.0,
            "the body we steer was moved a second time"
        );
    }

    /// The server stops a companion dead at arm's reach of its work, while the
    /// velocity this end carries forward is still the walk. Carried a round
    /// trip past that, it walked into the stone and was dragged back.
    #[test]
    fn an_ally_is_not_carried_past_its_errand() {
        use mmorpg_net::dim2::{Deed, Errand, Position, Velocity, WALK_SPEED};

        let mut app = App::new();
        app.init_resource::<Time<Fixed>>()
            .init_resource::<crate::scenery::mine::Mined>()
            .init_resource::<crate::scenery::tree::Felled>()
            .init_resource::<crate::scenery::tree::Fed>()
            .init_resource::<crate::world::clock::Clock>()
            .add_systems(Update, carry);

        let errand = Errand {
            at: Vec2::new(48.0, 8.0),
            reach: Deed::Mine.reach(),
        };
        let ally = app
            .world_mut()
            .spawn((
                Predicted,
                Position(Vec2::new(8.0, 8.0)),
                Velocity(Vec2::new(WALK_SPEED, 0.0)),
                errand,
            ))
            .id();

        // Half a second at a walk is 30 pixels, ten past where it stops.
        let step = std::time::Duration::from_secs_f32(1.0 / f32::from(mmorpg_net::TICK_HZ));
        for _ in 0..mmorpg_net::TICK_HZ / 2 {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(step);
            app.update();
        }

        let away = app
            .world()
            .get::<Position>(ally)
            .unwrap()
            .0
            .distance(errand.at);
        assert!(
            (away - errand.reach).abs() < 1e-3,
            "carried to {away} from its errand, not to its reach of {}",
            errand.reach
        );
    }

    /// A running ally spends as it goes, by the server's rule, rather than
    /// holding its last number until a correction arrives a point behind.
    #[test]
    fn an_ally_pays_for_its_run_between_updates() {
        use mmorpg_net::Energy;
        use mmorpg_net::dim2::{Breath, Position, RUN_SPEED, SPRINT_COST, Velocity};

        let mut app = App::new();
        app.init_resource::<Time<Fixed>>()
            .init_resource::<crate::scenery::mine::Mined>()
            .init_resource::<crate::scenery::tree::Felled>()
            .init_resource::<crate::scenery::tree::Fed>()
            .init_resource::<crate::world::clock::Clock>()
            .add_systems(Update, carry);
        let ally = app
            .world_mut()
            .spawn((
                Predicted,
                Position(Vec2::ZERO),
                Velocity(Vec2::new(RUN_SPEED, 0.0)),
                Energy::full(1200),
                Breath::default(),
            ))
            .id();

        let step = std::time::Duration::from_secs_f32(1.0 / f32::from(mmorpg_net::TICK_HZ));
        for _ in 0..mmorpg_net::TICK_HZ {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(step);
            app.update();
        }
        assert_eq!(
            app.world().get::<Energy>(ally).unwrap().current,
            1200 - SPRINT_COST as u16,
            "a second of running cost the ally the wrong amount"
        );
    }

    /// A companion predicted here would slide along in its standing frame.
    #[test]
    fn the_client_walks_the_body_it_steers_and_no_other() {
        use lightyear::input::native::prelude::ActionState;
        use mmorpg_net::dim2::{Driven, Position, Velocity};

        let mut app = App::new();
        // `Update`, because nothing in a bare `App` advances virtual time and
        // so nothing would run `FixedUpdate`. The rule reads `Time<Fixed>`,
        // which is handed to it below.
        app.init_resource::<Time<Fixed>>()
            .add_systems(Update, dim2::walk::<(With<Predicted>, With<Driven>), ()>);

        let ours = app
            .world_mut()
            .spawn((
                Predicted,
                Driven,
                ActionState::<PlayerInput>(PlayerInput::Idle),
                Position(Vec2::new(8.0, 8.0)),
                Velocity(Vec2::new(30.0, 0.0)),
            ))
            .id();
        // Theirs carries the velocity the server sent and an input nobody fills.
        let ally = app
            .world_mut()
            .spawn((
                Predicted,
                ActionState::<PlayerInput>(PlayerInput::Idle),
                Position(Vec2::new(8.0, 8.0)),
                Velocity(Vec2::new(30.0, 0.0)),
            ))
            .id();

        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
        app.update();

        assert_eq!(
            app.world().get::<Velocity>(ours).expect("our body").0,
            Vec2::ZERO,
            "the body we steer was not walked by its own idle input"
        );
        assert_eq!(
            app.world().get::<Velocity>(ally).expect("an ally").0,
            Vec2::new(30.0, 0.0),
            "an ally's replicated velocity was overwritten by our own walk rule"
        );
    }

    /// The storey is predicted by the rule the server walks by: our own body
    /// stepping off the car at the top, and an ally carried off it beside
    /// us, are on the deck's storey on this end on the same tick as on the
    /// server's, so neither is rolled back for it.
    #[test]
    fn a_body_stepping_off_the_car_is_predicted_onto_the_deck() {
        use lightyear::input::native::prelude::ActionState;
        use mmorpg_net::dim2::{Driven, MoveIntent, Position, Storey, Velocity, WALK_SPEED};
        use rareicon_world::structures::{self, CAR_RIDES, CAR_WAITS, Car};

        let tower = structures::all().next().expect("a tower");
        let now = rareicon_world::WorldTime {
            elapsed: CAR_WAITS + CAR_RIDES + 1.0,
        };
        assert_eq!(structures::car(now), Car::Up);

        let mut app = App::new();
        app.init_resource::<Time<Fixed>>()
            .init_resource::<crate::scenery::mine::Mined>()
            .init_resource::<crate::scenery::tree::Felled>()
            .init_resource::<crate::scenery::tree::Fed>()
            .init_resource::<crate::world::clock::Clock>()
            .insert_resource(dim2::Now(now))
            .add_systems(
                Update,
                (dim2::walk::<(With<Predicted>, With<Driven>), ()>, carry).chain(),
            );

        let ours = app
            .world_mut()
            .spawn((
                Predicted,
                Driven,
                ActionState(PlayerInput::Move(MoveIntent {
                    left: true,
                    ..default()
                })),
                Position(tower.car()),
                Velocity::default(),
                Storey::GROUND,
            ))
            .id();
        let ally = app
            .world_mut()
            .spawn((
                Predicted,
                Position(tower.car() + Vec2::Y * 8.0),
                Velocity(Vec2::new(-WALK_SPEED, 0.0)),
                Storey::GROUND,
            ))
            .id();

        let step = std::time::Duration::from_secs_f32(1.0 / f32::from(mmorpg_net::TICK_HZ));
        for _ in 0..mmorpg_net::TICK_HZ {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(step);
            app.update();
        }

        for (who, body) in [("our body", ours), ("an ally", ally)] {
            let at = app.world().get::<Position>(body).expect("a body").0;
            let storey = *app.world().get::<Storey>(body).expect("a storey");
            assert_eq!(storey, Storey::DECK, "{who} still on the ground at {at}");
            assert_eq!(
                structures::elevation(at, storey, now),
                structures::deck_height(),
                "{who} off the deck at {at}"
            );
        }
    }

    /// The input marker belongs to `net::party::keys`: on all three bodies of
    /// a party, `read_keys` writes to none.
    #[test]
    fn arriving_predicted_does_not_claim_the_keys() {
        let mut app = App::new();
        app.add_observer(claim);
        let body = app.world_mut().spawn((Predicted, Controlled)).id();
        app.world_mut().flush();

        assert!(
            app.world().get::<FrameInterpolate>(body).is_some(),
            "a predicted body drawn at the tick rate"
        );
        assert!(
            app.world().get::<InputMarker<PlayerInput>>(body).is_none(),
            "the keys were claimed by a body nobody said was driven"
        );
    }

    /// The keys as the window sends them, through bevy's own input path,
    /// into the same `read_keys` lightyear buffers from, a tick after each
    /// frame: what the options or the menu hold never reaches the wire.
    fn keyboard(way: crate::front::Way) -> (App, Entity) {
        use bevy::input::keyboard::KeyboardInput;

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            bevy::input::InputPlugin,
        ))
        .insert_resource(crate::i18n::english())
        .init_resource::<crate::ui::Typing>()
        .init_resource::<crate::ui::Open>()
        .init_resource::<crate::actor::camera::PixelZoom>()
        .insert_resource(crate::actor::blood::Gore(true))
        .insert_resource(crate::iso::weather::Lightning(true))
        .init_resource::<Bindings>()
        .init_resource::<super::super::strike::Aiming>()
        .insert_state(way)
        .add_plugins(crate::ui::options::OptionsPlugin)
        .add_systems(FixedPreUpdate, read_keys);
        app.add_message::<KeyboardInput>();
        let body = app
            .world_mut()
            .spawn((
                ActionState::<PlayerInput>::default(),
                InputMarker::<PlayerInput>::default(),
            ))
            .id();
        app.update();
        (app, body)
    }

    fn send(app: &mut App, key: KeyCode, state: bevy::input::ButtonState) {
        use bevy::input::keyboard::{Key, KeyboardInput};

        let window = Entity::PLACEHOLDER;
        app.world_mut().write_message(KeyboardInput {
            key_code: key,
            logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
            state,
            text: None,
            repeat: false,
            window,
        });
    }

    /// A frame, then the tick that follows it.
    fn tick(app: &mut App, body: Entity) -> PlayerInput {
        app.update();
        app.world_mut().run_schedule(FixedPreUpdate);
        app.world().get::<ActionState<PlayerInput>>(body).unwrap().0
    }

    /// Whether the keys asked the body for anything: a walk, a run, a swing.
    fn acting(input: &PlayerInput) -> bool {
        match input {
            PlayerInput::Move(intent) => {
                intent.up
                    || intent.down
                    || intent.left
                    || intent.right
                    || intent.run
                    || intent.strike.is_some()
            }
            _ => false,
        }
    }

    fn tap(app: &mut App, body: Entity, key: KeyCode) {
        send(app, key, bevy::input::ButtonState::Pressed);
        tick(app, body);
        send(app, key, bevy::input::ButtonState::Released);
        tick(app, body);
    }

    #[test]
    fn keys_held_under_the_options_never_reach_the_wire_and_walk_again_after() {
        use bevy::input::ButtonState::{Pressed, Released};

        let (mut app, body) = keyboard(crate::front::Way::Alone);
        tap(&mut app, body, KeyCode::Escape);
        assert!(app.world().resource::<crate::ui::options::Showing>().0);

        send(&mut app, KeyCode::KeyW, Pressed);
        send(&mut app, KeyCode::KeyS, Pressed);
        send(&mut app, KeyCode::KeyD, Pressed);
        for frame in 0..8 {
            assert!(
                !acting(&tick(&mut app, body)),
                "frame {frame}: a key under the options went on the wire"
            );
        }
        send(&mut app, KeyCode::KeyW, Released);
        send(&mut app, KeyCode::KeyS, Released);
        send(&mut app, KeyCode::KeyD, Released);
        tick(&mut app, body);

        tap(&mut app, body, KeyCode::Escape);
        assert!(!app.world().resource::<crate::ui::options::Showing>().0);
        send(&mut app, KeyCode::KeyW, Pressed);
        assert!(
            matches!(tick(&mut app, body), PlayerInput::Move(intent) if intent.up),
            "W did not walk once the options were shut"
        );
    }

    #[test]
    fn keys_on_the_start_menu_never_reach_the_wire() {
        use bevy::input::ButtonState::Pressed;

        let (mut app, body) = keyboard(crate::front::Way::Choosing);
        send(&mut app, KeyCode::KeyW, Pressed);
        send(&mut app, KeyCode::ArrowDown, Pressed);
        for _ in 0..6 {
            assert!(!acting(&tick(&mut app, body)));
        }
    }
}
