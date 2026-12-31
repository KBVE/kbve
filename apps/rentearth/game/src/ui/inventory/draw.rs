//! The bag's screen drawn: its tabs, grids, slots, the hold's list and tooltips.

use std::fmt::Display;

use crate::actors::camera::Eye;
use crate::actors::people::Player;
use crate::craft::drone::{self, Case, Fitting};
use crate::items::inventory::{Bag, Equipment};
use crate::items::kinds::{Item, ItemDefs};
use crate::items::storage::{Opened, Store};
use crate::ui::Said as Worded;
use crate::ui::language::{
    Language, keys::bag as bag_words, keys::drone as drone_words, keys::menu as words,
};
use crate::ui::settings::Settings;
use crate::ui::story::quests::{Rows, under_way};
use crate::ui::story::rewards::Earned;
use crate::ui::{
    self, ACCENT, CELL_BG, CELL_EDGE, EDGE, FAINT, INK, PAD, TITLE, WARN, Windows, block, put, text,
};
use bevy::window::PrimaryWindow;
use bevy_inventory::grid::Grid;
use bevy_quests::Journal;
use kbve_i18n::I18n;
use kbve_proto::kbve::vehicle::v1::fitted::At;

use super::*;

/// On the screen's root.
#[derive(Component)]
pub(super) struct Screen;

