//! The window system. A panel supplies a title, key and home; frame, dragging,
//! tooltip and click-through blocking come from [`Panel`].

pub mod almanac;
pub mod bag;
pub mod bed;
pub mod breaking;
pub mod character;
#[cfg(feature = "net")]
pub mod converse;
pub mod craft;
pub mod dice;
pub mod drag;
pub mod floater;
pub mod hand;
pub mod help;
pub mod hotbar;
pub mod hud;
pub mod icons;
#[cfg(feature = "net")]
pub mod interact;
pub mod inventory;
pub mod journal;
pub mod known;
pub mod lift;
pub mod mail;
pub mod map;
pub mod options;
pub mod party;
pub mod pins;
pub mod pointed;
pub mod post;
pub mod readout;
pub mod rebind;
pub mod shut;
pub mod skills;
pub mod slain;
pub mod start;
pub mod swipe;
pub mod theme;
pub mod thievery;
pub mod widget;

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use pointed::{Pointed, Pressable};
use swipe::Swipe;

use kbve_i18n::I18n;

use crate::GameSet;
use crate::i18n::keys;
use crate::input::{Finger, Touched};
use widget::label;

/// The registry: a variant plus its lines below is a whole new window.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Panel {
    Character,
    Bag,
    Skills,
    Help,
    /// A cart's bed or a shop's shelf, opened from it rather than a key.
    Goods,
    /// The letters, read at a town's post box rather than anywhere.
    Mail,
    Journal,
}

impl Panel {
    pub const ALL: [Panel; 7] = [
        Panel::Character,
        Panel::Bag,
        Panel::Skills,
        Panel::Help,
        Panel::Goods,
        Panel::Mail,
        Panel::Journal,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Panel::Character => keys::panel::CHARACTER,
            Panel::Bag => keys::panel::BAG,
            Panel::Skills => keys::panel::SKILLS,
            Panel::Help => keys::panel::HELP,
            Panel::Goods => keys::panel::GOODS,
            Panel::Mail => keys::panel::MAIL,
            Panel::Journal => keys::panel::JOURNAL,
        }
    }

    /// The genre's usual letters.
    pub fn key(self) -> Option<KeyCode> {
        match self {
            Panel::Character => Some(KeyCode::KeyC),
            Panel::Bag => Some(KeyCode::KeyI),
            Panel::Skills => Some(KeyCode::KeyK),
            Panel::Help => Some(KeyCode::Slash),
            Panel::Goods => None,
            Panel::Mail => None,
            Panel::Journal => Some(KeyCode::KeyJ),
        }
    }

    /// Spread out so windows opened together do not overlap.
    pub fn home(self) -> Vec2 {
        match self {
            Panel::Character => Vec2::new(24.0, 24.0),
            Panel::Bag => Vec2::new(300.0, 24.0),
            Panel::Skills => Vec2::new(600.0, 24.0),
            Panel::Help => Vec2::new(900.0, 24.0),
            // Beside the bag, which a cart is loaded from.
            Panel::Goods => Vec2::new(300.0, 360.0),
            Panel::Mail => Vec2::new(420.0, 60.0),
            Panel::Journal => Vec2::new(600.0, 360.0),
        }
    }
}

#[derive(Resource, Default, Debug)]
pub struct Open(HashSet<Panel>);

impl Open {
    pub fn is_open(&self, panel: Panel) -> bool {
        self.0.contains(&panel)
    }

    pub fn toggle(&mut self, panel: Panel) {
        if !self.0.remove(&panel) {
            self.0.insert(panel);
        }
    }

    pub fn any(&self) -> bool {
        !self.0.is_empty()
    }

    pub fn shut(&mut self) {
        self.0.clear();
    }
}

/// Not a [`Panel`], but interface all the same: a press on it is not also a
/// step or a reach into the world behind it.
#[derive(Component, Debug, Default)]
pub struct Solid;

/// Read by world pointer work, so a panel blocks clicks to what it covers.
#[derive(Resource, Default, Debug)]
pub struct PointerOverUi(pub bool);

/// Set while a text field has focus. Only [`swallow_keys`] reads it, so no
/// key-handling system has to remember to check.
#[derive(Resource, Default, Debug)]
pub struct Typing(pub bool);

/// Clears button state rather than filtering it, so every `ButtonInput<KeyCode>`
/// reader sees nothing held; the field reads `KeyboardInput` messages, which
/// this leaves alone. Runs first in `GameSet::Input`.
fn swallow_keys(typing: Res<Typing>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    if typing.0 {
        keys.reset_all();
    }
}

#[derive(Component, Debug)]
pub struct Body(pub Panel);

/// Also the drag handle.
#[derive(Component, Debug)]
struct TitleBar(Panel);

#[derive(Resource, Default, Debug)]
struct Dragging(Option<(Panel, Vec2)>);

/// Logical pixels a wheel line scrolls a panel, as it does the credits.
const WHEEL_LINE: f32 = 32.0;

/// One for the whole interface: only one thing can be under the cursor.
#[derive(Component)]
pub struct Tooltip;

