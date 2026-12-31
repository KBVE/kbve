//! Working at a station: the prompt when one is in reach, the list of what it
//! makes with what each lacks, and the bar while a go is under way. What a
//! station offers and what a player lacks are `rareicon_world::craft`'s own
//! rule, so the list says what the authority will; the making is the
//! authority's, asked with a [`Make`] and told with a [`Made`].

use bevy::prelude::*;
use bevy_skills::Standing;
use kbve_i18n::I18n;
use rareicon_world::craft::{self, Lacking, Recipe};
use rareicon_world::items::{Pack, Stack, get};
use rareicon_world::structures::Storey;

use super::inventory::Carried;
use super::pointed::{Pointed, Pressable};
use super::shut::{Shut, Shuttable};
use super::theme;
use super::widget::label;
use crate::GameSet;
use crate::actor::attire::Wearing;
use crate::actor::memao::Facing;
use crate::actor::player::Player;
use crate::i18n::keys::craft as words;
use crate::input::{Action, Bindings, Touched};
use crate::scenery::harvest::Focus;
use crate::scenery::spoils::Experience;

const BAR_WIDTH: f32 = 240.0;
const BAR_HEIGHT: f32 = 8.0;

/// The square beside a row that says how much it still teaches.
const MARK: f32 = 8.0;

/// Seconds a ruling stays on screen.
const SAID_FOR: f32 = 3.0;

/// Seconds past a go's own time that its ruling is waited for. The server
/// drops an ask without a word when the link has no body or the key is not a
/// recipe it knows, and a link that falls mid-go never answers at all; the
/// list stays shut while a go is under way, so without a limit it stays shut
/// for good.
const RULED_WITHIN: f32 = 5.0;

/// Levels past a body's own that a list still shows: what is coming next,
/// not every rung of the anvil at once.
const SHOWN_AHEAD: u32 = 10;

/// Number keys pick the first rows; a longer list is pressed.
const ROWS: [KeyCode; 9] = [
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

pub struct CraftPlugin;

impl Plugin for CraftPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Bench>()
            .add_message::<Make>()
            .add_message::<Made>()
            .add_systems(
                Update,
                (
                    find_station,
                    rehearse.run_if(|| crate::dev::asked("craft").is_some()),
                    choose,
                )
                    .chain()
                    .in_set(GameSet::Input),
            )
            .add_systems(
                Update,
                (hear, raise, fill, light).chain().in_set(GameSet::Present),
            )
            .add_observer(leave);
        crate::front::on_leaving(app, put_down);
    }
}

/// An open list holds Escape from the options, and a war has no way to shut it.
fn put_down(mut bench: ResMut<Bench>) {
    bench.open = false;
}

/// `RAREICON_CRAFT=anvil` opens that piece's list here, with no walk to
/// one: to see the list without finding a station.
fn rehearse(mut bench: ResMut<Bench>) {
    if bench.station.is_some() {
        return;
    }
    bench.station = crate::dev::asked("craft").map(|piece| (piece, Vec2::ZERO));
    bench.open = true;
}

/// A go asked for, by its action's key.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct Make(pub u32);

/// The authority's ruling on the last go: the action made, or why not.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct Made(pub Result<u32, Lacking>);

/// The station in reach, whether its list is open, the go under way and the
/// last thing said.
#[derive(Resource, Default)]
pub struct Bench {
    pub(crate) station: Option<(String, Vec2)>,
    open: bool,
    /// The recipe, when it began and how long it takes this body.
    making: Option<(&'static Recipe, f32, f32)>,
    said: Option<(String, f32)>,
}

impl Bench {
    /// Whether a station's list is up, which has the number keys.
    pub fn is_open(&self) -> bool {
        self.open
    }

