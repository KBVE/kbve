//! What acting on a thing does, and from how near: one rule, read by the
//! click that acts on what is picked, by the key of each thing in reach, and
//! by the hint that says what either will do (`places::scene::hover`).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::time::common_conditions::on_real_timer;
use kbve_i18n::I18n;
use std::time::Duration;

use crate::actors::figure::{Figure, Selected};
use crate::actors::people::{Ally, Npc, Player, Sighting, mark::Felled};
use crate::actors::select::{Clicked, Targetable, Under, pick};
use crate::base::state::Screen;
use crate::combat::hostile::Shootable;
use crate::craft::ship::Aboard;
use crate::items::storage::{self, Spots, Store};
use crate::ui::inventory::Open;
use crate::ui::language::keys::act as words;
use crate::ui::story::{Story, script::Script};

/// Metres from the player a thing is acted on.
pub const REACH: f32 = 4.0;
/// Metres off a thing under the cursor is still said to be too far.
const HINTED: f32 = 20.0;
/// The keys things in reach are acted on by, in turn; the first is for
/// people alone.
pub const KEYS: [(KeyCode, &str); 3] = [
    (KeyCode::KeyH, "H"),
    (KeyCode::KeyJ, "J"),
    (KeyCode::KeyK, "K"),
];
const EVERY: Duration = Duration::from_millis(100);

pub struct ActPlugin;

impl Plugin for ActPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Hints>().add_systems(
            Update,
            (
                hint.run_if(on_real_timer(EVERY)),
                used.run_if(crate::tools::views::in_play),
            )
                .chain()
                .after(pick)
                .in_set(crate::base::Phase::Pick),
        );
    }
}

/// What acting on a thing does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Open,
    Talk,
    /// Talk with someone of the npcdb, who may have a scene to play.
    Story,
    TooFar,
    None,
}

impl Act {
    /// Whether it does anything.
    pub fn does(self) -> bool {
        matches!(self, Self::Open | Self::Talk | Self::Story)
    }

    /// Its word in the menus' catalog.
    pub fn word(self) -> Option<&'static str> {
        match self {
            Self::Open => Some(words::OPEN),
            Self::Talk | Self::Story => Some(words::TALK),
            Self::TooFar => Some(words::TOO_FAR),
            Self::None => None,
        }
    }
}

/// A thing as the rule sees it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Thing {
    /// A store, and whether it or its hold is near enough to be opened.
    Store { reached: bool },
    /// Someone of the npcdb `off` metres away: the nearest of them, or not,
    /// as a conversation is the nearest one's.
    Named { off: f32, nearest: bool },
    /// One of the crowd.
    Passerby { off: f32 },
    /// Someone with nothing to say, a foe, or nothing at all.
    Other,
}

/// The rule.
pub fn act(thing: Thing) -> Act {
    let near = |near: bool, does: Act| match near {
        true => does,
        false => Act::TooFar,
    };
    match thing {
        Thing::Store { reached } => near(reached, Act::Open),
        Thing::Named { off, nearest } => near(nearest && off <= REACH, Act::Story),
        Thing::Passerby { off } => near(off <= REACH, Act::Talk),
        Thing::Other => Act::None,
    }
}

type Passing = (
    With<Figure>,
    Without<Player>,
    Without<Ally>,
    Without<Npc>,
    Without<Targetable>,
    Without<Shootable>,
);

/// The rule, asked of the world.
#[derive(SystemParam)]
pub struct Reach<'w, 's> {
    player: Query<'w, 's, &'static GlobalTransform, (With<Player>, Without<Aboard>)>,
    stores: Query<'w, 's, (Entity, &'static GlobalTransform, &'static Store)>,
    npcs: Query<'w, 's, (Entity, &'static GlobalTransform, &'static Npc), Without<Felled>>,
    passing: Query<'w, 's, &'static GlobalTransform, Passing>,
    script: Option<Res<'w, Script>>,
}

impl Reach<'_, '_> {
    fn from(&self) -> Option<Vec3> {
        self.player.single().ok().map(GlobalTransform::translation)
    }