/// Written by whichever panel is hovered, consumed by [`show_tooltip`].
#[derive(Resource, Default)]
pub struct Tip(pub Option<Told>);

/// Pieces rather than one string, so the heading can be styled apart from the body.
#[derive(Clone, PartialEq, Debug)]
pub struct Told {
    pub name: String,
    /// Drawn beside the name, not on its own line.
    pub count: Option<u16>,
    pub lines: Vec<String>,
}

impl Told {
    pub fn of(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            count: None,
            lines: Vec::new(),
        }
    }

    pub fn counted(mut self, count: u16) -> Self {
        self.count = Some(count);
        self
    }

    pub fn and(mut self, line: impl Into<String>) -> Self {
        self.lines.push(line.into());
        self
    }

    /// A count of one is not shown, matching the bag squares.
    fn heading(&self) -> String {
        match self.count {
            Some(many) if many > 1 => format!("{} x{many}", self.name),
            _ => self.name.clone(),
        }
    }

    fn body(&self) -> String {
        self.lines.join("\n")
    }
}

/// Found by marker rather than child index, so adding to the box cannot break it.
#[derive(Component)]
struct TipName;

#[derive(Component)]
struct TipBody;

/// Kept across frames because a fade is incremental, like `hud::Appearing`.
#[derive(Component, Default)]
struct Fading {
    /// 0..1, before easing.
    shown: f32,
    /// Lets a fading-out tooltip keep its words, and skips rewriting unchanged text.
    said: Option<Told>,
}

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        theme::install_faces(app);
        shut_between_worlds(app);
        app.insert_resource(crate::i18n::chosen())
            .init_resource::<Open>()
            .init_resource::<Dragging>()
            .init_resource::<PointerOverUi>()
            .init_resource::<Tip>()
            .init_resource::<Typing>()
            .add_plugins((
                character::CharacterPanelPlugin,
                bag::BagPanelPlugin,
                bed::BedPanelPlugin,
                icons::IconsPlugin,
                drag::DragPlugin,
                hand::HandPlugin,
                skills::SkillsPanelPlugin,
                journal::JournalPanelPlugin,
                mail::MailPanelPlugin,
                post::PostPlugin,
                pointed::PointedPlugin,
                (
                    start::StartPlugin,
                    options::OptionsPlugin,
                    rebind::RebindPlugin,
                ),
                lift::LiftPlatePlugin,
                shut::ShutPlugin,
            ))
            .add_observer(shut_panel)
            .add_systems(Startup, spawn_windows)
            .add_systems(Update, help::fill)
            .add_systems(
                Update,
                (
                    // First, so every cursor reader this frame agrees on `PointerOverUi`.
                    (
                        swallow_keys,
                        note_pointer,
                        toggle_panels.run_if(not(crate::museum::open)),
                        help::introduce,
                        drag_windows,
                        scroll_bodies,
                    )
                        .chain()
                        .in_set(GameSet::Input),
                    (
                        fit_ui_to_window,
                        fit_for_thumbs,
                        show_windows,
                        keep_panels_in_view,
                        hover_cells,
                        show_tooltip,
                    )
                        .chain()
                        .in_set(GameSet::Present),
                ),
            );
    }
}

/// Grows the interface with the window it is drawn in: sizes in [`theme`] are
/// pixels, and would shrink into a corner of a wide display. Against
/// [`theme::BASE`] as a floor, never below 1.0, and in eighths, since a scale
/// that follows a drag re-rasterises every glyph every frame.
fn fit_ui_to_window(window: Query<&Window, With<PrimaryWindow>>, mut scale: ResMut<UiScale>) {
    let Ok(window) = window.single() else {
        return;
    };
    let stepped = ui_scale_for(window.size());
    if stepped != scale.0 {
        scale.0 = stepped;
    }
}

fn ui_scale_for(size: Vec2) -> f32 {
    let want = (size / theme::BASE).min_element().clamp(1.0, 2.0);
    (want * 8.0).floor() / 8.0
}

/// A panel off the edge cannot be grabbed back: its home is a fixed corner and
/// nothing stopped a drag leaving, so a window that fits at one scale hangs
/// past the right of a narrower one.
fn keep_panels_in_view(
    window: Query<&Window, With<PrimaryWindow>>,
    scale: Res<UiScale>,
    mut panels: Query<(&mut Node, &ComputedNode), With<Panel>>,
) {
    let Ok(window) = window.single() else {
        return;
    };
    let room = window.size() / scale.0;
    for (mut node, computed) in &mut panels {
        if node.display == Display::None {
            continue;
        }
        let most = (room - ui_box(computed)).max(Vec2::ZERO);
        let at = Vec2::new(px(node.left), px(node.top)).clamp(Vec2::ZERO, most);
        if px(node.left) != at.x {
            node.left = Val::Px(at.x);
        }
        if px(node.top) != at.y {
            node.top = Val::Px(at.y);
        }
    }
}