    fn say(&mut self, line: impl Into<String>, now: f32) {
        self.said = Some((line.into(), now + SAID_FOR));
    }
}

/// What the laid piece `piece` is called, by its item row.
fn called(piece: &str) -> String {
    rareicon_world::items::placed_as(piece)
        .map(|(row, _)| row.name.to_lowercase())
        .unwrap_or_else(|| piece.to_string())
}

/// World pixels a body moves before the station in reach is looked for again.
const STATION_GRID: f32 = 2.0;

/// Asked again only once the player has moved [`STATION_GRID`] or a storey:
/// every settlement's props are walked to answer it.
fn find_station(
    player: Query<(&Transform, Option<&Storey>), With<Player>>,
    mut asked: Local<Option<(IVec2, Storey)>>,
    mut bench: ResMut<Bench>,
) {
    let Ok((at, storey)) = player.single() else {
        return;
    };
    let at = at.translation.truncate();
    let storey = storey.copied().unwrap_or(Storey::GROUND);
    // Reach ends partway across a tile.
    let here = ((at / STATION_GRID).floor().as_ivec2(), storey);
    if *asked == Some(here) {
        return;
    }
    *asked = Some(here);
    let found = craft::any_station_near(at, storey);
    fn piece(station: &Option<(String, Vec2)>) -> Option<&str> {
        station.as_ref().map(|(piece, _)| piece.as_str())
    }
    if piece(&found) != piece(&bench.station) {
        bench.station = found;
        if bench.station.is_none() {
            bench.open = false;
        }
    }
}

/// What the player wears as the rule counts it.
fn dressed(wearing: &Wearing) -> Vec<rareicon_world::items::Garb> {
    wearing
        .get()
        .map_or_else(Vec::new, |worn| worn.iter().map(Into::into).collect())
}

/// The player's bag as the rule counts it.
fn counted(carried: &Carried) -> Pack<Stack> {
    let mut bag = Pack::default();
    if let Some(held) = carried.get() {
        for (to, from) in bag.slots.iter_mut().zip(held.0.slots.iter()) {
            *to = from.map(Stack::from);
        }
    }
    bag
}

fn lacking(why: Lacking, recipe: &Recipe, i18n: &I18n) -> String {
    let key = match why {
        Lacking::Station => words::lacking::STATION,
        Lacking::Level(level) => {
            return i18n.fmt(
                words::lacking::LEVEL,
                &[("profession", &recipe.profession), ("level", &level)],
            );
        }
        Lacking::Inputs => words::lacking::INPUTS,
        Lacking::Room => words::lacking::ROOM,
        Lacking::Busy => words::lacking::BUSY,
        Lacking::Garment => words::lacking::GARMENT,
        Lacking::Fizzled => words::lacking::FIZZLED,
    };
    i18n.get(key).into()
}

/// The way a body turns to work at the laid piece `piece` standing at
/// `origin`: up the screen at one worked square on, else toward it.
fn working_facing(piece: &str, origin: Vec2, at: Vec2, was: Facing) -> Facing {
    match craft::worked_square_on(piece) {
        true => Facing::Back,
        false => Facing::toward(origin - at, was),
    }
}

/// What `station` lists for a body of `experience`, lowest rung first.
fn listed(station: &str, experience: &Experience) -> Vec<&'static Recipe> {
    let mut rows: Vec<&'static Recipe> = craft::offered_by(station)
        .filter(|recipe| {
            recipe.required_level <= experience.level(&recipe.profession) + SHOWN_AHEAD
        })
        .collect();
    rows.sort_by_key(|recipe| recipe.required_level);
    rows
}

/// Whether the work key is the list's: nothing in focus is worked by it, so a
/// trough or the heap itself does not keep the station's list shut.
pub(crate) fn work_key_free(focus: &Focus) -> bool {
    focus.0.is_none_or(|found| {
        found
            .what
            .deeds()
            .into_iter()
            .flatten()
            .all(|deed| deed.action() != Action::Work)
    })
}