    fn off(&self, entity: Entity, from: Vec3) -> Option<f32> {
        let at = (self.stores.get(entity).map(|(_, at, _)| at))
            .or_else(|_| self.npcs.get(entity).map(|(_, at, _)| at))
            .or_else(|_| self.passing.get(entity));
        at.ok().map(|at| at.translation().distance(from))
    }

    fn thing(&self, entity: Entity, from: Vec3) -> Thing {
        if let Ok((_, at, store)) = self.stores.get(entity) {
            let reached = at.translation().distance(from) <= storage::REACH
                || store.hold.is_some() && storage::reaches(from, entity, &self.spots());
            return Thing::Store { reached };
        }
        let Some(off) = self.off(entity, from) else {
            return Thing::Other;
        };
        match self.npcs.get(entity) {
            Ok((_, _, npc)) if self.speaks(npc) => {
                let nearest =
                    (self.npcs.iter()).all(|(_, at, _)| at.translation().distance(from) >= off);
                Thing::Named { off, nearest }
            }
            Ok(_) => Thing::Other,
            Err(_) => Thing::Passerby { off },
        }
    }

    fn spots(&self) -> Spots {
        (self.stores.iter())
            .map(|(entity, at, store)| (entity, at.translation(), store.hold))
            .collect()
    }

    fn speaks(&self, npc: &Npc) -> bool {
        let member = self
            .script
            .as_ref()
            .and_then(|script| script.member(&npc.0));
        member.is_some_and(|member| member.graph.is_some())
    }

    /// What acting on `entity` would do now.
    pub fn act(&self, entity: Entity) -> Act {
        match self.from() {
            Some(from) => act(self.thing(entity, from)),
            None => Act::None,
        }
    }

    fn name(&self, entity: Entity) -> Option<&str> {
        if let Ok((_, _, store)) = self.stores.get(entity) {
            return Some(&store.name);
        }
        let (_, _, npc) = self.npcs.get(entity).ok()?;
        self.script.as_ref()?.name(&npc.0)
    }
}

/// What is said of the thing under the cursor, and the key of each thing in
/// reach.
#[derive(Resource, Default, Clone, PartialEq, Debug)]
pub struct Hints {
    pub under: Option<Said>,
    pub keyed: Vec<Keyed>,
}

/// The cursor's thing: its name, if it has one, and what a click or its key
/// will do.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Said {
    pub name: Option<String>,
    pub does: String,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Keyed {
    pub entity: Entity,
    pub act: Act,
    /// Which of [`KEYS`].
    pub key: usize,
    /// The key and what it does, as it is shown.
    pub label: String,
}

/// Things in reach, how far off and what each does, given a key each:
/// those of the npcdb, then the rest, nearest first.
fn keyed(mut things: Vec<(Entity, Act, f32)>) -> Vec<(Entity, Act, usize)> {
    let turn = |act: Act| match act {
        Act::Story => 0,
        Act::Talk => 1,
        _ => 2,
    };
    things.retain(|(_, act, _)| act.does());
    things.sort_by(|a, b| turn(a.1).cmp(&turn(b.1)).then(a.2.total_cmp(&b.2)));
    let mut next = 0;
    things
        .into_iter()
        .map_while(|(entity, act, _)| {
            let key = match act {
                Act::Open => next.max(1),
                _ => next,
            };
            next = key + 1;
            (key < KEYS.len()).then_some((entity, act, key))
        })
        .collect()
}

/// What is said of a thing: what a click does, unless the weapon is out and
/// a click is a shot, and what its key does.
fn said(spoken: &I18n, act: Act, picked: bool, armed: bool, key: Option<usize>) -> Option<String> {
    let word = spoken.get(act.word()?);
    let mut parts = Vec::new();
    if !armed && !picked {
        parts.push(spoken.fmt(words::CLICK, &[("what", &spoken.get(words::PICK))]));
    } else if !armed && act.does() {
        parts.push(spoken.fmt(words::CLICK, &[("what", &word)]));
    }
    match key {
        Some(key) if act.does() => parts.push(labelled(spoken, key, word)),
        _ if act == Act::TooFar => parts.push(word.to_owned()),
        _ => {}
    }
    (!parts.is_empty()).then(|| parts.join("   "))
}

fn labelled(spoken: &I18n, key: usize, word: &str) -> String {
    spoken.fmt(words::KEY, &[("key", &KEYS[key].1), ("what", &word)])
}