fn spawn_windows(mut commands: Commands, i18n: Res<I18n>) {
    for panel in Panel::ALL {
        let home = panel.home();
        let window = commands
            .spawn((
                panel,
                widget::framed(Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(home.x),
                    top: Val::Px(home.y),
                    max_height: Val::Vh(100.0),
                    flex_direction: FlexDirection::Column,
                    display: Display::None,
                    ..default()
                }),
                GlobalZIndex(theme::PANEL_LAYER),
                shut::Shuttable,
            ))
            .id();

        let bar = commands
            .spawn((
                TitleBar(panel),
                Pressable,
                Node {
                    height: Val::Px(theme::TITLE_HEIGHT),
                    flex_shrink: 0.0,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    padding: UiRect::horizontal(Val::Px(theme::PAD * 0.6)),
                    column_gap: Val::Px(theme::PAD),
                    ..default()
                },
                BackgroundColor(theme::TITLE_BAR),
                children![(
                    Text::new(i18n.get(panel.title())),
                    theme::display(theme::TITLE_TEXT),
                    TextColor(theme::INK),
                )],
            ))
            .id();

        let body = commands
            .spawn((
                Body(panel),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(theme::ROW_GAP),
                    padding: UiRect::all(Val::Px(theme::PAD)),
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
                ScrollPosition::DEFAULT,
            ))
            .id();

        commands.entity(window).add_children(&[bar, body]);
    }

    commands.spawn((
        Tooltip,
        Fading::default(),
        Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
            border: UiRect::all(Val::Px(theme::EDGE)),
            border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
            // See [`theme::TIP_WIDTH`].
            max_width: Val::Px(theme::TIP_WIDTH),
            display: Display::None,
            ..default()
        },
        BackgroundColor(theme::PANEL),
        BorderColor::all(theme::PANEL_EDGE),
        // Explicit: spawn order is not draw order for roots.
        GlobalZIndex(theme::TIP_LAYER),
        children![
            (TipName, label("", theme::TEXT, theme::INK)),
            (TipBody, label("", theme::SMALL_TEXT, theme::FAINT)),
        ],
    ));
}

/// Uses the computed layout, so dragged windows are measured where they are.
pub(crate) fn note_pointer(
    windows: Query<&Window>,
    scale: Res<UiScale>,
    finger: Res<Finger>,
    open: Res<Open>,
    panels: Query<(&Panel, &ComputedNode, &UiGlobalTransform)>,
    solid: Query<(&ComputedNode, &UiGlobalTransform), With<Solid>>,
    showing: Option<Res<options::Showing>>,
    way: Option<Res<State<crate::front::Way>>>,
    mut over: ResMut<PointerOverUi>,
) {
    if options::covered(showing.as_deref(), way.as_deref()) {
        over.0 = true;
        return;
    }
    let Some(cursor) = windows
        .single()
        .ok()
        .and_then(|w| ui_cursor(w, &finger, &scale))
    else {
        over.0 = false;
        return;
    };
    over.0 = panels
        .iter()
        .any(|(panel, node, at)| open.is_open(*panel) && covers(node, at, cursor))
        || solid.iter().any(|(node, at)| covers(node, at, cursor));
}

fn covers(node: &ComputedNode, at: &UiGlobalTransform, cursor: Vec2) -> bool {
    let half = ui_box(node) / 2.0;
    let middle = at.translation * node.inverse_scale_factor();
    (cursor.x - middle.x).abs() <= half.x && (cursor.y - middle.y).abs() <= half.y
}

/// Clamped as well as laid out, as the credits roll is, so a scroll past the
/// end does not have to be wound back first.
pub(crate) fn scroll_bodies(
    windows: Query<&Window>,
    scale: Res<UiScale>,
    finger: Res<Finger>,
    open: Res<Open>,
    swipe: Res<Swipe>,
    mut wheel: MessageReader<MouseWheel>,
    mut bodies: Query<(
        Entity,
        &Body,
        &ComputedNode,
        &UiGlobalTransform,
        &mut ScrollPosition,
    )>,
) {
    let by: f32 = wheel
        .read()
        .map(|turned| match turned.unit {
            MouseScrollUnit::Line => -turned.y * WHEEL_LINE,
            MouseScrollUnit::Pixel => -turned.y,
        })
        .sum();
    let swiped = swipe.scrolled();
    if by == 0.0 && swiped.is_none() {
        return;
    }
    let cursor = windows
        .single()
        .ok()
        .and_then(|w| ui_cursor(w, &finger, &scale));
    for (entity, body, node, at, mut scrolled) in &mut bodies {
        if !open.is_open(body.0) {
            continue;
        }
        let wheeled = match cursor {
            Some(cursor) if covers(node, at, cursor) => by,
            _ => 0.0,
        };
        let dragged = match swiped {
            Some((dragged, by)) if dragged == entity => by,
            _ => 0.0,
        };
        let moved = wheeled + dragged;
        if moved == 0.0 {
            continue;
        }
        let to = (scrolled.0.y + moved).clamp(0.0, hidden(node));
        if scrolled.0.y != to {
            scrolled.0.y = to;
        }
    }
}

/// How much of a body's height its panel has no room for, in UI units.
pub(crate) fn hidden(node: &ComputedNode) -> f32 {
    ((node.content_size.y - node.size.y) * node.inverse_scale_factor).max(0.0)
}

