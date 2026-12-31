//! The player's menu, in tabs: the bag, a grid of cells with each item a
//! block of them, as in Diablo; what is worn, slot by slot; quests; and
//! settings, the language picked there kept for the next run. I opens and closes it; Escape or the x
//! on its panel closes it. Laid out of the screen kit (`ui`).
//!
//! - Left click picks an item up, from the bag or a slot; with one held, it
//!   puts it down: onto free cells, onto exactly one item (which comes up
//!   into the hand in its place), onto a stack of its kind (which takes
//!   what it can), or into the slot it is worn in.
//! - Right click puts on what is in the bag, or takes off what is worn; on
//!   the drone's case it opens the case, and shuts it.
//! - R turns what is held a quarter; T tidies the bag.
//! - What is held, put down off every panel, falls to the floor (`loose`);
//!   a ship's part over a mount goes in there (`craft::aboard::snap`).
//!
//! The drone's case opened is a bag within the bag, beside it: the drone's
//! health, a button that recalls it or sends it out, and its frame's mounts
//! and bays, taking a part from the hand if the drone still flies with it and
//! giving one up if it flies without, and saying why not.
//! `RENTEARTH_DRONE_PANEL=1` has it open from the start.
//!
//! Each panel is dragged by its title and stays where it is put
//! (`ui::Windows`); the case keeps beside the bag until it is put somewhere
//! itself. Both are drawn to the window's size (`ui::fit`).
//!
//! While it is open the pointer is free and its clicks are the screen's: it
//! runs straight after the input is read and spends the buttons it uses, so
//! the camera, the rifle and the selection never see them.
//!
//! A store opened (`storage`) is another grid of cells beside the bag, taken
//! from and put into as the bag is; shift-click moves an item across. One of
//! a hold (the starship's crates) has the whole hold listed beside it, those
//! holding something first: a row clicked opens that store, and it glows.
//!
//! `RENTEARTH_INVENTORY=1` opens it from the start (`equipment` or `quests`
//! on that tab), and `RENTEARTH_HOVER=x,y` puts the pointer there, for a
//! shot of it.

use bevy::input::ButtonState;
use bevy::input::InputSystems;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{AccumulatedMouseScroll, MouseButtonInput};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_inventory::grid::Footprint;

use crate::actors::figure::Selected;
use crate::actors::people::Player;
use crate::craft::aboard::snap::{Put, Snapped, Stands};
use crate::craft::drone::{self, Case, Fitting};
use crate::items::cooking::{PAN_ITEM, TakeUp};
use crate::items::gear::Slot;
use crate::items::inventory::{Bag, Equipment, equip, stow, unequip};
use crate::items::kinds::{Item, ItemDefs};
use crate::items::meals::{Eat, Meal};
use crate::items::storage::{Opened, Store};
use crate::ui::language::{self, Language, keys::menu as words};
use crate::ui::settings::{self, Choice, Kept, Settings};
use crate::ui::{self, PAD, Windows};
use kbve_i18n::I18n;

mod draw;
mod hands;
mod layout;
use draw::*;
use hands::*;
use layout::*;

pub struct InventoryUiPlugin;

impl Plugin for InventoryUiPlugin {
    fn build(&self, app: &mut App) {
        let asked = crate::base::dev::get("RENTEARTH_INVENTORY").unwrap_or_default();
        let tab = Tab::ALL
            .into_iter()
            .find(|tab| tab.name().eq_ignore_ascii_case(asked));
        let open = asked == "1" || tab.is_some();
        app.insert_resource(Open(open))
            .init_resource::<Held>()
            .init_resource::<Outside>()
            .init_resource::<Case>()
            .init_resource::<Fitting>()
            .insert_resource(Said {
                open: crate::base::dev::get("RENTEARTH_DRONE_PANEL").is_some_and(|v| v == "1"),
                why: None,
                tab: tab.unwrap_or_default(),
                search: String::new(),
                searching: false,
                note: None,
                hold_search: String::new(),
                hold_searching: false,
                hold_from: 0,
            })
            .add_systems(
                PreUpdate,
                handle
                    .after(InputSystems)
                    .run_if(crate::base::state::world_runs),
            )
            .add_systems(Update, draw);
    }
}