type Up<'w> = (
    Option<Res<'w, Story>>,
    Option<Res<'w, Open>>,
    Option<Res<'w, crate::world::map::MapView>>,
    Option<Res<'w, crate::world::system_map::View>>,
    Option<Res<'w, State<Screen>>>,
);

/// The hints as things stand, a few times a second.
fn hint(
    reach: Reach,
    under: Res<Under>,
    spoken: Res<I18n>,
    sighting: Option<Res<Sighting>>,
    picked: Query<Entity, With<Selected>>,
    (story, bag, map, system, screen): Up,
    mut hints: ResMut<Hints>,
) {
    let busy = story.is_some_and(|story| story.0.is_some())
        || bag.is_some_and(|bag| bag.0)
        || map.is_some_and(|map| map.open)
        || system.is_some_and(|view| view.open)
        || screen.is_some_and(|screen| *screen.get() != Screen::Playing);
    let Some(from) = reach.from().filter(|_| !busy) else {
        hints.set_if_neq(Hints::default());
        return;
    };
    let mut asked: Vec<Entity> = under.0.into_iter().chain(&picked).collect();
    asked.extend(reach.npcs.iter().map(|(entity, ..)| entity));
    let beside = |at: &GlobalTransform| at.translation().distance(from) <= storage::REACH;
    let stores = reach.stores.iter().filter(|(_, at, _)| beside(at));
    asked.extend(stores.map(|(entity, ..)| entity));
    asked.sort();
    asked.dedup();
    let things = asked
        .into_iter()
        .filter_map(|entity| Some((entity, reach.act(entity), reach.off(entity, from)?)))
        .collect();
    let keyed: Vec<Keyed> = keyed(things)
        .into_iter()
        .filter_map(|(entity, act, key)| {
            let label = labelled(&spoken, key, spoken.get(act.word()?));
            Some(Keyed {
                entity,
                act,
                key,
                label,
            })
        })
        .collect();
    let armed = sighting.is_some_and(|sighting| sighting.armed);
    let under = under
        .0
        .filter(|entity| reach.off(*entity, from).is_some_and(|off| off <= HINTED))
        .and_then(|entity| {
            let key = keyed.iter().find(|k| k.entity == entity).map(|k| k.key);
            let picked = picked.contains(entity);
            Some(Said {
                name: reach.name(entity).map(str::to_owned),
                does: said(&spoken, reach.act(entity), picked, armed, key)?,
            })
        });
    hints.set_if_neq(Hints { under, keyed });
}

