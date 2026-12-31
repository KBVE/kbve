//! What a body says, over its head: a line the server put on a villager, or
//! small talk this end makes up for people standing together. Both are a
//! [`Speech`], and this draws whichever is up.

use bevy::prelude::*;
use kbve_i18n::I18n;
use mmorpg_net::dim2::Saying;

use super::bodies::Dressed;
use crate::GameSet;

/// World pixels above the feet: a line over the name plate.
const SAID_HEIGHT: f32 = crate::actor::ailment::OVER_HEAD + 16.0;

/// World units, as the name plate's.
const SAID_SIZE: f32 = 5.0;

const SAID_COLOUR: Color = Color::srgb(1.0, 0.95, 0.78);

/// A line over a body's head, whoever chose it.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Speech(pub String);

/// A [`Speech`] that is the server's [`Saying`], so it comes down when that
/// does and small talk never talks over it.
#[derive(Component)]
pub struct Told;

/// The line drawn over a body, by the entity it is drawn as.
#[derive(Component)]
struct Said(Entity);

pub struct TalkPlugin;

impl Plugin for TalkPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (heard, unheard, say, hush).chain().in_set(GameSet::Present),
        );
    }
}

/// `saying` in `i18n`'s words: a row's line through the row translations,
/// anything else through the game catalog.
pub fn words(saying: &Saying, i18n: &I18n) -> String {
    if let Some(said) = rareicon_world::spoken::row_said(&saying.line, &saying.args, i18n.locale())
    {
        return said;
    }
    let args: Vec<(&str, &dyn std::fmt::Display)> = saying
        .args
        .iter()
        .map(|(slot, value)| (slot.as_str(), value as &dyn std::fmt::Display))
        .collect();
    i18n.fmt(&saying.line, &args)
}

/// The server's line is the one up, over any small talk.
fn heard(
    mut commands: Commands,
    i18n: Res<I18n>,
    saying: Query<(Entity, &Saying), Changed<Saying>>,
) {
    for (body, line) in &saying {
        commands
            .entity(body)
            .insert((Speech(words(line, &i18n)), Told));
    }
}

fn unheard(
    mut commands: Commands,
    mut quiet: RemovedComponents<Saying>,
    told: Query<(), With<Told>>,
) {
    for body in quiet.read() {
        if told.contains(body) {
            commands.entity(body).remove::<(Speech, Told)>();
        }
    }
}

/// Waits for [`Dressed`] as the name plate does: a line can land before the
/// body has a `Transform` to hang it from.
fn say(
    mut commands: Commands,
    speaking: Query<
        (Entity, &Speech, Option<&Said>),
        (With<Dressed>, Or<(Changed<Speech>, Added<Dressed>)>),
    >,
    mut lines: Query<&mut Text2d>,
) {
    for (body, line, said) in &speaking {
        if let Some(said) = said
            && let Ok(mut text) = lines.get_mut(said.0)
        {
            text.0.clone_from(&line.0);
            continue;
        }
        let drawn = commands
            .spawn((
                Text2d::new(line.0.clone()),
                TextFont {
                    font_size: FontSize::Px(SAID_SIZE),
                    ..default()
                },
                TextColor(SAID_COLOUR),
                Transform::from_xyz(0.0, SAID_HEIGHT, 2.0),
                ChildOf(body),
            ))
            .id();
        commands.entity(body).insert(Said(drawn));
    }
}

fn hush(
    mut commands: Commands,
    mut quiet: RemovedComponents<Speech>,
    said: Query<&Said, Without<Speech>>,
) {
    for body in quiet.read() {
        let Ok(said) = said.get(body) else {
            continue;
        };
        commands.entity(said.0).despawn();
        commands.entity(body).remove::<Said>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(app: &mut App) -> Vec<String> {
        app.world_mut()
            .query::<&Text2d>()
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect()
    }

    fn app() -> App {
        let mut app = App::new();
        app.insert_resource(crate::i18n::english());
        app.add_systems(Update, (heard, unheard, say, hush).chain());
        app
    }

    /// A line goes up over a dressed body when the server puts it on, changes
    /// with it, and comes down when the server takes it off.
    #[test]
    fn a_line_is_drawn_while_it_is_said() {
        let mut app = app();
        let body = app
            .world_mut()
            .spawn((Dressed, Transform::default(), Saying::from("say.thief.cry")))
            .id();
        app.update();
        app.update();
        assert_eq!(lines(&mut app), ["Stop, thief!"]);
        app.world_mut()
            .entity_mut(body)
            .insert(Saying::from(rareicon_world::thievery::caught(40, 0)));
        app.update();
        app.update();
        assert_eq!(
            lines(&mut app),
            ["Got you, thief. 40 copper back where it came from. The watch will know your name."]
        );
        app.world_mut().entity_mut(body).remove::<Saying>();
        app.update();
        app.update();
        assert!(lines(&mut app).is_empty());
        assert!(app.world().get::<Said>(body).is_none());
    }

    /// Every line the world crate keys by hand is in the catalog, slots and all.
    #[test]
    fn every_keyed_line_reads_in_english() {
        use rareicon_world::great_doors::Answer;
        use rareicon_world::thievery;
        let english = crate::i18n::english();
        let mut lines: Vec<Saying> = [
            thievery::CRY,
            thievery::CALLED_OUT,
            thievery::NOT_SERVED,
            thievery::LOST,
        ]
        .into_iter()
        .chain(
            [
                Answer::LetIn,
                Answer::LockedDown,
                Answer::Unheard,
                Answer::ByDay,
                Answer::KnownThief,
            ]
            .map(Answer::said),
        )
        .map(Saying::from)
        .collect();
        lines.extend(
            [(0, 0), (5, 0), (0, 7), (5, 7)]
                .map(|(back, fined)| thievery::caught(back, fined).into()),
        );
        for line in &lines {
            let said = words(line, &english);
            assert_ne!(said, line.line, "{} is not in the catalog", line.line);
            assert!(!said.contains("{{"), "{said}");
        }
    }

    /// Small talk this end made up is drawn the same way, and taken down by
    /// whatever put it up rather than by the server.
    #[test]
    fn small_talk_is_drawn_as_a_line_is() {
        let mut app = app();
        let body = app
            .world_mut()
            .spawn((
                Dressed,
                Transform::default(),
                Speech("Rain by evening.".into()),
            ))
            .id();
        app.update();
        assert_eq!(lines(&mut app), ["Rain by evening."]);
        app.world_mut().entity_mut(body).remove::<Speech>();
        app.update();
        assert!(lines(&mut app).is_empty());
    }
}
