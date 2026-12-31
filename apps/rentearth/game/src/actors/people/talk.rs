//! What one of the crowd says when stopped: picked, a click on them again
//! from near has them stop, face the player and say a line of the passerby
//! graph in a bubble over their head; each click after, another line. With
//! the player's weapon out, what they say is about the weapon. Anyone else
//! is given a line of their own graph by [`Spoken`].

use bevy::prelude::*;

use crate::world::anchor::{Carried, Rebased};
use bevy_kbve_dialogue::{GraphId, NodeId};

use super::{Player, Wander};
use crate::actors::camera::Eye;
use crate::actors::select::Clicked;
use crate::ui;
use crate::ui::story::script::Script;

/// Metres from the player one of the crowd is stopped from, and past which
/// they give up and go on.
const REACH: f32 = 4.0;
const LEFT_ALONE: f32 = 10.0;
/// Metres over their feet the bubble stands.
const HEAD: f32 = 2.05;
/// The bubble's widest, in laid-out pixels.
const WIDE: f32 = 260.0;
const GRAPH: &str = "rentearth-passerby";

const PAPER: Color = Color::srgba(0.95, 0.95, 0.92, 0.94);
const PRINT: Color = Color::srgb(0.08, 0.08, 0.1);

pub struct TalkPlugin;

impl Plugin for TalkPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.carry::<Says>()
            .add_message::<Spoken>()
            .add_systems(Startup, lines)
            .add_systems(
                Update,
                (heard, spoken, float)
                    .chain()
                    .in_set(crate::base::Phase::React),
            )
            .add_observer(unsaid);
    }
}

/// `who` to say a line of `graph` in a bubble: its `greet` node first, then
/// its `more`.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spoken {
    pub who: Entity,
    pub graph: GraphId,
}

/// The passerby graph's greeting, what is said each time after, and what is
/// said to a drawn weapon.
#[derive(Resource, Clone, Copy)]
struct Lines {
    greet: NodeId,
    more: NodeId,
    armed: NodeId,
}

impl Carried for Says {
    fn carry(&mut self, by: &Rebased) {
        self.toward.carry(by);
    }
}

/// One of the crowd stopped and talking to the player.
#[derive(Component)]
pub struct Says {
    /// Where the player stands, to face.
    pub toward: Vec2,
    left: f32,
    said: u32,
    bubble: Entity,
    words: Entity,
}

fn lines(mut commands: Commands, script: Option<Res<Script>>) {
    let Some(script) = script else {
        return;
    };
    let Some(graph) = script.book.graph_id(GRAPH) else {
        warn!("talk: no {GRAPH} conversation");
        return;
    };
    let node = |id: &str| {
        (0..)
            .map(NodeId)
            .map_while(|at| Some((at, script.book.node(at)?)))
            .find(|(_, node)| node.graph == graph && &*node.id == id)
            .map(|(at, _)| at)
    };
    if let (Some(greet), Some(more), Some(armed)) = (node("greet"), node("more"), node("armed")) {
        commands.insert_resource(Lines { greet, more, armed });
    }
}

/// The `said`th line one of the crowd says: a greeting first, then chatter,
/// each passerby starting from their own; to a drawn weapon, about it.
fn line(script: &Script, lines: Lines, who: Entity, said: u32, armed: bool) -> Option<String> {
    let node = match (armed, said) {
        (true, _) => lines.armed,
        (false, 0) => lines.greet,
        (false, _) => lines.more,
    };
    pick(script, node, who, said)
}

/// The `said`th line of `graph`, said by `who`.
fn aside(script: &Script, graph: GraphId, who: Entity, said: u32) -> Option<String> {
    let book = &script.book;
    let greet = book.node_named(graph, "greet");
    let node = match said {
        0 => greet,
        _ => book.node_named(graph, "more").or(greet),
    };
    pick(script, node?, who, said)
}

/// One of `node`'s lines, each speaker starting from their own.
fn pick(script: &Script, node: NodeId, who: Entity, said: u32) -> Option<String> {
    let n = script.book.node(node)?.texts.len();
    let at = (who.to_bits() as usize)
        .wrapping_mul(7)
        .wrapping_add(said as usize * 3)
        % n.max(1);
    script.text(node, at).map(str::to_string)
}

/// Seconds a line stays up, by how long it is to read.
fn lasts(line: &str) -> f32 {
    (2.5 + 0.06 * line.chars().count() as f32).min(7.0)
}