/// A thing's key acts on it as a click on it picked does.
fn used(
    mut commands: Commands,
    reach: Reach,
    hints: Res<Hints>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut clicks: MessageWriter<Clicked>,
    picked: Query<Entity, With<Selected>>,
) {
    let pressed = (hints.keyed.iter()).find(|hint| keys.just_pressed(KEYS[hint.key].0));
    let Some(hint) = pressed.filter(|hint| reach.act(hint.entity).does()) else {
        return;
    };
    keys.reset(KEYS[hint.key].0);
    clicks.write(Clicked {
        entity: hint.entity,
        again: true,
    });
    // A store opened is the one picked, which the hold's list marks.
    if hint.act == Act::Open && !picked.contains(hint.entity) {
        for was in &picked {
            commands.entity(was).remove::<Selected>();
        }
        commands.entity(hint.entity).insert(Selected);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(n: u32) -> Entity {
        Entity::from_raw_u32(n).unwrap()
    }

    #[test]
    fn each_thing_is_acted_on_within_reach_and_is_too_far_past_it() {
        assert_eq!(act(Thing::Store { reached: true }), Act::Open);
        assert_eq!(act(Thing::Store { reached: false }), Act::TooFar);
        for (off, talk, story) in [
            (REACH, Act::Talk, Act::Story),
            (REACH + 0.1, Act::TooFar, Act::TooFar),
        ] {
            assert_eq!(act(Thing::Passerby { off }), talk);
            assert_eq!(act(Thing::Named { off, nearest: true }), story);
        }
        assert_eq!(act(Thing::Other), Act::None);
    }

    #[test]
    fn only_the_nearest_of_the_npcdb_is_talked_with() {
        let thing = Thing::Named {
            off: 1.0,
            nearest: false,
        };
        assert_eq!(act(thing), Act::TooFar);
    }

    #[test]
    fn a_key_goes_to_each_thing_once_with_h_to_people_first() {
        let things = vec![
            (entity(1), Act::Open, 0.5),
            (entity(2), Act::Talk, 1.0),
            (entity(3), Act::Story, 3.0),
            (entity(4), Act::TooFar, 0.1),
        ];
        assert_eq!(
            keyed(things),
            [
                (entity(3), Act::Story, 0),
                (entity(2), Act::Talk, 1),
                (entity(1), Act::Open, 2),
            ]
        );
    }

    #[test]
    fn stores_alone_leave_h_be_and_stop_at_the_last_key() {
        let things = (1..6).map(|n| (entity(n), Act::Open, n as f32)).collect();
        let keys: Vec<_> = keyed(things).into_iter().map(|(_, _, key)| key).collect();
        assert_eq!(keys, [1, 2]);
    }

    #[test]
    fn a_hint_says_what_the_click_and_the_key_will_do() {
        let english = crate::ui::language::words("en");
        let said = |act, picked, armed, key| said(&english, act, picked, armed, key);
        assert_eq!(
            said(Act::Open, false, false, Some(1)).as_deref(),
            Some("Click: Select   J: Open")
        );
        assert_eq!(
            said(Act::Talk, true, false, None).as_deref(),
            Some("Click: Talk")
        );
        assert_eq!(
            said(Act::TooFar, true, false, None).as_deref(),
            Some("Too far")
        );
        assert_eq!(
            said(Act::Talk, true, true, Some(0)).as_deref(),
            Some("H: Talk"),
            "armed, a click is a shot"
        );
        assert_eq!(said(Act::None, false, false, None), None);
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_message::<Clicked>()
            .init_resource::<Under>()
            .init_resource::<Hints>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(crate::ui::language::words("en"))
            .insert_resource(Script::baked("en"))
            .add_systems(Update, (hint, used).chain());
        app.world_mut().spawn((Player, GlobalTransform::IDENTITY));
        app
    }

    fn press(app: &mut App, key: KeyCode) -> Vec<Entity> {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        let mut clicks = app.world_mut().resource_mut::<Messages<Clicked>>();
        let acted = clicks.drain().filter(|click| click.again);
        acted.map(|click| click.entity).collect()
    }

    #[test]
    fn h_talks_to_lucky_and_j_opens_the_crate() {
        let mut app = app();
        let at = GlobalTransform::from_xyz(2.0, 0.0, 0.0);
        let lucky = (Ally, Npc("rentearth-lucky".into()), Figure::default(), at);
        let lucky = app.world_mut().spawn(lucky).id();
        let store = app.world_mut().spawn((Store::new("Crate", 2, 2), at)).id();
        assert_eq!(press(&mut app, KeyCode::KeyH), [lucky]);
        assert_eq!(press(&mut app, KeyCode::KeyJ), [store]);
        assert!(app.world().get::<Selected>(store).is_some());
        assert!(press(&mut app, KeyCode::KeyK).is_empty());
    }

    #[test]
    fn a_passerby_has_a_key_only_once_picked() {
        let mut app = app();
        let at = GlobalTransform::from_xyz(2.0, 0.0, 0.0);
        let passerby = app.world_mut().spawn((Figure::default(), at)).id();
        assert!(press(&mut app, KeyCode::KeyH).is_empty());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut().entity_mut(passerby).insert(Selected);
        assert_eq!(press(&mut app, KeyCode::KeyH), [passerby]);
    }

    #[test]
    fn nothing_is_hinted_with_the_bag_up() {
        let mut app = app();
        let at = GlobalTransform::from_xyz(2.0, 0.0, 0.0);
        app.world_mut().spawn((Store::new("Crate", 2, 2), at));
        app.update();
        assert_eq!(app.world().resource::<Hints>().keyed.len(), 1);
        app.insert_resource(Open(true));
        app.update();
        assert_eq!(*app.world().resource::<Hints>(), Hints::default());
        app.insert_resource(Open(false))
            .insert_resource(State::new(Screen::Title));
        app.update();
        assert_eq!(*app.world().resource::<Hints>(), Hints::default());
    }
}