/// The work key opens the list when nothing it works is in focus; a number key
/// or a press asks for its row; Escape closes.
#[allow(clippy::too_many_arguments)]
fn choose(
    keys: Res<ButtonInput<KeyCode>>,
    bound: Res<Bindings>,
    focus: Res<Focus>,
    time: Res<Time>,
    experience: Res<Experience>,
    carried: Carried,
    wearing: Wearing,
    i18n: Res<I18n>,
    mut bench: ResMut<Bench>,
    mut asked: MessageWriter<Make>,
    mut player: Query<(&Transform, &mut Facing), With<Player>>,
    lines: Query<(&Pointed, &Line), Changed<Pointed>>,
) {
    let now = time.elapsed_secs();
    let Some((station, origin)) = bench.station.clone() else {
        return;
    };
    if keys.just_pressed(KeyCode::Escape) {
        bench.open = false;
        return;
    }
    if work_key_free(&focus) && bound.just_pressed(Action::Work, &keys) {
        bench.open = !bench.open;
        return;
    }
    if !bench.open || bench.making.is_some() {
        return;
    }
    let pressed = || {
        lines
            .iter()
            .find_map(|(pointed, line)| (*pointed == Pointed::Pressed).then_some(line.0))
    };
    let Some(row) = ROWS
        .iter()
        .position(|key| keys.just_pressed(*key))
        .or_else(pressed)
    else {
        return;
    };
    let Some(recipe) = listed(&station, &experience).get(row).copied() else {
        return;
    };
    let level = experience.level(&recipe.profession);
    match craft::may_wearing(recipe, true, level, &counted(&carried), &dressed(&wearing)) {
        Ok(()) if cfg!(not(feature = "net")) => {
            bench.say(i18n.get(words::OFFLINE), now);
        }
        Ok(()) => {
            asked.write(Make(recipe.key));
            bench.making = Some((recipe, now, recipe.secs_at(level)));
            if let Ok((at, mut facing)) = player.single_mut() {
                *facing = working_facing(&station, origin, at.translation.truncate(), *facing);
            }
        }
        Err(why) => bench.say(lacking(why, recipe, &i18n), now),
    }
}

fn hear(mut made: MessageReader<Made>, time: Res<Time>, i18n: Res<I18n>, mut bench: ResMut<Bench>) {
    let now = time.elapsed_secs();
    for ruling in made.read() {
        let recipe = bench.making.take().map(|(recipe, ..)| recipe);
        match (ruling.0, recipe) {
            (Ok(_), Some(recipe)) => {
                bench.say(i18n.fmt(words::DONE, &[("what", &recipe.name)]), now)
            }
            (Ok(_), None) => {}
            (Err(why), Some(recipe)) => bench.say(lacking(why, recipe, &i18n), now),
            (Err(_), None) => bench.say(i18n.get(words::FAILED), now),
        }
    }
    if bench
        .making
        .is_some_and(|(_, started, secs)| now > started + secs + RULED_WITHIN)
    {
        bench.making = None;
        bench.say(i18n.get(words::UNANSWERED), now);
    }
    if bench.said.as_ref().is_some_and(|(_, until)| now > *until) {
        bench.said = None;
    }
}

#[derive(Component)]
struct Board;

#[derive(Component)]
struct Fill;

/// The board's panel while it is a list, not just a word over the world.
#[derive(Component)]
struct List;

/// A recipe's row, by its place in the list.
#[derive(Component, Clone, Copy)]
struct Line(usize);

/// How much a row still teaches, at a glance.
fn mark_of(standing: Standing) -> Color {
    match standing {
        Standing::Beyond => Color::NONE,
        Standing::Fresh => theme::BRASS,
        Standing::Fading => theme::STEEL,
        Standing::Outgrown => theme::CELL_EDGE,
    }
}