pub(crate) fn toggle_panels(keys: Res<ButtonInput<KeyCode>>, mut open: ResMut<Open>) {
    for panel in Panel::ALL {
        if panel.key().is_some_and(|key| keys.just_pressed(key)) {
            open.toggle(panel);
        }
    }
    if keys.just_pressed(KeyCode::Escape) && open.any() {
        open.shut();
    }
}

/// A title-high bar is a click target, not a tap target: grown once, the
/// first time a finger lands, so a desktop keeps its compact bar.
fn fit_for_thumbs(touched: Res<Touched>, mut bars: Query<&mut Node, With<TitleBar>>) {
    if !touched.is_changed() || !touched.0 {
        return;
    }
    for mut bar in &mut bars {
        bar.height = Val::Px(theme::THUMB);
    }
}

/// On the way into a war as well: a key on the frame play ends opens a panel
/// again, and a war takes the Escape that would shut it.
fn shut_between_worlds(app: &mut App) {
    crate::front::on_leaving(app, shut_panels);
    app.add_systems(OnEnter(crate::front::Way::Alone), shut_panels);
}

fn shut_panels(mut open: ResMut<Open>) {
    open.shut();
}

fn shut_panel(shut: On<shut::Shut>, panels: Query<&Panel>, mut open: ResMut<Open>) {
    if let Ok(panel) = panels.get(shut.entity) {
        open.0.remove(panel);
    }
}

/// Keeps the grab offset so the window does not jump to centre on the cursor.
fn drag_windows(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    scale: Res<UiScale>,
    finger: Res<Finger>,
    mut dragging: ResMut<Dragging>,
    bars: Query<(&Pointed, &TitleBar)>,
    mut panels: Query<(&Panel, &mut Node)>,
) {
    let cursor = windows
        .single()
        .ok()
        .and_then(|w| ui_cursor(w, &finger, &scale));
    if mouse.just_released(MouseButton::Left) {
        dragging.0 = None;
    }
    let Some(cursor) = cursor else {
        return;
    };

    if mouse.just_pressed(MouseButton::Left) && dragging.0.is_none() {
        for (interaction, bar) in &bars {
            if *interaction == Pointed::None {
                continue;
            }
            let corner = panels
                .iter()
                .find(|(panel, _)| **panel == bar.0)
                .map(|(_, node)| Vec2::new(px(node.left), px(node.top)))
                .unwrap_or_default();
            dragging.0 = Some((bar.0, cursor - corner));
            break;
        }
    }

    let Some((held, grab)) = dragging.0 else {
        return;
    };
    for (panel, mut node) in &mut panels {
        if *panel != held {
            continue;
        }
        let at = cursor - grab;
        node.left = Val::Px(at.x.max(0.0));
        node.top = Val::Px(at.y.max(0.0));
    }
}

fn px(value: Val) -> f32 {
    match value {
        Val::Px(pixels) => pixels,
        _ => 0.0,
    }
}

/// The cursor in the units a `Node` is written in.
///
/// `Window::cursor_position` is logical pixels; every `Val::Px` in the
/// interface is multiplied by [`UiScale`] on its way to the screen. The two
/// are the same number only at a scale of one, so a panel was grabbed and a
/// tooltip placed off by that factor on any display wide enough to earn one.
pub(super) fn ui_cursor(window: &Window, finger: &Finger, scale: &UiScale) -> Option<Vec2> {
    crate::input::cursor(window, finger).map(|at| at / scale.0)
}

/// A node's own box in the units it was written in, from the physical one
/// `ComputedNode` reports.
pub(super) fn ui_box(node: &ComputedNode) -> Vec2 {
    node.size() * node.inverse_scale_factor()
}

fn show_windows(open: Res<Open>, mut panels: Query<(&Panel, &mut Node)>) {
    if !open.is_changed() {
        return;
    }
    for (panel, mut node) in &mut panels {
        node.display = match open.is_open(*panel) {
            true => Display::Flex,
            false => Display::None,
        };
    }
}

fn hover_cells(mut cells: Query<(&Pointed, &mut BackgroundColor, &widget::Fill)>) {
    for (interaction, mut colour, fill) in &mut cells {
        let wanted = match interaction {
            Pointed::None => fill.resting(),
            _ => theme::CELL_HOVER,
        };
        if colour.0 != wanted {
            colour.0 = wanted;
        }
    }
}