/// Whether the bag's screen is up: while it is the pointer is free.
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq)]
pub struct Open(pub bool);

/// The item in the hand, and where it came from, to go back to if the
/// screen is closed with it held.
#[derive(Resource, Default)]
struct Held(Option<HeldItem>);

/// What is held with the pointer off every panel, over the world.
#[derive(Resource, Default)]
pub struct Outside(pub Option<Item>);

struct HeldItem {
    item: Item,
    footprint: Footprint,
    turned: bool,
    from: From,
}

/// The drone's case on the screen: whether it is open, and why its fitting
/// last refused a part.
#[derive(Resource, Default)]
struct Said {
    open: bool,
    why: Option<String>,
    /// Which of the menu's tabs is shown.
    tab: Tab,
    /// What the settings are searched for, whether it is being typed, and
    /// what an export or import last said.
    search: String,
    searching: bool,
    note: Option<String>,
    /// What the hold is searched for, whether it is being typed, and how far
    /// down its list is scrolled.
    hold_search: String,
    hold_searching: bool,
    hold_from: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Inventory,
    Equipment,
    Quests,
    Settings,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Inventory, Tab::Equipment, Tab::Quests, Tab::Settings];

    fn name(self) -> &'static str {
        match self {
            Tab::Inventory => "Inventory",
            Tab::Equipment => "Equipment",
            Tab::Quests => "Quests",
            Tab::Settings => "Settings",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Tab::Inventory => words::tabs::INVENTORY,
            Tab::Equipment => words::tabs::EQUIPMENT,
            Tab::Quests => words::tabs::QUESTS,
            Tab::Settings => words::tabs::SETTINGS,
        }
    }
}

/// A row of the settings.
#[derive(Clone, Debug, PartialEq)]
enum Row {
    Search,
    Language(String),
    Set(Choice),
    Export,
    Import,
}

impl Row {
    /// What it reads, in `words`.
    fn said(&self, words: &I18n, set: &Settings) -> String {
        match self {
            Row::Search => words.get(words::settings::SEARCH).to_string(),
            Row::Language(code) => (language::offered().iter())
                .find(|(at, _)| at == code)
                .map_or_else(|| code.clone(), |(_, name)| name.clone()),
            Row::Set(choice) => {
                let value = choice.value(set, words.locale(), words);
                let args: [(&str, &dyn std::fmt::Display); 2] =
                    [("name", &words.get(choice.key())), ("value", &value)];
                words.fmt(words::settings::ROW, &args)
            }
            Row::Export => words.get(words::settings::EXPORT).to_string(),
            Row::Import => words.get(words::settings::IMPORT).to_string(),
        }
    }

    /// Whether it is what `search` asks for, in the language spoken or in
    /// English, which a player may know a setting's name in either way.
    fn answers(&self, spoken: &I18n, set: &Settings, search: &str) -> bool {
        let search = search.trim().to_lowercase();
        if search.is_empty() || *self == Row::Search {
            return true;
        }
        static ENGLISH: std::sync::LazyLock<I18n> =
            std::sync::LazyLock::new(|| language::words("en"));
        let english: &I18n = &ENGLISH;
        let mut said = [spoken, english]
            .map(|words| self.said(words, set))
            .join(" ");
        if let Row::Language(code) = self {
            said += &format!(
                " {code} {} {}",
                spoken.get(words::settings::LANGUAGE),
                english.get(words::settings::LANGUAGE)
            );
        }
        said.to_lowercase().contains(&search)
    }
}

#[derive(Clone, Copy)]
enum From {
    Bag(u16, u16, bool),
    Stash(u16, u16, bool),
    Slot(Slot),
}

