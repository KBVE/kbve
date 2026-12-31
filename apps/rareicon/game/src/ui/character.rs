//! The wardrobe: one tile a slot; clicking a tile puts that garment back in the
//! bag, and dragging it drops it on a square of the bag or an open store.

use crate::ui::pointed::{Pointed, Pressable};
use bevy::prelude::*;
use kbve_i18n::I18n;

use super::widget::{Fill, fixed_label, label, row, sized_cell};
use super::{Body, Panel, Tip, Told, theme};
use crate::GameSet;
use crate::actor::attire::{Slot, Wearing};
use crate::actor::memao::MemaoArt;
use crate::i18n::keys;
use crate::ui::inventory::Carried;
use rareicon_world::WorldTime;

const TILE_WIDTH: f32 = 96.0;

/// Pictures are cropped to the garment (`memao::framed`), so the room goes to the thing.
const TILE_ICON: f32 = 72.0;

const ACROSS: usize = 4;

/// Fixed so the window does not change width when a tab with fewer tiles is picked.
const PANEL_WIDTH: f32 = ACROSS as f32 * TILE_WIDTH + (ACROSS - 1) as f32 * theme::GAP;

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    All,
    Clothes,
    Kit,
    Hands,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::All, Tab::Clothes, Tab::Kit, Tab::Hands];

    pub fn title(self) -> &'static str {
        match self {
            Tab::All => keys::character::tab::ALL,
            Tab::Clothes => keys::character::tab::CLOTHES,
            Tab::Kit => keys::character::tab::KIT,
            Tab::Hands => keys::character::tab::HANDS,
        }
    }

    pub fn slots(self) -> &'static [Slot] {
        match self {
            Tab::All => &[
                Slot::Shirt,
                Slot::Jacket,
                Slot::Bottoms,
                Slot::Belt,
                Slot::Socks,
                Slot::Shoes,
                Slot::Gloves,
                Slot::Shoulders,
                Slot::Wings,
                Slot::Eyes,
                Slot::Hat,
                Slot::Axe,
                Slot::Pick,
                Slot::Farm,
                Slot::Sword,
            ],
            Tab::Clothes => &[Slot::Shirt, Slot::Jacket, Slot::Bottoms, Slot::Belt],
            Tab::Kit => &[
                Slot::Socks,
                Slot::Shoes,
                Slot::Gloves,
                Slot::Shoulders,
                Slot::Wings,
                Slot::Eyes,
                Slot::Hat,
            ],
            Tab::Hands => &[Slot::Axe, Slot::Pick, Slot::Farm, Slot::Sword],
        }
    }
}

pub fn slot_title(slot: Slot) -> &'static str {
    use keys::character::slot::*;
    match slot {
        Slot::Shirt => SHIRT,
        Slot::Jacket => JACKET,
        Slot::Bottoms => BOTTOMS,
        Slot::Belt => BELT,
        Slot::Socks => SOCKS,
        Slot::Shoes => SHOES,
        Slot::Gloves => GLOVES,
        Slot::Shoulders => SHOULDERS,
        Slot::Wings => WINGS,
        Slot::Eyes => EYES,
        Slot::Hat => HAT,
        Slot::Axe => AXE,
        Slot::Pick => PICK,
        Slot::Farm => FARM,
        Slot::Sword => SWORD,
    }
}

#[derive(Resource, Default, Debug)]
pub struct Showing(pub Tab);

#[derive(Component, Clone, Copy)]
pub struct WornCell(pub Slot);

#[derive(Component, Clone, Copy)]
struct TabChip(Tab);

pub struct CharacterPanelPlugin;

impl Plugin for CharacterPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Showing>()
            .add_message::<crate::ui::bag::Tapped>()
            .add_systems(
                Update,
                (
                    // Before `fill`, so a clicked tab shows on the same frame.
                    (pick_tab, strip.after(super::drag::LetGo))
                        .chain()
                        .in_set(GameSet::Input),
                    (fill, tell).chain().in_set(GameSet::Present),
                ),
            );
    }
}