/// Opacity and rise are eased; position and text are not, so it never trails
/// the cursor and sweeping a grid reads as one tooltip. The fade-out covers
/// gaps between squares, since a re-request mid-fade turns it round.
fn show_tooltip(
    time: Res<Time>,
    mut tip: ResMut<Tip>,
    windows: Query<&Window>,
    scale: Res<UiScale>,
    finger: Res<Finger>,
    mut tooltip: Query<
        (
            &mut Node,
            &mut Fading,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        With<Tooltip>,
    >,
    mut headings: Query<&mut Text, (With<TipName>, Without<TipBody>)>,
    mut bodies: Query<(&mut Text, &mut Node), (With<TipBody>, Without<TipName>, Without<Tooltip>)>,
    // Only the tooltip's own text, or the whole interface would fade with it.
    mut inks: Query<(&mut TextColor, Has<TipName>), Or<(With<TipName>, With<TipBody>)>>,
) {
    let Ok((mut node, mut fading, mut panel, mut edge)) = tooltip.single_mut() else {
        return;
    };
    let said = tip.0.take();
    let cursor = windows
        .single()
        .ok()
        .and_then(|w| ui_cursor(w, &finger, &scale));

    // Losing the cursor fades it out like moving off a square.
    let wanted = said.is_some() && cursor.is_some();
    let step = time.delta_secs() / theme::TIP_FADE.max(f32::EPSILON);
    fading.shown = match wanted {
        true => (fading.shown + step).min(1.0),
        false => (fading.shown - step).max(0.0),
    };

    // Only on change, so a resting cursor does not relayout every frame.
    if let Some(said) = said
        && fading.said.as_ref() != Some(&said)
    {
        if let Ok(mut heading) = headings.single_mut() {
            heading.0 = said.heading();
        }
        if let Ok((mut body, mut shape)) = bodies.single_mut() {
            body.0 = said.body();
            // An empty text still takes a line's height.
            shape.display = match body.0.is_empty() {
                true => Display::None,
                false => Display::Flex,
            };
        }
        fading.said = Some(said);
    }

    let shown = eased(fading.shown);
    // A written `Node` relayouts the UI tree, and the tooltip is hidden most frames.
    if shown <= 0.0 {
        if node.display != Display::None {
            node.display = Display::None;
        }
        fading.said = None;
        return;
    }
    if node.display != Display::Flex {
        node.display = Display::Flex;
    }

    if let Some(at) = cursor {
        let left = Val::Px(at.x + theme::TIP_GAP);
        let top = Val::Px(at.y + theme::TIP_GAP + (1.0 - shown) * theme::TIP_RISE);
        if node.left != left || node.top != top {
            node.left = left;
            node.top = top;
        }
    }

    panel.set_if_neq(BackgroundColor(
        theme::PANEL.with_alpha(theme::PANEL.alpha() * shown),
    ));
    edge.set_if_neq(BorderColor::all(theme::PANEL_EDGE.with_alpha(shown)));
    for (mut ink, heading) in &mut inks {
        let colour = match heading {
            true => theme::INK,
            false => theme::FAINT,
        };
        ink.set_if_neq(TextColor(colour.with_alpha(shown)));
    }
}

/// Smoothstep, shared with the HUD so the two cannot drift apart.
pub(crate) fn eased(shown: f32) -> f32 {
    let shown = shown.clamp(0.0, 1.0);
    shown * shown * (3.0 - 2.0 * shown)
}

/// Rebuilt wholesale: a few dozen nodes, and nothing stale can survive.
pub fn clear_body(commands: &mut Commands, children: Option<&Children>) {
    let Some(children) = children else {
        return;
    };
    for child in children.iter() {
        commands.entity(child).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hovering() -> App {
        let mut app = App::new();
        app.insert_resource(crate::i18n::english())
            .init_resource::<Tip>()
            .init_resource::<Time>()
            .init_resource::<UiScale>()
            .init_resource::<Finger>()
            .add_systems(Startup, spawn_windows)
            .add_systems(Update, show_tooltip);

        let mut window = Window::default();
        window.set_physical_cursor_position(Some(bevy::math::DVec2::new(100.0, 100.0)));
        app.world_mut().spawn(window);
        app.update();
        app
    }

    fn wait(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    fn shown(app: &mut App) -> f32 {
        let mut fading = app.world_mut().query_filtered::<&Fading, With<Tooltip>>();
        fading.single(app.world()).expect("one tooltip").shown
    }

    fn drawn(app: &mut App) -> bool {
        let mut nodes = app.world_mut().query_filtered::<&Node, With<Tooltip>>();
        nodes.single(app.world()).expect("one tooltip").display != Display::None
    }

    #[test]
    fn every_panel_has_the_corner_box_and_it_shuts_that_panel() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(crate::i18n::english())
            .init_resource::<Touched>()
            .init_resource::<Open>()
            .add_plugins(shut::ShutPlugin)
            .add_observer(shut_panel)
            .add_systems(Startup, spawn_windows);
        app.update();
        let world = app.world_mut();
        let boxes: Vec<(Entity, Panel)> = world
            .query::<(Entity, &ChildOf)>()
            .iter(world)
            .filter(|(piece, _)| world.get::<shut::ShutBox>(*piece).is_some())
            .filter_map(|(piece, child)| world.get::<Panel>(child.parent()).map(|p| (piece, *p)))
            .collect();
        assert_eq!(boxes.len(), Panel::ALL.len());

        let (shut, panel) = boxes[0];
        app.world_mut().resource_mut::<Open>().toggle(panel);
        assert!(app.world().resource::<Open>().is_open(panel));
        app.world_mut().entity_mut(shut).insert(Pointed::Pressed);
        app.update();
        assert!(!app.world().resource::<Open>().is_open(panel));
    }

    #[test]
    fn no_panel_outlives_the_world_it_was_opened_in() {
        use crate::front::Way;
        for way in [Way::Alone, Way::Realm, Way::Lobby, Way::Museum] {
            let mut app = between_worlds(way);
            assert!(app.world().resource::<Open>().is_open(Panel::Bag));
            go(&mut app, Way::Choosing);
            assert!(!app.world().resource::<Open>().any(), "left {way:?}");
        }
    }

    #[test]
    fn a_war_is_entered_with_no_panel_open() {
        use crate::front::Way;
        let mut app = between_worlds(Way::Choosing);
        app.insert_resource(crate::front::WarSim);
        go(&mut app, Way::Alone);
        assert!(!app.world().resource::<Open>().any());
    }

    /// In `way`, with the bag open.
    fn between_worlds(way: crate::front::Way) -> App {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(way)
            .init_resource::<Open>();
        shut_between_worlds(&mut app);
        app.update();
        app.world_mut().resource_mut::<Open>().toggle(Panel::Bag);
        app
    }

    fn go(app: &mut App, way: crate::front::Way) {
        app.world_mut()
            .resource_mut::<NextState<crate::front::Way>>()
            .set(way);
        app.update();
    }

    /// The box goes in first, and a later sibling at the same z is drawn over
    /// it and takes its press: the bar's fill hid it on every panel.
    #[test]
    fn every_panels_box_stands_over_its_title_bar() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(crate::i18n::english())
            .init_resource::<Touched>()
            .add_plugins(shut::ShutPlugin)
            .add_systems(Startup, spawn_windows);
        app.update();
        let world = app.world_mut();
        let boxes: Vec<(Entity, Entity)> = world
            .query_filtered::<(Entity, &ChildOf), With<shut::ShutBox>>()
            .iter(world)
            .map(|(piece, child)| (piece, child.parent()))
            .collect();
        assert_eq!(boxes.len(), Panel::ALL.len());
        let z = |piece| world.get::<ZIndex>(piece).map_or(0, |z| z.0);
        for (shut, panel) in boxes {
            let bar = world
                .get::<Children>(panel)
                .unwrap()
                .iter()
                .find(|piece| world.get::<TitleBar>(*piece).is_some())
                .unwrap();
            assert!(z(shut) > z(bar), "the bar covers the box");
        }
    }

    #[test]
    fn the_tooltip_fades_in_and_out_rather_than_snapping() {
        let mut app = hovering();

        app.world_mut().resource_mut::<Tip>().0 = Some(Told::of("Meat").counted(3));
        wait(&mut app, theme::TIP_FADE / 3.0);
        let part = shown(&mut app);
        assert!(
            part > 0.0 && part < 1.0,
            "it arrived in one frame, at {part}"
        );
        assert!(drawn(&mut app), "it is fading in and not being drawn");

        for _ in 0..4 {
            app.world_mut().resource_mut::<Tip>().0 = Some(Told::of("Meat").counted(3));
            wait(&mut app, theme::TIP_FADE / 2.0);
        }
        assert_eq!(shown(&mut app), 1.0, "it never finished arriving");

        wait(&mut app, theme::TIP_FADE / 3.0);
        let leaving = shown(&mut app);
        assert!(
            leaving > 0.0 && leaving < 1.0,
            "it vanished in one frame, at {leaving}"
        );
        assert!(
            drawn(&mut app),
            "it stopped being drawn while still visible"
        );

        wait(&mut app, theme::TIP_FADE);
        assert_eq!(shown(&mut app), 0.0);
        assert!(
            !drawn(&mut app),
            "a tooltip at nothing is still a node to sort"
        );
    }

    #[test]
    fn moving_between_two_squares_does_not_start_the_fade_over() {
        let mut app = hovering();
        for _ in 0..8 {
            app.world_mut().resource_mut::<Tip>().0 = Some(Told::of("Meat"));
            wait(&mut app, theme::TIP_FADE / 2.0);
        }
        assert_eq!(shown(&mut app), 1.0);

        app.world_mut().resource_mut::<Tip>().0 = Some(Told::of("Feather"));
        wait(&mut app, 1.0 / 60.0);
        assert_eq!(shown(&mut app), 1.0, "the tooltip blinked between squares");

        let mut names = app.world_mut().query_filtered::<&Text, With<TipName>>();
        assert_eq!(names.single(app.world()).expect("a heading").0, "Feather");
    }

    #[test]
    fn the_tooltip_wraps_rather_than_running_off_the_screen() {
        let mut app = hovering();
        let mut nodes = app.world_mut().query_filtered::<&Node, With<Tooltip>>();
        let node = nodes.single(app.world()).expect("one tooltip");
        assert_eq!(node.max_width, Val::Px(theme::TIP_WIDTH));
        assert_eq!(
            node.flex_direction,
            FlexDirection::Column,
            "the heading and the lines under it run along one row"
        );
    }

    #[test]
    fn a_tooltip_with_nothing_to_add_draws_no_empty_line() {
        let mut app = hovering();
        app.world_mut().resource_mut::<Tip>().0 = Some(Told::of("Log").counted(4));
        wait(&mut app, theme::TIP_FADE);

        let mut bodies = app
            .world_mut()
            .query_filtered::<(&Text, &Node), With<TipBody>>();
        let (text, node) = bodies.single(app.world()).expect("a body");
        assert!(text.0.is_empty());
        assert_eq!(
            node.display,
            Display::None,
            "an empty line still takes a line's height"
        );
    }

    #[test]
    fn the_wheel_scrolls_the_body_under_it_and_no_further_than_its_end() {
        let mut app = App::new();
        app.add_message::<MouseWheel>()
            .init_resource::<UiScale>()
            .init_resource::<Finger>()
            .init_resource::<Open>()
            .init_resource::<Swipe>()
            .add_systems(Update, scroll_bodies);
        let mut window = Window::default();
        window.set_physical_cursor_position(Some(bevy::math::DVec2::new(100.0, 100.0)));
        let window = app.world_mut().spawn(window).id();
        let body = app
            .world_mut()
            .spawn((
                Body(Panel::Bag),
                ComputedNode {
                    size: Vec2::splat(200.0),
                    content_size: Vec2::new(200.0, 300.0),
                    inverse_scale_factor: 1.0,
                    ..default()
                },
                UiGlobalTransform::from_translation(Vec2::splat(100.0)),
                ScrollPosition::DEFAULT,
            ))
            .id();
        let turn = |app: &mut App, lines: f32| {
            app.world_mut().write_message(MouseWheel {
                unit: MouseScrollUnit::Line,
                x: 0.0,
                y: lines,
                window,
                phase: bevy::input::touch::TouchPhase::Moved,
            });
            app.update();
            app.world().get::<ScrollPosition>(body).unwrap().0.y
        };

        assert_eq!(turn(&mut app, -1.0), 0.0, "a shut panel scrolled");
        app.world_mut().resource_mut::<Open>().toggle(Panel::Bag);
        assert_eq!(turn(&mut app, -1.0), WHEEL_LINE);
        assert_eq!(turn(&mut app, -10.0), 100.0, "scrolled past the end");
        assert_eq!(turn(&mut app, 10.0), 0.0, "scrolled above the top");
    }

    #[test]
    fn a_panel_taller_than_a_phone_fits_it_and_scrolls() {
        use bevy::app::{HierarchyPropagatePlugin, PropagateSet};
        use bevy::camera::{ComputedCameraValues, RenderTargetInfo};
        use bevy::ui::ui_surface::UiSurface;
        use bevy::ui::update::propagate_ui_target_cameras;
        use bevy::ui::{ComputedUiRenderTargetInfo, ComputedUiTargetCamera, ui_layout_system};

        let phone = Vec2::new(667.0, 375.0);
        for scale in [1.0, 2.0] {
            let screen = phone * scale;
            let mut app = App::new();
            app.add_plugins((
                MinimalPlugins,
                HierarchyPropagatePlugin::<ComputedUiTargetCamera>::new(PostUpdate),
                HierarchyPropagatePlugin::<ComputedUiRenderTargetInfo>::new(PostUpdate),
            ))
            .insert_resource(crate::i18n::english())
            .insert_resource(UiScale(scale))
            .init_resource::<UiSurface>()
            .init_resource::<bevy::text::FontCx>()
            .init_resource::<RemSize>()
            .init_resource::<Open>()
            .add_systems(Startup, spawn_windows)
            .add_systems(Update, show_windows)
            .add_systems(
                PostUpdate,
                (propagate_ui_target_cameras, ui_layout_system).chain(),
            )
            .configure_sets(
                PostUpdate,
                (
                    PropagateSet::<ComputedUiTargetCamera>::default(),
                    PropagateSet::<ComputedUiRenderTargetInfo>::default(),
                )
                    .after(propagate_ui_target_cameras)
                    .before(ui_layout_system),
            );
            app.world_mut().spawn(Camera {
                computed: ComputedCameraValues {
                    target_info: Some(RenderTargetInfo {
                        physical_size: screen.as_uvec2(),
                        scale_factor: 1.0,
                    }),
                    ..default()
                },
                ..default()
            });
            app.world_mut().resource_mut::<Open>().toggle(Panel::Bag);
            app.update();

            let world = app.world_mut();
            let (body, window) = world
                .query::<(Entity, &Body, &ChildOf)>()
                .iter(world)
                .find(|(_, body, _)| body.0 == Panel::Bag)
                .map(|(body, _, child)| (body, child.parent()))
                .expect("the bag has a body");
            for _ in 0..12 {
                world.entity_mut(body).with_children(|rows| {
                    rows.spawn(widget::row(theme::GAP)).with_child(Node {
                        width: Val::Px(theme::CELL_SIZE),
                        height: Val::Px(theme::CELL_SIZE),
                        ..default()
                    });
                });
            }
            app.update();

            let tall = app.world().get::<ComputedNode>(window).unwrap().size.y;
            assert!(tall <= screen.y, "{tall} tall on {screen}");
            let body = app.world().get::<ComputedNode>(body).unwrap();
            assert!(body.size.y > 0.0 && body.size.y < tall);
            let rows = 12.0 * theme::CELL_SIZE;
            assert!(
                hidden(body) > rows - phone.y,
                "only {} scrolls at {scale}",
                hidden(body)
            );
        }
    }

    /// Regression: the ratio was taken against the window the sizes were drawn
    /// in, so a laptop panel rounded back down to 1.0 while a 4k display got
    /// 2.0 and the interface was half the size on the screen held closest.
    #[test]
    fn a_laptop_window_earns_more_than_the_smallest_scale() {
        // A 14-inch panel's CSS box, browser chrome off.
        let laptop = ui_scale_for(Vec2::new(1470.0, 866.0));
        assert!(
            laptop >= 1.375,
            "a laptop window was scaled to {laptop}, no better than a phone"
        );

        // Nothing may outgrow the room it is given.
        for size in [
            Vec2::new(1470.0, 866.0),
            Vec2::new(1280.0, 720.0),
            Vec2::new(1920.0, 1000.0),
            Vec2::new(3840.0, 2000.0),
        ] {
            let room = size / ui_scale_for(size);
            assert!(
                room.cmpge(theme::BASE).all(),
                "{size} scaled to {} leaves only {room}",
                ui_scale_for(size)
            );
        }

        assert_eq!(
            ui_scale_for(Vec2::new(3840.0, 2000.0)),
            2.0,
            "capped at 2.0"
        );
        assert_eq!(ui_scale_for(Vec2::new(640.0, 360.0)), 1.0, "floored at 1.0");
    }

    #[test]
    fn a_heading_names_the_thing_and_counts_it_only_when_there_are_several() {
        assert_eq!(Told::of("Sword").heading(), "Sword");
        assert_eq!(Told::of("Sword").counted(1).heading(), "Sword");
        assert_eq!(Told::of("Meat").counted(12).heading(), "Meat x12");

        let told = Told::of("Rune").counted(3).and("one").and("two");
        assert_eq!(told.heading(), "Rune x3");
        assert_eq!(told.body(), "one\ntwo");
        assert!(Told::of("Rune").body().is_empty());
    }

    /// Regression: with no layers set, draw order followed archetype order and
    /// broke when a window gained or lost a component.
    #[test]
    fn the_tooltip_draws_over_every_window() {
        let mut app = App::new();
        app.insert_resource(crate::i18n::english())
            .add_systems(Startup, spawn_windows);
        app.update();

        let mut tips = app
            .world_mut()
            .query_filtered::<&GlobalZIndex, With<Tooltip>>();
        let tip = tips.single(app.world()).expect("one tooltip").0;

        let mut windows = app.world_mut().query::<(&Panel, &GlobalZIndex)>();
        let mut counted = 0;
        for (panel, layer) in windows.iter(app.world()) {
            assert!(tip > layer.0, "{panel:?} draws over the tooltip");
            counted += 1;
        }
        // Every window must carry a layer; default 0 is what this guards against.
        assert_eq!(
            counted,
            Panel::ALL.len(),
            "a window has no layer of its own"
        );
    }

    #[test]
    fn every_panel_has_its_own_key() {
        let keyed: Vec<KeyCode> = Panel::ALL.iter().filter_map(|p| p.key()).collect();
        let mut keys: Vec<String> = keyed.iter().map(|key| format!("{key:?}")).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), keyed.len(), "two panels share a key");
        assert!(
            !keys.contains(&format!("{:?}", KeyCode::Escape)),
            "a panel is on the key that shuts them all"
        );
    }

    #[test]
    fn no_two_panels_open_in_the_same_place() {
        for panel in Panel::ALL {
            let home = panel.home();
            assert!(home.x >= 0.0 && home.y >= 0.0, "{panel:?} opens off screen");
            assert!(home.x < 1280.0 && home.y < 720.0, "{panel:?} opens outside");
            for other in Panel::ALL {
                if other == panel {
                    continue;
                }
                assert!(
                    home.distance(other.home()) > theme::CELL_SIZE,
                    "{panel:?} opens on top of {other:?}"
                );
            }
        }
    }

    #[test]
    fn the_titles_read_as_they_did() {
        let i18n = crate::i18n::english();
        let titles: Vec<&str> = Panel::ALL.iter().map(|p| i18n.get(p.title())).collect();
        assert_eq!(
            titles,
            [
                "Wardrobe", "Bag", "Skills", "Controls", "Goods", "Letters", "Journal"
            ]
        );
    }

    #[test]
    fn the_windows_open_and_shut() {
        let mut open = Open::default();
        assert!(!open.any());
        open.toggle(Panel::Bag);
        assert!(open.is_open(Panel::Bag));
        assert!(!open.is_open(Panel::Character));
        open.toggle(Panel::Bag);
        assert!(!open.is_open(Panel::Bag));

        open.toggle(Panel::Bag);
        open.toggle(Panel::Character);
        assert!(open.any());
        open.shut();
        assert!(!open.any());
    }
}