/// Pixels a cell is across.
const CELL: f32 = 64.0;
/// The settings: the search box's height, how far down under their heading
/// the rows start, how tall each, and the room between the two columns.
const SEARCH: f32 = 30.0;
const LANGUAGE_TOP: f32 = 30.0;
const LANGUAGE_ROW: f32 = 34.0;
const COLUMNS_APART: f32 = 16.0;
/// Cells down the gear takes.
const GEAR_ROWS: u16 = 5;
/// The drone's fitting: how wide its panel, how far down it its mounts start
/// under its lines of numbers, and the room a label takes.
const FIT_W: f32 = PAD * 2.0 + 4.0 * CELL;
const FIT_TOP: f32 = 84.0;
const FIT_BUTTON: f32 = 30.0;
const FIT_LABEL: f32 = 22.0;
/// Under a store's cells, the room its hint takes.
const STASH_FOOT: f32 = 22.0;
/// About how tall the case's panel is, to keep it on the screen.
const FIT_TALL: f32 = 490.0;
/// Each slot's box, in cells of the gear's area: x, y, w, h.
const SLOTS: [(Slot, u16, u16, u16, u16); 7] = [
    (Slot::Weapon, 0, 0, 2, 4),
    (Slot::Head, 4, 0, 2, 2),
    (Slot::Torso, 4, 2, 2, 3),
    (Slot::Back, 6, 0, 2, 3),
    (Slot::Hands, 2, 3, 2, 2),
    (Slot::Legs, 8, 0, 2, 3),
    (Slot::Feet, 8, 3, 2, 2),
];

const FITS: Color = Color::srgba(0.3, 0.85, 0.4, 0.35);
const SWAPS: Color = Color::srgba(0.95, 0.8, 0.25, 0.35);
const BLOCKED: Color = Color::srgba(0.95, 0.25, 0.2, 0.35);

/// Where a held item of `size` goes down with the pointer on `cell`: its
/// middle under the pointer, kept inside a grid `within` across and down.
fn drop_cell(cell: Vec2, size: (u16, u16), (bw, bh): (u16, u16)) -> (u16, u16) {
    let x = (cell.x - size.0 as f32 / 2.0 + 0.5).floor();
    let y = (cell.y - size.1 as f32 / 2.0 + 0.5).floor();
    (
        x.clamp(0.0, bw.saturating_sub(size.0) as f32) as u16,
        y.clamp(0.0, bh.saturating_sub(size.1) as f32) as u16,
    )
}

/// The settings written out where the player can carry them; what that said.
fn export(set: &Settings, menu: &I18n) -> String {
    let Some(file) = settings::carried() else {
        return menu.fmt(words::settings::NOT_EXPORTED, &[("path", &"~")]);
    };
    let path = file.display();
    match set.write(&file) {
        Ok(()) => menu.fmt(words::settings::EXPORTED, &[("path", &path)]),
        Err(why) => {
            warn!("settings: {path} not written: {why}");
            menu.fmt(words::settings::NOT_EXPORTED, &[("path", &path)])
        }
    }
}

/// The settings read back from where an export put them: a language this
/// game does not speak is left as it was.
fn import(set: &mut Settings, spoken: &mut Language, menu: &I18n) -> String {
    let Some(file) = settings::carried() else {
        return menu.fmt(words::settings::NOT_IMPORTED, &[("path", &"~")]);
    };
    let path = file.display();
    match Settings::read(&file) {
        Ok(mut read) => {
            match read.language.as_deref().and_then(Language::of) {
                Some(asked) => *spoken = asked,
                None => read.language = set.language.clone(),
            }
            *set = read;
            menu.fmt(words::settings::IMPORTED, &[("path", &path)])
        }
        Err(why) => {
            warn!("settings: {path} not read: {why}");
            menu.fmt(words::settings::NOT_IMPORTED, &[("path", &path)])
        }
    }
}