/// What one row of the list says: its key, name, what it uses and, greyed,
/// what it lacks. Outgrown is said as well as marked, a colour being no use
/// to everybody.
fn row_line(
    row: usize,
    recipe: &Recipe,
    lack: Option<String>,
    standing: Standing,
    i18n: &I18n,
) -> (String, Color) {
    let uses: Vec<String> = recipe
        .inputs
        .iter()
        .map(|(key, count)| {
            i18n.fmt(
                words::row::USES,
                &[("item", &get(*key).name), ("count", count)],
            )
        })
        .collect();
    let uses = uses.join(i18n.get(words::row::BETWEEN));
    let row = row + 1;
    let args: [(&str, &dyn std::fmt::Display); 3] =
        [("row", &row), ("name", &recipe.name), ("uses", &uses)];
    match lack {
        Some(why) => (
            i18n.fmt(
                words::row::LACKING,
                &[args[0], args[1], args[2], ("why", &why)],
            ),
            theme::FAINT,
        ),
        None if standing == Standing::Outgrown => (
            i18n.fmt(
                words::row::LACKING,
                &[
                    args[0],
                    args[1],
                    args[2],
                    ("why", &i18n.get(words::row::OUTGROWN)),
                ],
            ),
            theme::INK,
        ),
        None => (i18n.fmt(words::row::LINE, &args), theme::INK),
    }
}