#[allow(clippy::too_many_arguments)]
fn fill(
    mut commands: Commands,
    assets: Res<AssetServer>,
    painted: Res<crate::actor::memao::Painted>,
    // Absent for a frame or two at startup until the grids are cut.
    art: Option<Res<MemaoArt>>,
    mut wearing: Wearing,
    showing: Res<Showing>,
    bodies: Query<(Entity, &Body, Option<&Children>)>,
    // Switching party member changes who is dressed without anything reading
    // as changed, so the last wearer is tracked here.
    mut shown_for: Local<Option<Entity>>,
    open: Res<super::Open>,
    // A shut wardrobe is not rebuilt as garments wear; it catches up when opened.
    mut stale: Local<bool>,
    clock: Res<crate::world::clock::Clock>,
    i18n: Res<I18n>,
) {
    let wearer = wearing.who();
    if wearing.changed()
        || *shown_for != wearer
        || showing.is_changed()
        || art.as_ref().is_some_and(|art| art.is_added())
    {
        *stale = true;
        *shown_for = wearer;
    }
    if !*stale || !open.is_open(Panel::Character) {
        return;
    }
    *stale = false;
    let kit = wearing.get();

    for (entity, body, children) in &bodies {
        if body.0 != Panel::Character {
            continue;
        }
        super::clear_body(&mut commands, children);

        let tabs = commands.spawn(row(theme::GAP)).id();
        for tab in Tab::ALL {
            let on = tab == showing.0;
            let chip = commands
                .spawn((
                    TabChip(tab),
                    Pressable,
                    Node {
                        height: Val::Px(theme::TITLE_HEIGHT),
                        align_items: AlignItems::Center,
                        padding: UiRect::horizontal(Val::Px(7.0)),
                        border: UiRect::all(Val::Px(theme::EDGE)),
                        border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
                        ..default()
                    },
                    BackgroundColor(match on {
                        true => theme::CELL_HOVER,
                        false => theme::CELL_EMPTY,
                    }),
                    BorderColor::all(match on {
                        true => theme::ACCENT,
                        false => theme::CELL_EDGE,
                    }),
                    children![label(
                        i18n.get(tab.title()),
                        theme::SMALL_TEXT,
                        match on {
                            true => theme::INK,
                            false => theme::FAINT,
                        }
                    )],
                ))
                .id();
            commands.entity(tabs).add_child(chip);
        }
        commands.entity(entity).add_child(tabs);

        // Fixed width so the window holds still across tabs; wrapped so tiles
        // fill across before down.
        let grid = commands
            .spawn(Node {
                width: Val::Px(PANEL_WIDTH),
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(theme::GAP),
                row_gap: Val::Px(theme::ROW_GAP),
                ..default()
            })
            .id();
        commands.entity(entity).add_child(grid);

        for slot in showing.0.slots() {
            let held = kit.and_then(|worn| worn.get(*slot));
            let fill = match held.is_some() {
                true => Fill::Holding,
                false => Fill::Empty,
            };
            let square = commands
                .spawn((
                    WornCell(*slot),
                    Pressable,
                    fill,
                    sized_cell(fill, TILE_WIDTH, TILE_ICON),
                ))
                .id();
            if let Some(garb) = held
                && let Some(art) = art.as_deref()
                && let Some(picture) =
                    crate::actor::attire::icon(&assets, art, &painted, garb, TILE_ICON)
            {
                let drawn = commands.spawn(picture).id();
                commands.entity(square).add_child(drawn);
            }
            let tile = commands
                .spawn((
                    Node {
                        width: Val::Px(TILE_WIDTH),
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    children![
                        fixed_label(
                            i18n.get(slot_title(*slot)),
                            theme::SMALL_TEXT,
                            theme::FAINT,
                            TILE_WIDTH,
                        ),
                        fixed_label(
                            held.map_or("--".into(), |garb| garb.name()),
                            theme::TEXT,
                            match held.is_some() {
                                true => theme::INK,
                                false => theme::FAINT,
                            },
                            TILE_WIDTH,
                        ),
                        // Its own line so the name does not rewrite itself as
                        // the garment wears.
                        fixed_label(
                            held.map_or(String::new(), |garb| condition_of(&i18n, garb, clock.0)),
                            theme::SMALL_TEXT,
                            held.map_or(theme::FAINT, |garb| colour_of(garb, clock.0)),
                            TILE_WIDTH,
                        ),
                    ],
                ))
                .id();
            commands.entity(tile).insert_children(0, &[square]);
            commands.entity(grid).add_child(tile);
        }
    }
}

fn condition_of(i18n: &I18n, garb: crate::actor::attire::Garb, now: WorldTime) -> String {
    let condition = match garb.ruined(now) {
        true => i18n.get(keys::character::RUINED).to_string(),
        false => i18n.fmt(
            keys::character::CONDITION,
            &[("percent", &garb.percent(now))],
        ),
    };
    match rareicon_world::items::Garb::from(garb).sigil() {
        Some(sigil) => {
            let name = &rareicon_world::items::get(sigil).name;
            let bound = i18n.fmt(keys::bag::BOUND, &[("sigil", name)]);
            format!("{condition} · {bound}")
        }
        None => condition,
    }
}

/// Fraction of wear left below which the condition is drawn in the accent.
const SHABBY: f32 = 0.25;

fn colour_of(garb: crate::actor::attire::Garb, now: WorldTime) -> Color {
    match garb.condition(now) {
        left if left <= 0.0 => theme::PICKED,
        left if left <= SHABBY => theme::ACCENT,
        _ => theme::FAINT,
    }
}

fn pick_tab(mut showing: ResMut<Showing>, chips: Query<(&Pointed, &TabChip), Changed<Pointed>>) {
    for (interaction, chip) in &chips {
        if *interaction != Pointed::Pressed {
            continue;
        }
        if showing.0 != chip.0 {
            showing.0 = chip.0;
        }
    }
}

/// Put back on if the bag is full: a click should never make something disappear.
/// Online it is only asked for, and what the server sends back is what shows.
fn strip(
    mut carried: Carried,
    mut wearing: Wearing,
    clock: Res<crate::world::clock::Clock>,
    online: Option<Res<crate::net::Online>>,
    mut tapped: MessageWriter<crate::ui::bag::Tapped>,
    mut clicked: MessageReader<super::drag::Clicked>,
) {
    let (Some(mut bag), Some(mut worn)) = (carried.get_mut(), wearing.get_mut()) else {
        return;
    };
    for super::drag::Clicked(square) in clicked.read() {
        let super::drag::Square::Worn(slot) = *square else {
            continue;
        };
        if online.is_some() {
            if worn.get(slot).is_some() {
                tapped.write(crate::ui::bag::Tapped::TookOff(slot));
            }
            continue;
        }
        if worn.get(slot).is_some() && !worn.change(slot, &mut bag.0, None, clock.0) {
            info!("ui: the bag is full, so the {slot:?} stays on");
        }
    }
}

fn tell(
    mut tip: ResMut<Tip>,
    wearing: Wearing,
    clock: Res<crate::world::clock::Clock>,
    cells: Query<(&Pointed, &WornCell)>,
    i18n: Res<I18n>,
) {
    let Some(worn) = wearing.get() else {
        return;
    };
    for (interaction, cell) in &cells {
        if *interaction == Pointed::None {
            continue;
        }
        tip.0 = Some(match worn.get(cell.0) {
            Some(garb) => Told::of(garb.name())
                .and(match garb.ruined(clock.0) {
                    true => i18n.get(keys::character::WORN_OUT).to_string(),
                    false => i18n.fmt(
                        keys::character::WEAR_LEFT,
                        &[("percent", &garb.percent(clock.0))],
                    ),
                })
                .and(i18n.get(keys::character::TAKE_OFF)),
            // An empty slot still names itself, or it reads as broken.
            None => {
                Told::of(i18n.get(slot_title(cell.0))).and(i18n.get(keys::character::NOTHING_ON))
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::actor::attire::RACKS;

    /// Two `Node`s in one bundle panics at spawn rather than failing to compile,
    /// and has happened twice here (`widget::column` carries a `Node`).
    #[test]
    fn every_tab_builds() {
        use bevy::asset::AssetPlugin;

        for tab in Tab::ALL {
            let mut app = App::new();
            app.add_plugins((bevy::app::TaskPoolPlugin::default(), AssetPlugin::default()))
                .insert_resource(crate::i18n::english())
                .init_resource::<Showing>()
                .init_resource::<crate::actor::memao::Painted>()
                .init_resource::<super::super::Open>()
                .init_resource::<crate::world::clock::Clock>()
                .add_systems(Update, fill);
            app.world_mut().resource_mut::<Showing>().0 = tab;
            app.world_mut()
                .resource_mut::<super::super::Open>()
                .toggle(Panel::Character);
            app.world_mut().spawn((
                crate::actor::player::Player,
                crate::actor::attire::Worn::default(),
            ));
            let panel = app.world_mut().spawn(Body(Panel::Character)).id();

            app.update();

            let children = app.world().entity(panel).get::<Children>();
            assert!(
                children.is_some_and(|children| !children.is_empty()),
                "the {} tab drew nothing",
                tab.title()
            );
        }
    }

    #[test]
    fn a_shut_wardrobe_is_current_on_the_frame_it_opens() {
        use bevy::asset::AssetPlugin;

        let mut app = App::new();
        app.add_plugins((bevy::app::TaskPoolPlugin::default(), AssetPlugin::default()))
            .insert_resource(crate::i18n::english())
            .init_resource::<Showing>()
            .init_resource::<crate::actor::memao::Painted>()
            .init_resource::<super::super::Open>()
            .init_resource::<crate::world::clock::Clock>()
            .add_systems(Update, fill);
        app.world_mut().spawn((
            crate::actor::player::Player,
            crate::actor::attire::Worn::default(),
        ));
        app.world_mut().spawn(Body(Panel::Character));
        app.update();

        let mut cells = app.world_mut().query::<&WornCell>();
        assert_eq!(
            cells.iter(app.world()).count(),
            0,
            "a shut wardrobe was built"
        );

        app.world_mut().resource_mut::<Showing>().0 = Tab::Hands;
        app.update();
        app.world_mut()
            .resource_mut::<super::super::Open>()
            .toggle(Panel::Character);
        app.update();

        let shown: Vec<Slot> = cells.iter(app.world()).map(|cell| cell.0).collect();
        assert_eq!(
            shown.len(),
            Tab::Hands.slots().len(),
            "it opened on a tab picked while shut ({shown:?})"
        );
        assert!(shown.iter().all(|slot| Tab::Hands.slots().contains(slot)));
    }

    #[test]
    fn every_slot_is_on_the_all_tab_and_on_one_group() {
        // On no tab, a garment could never be taken off; on two, the grid
        // cannot be learned.
        for rack in &RACKS {
            assert!(
                Tab::All.slots().contains(&rack.slot),
                "{:?} is missing from the tab that shows everything",
                rack.slot
            );
            let groups = Tab::ALL
                .into_iter()
                .filter(|tab| *tab != Tab::All && tab.slots().contains(&rack.slot))
                .count();
            assert_eq!(
                groups, 1,
                "{:?} is on {groups} groups rather than one",
                rack.slot
            );
        }
    }

    #[test]
    fn the_grid_is_wide_enough_to_be_worth_wrapping() {
        // The grid is fixed-width and wraps, so it must fit exactly ACROSS tiles.
        let fits = ((PANEL_WIDTH + theme::GAP) / (TILE_WIDTH + theme::GAP)).floor() as usize;
        assert_eq!(fits, ACROSS, "{fits} tiles fit on a line, not {ACROSS}");
    }

    #[test]
    fn a_slot_is_called_what_its_debug_name_was() {
        let i18n = crate::i18n::english();
        for slot in Tab::All.slots() {
            assert_eq!(i18n.get(slot_title(*slot)), format!("{slot:?}"));
        }
        let tabs: Vec<&str> = Tab::ALL.iter().map(|tab| i18n.get(tab.title())).collect();
        assert_eq!(tabs, ["All", "Clothes", "Kit", "Hands"]);
    }

    #[test]
    fn no_tab_is_empty() {
        for tab in Tab::ALL {
            assert!(!tab.slots().is_empty(), "{} shows nothing", tab.title());
        }
    }

    #[test]
    fn a_row_is_wide_enough_for_the_longest_thing_it_can_say() {
        // Rough: half the font size approximates a lower-case glyph's width.
        let longest = RACKS
            .iter()
            .flat_map(|rack| {
                (1..=rack.last()).map(move |pick| {
                    crate::actor::attire::Garb {
                        slot: rack.slot,
                        pick,
                        hue: 0,
                        worn: rareicon_world::wear::Stamp::NEW,
                        mark: 0,
                    }
                    .name()
                    .len()
                })
            })
            .max()
            .unwrap_or(0);
        let needed = longest as f32 * theme::TEXT * 0.5;
        assert!(
            TILE_WIDTH >= needed,
            "a tile is {TILE_WIDTH} wide and the longest name wants about {needed}"
        );
    }
}