/// The screen opened and closed, and what the pointer does on it.
#[allow(clippy::too_many_arguments)]
fn handle(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut open: ResMut<Open>,
    mut held: ResMut<Held>,
    defs: Res<ItemDefs>,
    mut case: ResMut<Case>,
    (mut fitting, mut said, mut windows): (ResMut<Fitting>, ResMut<Said>, ResMut<Windows>),
    mut clicks: MessageReader<MouseButtonInput>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut player: Query<(&mut Bag, &mut Equipment, &GlobalTransform), With<Player>>,
    (mut spoken, kept, mut set, menu): (ResMut<Language>, Res<Kept>, ResMut<Settings>, Res<I18n>),
    (mut opened, mut stores): (
        ResMut<Opened>,
        Query<(Entity, &mut Store, &GlobalTransform)>,
    ),
    (mut commands, marked, mut typed, mut scroll): (
        Commands,
        Query<Entity, With<Selected>>,
        MessageReader<KeyboardInput>,
        ResMut<AccumulatedMouseScroll>,
    ),
    (mut outside, snapped, mut puts): (ResMut<Outside>, Res<Snapped>, MessageWriter<Put>),
    (mut fallen, mut eats, mut pans): (
        MessageWriter<crate::items::loose::LetFall>,
        MessageWriter<Eat>,
        MessageWriter<TakeUp>,
    ),
) {
    let typed: Vec<_> = typed
        .read()
        .filter(|key| key.state.is_pressed())
        .cloned()
        .collect();
    let let_go = clicks
        .read()
        .any(|click| click.button == MouseButton::Left && click.state == ButtonState::Released);
    outside.0 = None;
    let Ok((mut bag, mut equipment, from)) = player.single_mut() else {
        return;
    };
    let (all, hold) = opened.0.map_or_else(Default::default, |open| {
        let near = from.translation();
        hold_list(open, near, stores.iter(), &defs, &said.hold_search)
    });
    let rows = (!all.is_empty()).then(|| hold.len().min(HOLD_ROWS));
    let mut store = opened
        .0
        .and_then(|store| stores.get_mut(store).ok())
        .map(|(_, store, _)| store);
    let cells = store.as_ref().map(|s| (s.grid.width(), s.grid.height()));
    let layout = window
        .single()
        .ok()
        .map(|window| Layout::of(window, &windows, said.tab, cells, rows));
    let seen = layout
        .as_ref()
        .and_then(|l| l.hold)
        .map_or(0, |(_, rows)| rows);
    said.hold_from = said.hold_from.min(hold.len().saturating_sub(seen));
    let at = window.single().ok().and_then(ui::pointer);
    if windows.follow(at, open.0 && !let_go) {
        buttons.reset_all();
        return;
    }
    // Typed into the hold's search.
    if open.0 && said.hold_searching && rows.is_some() {
        for key in &typed {
            match &key.logical_key {
                Key::Backspace => {
                    said.hold_search.pop();
                }
                Key::Escape | Key::Enter => said.hold_searching = false,
                _ => {
                    let text = key.text.as_deref().unwrap_or_default();
                    said.hold_search
                        .extend(text.chars().filter(|c| !c.is_control()));
                }
            }
            said.hold_from = 0;
        }
        keys.reset_all();
    }
    // Typed into the settings' search, and nowhere else.
    if open.0 && said.tab == Tab::Settings && said.searching {
        for key in &typed {
            match &key.logical_key {
                Key::Backspace => {
                    said.search.pop();
                }
                Key::Escape | Key::Enter => said.searching = false,
                _ => {
                    let text = key.text.as_deref().unwrap_or_default();
                    said.search.extend(text.chars().filter(|c| !c.is_control()));
                }
            }
        }
        keys.reset_all();
    }
    let clicked = |rect: Rect| {
        buttons.just_pressed(MouseButton::Left) && at.is_some_and(|at| rect.contains(at))
    };
    let on_x = layout
        .as_ref()
        .is_some_and(|l| clicked(ui::close(l.panel())));
    let closing =
        open.0 && (keys.just_pressed(KeyCode::KeyI) || keys.just_pressed(KeyCode::Escape) || on_x);
    if closing {
        buttons.reset_all();
        if let Some(hand) = held.0.take()
            && let Err(hand) = put_back(
                hand,
                &mut bag,
                &mut equipment,
                store.as_mut().map(|s| &mut s.grid),
                &defs,
            )
        {
            // Nowhere for it: the screen stays up with it in hand.
            held.0 = Some(hand);
            return;
        }
        open.0 = false;
        said.why = None;
        said.open = false;
        keys.reset(KeyCode::Escape);
        return;
    }
    if !open.0 {
        if keys.just_pressed(KeyCode::KeyI) {
            open.0 = true;
        }
        return;
    }
    // Spent here: R reloads and G throws outside the screen, and
    // nothing else should take a click meant for it.
    let turn = keys.just_pressed(KeyCode::KeyR);
    let tidy = keys.just_pressed(KeyCode::KeyT);
    keys.reset(KeyCode::KeyR);
    keys.reset(KeyCode::KeyT);
    // Nor is a grenade thrown from an open bag.
    keys.reset(KeyCode::KeyG);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let left = buttons.just_pressed(MouseButton::Left);
    let right = buttons.just_pressed(MouseButton::Right);
    buttons.reset_all();

    if turn
        && let Some(hand) = held.0.as_mut()
        && hand.footprint.turns().len() > 1
    {
        hand.turned = !hand.turned;
    }
    if tidy {
        for (item, _) in bag.0.tidy() {
            let _ = stow(&mut bag, item, &defs);
        }
    }
    let (Some(at), Some(layout)) = (at, layout) else {
        return;
    };
    let cell = layout.cell(at);
    let slot = layout.slot(at);
    // A tab is turned to with whatever is in the hand still in it.
    if left && let Some(tab) = layout.tab_at(at) {
        said.tab = tab;
        return;
    }
    let rows = layout.settings(&menu, &set, &said.search);
    let picked = rows.into_iter().find(|(_, row)| row.contains(at));
    if left && layout.tab == Tab::Settings {
        said.searching = matches!(picked, Some((Row::Search, _)));
    }
    let turned = right && matches!(picked, Some((Row::Set(_), _)));
    if (left || turned)
        && let Some((row, _)) = picked
    {
        let changed = match row {
            Row::Search => false,
            Row::Language(code) => {
                set.language = Some(code.clone());
                spoken.0 = code;
                true
            }
            Row::Set(choice) => {
                choice.turn(&mut set, &spoken.0, if right { -1 } else { 1 });
                true
            }
            Row::Export => {
                said.note = Some(export(&set, &menu));
                false
            }
            Row::Import => {
                said.note = Some(import(&mut set, &mut spoken, &menu));
                true
            }
        };
        if changed {
            kept.keep(&set);
        }
        return;
    }
    said.open &= cased(&bag);
    let frame = said.open.then(|| fitting.frame().cloned()).flatten();
    // Let go off every panel, what is held falls to the floor.
    let on_a_panel = [
        Some(layout.panel()),
        frame.as_ref().map(|frame| layout.case(frame)),
        layout.stash_panel(),
        layout.hold_panel(),
    ]
    .into_iter()
    .flatten()
    .any(|panel| panel.contains(at));
    if left
        && !on_a_panel
        && let Some(hand) = held.0.take()
    {
        match &snapped.0 {
            Some(aim) if matches!(aim.stands, Stands::Refused(_)) => held.0 = Some(hand),
            Some(aim) => {
                puts.write(Put {
                    item: hand.item,
                    mount: aim.mount.clone(),
                });
            }
            None => {
                fallen.write(crate::items::loose::LetFall(hand.item));
            }
        }
        return;
    }
    if !on_a_panel {
        outside.0 = held.0.as_ref().map(|hand| hand.item.clone());
    }
    if left && held.0.is_none() {
        let case = frame.as_ref().map(|frame| layout.case(frame));
        let panels = [
            (CASE_WINDOW, case),
            (STASH_WINDOW, layout.stash_panel()),
            (HOLD_WINDOW, layout.hold_panel()),
            (BAG_WINDOW, Some(layout.panel())),
        ]
        .into_iter()
        .filter_map(|(name, panel)| Some((name, panel?)));
        if windows.take(panels, at) {
            return;
        }
    }
    if let Some(frame) = &frame
        && left
        && ui::close(layout.case(frame)).contains(at)
    {
        said.open = false;
        return;
    }
    if let Some(frame) = &frame
        && layout.recall(frame).contains(at)
    {
        if left && held.0.is_none() {
            case.toggle();
        }
        return;
    }
    if let Some(spot) = frame.and_then(|frame| layout.spot(at, &frame)) {
        if left {
            held.0 = refit(held.0.take(), spot, &mut fitting, &mut said, &defs);
        }
        return;
    }
    let closed = |panel: Option<Rect>| panel.is_some_and(|p| ui::close(p).contains(at));
    if left && (closed(layout.stash_panel()) || closed(layout.hold_panel())) {
        opened.0 = None;
        return;
    }
    let over_hold = layout.hold_panel().is_some_and(|p| p.contains(at));
    if over_hold && scroll.delta.y != 0.0 {
        let most = hold.len().saturating_sub(seen);
        said.hold_from = match scroll.delta.y > 0.0 {
            true => said.hold_from.saturating_sub(1),
            false => (said.hold_from + 1).min(most),
        };
        scroll.delta = Vec2::ZERO;
    }
    if left {
        said.hold_searching = layout.hold_search().is_some_and(|b| b.contains(at));
        if said.hold_searching {
            return;
        }
    }
    if let Some(nth) = layout.hold_row_at(at) {
        if left
            && held.0.is_none()
            && let Some(&chosen) = hold.get(said.hold_from + nth)
        {
            opened.0 = Some(chosen);
            for was in &marked {
                commands.entity(was).remove::<Selected>();
            }
            commands.entity(chosen).insert(Selected);
        }
        return;
    }
    if let (Some(store), Some(spot)) = (store.as_mut(), layout.stash_cell(at)) {
        let grid = &mut store.grid;
        if (right || (left && shift)) && held.0.is_none() {
            across(grid, spot, &mut bag.0, &defs);
        } else if left {
            held.0 = match held.0.take() {
                Some(hand) => lay(hand, spot, grid, &defs, From::Stash),
                None => lift(spot, grid, From::Stash),
            };
        }
        return;
    }
    if left
        && shift
        && held.0.is_none()
        && let (Some(store), Some(cell)) = (store.as_mut(), cell)
    {
        across(&mut bag.0, cell, &mut store.grid, &defs);
        return;
    }
    if left {
        match held.0.take() {
            Some(hand) => {
                held.0 = put_down(hand, cell, slot, &mut bag, &mut equipment, &defs);
            }
            None => {
                held.0 = pick_up(cell, slot, &mut bag, &mut equipment, &defs);
            }
        }
    }
    if right && held.0.is_none() {
        if let Some(cell) = cell
            && let Some(id) = bag.0.at(cell.x as u16, cell.y as u16)
        {
            if bag.0.get(id).is_some_and(|p| p.item.key == drone::ITEM) {
                said.open = !said.open;
                said.why = None;
            } else {
                match bag.0.get(id).map(|p| p.item.key.clone()) {
                    Some(key) if key == PAN_ITEM => {
                        pans.write(TakeUp);
                    }
                    Some(key) if Meal::of(&key).is_some() => {
                        eats.write(Eat(key));
                    }
                    _ => {
                        let _ = equip(&mut bag, &mut equipment, id, &defs);
                    }
                }
            }
        } else if let Some(slot) = slot {
            let _ = unequip(&mut bag, &mut equipment, slot, &defs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::inventory::stow_in;

    #[test]
    fn a_held_item_goes_down_centred_on_the_pointer_and_inside_the_bag() {
        let bag = crate::items::inventory::BAG;
        assert_eq!(drop_cell(Vec2::new(5.5, 2.5), (1, 1), bag), (5, 2));
        assert_eq!(drop_cell(Vec2::new(5.2, 2.2), (2, 2), bag), (4, 1));
        assert_eq!(drop_cell(Vec2::new(0.1, 0.1), (2, 2), bag), (0, 0));
        let (bw, bh) = bag;
        assert_eq!(
            drop_cell(Vec2::new(9.9, 5.9), (5, 2), bag),
            (bw - 5, bh - 2)
        );
        assert_eq!(drop_cell(Vec2::new(5.9, 3.9), (2, 2), (6, 4)), (4, 2));
    }

    #[test]
    fn the_slots_and_the_bag_do_not_overlap() {
        let on = |tab: Tab| Layout {
            left: 100.0,
            top: 50.0,
            case: Vec2::ZERO,
            tab,
            stash: None,
            hold: None,
        };
        let (layout, packed) = (on(Tab::Equipment), on(Tab::Inventory));
        for (slot, x, y, w, h) in SLOTS {
            let middle = layout.gear()
                + Vec2::new(x as f32 + w as f32 / 2.0, y as f32 + h as f32 / 2.0) * CELL;
            assert_eq!(layout.slot(middle), Some(slot));
            assert!(layout.cell(middle).is_none());
            assert!(x + w <= crate::items::inventory::BAG.0 && y + h <= GEAR_ROWS);
        }
        assert!(packed.cell(packed.bag() + 1.0).is_some());
        assert!(
            packed.slot(packed.bag() + 1.0).is_none(),
            "nor on the bag's tab"
        );
        let quests = ui::tab(packed.panel(), 2, Tab::ALL.len()).center();
        assert_eq!(packed.tab_at(quests), Some(Tab::Quests));
        assert!(packed.languages().is_empty(), "nor the settings");
    }

    #[test]
    fn every_language_is_a_row_of_the_settings_on_the_panel_and_apart() {
        let layout = Layout {
            left: 100.0,
            top: 50.0,
            case: Vec2::ZERO,
            tab: Tab::Settings,
            stash: None,
            hold: None,
        };
        let rows = layout.languages();
        assert_eq!(rows.len(), crate::ui::language::offered().len());
        let all = layout.settings(&language::words("en"), &Settings::default(), "");
        for (nth, (_, row)) in all.iter().enumerate() {
            assert!(layout.panel().contains(row.max), "on the panel");
            assert_eq!(layout.tab_at(row.center()), None);
            for (_, other) in &all[nth + 1..] {
                assert!(row.intersect(*other).is_empty());
            }
        }
    }

    #[test]
    fn a_search_leaves_the_settings_it_names_in_either_language() {
        let layout = Layout {
            left: 100.0,
            top: 50.0,
            case: Vec2::ZERO,
            tab: Tab::Settings,
            stash: None,
            hold: None,
        };
        let set = Settings::default();
        let found = |words: &I18n, search: &str| -> Vec<Row> {
            let rows = layout.settings(words, &set, search).into_iter();
            rows.map(|(row, _)| row)
                .filter(|row| *row != Row::Search)
                .collect()
        };
        let (english, japanese) = (language::words("en"), language::words("ja"));
        assert_eq!(
            found(&english, "SPEED"),
            [Row::Set(Choice::TextSpeed), Row::Set(Choice::AutoSpeed)]
        );
        assert_eq!(
            found(&japanese, "速さ"),
            [Row::Set(Choice::TextSpeed), Row::Set(Choice::AutoSpeed)]
        );
        assert_eq!(
            found(&japanese, "speed"),
            [Row::Set(Choice::TextSpeed), Row::Set(Choice::AutoSpeed)]
        );
        assert_eq!(found(&english, "日本"), [Row::Language("ja".into())]);
        assert_eq!(found(&english, "language").len(), language::offered().len());
        assert_eq!(
            found(&english, "export"),
            [Row::Export, Row::Import],
            "a pair"
        );
        assert!(found(&english, "zzz").is_empty());
        let shown = layout.settings(&english, &set, "skip");
        let (_, skip) = &shown[1];
        assert_eq!(
            *skip,
            layout.settings(&english, &set, "")[1].1,
            "moved up to the top"
        );
    }

    /// What an item says of itself is lettered in the menus' faces.
    #[test]
    fn every_letter_an_item_says_is_one_the_menus_can_letter() {
        let read = |path: &str| std::fs::read(crate::assets_dir().join(path)).unwrap();
        let bytes = [
            read("fonts/FiraMono-Medium.ttf"),
            read("fonts/NotoSansDevanagari-Bold.ttf"),
            read("fonts/NotoSansJP-Bold.ttf"),
        ];
        let faces: Vec<_> = bytes
            .iter()
            .map(|b| ttf_parser::Face::parse(b, 0).unwrap())
            .collect();
        for (key, def) in &ItemDefs::read().0 {
            for line in [&def.name, &def.description] {
                let missing = crate::ui::story::panel::unlettered(&faces, line);
                assert!(
                    missing.is_empty(),
                    "{key}: no face has {missing:?} of {line:?}"
                );
            }
        }
        for (code, json) in kbve_registry::translations::BAKED {
            let words: serde_json::Value = serde_json::from_str(json).unwrap();
            for (key, said) in words.as_object().into_iter().flatten() {
                let Some(line) = said.as_str().filter(|_| key.starts_with("itemdb.")) else {
                    continue;
                };
                let missing = crate::ui::story::panel::unlettered(&faces, line);
                assert!(
                    missing.is_empty(),
                    "{code} {key}: no face has {missing:?} of {line:?}"
                );
            }
        }
    }

    #[test]
    fn the_hold_lists_what_holds_something_first_and_finds_by_what_it_holds() {
        let defs = ItemDefs::read();
        let hold = Entity::from_raw_u32(1).unwrap();
        let store = |name: &str, holding: Option<&str>| {
            let mut store = Store::new(name, 4, 4);
            store.hold = Some(hold);
            if let Some(key) = holding {
                stow_in(&mut store.grid, Item::new(key), &defs).unwrap();
            }
            store
        };
        let stores = [
            store("Crate 1", None),
            store("Crate 2", Some("medkit")),
            store("Crate 3", Some("bandage")),
            store("Elsewhere", Some("medkit")),
        ];
        let mut stores = stores.to_vec();
        stores[3].hold = None;
        let at = [
            GlobalTransform::from_xyz(1.0, 0.0, 0.0),
            GlobalTransform::from_xyz(9.0, 0.0, 0.0),
            GlobalTransform::from_xyz(5.0, 0.0, 0.0),
            GlobalTransform::from_xyz(0.0, 0.0, 0.0),
        ];
        let ids: Vec<Entity> = (10..14).map(|n| Entity::from_raw_u32(n).unwrap()).collect();
        let each = || (0..4).map(|n| (ids[n], &stores[n], &at[n]));
        let (all, shown) = hold_list(ids[0], Vec3::ZERO, each(), &defs, "");
        assert_eq!(
            all,
            vec![ids[2], ids[1], ids[0]],
            "full first, nearest first"
        );
        assert_eq!(shown, all);
        let (_, found) = hold_list(ids[0], Vec3::ZERO, each(), &defs, "MEDK");
        assert_eq!(found, vec![ids[1]], "by what it holds, in any case");
        let (_, named) = hold_list(ids[0], Vec3::ZERO, each(), &defs, "crate 1");
        assert_eq!(named, vec![ids[0]], "by its own name");
        let (none, _) = hold_list(ids[3], Vec3::ZERO, each(), &defs, "");
        assert!(none.is_empty(), "a store of no hold lists none");
    }

    #[test]
    fn a_dropped_piece_goes_only_into_its_own_slot() {
        let defs = ItemDefs::read();
        let mut bag = Bag::default();
        let mut equipment = Equipment::default();
        let hand = HeldItem {
            item: Item::new("soldier-boots"),
            footprint: Footprint::new(2, 2),
            turned: false,
            from: From::Bag(0, 0, false),
        };
        let back = put_down(
            hand,
            None,
            Some(Slot::Head),
            &mut bag,
            &mut equipment,
            &defs,
        );
        assert!(back.is_some(), "boots do not go on the head");
        let back = put_down(
            back.unwrap(),
            None,
            Some(Slot::Feet),
            &mut bag,
            &mut equipment,
            &defs,
        );
        assert!(back.is_none());
        assert_eq!(equipment.0[&Slot::Feet].key, "soldier-boots");
    }
}