/// The screen drawn again whenever what it shows changes: the bag and gear
/// as they are, the item in hand by the pointer, the cells it would take
/// lit by whether it fits, and what the pointer is over described.
/// The settings: the search box, the story's rows and the languages, each
/// under its heading where any is left by the search, and what an export or
/// import said.
pub(super) fn settings_tab(
    commands: &mut Commands,
    root: Entity,
    layout: &Layout,
    said: &Said,
    (menu, set, spoken): (&I18n, &Settings, &Language),
) {
    let rows = layout.settings(menu, set, &said.search);
    for (row, rect) in &rows {
        match row {
            Row::Search => {
                let mut node = block(rect.min.x, rect.min.y, rect.width(), rect.height());
                node.border = UiRect::all(ui::px(1.0));
                node.border_radius = BorderRadius::all(ui::px(3.0));
                node.align_items = AlignItems::Center;
                node.padding = UiRect::horizontal(ui::px(10.0));
                let edge = if said.searching { INK } else { EDGE };
                let field = put(
                    commands,
                    root,
                    (node, BackgroundColor(CELL_BG)),
                    Some(BorderColor::all(edge)),
                );
                let (shown, ink) = match (said.search.is_empty(), said.searching) {
                    (true, false) => (row.said(menu, set), FAINT),
                    (_, true) => (format!("{}|", said.search), INK),
                    (false, false) => (said.search.clone(), INK),
                };
                commands.spawn((text(&shown, 14.0, ink), ChildOf(field)));
            }
            Row::Language(code) => {
                let ink = if *code == spoken.0 { INK } else { FAINT };
                ui::button(commands, root, *rect, &row.said(menu, set), ink);
                if *code == spoken.0 {
                    let mark =
                        Rect::from_corners(rect.min, rect.min + Vec2::new(4.0, rect.height()));
                    put(
                        commands,
                        root,
                        (
                            block(mark.min.x, mark.min.y, mark.width(), mark.height()),
                            BackgroundColor(INK),
                        ),
                        None,
                    );
                }
            }
            _ => ui::button(commands, root, *rect, &row.said(menu, set), INK),
        }
    }
    let [story, languages] = layout.columns();
    let shown = |left: bool| {
        rows.iter().any(|(row, _)| match row {
            Row::Search => false,
            Row::Language(_) => !left,
            _ => left,
        })
    };
    let headings = [
        (story, shown(true), words::settings::STORY),
        (languages, shown(false), words::settings::LANGUAGE),
    ];
    for (column, shown, key) in headings {
        if shown {
            let words = (menu.get(key), 14.0, FAINT);
            ui::line(
                commands,
                root,
                column.min + Vec2::new(4.0, 4.0),
                column.width(),
                words,
            );
        }
    }
    if !shown(true) && !shown(false) {
        let nothing = (menu.get(words::settings::NOTHING), 14.0, FAINT);
        ui::line(
            commands,
            root,
            story.min + Vec2::new(4.0, 4.0),
            story.width(),
            nothing,
        );
    }
    if let Some(note) = &said.note {
        let lowest = rows
            .iter()
            .map(|(_, rect)| rect.max.y)
            .fold(story.max.y, f32::max);
        let at = Vec2::new(story.min.x + 4.0, lowest + 10.0);
        let (w, _) = Layout::size();
        ui::line(commands, root, at, w - PAD * 2.0, (note, 11.0, FAINT));
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn draw(
    mut commands: Commands,
    open: Res<Open>,
    held: Res<Held>,
    defs: Res<ItemDefs>,
    case: Res<Case>,
    (fitting, said, windows): (Res<Fitting>, Res<Said>, Res<Windows>),
    (spoken, menu, set): (Res<Language>, Res<I18n>, Res<Settings>),
    window: Query<&Window, With<PrimaryWindow>>,
    eye: Query<Entity, With<Eye>>,
    player: Query<(&Bag, &Equipment, &GlobalTransform), With<Player>>,
    screens: Query<Entity, With<Screen>>,
    (mut last, mut follows): (Local<Option<String>>, Query<(&Follows, &mut Node)>),
    (opened, stores): (Res<Opened>, Query<(Entity, &Store, &GlobalTransform)>),
    (rows, journal, earned): (Option<Res<Rows>>, Option<Res<Journal>>, Option<Res<Earned>>),
) {
    let quests = match (rows, journal) {
        (Some(rows), Some(journal)) if said.tab == Tab::Quests => under_way(*rows, &journal, &menu),
        _ => Vec::new(),
    };
    let Ok(window) = window.single() else {
        return;
    };
    let store = opened
        .0
        .and_then(|store| stores.get(store).ok())
        .map(|(_, store, _)| store);
    let from = player
        .single()
        .map_or(Vec3::ZERO, |(.., at)| at.translation());
    let (all, hold) = opened.0.map_or_else(Default::default, |open| {
        hold_list(open, from, stores.iter(), &defs, &said.hold_search)
    });
    let rows = (!all.is_empty()).then(|| hold.len().min(HOLD_ROWS));
    let cells = store.map(|s| (s.grid.width(), s.grid.height()));
    let layout = Layout::of(window, &windows, said.tab, cells, rows);
    let seen = layout.hold.map_or(0, |(_, rows)| rows);
    let listed: Vec<(&str, String, bool)> = hold
        .iter()
        .skip(said.hold_from)
        .take(seen)
        .filter_map(|each| stores.get(*each).ok())
        .map(|(each, s, _)| {
            (
                s.name.as_str(),
                summary(&s.grid, &defs),
                Some(each) == opened.0,
            )
        })
        .collect();
    let at = ui::pointer(window);
    // What the screen shows, as text: drawn again only when it changes.
    let shown = match (open.0, player.single()) {
        (true, Ok((bag, equipment, _))) => Some(format!(
            "{:?}|{:?}|{:?}|{:?}|{:?}|{}x{}|{:?}|{:?}|{:?}|{:?}|{:?}|{}|{:?}|{:?}|{}|{quests:?}",
            laid(&bag.0),
            store.map(|s| laid(&s.grid)),
            equipment.0,
            held.0.as_ref().map(|h| (&h.item, h.turned)),
            at.map(|at| {
                let frame = (said.open && cased(bag)).then(|| fitting.frame()).flatten();
                (
                    layout.cell(at),
                    layout.slot(at),
                    layout.stash_cell(at),
                    frame.and_then(|frame| layout.spot(at, frame)),
                )
            }),
            window.width(),
            window.height(),
            (
                case.out,
                case.inside,
                case.health.map(|health| health.now.round() as i32)
            ),
            fitting.parts(),
            (said.open, &said.why),
            (layout.left, layout.top, layout.case, ui::scale(), said.tab),
            layout.stash,
            spoken.0,
            (
                &listed,
                layout.hold,
                &said.hold_search,
                said.hold_searching,
                said.hold_from
            ),
            (&said.search, said.searching, &said.note, &*set),
            menu.locale(),
        )),
        _ => None,
    };
    // Over the same cell as before, only what goes with the pointer moves.
    if *last == shown {
        if let Some(at) = at {
            for (follows, mut node) in &mut follows {
                let left = ui::px((at.x + follows.off.x).max(follows.least));
                let top = ui::px(at.y + follows.off.y);
                if node.left != left || node.top != top {
                    (node.left, node.top) = (left, top);
                }
            }
        }
        return;
    }
    *last = shown;
    for screen in &screens {
        commands.entity(screen).despawn();
    }
    let (true, Ok((bag, equipment, _)), Ok(eye)) = (open.0, player.single(), eye.single()) else {
        return;
    };
    let (w, _) = Layout::size();
    let root = commands
        .spawn((
            Screen,
            UiTargetCamera(eye),
            GlobalZIndex(80),
            Node {
                position_type: PositionType::Absolute,
                left: ui::px(0.0),
                top: ui::px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ))
        .id();
    ui::panel(
        &mut commands,
        root,
        layout.panel(),
        menu.get(said.tab.key()),
    );
    let names = Tab::ALL.map(|tab| menu.get(tab.key()));
    let shown = Tab::ALL.iter().position(|tab| *tab == said.tab);
    ui::tabs(
        &mut commands,
        root,
        layout.panel(),
        &names,
        shown.unwrap_or(0),
    );
    if said.tab == Tab::Settings {
        settings_tab(&mut commands, root, &layout, &said, (&menu, &set, &spoken));
    }
    if said.tab == Tab::Quests {
        let at = layout.bag() + Vec2::new(4.0, 8.0);
        let wide = w - PAD * 2.0;
        if quests.is_empty() {
            let none = (menu.get(words::NO_QUESTS), 14.0, FAINT);
            ui::line(&mut commands, root, at, wide, none);
        }
        for (nth, (title, asks)) in quests.iter().enumerate() {
            let at = at + Vec2::Y * 52.0 * nth as f32;
            ui::line(&mut commands, root, at, wide, (title, 16.0, INK));
            let under = at + Vec2::Y * 22.0;
            ui::line(&mut commands, root, under, wide, (asks, 14.0, FAINT));
        }
        if let Some(all) = earned.and_then(|earned| earned.so_far(&menu)) {
            let at = at + Vec2::Y * 52.0 * quests.len().max(1) as f32;
            ui::line(&mut commands, root, at, wide, (&all, 14.0, ACCENT));
        }
    }
    let keys = [
        (Worded::plain("R"), Worded::key(bag_words::TURN)),
        (Worded::plain("T"), Worded::key(bag_words::TIDY)),
        (Worded::key(bag_words::RIGHT), Worded::key(bag_words::WEAR)),
        (Worded::plain("I"), Worded::key(bag_words::CLOSE)),
    ];
    let bar = layout.panel();
    let end = ui::close(bar).min.x - 14.0;
    caps(
        &mut commands,
        root,
        (bar.min.x, bar.min.y + PAD - 2.0, end),
        &keys,
    );
    if let (Some(store), Some(panel), Some(origin)) =
        (store, layout.stash_panel(), layout.stash_origin())
    {
        ui::panel(&mut commands, root, panel, &store.name);
        let within = (store.grid.width(), store.grid.height());
        sockets(&mut commands, root, origin, within);
        contents(&mut commands, root, origin, &store.grid, &defs, &case);
        let foot = Vec2::new(origin.x, panel.max.y - PAD - STASH_FOOT + 6.0);
        let keys = [(
            Worded::key(bag_words::ACROSS_BY),
            Worded::key(bag_words::ACROSS),
        )];
        caps(
            &mut commands,
            root,
            (foot.x, foot.y, panel.max.x - PAD),
            &keys,
        );
    }
    if let Some(panel) = layout.hold_panel() {
        ui::panel(&mut commands, root, panel, menu.get(bag_words::HOLD));
        let things: u32 = (all.iter().filter_map(|each| stores.get(*each).ok()))
            .map(|(_, s, _)| s.grid.iter().map(|(_, p)| p.item.count).sum::<u32>())
            .sum();
        let mut head = [
            menu.count(bag_words::STORES, all.len() as u64, &[]),
            menu.count(bag_words::THINGS, u64::from(things), &[]),
        ]
        .join("  ·  ");
        if hold.len() > seen {
            let shown = (said.hold_from + 1, (said.hold_from + seen).min(hold.len()));
            let part: [(&str, &dyn Display); 3] =
                [("from", &shown.0), ("to", &shown.1), ("all", &hold.len())];
            head.push_str("  ·  ");
            head.push_str(&menu.fmt(bag_words::RANGE, &part));
        } else if hold.len() < all.len() {
            head.push_str("  ·  ");
            head.push_str(&menu.fmt(bag_words::FOUND, &[("n", &hold.len())]));
        }
        let top = panel.min + Vec2::new(PAD, PAD + TITLE);
        ui::line(
            &mut commands,
            root,
            top,
            HOLD_W - PAD * 2.0,
            (&head, 12.0, FAINT),
        );
        if let Some(rect) = layout.hold_search() {
            let mut node = block(rect.min.x, rect.min.y, rect.width(), rect.height());
            node.border = UiRect::all(ui::px(1.0));
            node.border_radius = BorderRadius::all(ui::px(3.0));
            node.align_items = AlignItems::Center;
            node.padding = UiRect::horizontal(ui::px(10.0));
            let edge = if said.hold_searching { INK } else { EDGE };
            let field = put(
                &mut commands,
                root,
                (node, BackgroundColor(CELL_BG)),
                Some(BorderColor::all(edge)),
            );
            let (shown, ink) = match (said.hold_search.is_empty(), said.hold_searching) {
                (true, false) => (menu.get(bag_words::SEARCH_HOLD).to_owned(), FAINT),
                (_, true) => (format!("{}|", said.hold_search), INK),
                (false, false) => (said.hold_search.clone(), INK),
            };
            commands.spawn((text(&shown, 13.0, ink), ChildOf(field)));
        }
        for (nth, (name, held_in, open)) in listed.iter().enumerate() {
            let Some(row) = layout.hold_row(nth) else {
                continue;
            };
            let mut node = block(row.min.x, row.min.y, row.width(), row.height());
            node.border = UiRect::all(ui::px(1.0));
            node.border_radius = BorderRadius::all(ui::px(3.0));
            let edge = if *open { INK } else { CELL_EDGE };
            put(
                &mut commands,
                root,
                (node, BackgroundColor(CELL_BG)),
                Some(BorderColor::all(edge)),
            );
            let ink = if held_in.is_empty() { FAINT } else { INK };
            let words = match held_in.is_empty() {
                true => format!("{name}  ·  {}", menu.get(bag_words::HOLDS_NOTHING)),
                false => format!("{name}  ·  {held_in}"),
            };
            let words = match crate::ui::language::first(&words, ROW_LETTERS) {
                (cut, true) => cut.to_owned(),
                (cut, false) => format!("{cut}..."),
            };
            let at = row.min + Vec2::new(8.0, 6.0);
            ui::line(
                &mut commands,
                root,
                at,
                row.width() - 12.0,
                (&words, 12.0, ink),
            );
        }
    }
    // The drone's case, opened.
    let frame = (said.open && cased(bag)).then(|| fitting.frame()).flatten();
    if let Some(frame) = frame {
        let origin = layout.fitting();
        let tall = layout.fitting_height(frame);
        ui::panel(&mut commands, root, layout.case(frame), &frame.name);
        let line = |commands: &mut Commands, y: f32, words: &str, size: f32, colour: Color| {
            let at = Vec2::new(origin.x, y);
            ui::line(commands, root, at, FIT_W - PAD * 2.0, (words, size, colour));
        };
        let (drawn, supplied) = fitting.power();
        let shield = menu.fmt(
            drone_words::SHIELD,
            &[("n", &format!("{:.0}", fitting.shield()))],
        );
        line(&mut commands, origin.y, &shield, 14.0, INK);
        let (drawn, supplied) = (format!("{drawn:.0}"), format!("{supplied:.0}"));
        let power = menu.fmt(
            drone_words::POWER,
            &[("drawn", &drawn), ("supplied", &supplied)],
        );
        line(&mut commands, origin.y + 18.0, &power, 14.0, FAINT);
        if let Some(health) = case.health {
            let (now, most) = (format!("{:.0}", health.now), format!("{:.0}", health.most));
            let hull = menu.fmt(drone_words::HULL, &[("now", &now), ("most", &most)]);
            line(&mut commands, origin.y + 36.0, &hull, 14.0, FAINT);
            line(
                &mut commands,
                origin.y + 54.0,
                menu.get(case.status()),
                14.0,
                FAINT,
            );
            let (words, colour) = match (case.out, case.flies()) {
                (true, _) => (drone_words::RECALL, INK),
                (false, true) => (drone_words::SEND_OUT, INK),
                (false, false) => (drone_words::UNDER_REPAIR, FAINT),
            };
            ui::button(
                &mut commands,
                root,
                layout.recall(frame),
                menu.get(words),
                colour,
            );
        }
        let socket = |commands: &mut Commands, at: Vec2| ui::socket(commands, root, at, CELL);
        for (nth, mount) in frame.mounts.iter().enumerate() {
            let at = layout.mount(nth);
            socket(&mut commands, at);
            let name = mount.id.to_uppercase();
            line(&mut commands, at.y + CELL + 2.0, &name, 10.0, FAINT);
        }
        let bays = layout.bays(frame);
        for (bay, at) in frame.bays.iter().zip(&bays) {
            line(
                &mut commands,
                at.y - 15.0,
                &bay.id.to_uppercase(),
                10.0,
                FAINT,
            );
            for y in 0..bay.depth {
                for x in 0..bay.width {
                    socket(&mut commands, at + Vec2::new(x as f32, y as f32) * CELL);
                }
            }
        }
        for part in fitting.parts() {
            let item = Item::new(&part.item);
            let size = defs.footprint(&item).size(part.turned);
            let placed = match &part.at {
                Some(At::Mount(id)) => {
                    let nth = frame.mounts.iter().position(|mount| &mount.id == id);
                    nth.map(|nth| (layout.mount(nth), Vec2::ONE))
                }
                Some(At::Cell(cell)) => {
                    let nth = frame.bays.iter().position(|bay| bay.id == cell.bay);
                    nth.map(|nth| {
                        let corner = bays[nth] + Vec2::new(cell.x as f32, cell.y as f32) * CELL;
                        (corner, Vec2::new(size.0 as f32, size.1 as f32))
                    })
                }
                None => None,
            };
            if let Some((corner, cells)) = placed {
                item_block(
                    &mut commands,
                    root,
                    &item,
                    &defs,
                    &case,
                    Rect::from_corners(corner + 3.0, corner + cells * CELL - 3.0),
                );
            }
        }
        if let Some(why) = &said.why {
            line(
                &mut commands,
                layout.case.y + tall - PAD - 26.0,
                why,
                11.0,
                WARN,
            );
        }
    }
    // The gear's slots, each with what is worn in it.
    let gear = layout.gear();
    let worn = SLOTS.into_iter().filter(|_| said.tab == Tab::Equipment);
    for (slot, x, y, sw, sh) in worn {
        let (px, py) = (gear.x + x as f32 * CELL, gear.y + y as f32 * CELL);
        let mut node = block(
            px + 2.0,
            py + 2.0,
            sw as f32 * CELL - 4.0,
            sh as f32 * CELL - 4.0,
        );
        node.border = UiRect::all(ui::px(1.0));
        put(
            &mut commands,
            root,
            (node, BackgroundColor(CELL_BG)),
            Some(BorderColor::all(CELL_EDGE)),
        );
        commands.spawn((
            block(
                px + 6.0,
                py + sh as f32 * CELL - 18.0,
                sw as f32 * CELL,
                14.0,
            ),
            ui::heading(&menu.get(slot_word(slot)).to_uppercase(), 11.0, FAINT),
            ChildOf(root),
        ));
        if let Some(item) = equipment.0.get(&slot) {
            item_block(
                &mut commands,
                root,
                item,
                &defs,
                &case,
                Rect::from_corners(
                    Vec2::new(px + 5.0, py + 5.0),
                    Vec2::new(px + sw as f32 * CELL - 5.0, py + sh as f32 * CELL - 20.0),
                ),
            );
        }
    }
    // The bag's cells, then what lies in them.
    let origin = layout.bag();
    if said.tab == Tab::Inventory {
        sockets(&mut commands, root, origin, crate::items::inventory::BAG);
        contents(&mut commands, root, origin, &bag.0, &defs, &case);
    }
    let Some(at) = at else {
        return;
    };
    match &held.0 {
        // The cells it would take, lit by whether it goes down there.
        Some(hand) => {
            let size = hand.footprint.size(hand.turned);
            let stashed = || Some((&store?.grid, layout.stash_origin()?, layout.stash_cell(at)?));
            let under = (layout.cell(at).map(|cell| (&bag.0, origin, cell))).or_else(stashed);
            if let Some((grid, origin, cell)) = under {
                landing(&mut commands, root, (grid, origin, cell), hand, &defs);
            }
            let span = Vec2::new(size.0 as f32, size.1 as f32) * CELL;
            let corner = at - span / 2.0 + 3.0;
            let rect = Rect::from_corners(corner, at + span / 2.0 - 3.0);
            let block = item_block(&mut commands, root, &hand.item, &defs, &case, rect);
            let off = corner - at;
            commands.entity(block).insert(Follows {
                off,
                least: f32::MIN,
            });
        }
        // What the pointer is over, described.
        None => {
            let part = frame
                .and_then(|frame| layout.spot(at, frame))
                .and_then(|spot| fitting.holds(&spot))
                .map(|part| Item::new(&fitting.parts()[part].item));
            let over = layout
                .cell(at)
                .and_then(|cell| bag.0.at(cell.x as u16, cell.y as u16))
                .and_then(|id| bag.0.get(id))
                .map(|p| &p.item)
                .or_else(|| layout.slot(at).and_then(|slot| equipment.0.get(&slot)))
                .or_else(|| {
                    let (store, cell) = (store?, layout.stash_cell(at)?);
                    let id = store.grid.at(cell.x as u16, cell.y as u16)?;
                    store.grid.get(id).map(|p| &p.item)
                })
                .or(part.as_ref());
            if let Some(item) = over {
                let tip = tooltip(
                    &mut commands,
                    root,
                    item,
                    &defs,
                    (&case, &fitting),
                    &menu,
                    at,
                );
                commands.entity(tip).insert(Follows {
                    off: TIP_OFF,
                    least: 4.0,
                });
            }
        }
    }
}

/// The stores of the open one's hold, those holding something first, then
/// the nearest; and of them, those whose name or what they hold answers
/// `search`. Both none if it is of no hold.
pub(super) fn hold_list<'a>(
    open: Entity,
    from: Vec3,
    stores: impl Iterator<Item = (Entity, &'a Store, &'a GlobalTransform)>,
    defs: &ItemDefs,
    search: &str,
) -> (Vec<Entity>, Vec<Entity>) {
    let all: Vec<_> = stores
        .map(|(each, store, at)| (each, store, at.translation().distance(from)))
        .collect();
    let Some(hold) = (all.iter())
        .find(|(each, ..)| *each == open)
        .and_then(|(_, store, _)| store.hold)
    else {
        return Default::default();
    };
    let mut of: Vec<_> = all.into_iter().filter(|s| s.1.hold == Some(hold)).collect();
    of.sort_by(|a, b| (a.1.grid.is_empty().cmp(&b.1.grid.is_empty())).then(a.2.total_cmp(&b.2)));
    let search = search.trim().to_lowercase();
    let answers = |store: &Store| {
        let named = |key: &str| {
            let name = defs.get(key).map_or(key, |d| d.name.as_str());
            name.to_lowercase().contains(&search) || key.contains(&search)
        };
        search.is_empty()
            || store.name.to_lowercase().contains(&search)
            || store.grid.iter().any(|(_, p)| named(&p.item.key))
    };
    let shown = of.iter().filter(|s| answers(s.1)).map(|s| s.0).collect();
    (of.into_iter().map(|s| s.0).collect(), shown)
}

/// Keys and what they do in a row from `left`, at `top`, up to `end`.
fn caps(
    commands: &mut Commands,
    root: Entity,
    (left, top, end): (f32, f32, f32),
    keys: &[(Worded, Worded)],
) {
    let mut node = block(left, top, end - left, 20.0);
    node.justify_content = JustifyContent::End;
    node.column_gap = ui::px(14.0);
    let row = commands.spawn((node, Pickable::IGNORE, ChildOf(root))).id();
    for pair in keys {
        ui::key(commands, row, pair.clone(), ui::scale());
    }
}

fn slot_word(slot: Slot) -> &'static str {
    use bag_words::slot;
    match slot {
        Slot::Head => slot::HEAD,
        Slot::Torso => slot::TORSO,
        Slot::Back => slot::BACK,
        Slot::Hands => slot::HANDS,
        Slot::Legs => slot::LEGS,
        Slot::Feet => slot::FEET,
        Slot::Weapon => slot::WEAPON,
    }
}

/// What a grid holds, said shortly: each kind's name and how many.
pub(super) fn summary(grid: &Grid<Item>, defs: &ItemDefs) -> String {
    let said: Vec<String> = grid
        .iter()
        .map(|(_, p)| {
            let name = defs
                .get(&p.item.key)
                .map_or(p.item.key.as_str(), |d| d.name.as_str());
            match p.item.count {
                1 => name.to_owned(),
                n => format!("{name} x{n}"),
            }
        })
        .collect();
    said.join(", ")
}

/// What a grid holds and where, to know when it changes.
pub(super) fn laid(grid: &Grid<Item>) -> Vec<(u32, &Item, u16, u16, bool)> {
    grid.iter()
        .map(|(id, p)| (id.0, &p.item, p.x, p.y, p.turned))
        .collect()
}

/// A grid's empty cells, `within` across and down from `origin`.
pub(super) fn sockets(commands: &mut Commands, root: Entity, origin: Vec2, (w, h): (u16, u16)) {
    for cy in 0..h {
        for cx in 0..w {
            let mut node = block(
                origin.x + cx as f32 * CELL + 1.0,
                origin.y + cy as f32 * CELL + 1.0,
                CELL - 2.0,
                CELL - 2.0,
            );
            node.border = UiRect::all(ui::px(1.0));
            put(
                commands,
                root,
                (node, BackgroundColor(CELL_BG)),
                Some(BorderColor::all(CELL_EDGE)),
            );
        }
    }
}

/// What lies in a grid, each over the cells it takes.
pub(super) fn contents(
    commands: &mut Commands,
    root: Entity,
    origin: Vec2,
    grid: &Grid<Item>,
    defs: &ItemDefs,
    case: &Case,
) {
    for (_, placed) in grid.iter() {
        let (iw, ih) = placed.size();
        let corner = origin + Vec2::new(placed.x as f32, placed.y as f32) * CELL;
        let cells = Vec2::new(iw as f32, ih as f32) * CELL;
        let rect = Rect::from_corners(corner + 3.0, corner + cells - 3.0);
        item_block(commands, root, &placed.item, defs, case, rect);
    }
}

/// The cells the held item would take in a grid, lit by whether it goes
/// down there.
pub(super) fn landing(
    commands: &mut Commands,
    root: Entity,
    (grid, origin, cell): (&Grid<Item>, Vec2, Vec2),
    hand: &HeldItem,
    defs: &ItemDefs,
) {
    let size = hand.footprint.size(hand.turned);
    let (x, y) = drop_cell(cell, size, (grid.width(), grid.height()));
    let under = grid.under(x, y, size.0, size.1);
    let stacks = grid
        .at(cell.x as u16, cell.y as u16)
        .and_then(|id| grid.get(id))
        .is_some_and(|p| p.item.room_for(&hand.item, defs.get(&hand.item.key)) > 0);
    let colour = match (under.len(), stacks) {
        (_, true) | (1, _) => SWAPS,
        (0, _) => FITS,
        _ => BLOCKED,
    };
    let corner = origin + Vec2::new(x as f32, y as f32) * CELL;
    let span = Vec2::new(size.0 as f32, size.1 as f32) * CELL;
    put(
        commands,
        root,
        (
            block(corner.x, corner.y, span.x, span.y),
            BackgroundColor(colour),
        ),
        None,
    );
}

/// An item drawn in a box: its rarity's colour, its name, how many, and how
/// worn.
pub(super) fn item_block(
    commands: &mut Commands,
    root: Entity,
    item: &Item,
    defs: &ItemDefs,
    case: &Case,
    rect: Rect,
) -> Entity {
    let def = defs.get(&item.key);
    let colour = def.map_or(Color::srgb(0.5, 0.5, 0.5), |d| d.rarity.colour());
    let name = def.map_or(item.key.as_str(), |d| d.name.as_str());
    let size = rect.size();
    let node = Node {
        position_type: PositionType::Absolute,
        left: ui::px(rect.min.x),
        top: ui::px(rect.min.y),
        width: ui::px(size.x.max(4.0)),
        height: ui::px(size.y.max(4.0)),
        padding: UiRect::all(ui::px(4.0)),
        border: UiRect::all(ui::px(1.0)),
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::SpaceBetween,
        // A name too long for its box is cut at the box, not laid over the next.
        overflow: Overflow::clip(),
        ..default()
    };
    // Its rarity rises from the foot of it, and is brightest along it.
    let block = commands
        .spawn((
            node,
            BackgroundColor(ui::PANEL),
            ui::scrim(colour.with_alpha(0.42), LinearGradient::TO_TOP, 0.0),
            BorderColor::all(colour.with_alpha(0.4)),
            ChildOf(root),
        ))
        .id();
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::ZERO,
            right: Val::ZERO,
            bottom: Val::ZERO,
            height: ui::px(3.0),
            ..default()
        },
        BackgroundColor(colour),
        ChildOf(block),
    ));
    let letters = if size.x < 70.0 { 13.0 } else { 15.0 };
    commands.spawn((
        ui::heading(name, letters, INK),
        TextLayout::linebreak(LineBreak::WordOrCharacter),
        ChildOf(block),
    ));
    let mut foot = Vec::new();
    if item.count > 1 {
        foot.push(format!("x{}", item.count));
    }
    if item.tier > 0 {
        foot.push(format!("+{}", item.tier));
    }
    if !foot.is_empty() {
        commands.spawn((
            Node {
                align_self: AlignSelf::End,
                margin: UiRect::bottom(ui::px(4.0)),
                ..default()
            },
            ui::heading(&foot.join(" "), 15.0, INK),
            ChildOf(block),
        ));
    }
    // The drone's case shows the drone's health as other things their wear.
    let health = (item.key == drone::ITEM)
        .then_some(case.health)
        .flatten()
        .map(|health| health.share());
    if health.is_some() || def.and_then(|d| d.life).is_some() {
        let condition = health.unwrap_or_else(|| item.condition(def));
        let wear = Color::srgb(1.0 - condition, 0.25 + 0.6 * condition, 0.25);
        commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: ui::px(3.0),
                bottom: ui::px(5.0),
                width: ui::px((size.x - 8.0).max(1.0) * condition),
                height: ui::px(2.0),
                ..default()
            },
            BackgroundColor(wear),
            ChildOf(block),
        ));
    }
    block
}