#[allow(clippy::too_many_arguments)]
fn raise(
    mut commands: Commands,
    bench: Res<Bench>,
    bound: Res<Bindings>,
    focus: Res<Focus>,
    experience: Res<Experience>,
    mut carried: Carried,
    mut wearing: Wearing,
    i18n: Res<I18n>,
    touched: Option<Res<Touched>>,
    boards: Query<Entity, With<Board>>,
) {
    let thumb = touched.is_some_and(|touched| touched.0);
    let bag_changed = carried.changed() || wearing.changed();
    if !bench.is_changed() && !bag_changed && !focus.is_changed() {
        return;
    }
    for board in &boards {
        commands.entity(board).despawn();
    }
    let Some(station) = bench.station.as_ref().map(|(piece, _)| piece.as_str()) else {
        return;
    };
    let bag = counted(&carried);
    let kit = dressed(&wearing);
    let mut lines: Vec<(String, f32, Color)> = Vec::new();
    let mut offered: Vec<(String, Color, Color)> = Vec::new();
    let mut after: Vec<(String, f32, Color)> = Vec::new();
    if bench.open {
        lines.push((
            i18n.fmt(words::TITLE, &[("station", &called(station))]),
            theme::TITLE_TEXT,
            theme::ACCENT,
        ));
        for (row, recipe) in listed(station, &experience).into_iter().enumerate() {
            let level = experience.level(&recipe.profession);
            let lack = craft::may_wearing(recipe, true, level, &bag, &kit)
                .err()
                .map(|why| lacking(why, recipe, &i18n));
            let standing = recipe.practice.standing(level);
            let (line, colour) = row_line(row, recipe, lack, standing, &i18n);
            offered.push((line, colour, mark_of(standing)));
            if recipe.breaks_down()
                && let Some(garb) = craft::broken_next(&bag)
            {
                let garment = crate::actor::attire::Garb::from(garb).name();
                after.push((
                    i18n.fmt(words::BREAKS_NEXT, &[("garment", &garment)]),
                    theme::SMALL_TEXT,
                    theme::FAINT,
                ));
            }
        }
        // A phone has neither a number key nor Escape to be told about.
        if !thumb {
            after.push((
                i18n.get(words::HINT).into(),
                theme::SMALL_TEXT,
                theme::FAINT,
            ));
        }
    } else if focus.0.is_none() {
        lines.push((
            i18n.fmt(
                words::PROMPT,
                &[
                    ("key", &bound.label(Action::Work)),
                    ("station", &called(station)),
                ],
            ),
            theme::TEXT,
            theme::INK,
        ));
    }
    if let Some((line, _)) = &bench.said {
        after.push((line.clone(), theme::TEXT, theme::ACCENT));
    }
    if lines.is_empty() && after.is_empty() && bench.making.is_none() {
        return;
    }
    commands
        .spawn((Board, super::widget::stage()))
        .with_children(|board| {
            let mut list = board.spawn((super::widget::framed(Node {
                padding: UiRect::all(Val::Px(theme::PAD)),
                row_gap: Val::Px(theme::ROW_GAP),
                flex_direction: FlexDirection::Column,
                ..default()
            }),));
            if bench.open {
                list.insert((List, Shuttable, super::Solid));
            }
            list.with_children(|panel| {
                for (line, size, colour) in lines {
                    panel.spawn((
                        label(line, size, colour),
                        // Clear of the close box, which a finger grows.
                        Node {
                            min_height: match thumb {
                                true => Val::Px(theme::THUMB - theme::PAD),
                                false => Val::Auto,
                            },
                            ..default()
                        },
                    ));
                }
                for (row, (line, colour, mark)) in offered.into_iter().enumerate() {
                    panel.spawn((
                        Line(row),
                        Pressable,
                        Node {
                            min_height: match thumb {
                                true => Val::Px(theme::THUMB),
                                false => Val::Auto,
                            },
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(theme::GAP),
                            margin: UiRect::horizontal(Val::Px(-theme::GAP)),
                            padding: UiRect::horizontal(Val::Px(theme::GAP)),
                            border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                        children![
                            (
                                Node {
                                    width: Val::Px(MARK),
                                    height: Val::Px(MARK),
                                    ..default()
                                },
                                BackgroundColor(mark),
                            ),
                            label(line, theme::TEXT, colour),
                        ],
                    ));
                }
                for (line, size, colour) in after {
                    panel.spawn(label(line, size, colour));
                }
                if bench.making.is_some() {
                    panel
                        .spawn((
                            Node {
                                width: Val::Px(BAR_WIDTH),
                                height: Val::Px(BAR_HEIGHT),
                                ..default()
                            },
                            BackgroundColor(theme::CELL_EMPTY),
                        ))
                        .with_child((
                            Fill,
                            Node {
                                width: Val::Percent(0.0),
                                height: Val::Percent(100.0),
                                ..default()
                            },
                            BackgroundColor(theme::ACCENT),
                        ));
                }
            });
        });
}

fn light(mut lines: Query<(&Pointed, &mut BackgroundColor), (With<Line>, Changed<Pointed>)>) {
    for (pointed, mut fill) in &mut lines {
        fill.set_if_neq(BackgroundColor(match pointed {
            Pointed::None => Color::NONE,
            Pointed::Hovered | Pointed::Pressed => theme::CELL_HOVER,
        }));
    }
}

fn leave(shut: On<Shut>, lists: Query<(), With<List>>, mut bench: ResMut<Bench>) {
    if lists.contains(shut.entity) {
        bench.open = false;
    }
}

/// The bar's fill, by how far into its time the go is; the go itself ends
/// only when the authority says.
fn fill(bench: Res<Bench>, time: Res<Time>, mut fills: Query<&mut Node, With<Fill>>) {
    let Some((_, started, secs)) = bench.making else {
        return;
    };
    let done = ((time.elapsed_secs() - started) / secs.max(0.01)).clamp(0.0, 1.0);
    for mut node in &mut fills {
        node.width = Val::Percent(done * 100.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::shut::{ShutBox, ShutPlugin};

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(crate::i18n::english())
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Bindings>()
            .init_resource::<Focus>()
            .init_resource::<Experience>()
            .init_resource::<Touched>()
            .init_resource::<Bench>()
            .add_message::<Make>()
            .add_plugins(ShutPlugin)
            .add_observer(leave)
            .add_systems(Update, (choose, raise).chain());
        app
    }

    fn at_a_station(app: &mut App) {
        let mut bench = app.world_mut().resource_mut::<Bench>();
        bench.station = Some(("forge_e".to_string(), Vec2::ZERO));
        bench.open = true;
    }

    fn one<C: Component>(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<C>>()
            .iter(world)
            .next()
            .expect("one on the board")
    }

    #[test]
    fn a_press_on_a_row_asks_as_its_number_key_does() {
        let mut app = app();
        at_a_station(&mut app);
        app.update();
        assert!(app.world().resource::<Bench>().said.is_none());

        let line = one::<Line>(&mut app);
        app.world_mut().entity_mut(line).insert(Pointed::Pressed);
        app.update();
        assert!(
            app.world().resource::<Bench>().said.is_some(),
            "an empty bag was not told what it lacks"
        );
    }

    /// A go the authority never rules on gives the list back, saying so,
    /// rather than holding the number keys for good.
    #[test]
    fn a_go_nobody_answers_lets_the_list_go() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(100),
            ))
            .insert_resource(crate::i18n::english())
            .init_resource::<Bench>()
            .add_message::<Made>()
            .add_systems(Update, hear);
        app.update();
        let recipe = &craft::recipes()[0];
        let secs = recipe.secs_at(0);
        let started = app.world().resource::<Time>().elapsed_secs();
        app.world_mut().resource_mut::<Bench>().making = Some((recipe, started, secs));

        let given_up_at = started + secs + RULED_WITHIN;
        let elapsed = |app: &App| app.world().resource::<Time>().elapsed_secs();
        while elapsed(&app) < given_up_at - 0.2 {
            app.update();
        }
        assert!(
            app.world().resource::<Bench>().making.is_some(),
            "given up on before its time and the wait were out"
        );
        while elapsed(&app) < given_up_at + 0.2 {
            app.update();
        }
        let bench = app.world().resource::<Bench>();
        assert!(bench.making.is_none(), "still waiting on a ruling");
        assert_eq!(
            bench.said.as_ref().map(|(line, _)| line.as_str()),
            Some(crate::i18n::english().get(words::UNANSWERED))
        );
    }

    #[test]
    fn the_box_shuts_the_list() {
        let mut app = app();
        at_a_station(&mut app);
        app.update();
        app.update();

        let shut = one::<ShutBox>(&mut app);
        app.world_mut().entity_mut(shut).insert(Pointed::Pressed);
        app.update();
        assert!(!app.world().resource::<Bench>().is_open());
    }

    #[test]
    fn the_list_does_not_outlive_the_world() {
        use crate::front::Way;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .insert_state(Way::Realm)
            .init_resource::<Bench>();
        crate::front::on_leaving(&mut app, put_down);
        app.update();
        at_a_station(&mut app);
        app.world_mut()
            .resource_mut::<NextState<Way>>()
            .set(Way::Choosing);
        app.update();
        assert!(!app.world().resource::<Bench>().is_open());
    }

    #[test]
    fn a_prompt_has_no_box_to_shut() {
        let mut app = app();
        at_a_station(&mut app);
        app.world_mut().resource_mut::<Bench>().open = false;
        app.update();
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&ShutBox>().iter(world).count(), 0);
    }

    /// A row a body has outgrown looks it and says so, and what it lacks
    /// comes first; a row with teaching left says nothing of it.
    #[test]
    fn a_row_shows_how_much_it_still_teaches() {
        let en = crate::i18n::english();
        let recipe = &craft::recipes()[0];
        let plain = row_line(0, recipe, None, Standing::Fading, &en).0;
        let outgrown = row_line(0, recipe, None, Standing::Outgrown, &en).0;
        assert_eq!(outgrown, format!("{plain} — it teaches you nothing now"));
        let lacking = row_line(0, recipe, Some("why".into()), Standing::Outgrown, &en).0;
        assert_eq!(lacking, format!("{plain} — why"));
        let marks = [Standing::Fresh, Standing::Fading, Standing::Outgrown].map(mark_of);
        assert!(marks[0] != marks[1] && marks[1] != marks[2] && marks[0] != marks[2]);
        assert_eq!(mark_of(Standing::Beyond), Color::NONE);
    }

    #[test]
    fn the_words_read_as_they_did_before_the_catalog() {
        let en = crate::i18n::english();
        for recipe in craft::recipes() {
            assert_eq!(
                lacking(Lacking::Level(7), recipe, &en),
                format!("That wants {} 7.", recipe.profession)
            );
            let uses: Vec<String> = recipe
                .inputs
                .iter()
                .map(|(key, count)| format!("{} x{count}", get(*key).name))
                .collect();
            let line = format!("2  {}  ({})", recipe.name, uses.join(", "));
            let fresh = Standing::Fresh;
            assert_eq!(row_line(1, recipe, None, fresh, &en).0, line);
            assert_eq!(
                row_line(1, recipe, Some("why".into()), fresh, &en).0,
                format!("{line} — why")
            );
        }
    }
}