#[allow(clippy::too_many_arguments)]
fn heard(
    mut commands: Commands,
    mut clicks: MessageReader<Clicked>,
    script: Option<Res<Script>>,
    lines: Option<Res<Lines>>,
    sighting: Option<Res<super::Sighting>>,
    player: Query<&Transform, With<Player>>,
    mut crowd: Query<(&Transform, Option<&mut Says>), With<Wander>>,
    mut texts: Query<&mut Text>,
    eye: Query<Entity, With<Eye>>,
) {
    let (Some(script), Some(lines), Ok(from)) = (script, lines, player.single()) else {
        clicks.clear();
        return;
    };
    let armed = sighting.is_some_and(|sighting| sighting.armed);
    for click in clicks.read().filter(|click| click.again) {
        let Ok((at, says)) = crowd.get_mut(click.entity) else {
            continue;
        };
        if at.translation.distance(from.translation) > REACH {
            continue;
        }
        let said = says.as_ref().map_or(0, |says| says.said + 1);
        let Some(words) = line(&script, *lines, click.entity, said, armed) else {
            continue;
        };
        let eye = eye.single().ok();
        say(
            &mut commands,
            eye,
            &mut texts,
            (click.entity, says),
            said,
            words,
            from,
        );
    }
}

/// Lines asked of anyone by [`Spoken`].
pub(crate) fn spoken(
    mut commands: Commands,
    mut asked: MessageReader<Spoken>,
    script: Option<Res<Script>>,
    player: Query<&Transform, With<Player>>,
    mut speakers: Query<Option<&mut Says>>,
    mut texts: Query<&mut Text>,
    eye: Query<Entity, With<Eye>>,
) {
    let (Some(script), Ok(from)) = (script, player.single()) else {
        asked.clear();
        return;
    };
    for &Spoken { who, graph } in asked.read() {
        let Ok(says) = speakers.get_mut(who) else {
            continue;
        };
        let said = says.as_ref().map_or(0, |says| says.said + 1);
        let Some(words) = aside(&script, graph, who, said) else {
            continue;
        };
        let eye = eye.single().ok();
        say(
            &mut commands,
            eye,
            &mut texts,
            (who, says),
            said,
            words,
            from,
        );
    }
}

/// Has `who` say `words`: in the bubble they have up, or a new one.
fn say(
    commands: &mut Commands,
    eye: Option<Entity>,
    texts: &mut Query<&mut Text>,
    (who, says): (Entity, Option<Mut<Says>>),
    said: u32,
    words: String,
    from: &Transform,
) {
    if let Some(mut says) = says {
        says.said = said;
        says.left = lasts(&words);
        if let Ok(mut text) = texts.get_mut(says.words) {
            text.0 = words;
        }
        return;
    }
    let bubble = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: ui::px(WIDE),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::FlexEnd,
                align_items: AlignItems::Center,
                ..default()
            },
            GlobalZIndex(60),
            Visibility::Hidden,
        ))
        .id();
    if let Some(eye) = eye {
        commands.entity(bubble).insert(UiTargetCamera(eye));
    }
    let paper = commands
        .spawn((
            Node {
                max_width: ui::px(WIDE),
                padding: UiRect::axes(ui::px(10.0), ui::px(6.0)),
                border_radius: BorderRadius::all(ui::px(10.0)),
                ..default()
            },
            BackgroundColor(PAPER),
            ChildOf(bubble),
        ))
        .id();
    let lasting = lasts(&words);
    let words = commands
        .spawn((ui::text(&words, 14.0, PRINT), ChildOf(paper)))
        .id();
    commands.entity(who).insert(Says {
        toward: from.translation.xz(),
        left: lasting,
        said,
        bubble,
        words,
    });
}

/// Each bubble over its speaker's head on the screen, until its line is
/// done or the player has walked off.
fn float(
    mut commands: Commands,
    time: Res<Time>,
    player: Query<&Transform, With<Player>>,
    eye: Query<(&Camera, &GlobalTransform), With<Eye>>,
    mut talking: Query<(Entity, &Transform, &mut Says)>,
    mut bubbles: Query<(&mut Node, &mut Visibility, &ComputedNode)>,
) {
    let from = player.single().ok().map(|at| at.translation);
    for (entity, at, mut says) in &mut talking {
        says.left -= time.delta_secs();
        let away = from.map_or(f32::INFINITY, |from| from.distance(at.translation));
        if says.left <= 0.0 || away > LEFT_ALONE {
            commands.entity(entity).remove::<Says>();
            continue;
        }
        if let Some(from) = from {
            says.toward = from.xz();
        }
        let Ok((mut node, mut seen, laid)) = bubbles.get_mut(says.bubble) else {
            continue;
        };
        let head = at.translation + Vec3::Y * HEAD;
        let shown = eye
            .single()
            .ok()
            .and_then(|(camera, from)| camera.world_to_viewport(from, head).ok());
        let Some(on_screen) = shown else {
            seen.set_if_neq(Visibility::Hidden);
            continue;
        };
        let tall = laid.size().y * laid.inverse_scale_factor();
        let (left, top) = (
            Val::Px(on_screen.x - WIDE * ui::scale() / 2.0),
            Val::Px(on_screen.y - tall),
        );
        if node.left != left || node.top != top {
            (node.left, node.top) = (left, top);
        }
        seen.set_if_neq(Visibility::Inherited);
    }
}