/// Where a tooltip lies from the pointer.
const TIP_OFF: Vec2 = Vec2::new(-350.0, 16.0);

/// What an item is, by the pointer.
pub(super) fn tooltip(
    commands: &mut Commands,
    root: Entity,
    item: &Item,
    defs: &ItemDefs,
    (case, fitting): (&Case, &Fitting),
    words: &I18n,
    at: Vec2,
) -> Entity {
    let def = defs.get(&item.key);
    let mut lines = vec![];
    if let Some(def) = def {
        let (w, h) = (def.footprint.width, def.footprint.height);
        let mut kind = words.fmt(bag_words::SIZE, &[("n", &format!("{w}x{h}"))]);
        if let Some(slot) = def.slot {
            kind = format!("{}  ·  {kind}", words.get(slot_word(slot)));
        }
        if def.slot.is_some() && def.outfit.is_none() {
            kind.push_str("  ·  ");
            kind.push_str(words.get(bag_words::NOT_DRAWN));
        }
        lines.push(kind);
        if def.life.is_some() {
            let worn = format!("{:.0}%", item.condition(Some(def)) * 100.0);
            let mut line = words.fmt(bag_words::CONDITION, &[("n", &worn)]);
            if item.tier > 0 {
                line.push_str("  ·  ");
                line.push_str(&words.fmt(bag_words::TIER, &[("n", &item.tier)]));
            }
            lines.push(line);
        }
        if let Some(does) = fitting.says(&item.key, words) {
            lines.push(does);
            lines.push(
                words
                    .get(match fitting.mounted(&item.key) {
                        Some(true) => drone_words::ON_MOUNT,
                        _ => drone_words::IN_BAY,
                    })
                    .to_owned(),
            );
        }
        if item.key == drone::ITEM
            && let Some(health) = case.health
        {
            let (now, most) = (format!("{:.0}", health.now), format!("{:.0}", health.most));
            let hull = words.fmt(drone_words::HULL, &[("now", &now), ("most", &most)]);
            lines.push(format!("{hull}  ·  {}", words.get(case.status())));
            lines.push(words.get(drone_words::OPEN_CASE).to_owned());
        }
        if let Some(of) = &item.of {
            let name = crate::base::rows::npc(of).map_or(of.as_str(), |npc| npc.name.as_str());
            lines.push(words.fmt(bag_words::WHOSE, &[("name", &name)]));
        }
        if !def.description.is_empty() {
            let (cut, all) = crate::ui::language::first(&def.description, 140);
            lines.push(if all {
                cut.to_owned()
            } else {
                format!("{cut}...")
            });
        }
    }
    let panel = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: ui::px((at.x + TIP_OFF.x).max(4.0)),
                top: ui::px(at.y + TIP_OFF.y),
                width: ui::px(330.0),
                padding: UiRect::axes(ui::px(16.0), ui::px(12.0)),
                row_gap: ui::px(4.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            GlobalZIndex(95),
            ChildOf(root),
        ))
        .id();
    let colour = def.map_or(EDGE, |d| d.rarity.colour());
    ui::frame(commands, panel, ui::Framed::new(ui::PANEL, colour));
    let name = def.map_or(item.key.as_str(), |d| d.name.as_str());
    let ink = def.map_or(INK, |d| d.rarity.colour());
    commands.spawn((ui::heading(name, 20.0, ink), ChildOf(panel)));
    commands.spawn((
        Node {
            height: ui::px(1.0),
            margin: UiRect::bottom(ui::px(2.0)),
            ..default()
        },
        ui::scrim(colour, LinearGradient::TO_RIGHT, 0.0),
        ChildOf(panel),
    ));
    for line in lines {
        commands.spawn((text(&line, 12.0, FAINT), ChildOf(panel)));
    }
    panel
}

/// What goes along with the pointer, `off` it, and no further left than
/// `least`: moved as it moves, not drawn again.
#[derive(Component)]
pub(super) struct Follows {
    off: Vec2,
    least: f32,
}