fn unsaid(event: On<Remove<Says>>, mut commands: Commands, says: Query<&Says>) {
    if let Ok(says) = says.get(event.entity) {
        commands.entity(says.bubble).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Clicked>()
            .insert_resource(Script::baked("en"))
            .add_systems(Startup, lines)
            .add_systems(Update, heard)
            .add_observer(unsaid);
        app.world_mut().spawn((Player, Transform::default()));
        let passerby = app
            .world_mut()
            .spawn((
                Wander {
                    seed: 0,
                    goal: Vec2::ZERO,
                    yaw: 0.0,
                    way: Vec::new(),
                    resting: 0.0,
                    stuck: 0.0,
                    city: true,
                },
                Transform::from_xyz(2.0, 0.0, 0.0),
            ))
            .id();
        app.update();
        (app, passerby)
    }

    fn click(app: &mut App, entity: Entity, again: bool) {
        app.world_mut().write_message(Clicked { entity, again });
        app.update();
    }

    fn says(app: &App, who: Entity) -> Option<String> {
        let says = app.world().get::<Says>(who)?;
        Some(app.world().get::<Text>(says.words)?.0.clone())
    }

    #[test]
    fn the_passerby_graph_is_baked_with_its_greeting_and_its_chatter() {
        let (app, _) = app();
        assert!(app.world().get_resource::<Lines>().is_some());
    }

    #[test]
    fn a_passerby_picked_and_clicked_again_greets_then_chatters() {
        let (mut app, passerby) = app();
        click(&mut app, passerby, false);
        assert_eq!(says(&app, passerby), None, "a first click only picks");
        click(&mut app, passerby, true);
        let script = Script::baked("en");
        let lines = *app.world().resource::<Lines>();
        let greeting = says(&app, passerby).expect("a greeting");
        let greets = &script.book.node(lines.greet).unwrap().texts;
        assert!(greets.iter().any(|line| **line == *greeting));
        click(&mut app, passerby, true);
        let chatter = says(&app, passerby).expect("chatter");
        let chats = &script.book.node(lines.more).unwrap().texts;
        assert!(chats.iter().any(|line| **line == *chatter));
        assert_eq!(app.world().get::<Says>(passerby).unwrap().said, 1);
    }

    #[test]
    fn anyone_spoken_to_greets_from_their_own_graph_then_chatters() {
        let (mut app, _) = app();
        app.add_message::<Spoken>().add_systems(Update, spoken);
        let script = Script::baked("en");
        let graph = script.book.graph_id("rentearth-lucky").unwrap();
        let lucky = app.world_mut().spawn(Transform::default()).id();
        let lines = |id| {
            &script
                .book
                .node(script.book.node_named(graph, id).unwrap())
                .unwrap()
                .texts
        };
        app.world_mut().write_message(Spoken { who: lucky, graph });
        app.update();
        let greeting = says(&app, lucky).expect("a greeting");
        assert!(lines("greet").iter().any(|line| **line == *greeting));
        app.world_mut().write_message(Spoken { who: lucky, graph });
        app.update();
        let chatter = says(&app, lucky).expect("chatter");
        assert!(lines("more").iter().any(|line| **line == *chatter));
    }

    #[test]
    fn a_passerby_faced_with_a_drawn_weapon_says_so() {
        let (mut app, passerby) = app();
        app.insert_resource(super::super::Sighting {
            armed: true,
            aiming: false,
        });
        click(&mut app, passerby, true);
        let lines = *app.world().resource::<Lines>();
        let said = says(&app, passerby).expect("a line");
        let script = Script::baked("en");
        let armed = &script.book.node(lines.armed).unwrap().texts;
        assert!(armed.iter().any(|line| **line == *said));
    }

    #[test]
    fn a_passerby_out_of_reach_is_not_stopped_and_a_bubble_goes_with_its_line() {
        let (mut app, passerby) = app();
        app.world_mut()
            .entity_mut(passerby)
            .insert(Transform::from_xyz(20.0, 0.0, 0.0));
        click(&mut app, passerby, true);
        assert!(app.world().get::<Says>(passerby).is_none());
        app.world_mut()
            .entity_mut(passerby)
            .insert(Transform::from_xyz(2.0, 0.0, 0.0));
        click(&mut app, passerby, true);
        let bubble = app.world().get::<Says>(passerby).unwrap().bubble;
        app.world_mut().entity_mut(passerby).remove::<Says>();
        app.update();
        assert!(app.world().get_entity(bubble).is_err());
    }
}
