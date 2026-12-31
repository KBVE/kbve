//! Options, over the start menu or over the world. An overlay rather than a
//! way to play, so shutting it leaves whatever was under it as it was. Nothing
//! pauses meanwhile: online the world cannot, and alone it is the same server.

use bevy::input::InputSystems;
use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::text::FontSize;
#[cfg(not(target_arch = "wasm32"))]
use bevy::window::{PresentMode, PrimaryWindow};
use kbve_i18n::I18n;

use super::pointed::{Pointed, Pressable};
use super::start::MenuCamera;
use super::{Open, Typing, theme};
use crate::actor::blood::Gore;
use crate::actor::camera::{MAX_ZOOM, MIN_ZOOM, PixelZoom};
use crate::front::Way;
use crate::i18n::keys::options;

/// Whether the options are up.
#[derive(Resource, Default, Debug)]
pub struct Showing(pub bool);

/// The menu or the options cover the screen, and the world gets no input.
pub fn covered(showing: Option<&Showing>, way: Option<&State<Way>>) -> bool {
    showing.is_some_and(|showing| showing.0) || way.is_some_and(|way| *way.get() == Way::Choosing)
}

/// How War Sim marks a squad under the cursor: an outline, and its card. Kept
/// as `war_outline` and `war_card`; off, the card waits for a right-click.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WarCues {
    pub outline: bool,
    pub card_on_hover: bool,
}

impl WarCues {
    pub fn asked() -> WarCues {
        WarCues {
            outline: crate::settings::asked("war_outline").as_deref() != Some("off"),
            card_on_hover: crate::settings::asked("war_card").as_deref() == Some("on"),
        }
    }
}

/// The window's scale, kept for the next launch; `None` is the screen's own.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Resource, Debug)]
struct Scale(Option<f32>);

#[cfg(not(target_arch = "wasm32"))]
const SCALES: [f32; 3] = [1.0, 1.5, 2.0];

#[cfg(not(target_arch = "wasm32"))]
fn next_scale(now: Option<f32>) -> Option<f32> {
    match now {
        None => Some(SCALES[0]),
        Some(now) => SCALES.into_iter().find(|step| *step > now),
    }
}

/// One line of the sheet, in the order the keyboard walks them.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Zoom,
    #[cfg(not(target_arch = "wasm32"))]
    Vsync,
    #[cfg(not(target_arch = "wasm32"))]
    Scale,
    Gore,
    Lightning,
    Outline,
    Card,
    Keys,
    Leave,
    Back,
}

impl Row {
    fn all(way: Way) -> Vec<Row> {
        let mut rows = vec![
            Row::Zoom,
            #[cfg(not(target_arch = "wasm32"))]
            Row::Vsync,
            #[cfg(not(target_arch = "wasm32"))]
            Row::Scale,
            Row::Gore,
            Row::Lightning,
            Row::Outline,
            Row::Card,
            Row::Keys,
        ];
        if way != Way::Choosing {
            rows.push(Row::Leave);
        }
        rows.push(Row::Back);
        rows
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    By(i32),
    To(u32),
    Flip,
}

/// What has the keyboard, and what was asked of a row this frame.
#[derive(Resource, Debug, Default)]
pub struct Sheet {
    focus: usize,
    asked: Vec<(Row, Change)>,
    /// Pressed once: an offline world is gone once left.
    sure: bool,
    left: bool,
}

impl Sheet {
    /// The row the keyboard is on, by name, for `dev`'s runs.
    pub fn focused(&self, way: Way) -> String {
        let rows = Row::all(way);
        format!("{:?}", rows[self.focus.min(rows.len() - 1)])
    }
}

#[derive(Component)]
struct SheetRoot;

#[derive(Component)]
struct Segment(u32);

#[derive(Component)]
struct Step(i32);

#[derive(Component)]
struct Switch(Row);

#[derive(Component)]
struct Knob;

#[derive(Component)]
struct Value(Row);

#[derive(Component)]
pub(super) struct SheetPanel;

#[derive(Component)]
struct LeaveWords;

pub struct OptionsPlugin;

impl Plugin for OptionsPlugin {
    fn build(&self, app: &mut App) {
        let escape = escape.after(InputSystems);
        // After the menus that answer Escape first and clear it.
        #[cfg(feature = "net")]
        let escape = escape.after(super::interact::keys);
        app.init_resource::<Showing>()
            .init_resource::<Sheet>()
            .insert_resource(WarCues::asked())
            .add_systems(Startup, raise)
            .add_observer(shut)
            .add_systems(PreUpdate, (escape, steer, hush).chain())
            .add_systems(Update, (aim, press, show, paint).chain());
        #[cfg(not(target_arch = "wasm32"))]
        app.insert_resource(Scale(crate::settings::scale()));
        #[cfg(not(test))]
        app.add_systems(Update, leave.after(press));
    }
}

/// Escape shuts the options, or opens them over the world when nothing else
/// would take it: asked ahead of every other reader this frame, of what they
/// will see, so each still gets the Escape it would have had.
pub(crate) fn escape(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut showing: ResMut<Showing>,
    way: Option<Res<State<Way>>>,
    typing: Res<Typing>,
    open: Res<Open>,
    map: Option<Res<super::map::WorldMap>>,
    bench: Option<Res<super::craft::Bench>>,
    lock: Option<Res<super::thievery::Playing>>,
) {
    if !keys.just_pressed(KeyCode::Escape) {
        return;
    }
    if showing.0 {
        showing.0 = false;
        keys.clear_just_pressed(KeyCode::Escape);
        return;
    }
    let playing = way.is_some_and(|way| *way.get() != Way::Choosing);
    let taken = typing.0
        || open.any()
        || map.is_some_and(|map| map.open)
        || bench.is_some_and(|bench| bench.is_open())
        || lock.is_some_and(|lock| lock.is_playing());
    if playing && !taken {
        showing.0 = true;
        keys.clear_just_pressed(KeyCode::Escape);
    }
}

/// Up and down walk the rows, left and right change one, Enter or Space
/// flips one or takes Back.
fn steer(
    keys: Res<ButtonInput<KeyCode>>,
    showing: Res<Showing>,
    way: Res<State<Way>>,
    page: Option<Res<super::rebind::Page>>,
    mut sheet: ResMut<Sheet>,
) {
    if !showing.0 || page.is_some_and(|page| page.up) {
        return;
    }
    let rows = Row::all(*way.get());
    let up = keys.any_just_pressed([KeyCode::ArrowUp, KeyCode::KeyW]);
    let down = keys.any_just_pressed([KeyCode::ArrowDown, KeyCode::KeyS]);
    if up != down {
        sheet.focus = match up {
            true => (sheet.focus + rows.len() - 1) % rows.len(),
            false => (sheet.focus + 1) % rows.len(),
        };
    }
    let row = rows[sheet.focus.min(rows.len() - 1)];
    let less = keys.any_just_pressed([KeyCode::ArrowLeft, KeyCode::KeyA]);
    let more = keys.any_just_pressed([KeyCode::ArrowRight, KeyCode::KeyD]);
    let take = keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space]);
    let change = match row {
        Row::Zoom if less != more => Some(Change::By(if more { 1 } else { -1 })),
        Row::Zoom | Row::Keys | Row::Leave | Row::Back => take.then_some(Change::Flip),
        _ => (less || more || take).then_some(Change::Flip),
    };
    if let Some(change) = change {
        sheet.asked.push((row, change));
    }
}

/// Released the way `Typing` releases them, so a key held as the options
/// opened does not walk on under them, and nothing is left held after.
pub(crate) fn hush(
    showing: Res<Showing>,
    way: Option<Res<State<Way>>>,
    war: Option<Res<crate::front::WarSim>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
) {
    if !covered(Some(&showing), way.as_deref()) && war.is_none() {
        return;
    }
    if keys.get_pressed().next().is_some() || keys.get_just_released().next().is_some() {
        keys.reset_all();
    }
    if mouse.get_pressed().next().is_some() || mouse.get_just_released().next().is_some() {
        mouse.reset_all();
    }
}

fn shut(
    shut: On<super::shut::Shut>,
    sheets: Query<(), With<SheetPanel>>,
    mut showing: ResMut<Showing>,
) {
    if sheets.contains(shut.entity) {
        showing.0 = false;
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// Drawn by the menu's camera, which is over play's interface and the menu
/// alike, once it exists.
fn aim(
    sheets: Query<Entity, (With<SheetRoot>, Without<UiTargetCamera>)>,
    cameras: Query<Entity, With<MenuCamera>>,
    mut commands: Commands,
) {
    let Ok(camera) = cameras.single() else {
        return;
    };
    for sheet in &sheets {
        commands.entity(sheet).insert(UiTargetCamera(camera));
    }
}

fn press(
    rows: Query<(&Pointed, &Row), Changed<Pointed>>,
    segments: Query<(&Pointed, &Segment), Changed<Pointed>>,
    steps: Query<(&Pointed, &Step), Changed<Pointed>>,
    switches: Query<(&Pointed, &Switch), Changed<Pointed>>,
    way: Res<State<Way>>,
    mut sheet: ResMut<Sheet>,
    mut showing: ResMut<Showing>,
    mut zoom: ResMut<PixelZoom>,
    mut gore: ResMut<Gore>,
    mut lightning: ResMut<crate::iso::weather::Lightning>,
    mut cues: ResMut<WarCues>,
    mut page: Option<ResMut<super::rebind::Page>>,
    #[cfg(not(target_arch = "wasm32"))] mut windows: Query<&mut Window, With<PrimaryWindow>>,
    #[cfg(not(target_arch = "wasm32"))] mut scale: ResMut<Scale>,
) {
    let order = Row::all(*way.get());
    for (pointed, row) in &rows {
        let at = order.iter().position(|listed| listed == row).unwrap_or(0);
        #[cfg(not(target_arch = "wasm32"))]
        let whole = matches!(row, Row::Back | Row::Leave | Row::Keys | Row::Scale);
        #[cfg(target_arch = "wasm32")]
        let whole = matches!(row, Row::Back | Row::Leave | Row::Keys);
        match pointed {
            Pointed::Hovered if sheet.focus != at => sheet.focus = at,
            Pointed::Pressed if whole => {
                sheet.focus = at;
                sheet.asked.push((*row, Change::Flip));
            }
            _ => {}
        }
    }
    for (pointed, segment) in &segments {
        if *pointed == Pointed::Pressed {
            sheet.asked.push((Row::Zoom, Change::To(segment.0)));
        }
    }
    for (pointed, step) in &steps {
        if *pointed == Pointed::Pressed {
            sheet.asked.push((Row::Zoom, Change::By(step.0)));
        }
    }
    for (pointed, switch) in &switches {
        if *pointed == Pointed::Pressed {
            sheet.asked.push((switch.0, Change::Flip));
        }
    }
    if sheet.sure && order.get(sheet.focus) != Some(&Row::Leave) {
        sheet.sure = false;
    }
    if sheet.asked.is_empty() {
        return;
    }
    for (row, change) in std::mem::take(&mut sheet.asked) {
        if !showing.0 {
            continue;
        }
        match (row, change) {
            (Row::Zoom, Change::By(by)) => {
                let level = zoom.level.saturating_add_signed(by);
                set_zoom(&mut zoom, level);
            }
            (Row::Zoom, Change::To(level)) => set_zoom(&mut zoom, level),
            (Row::Zoom, Change::Flip) => {}
            (Row::Gore, _) => {
                gore.0 = !gore.0;
                crate::settings::keep("gore", on_off(gore.0));
            }
            (Row::Lightning, _) => {
                lightning.0 = !lightning.0;
                crate::settings::keep("lightning", on_off(lightning.0));
            }
            (Row::Outline, _) => {
                cues.outline = !cues.outline;
                crate::settings::keep("war_outline", on_off(cues.outline));
            }
            (Row::Card, _) => {
                cues.card_on_hover = !cues.card_on_hover;
                crate::settings::keep("war_card", on_off(cues.card_on_hover));
            }
            #[cfg(not(target_arch = "wasm32"))]
            (Row::Vsync, _) => {
                let Ok(mut window) = windows.single_mut() else {
                    continue;
                };
                let on = window.present_mode == PresentMode::AutoNoVsync;
                window.present_mode = match on {
                    true => PresentMode::AutoVsync,
                    false => PresentMode::AutoNoVsync,
                };
                crate::settings::keep("vsync", on_off(on));
            }
            #[cfg(not(target_arch = "wasm32"))]
            (Row::Scale, _) => {
                scale.0 = next_scale(scale.0);
                if let Ok(mut window) = windows.single_mut() {
                    window.resolution.set_scale_factor_override(scale.0);
                }
                let kept = scale
                    .0
                    .map_or_else(|| "screen".to_owned(), |to| to.to_string());
                crate::settings::keep("scale", &kept);
            }
            (Row::Keys, _) => {
                if let Some(page) = &mut page {
                    **page = super::rebind::Page::open();
                }
            }
            (Row::Leave, _) if sheet.sure => sheet.left = true,
            (Row::Leave, _) => sheet.sure = true,
            (Row::Back, _) => showing.0 = false,
        }
    }
}

/// Back to the menu in this process: each plugin takes down what its session
/// raised (`front::on_leaving`). A page has no menu of its own, so it is told,
/// and a run that never raised one starts again as it was started.
#[cfg(not(test))]
fn leave(
    mut sheet: ResMut<Sheet>,
    mut showing: ResMut<Showing>,
    mut next: ResMut<NextState<Way>>,
    mut quit: MessageWriter<AppExit>,
) {
    if !std::mem::take(&mut sheet.left) {
        return;
    }
    if crate::front::returns_to_menu() {
        showing.0 = false;
        next.set(Way::Choosing);
        #[cfg(target_arch = "wasm32")]
        crate::page::tell("menu");
        return;
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = &mut quit;
        crate::page::tell("leave");
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let again = std::env::current_exe().and_then(|game| {
            std::process::Command::new(game)
                .args(std::env::args_os().skip(1))
                .spawn()
        });
        match again {
            Ok(_) => {
                quit.write(AppExit::Success);
            }
            Err(fault) => warn!("could not start again for the menu: {fault}"),
        }
    }
}

fn set_zoom(zoom: &mut PixelZoom, level: u32) {
    let level = level.clamp(MIN_ZOOM, MAX_ZOOM);
    if level != zoom.level {
        zoom.level = level;
        crate::settings::keep("zoom", &level.to_string());
    }
}

fn show(
    showing: Res<Showing>,
    way: Res<State<Way>>,
    mut sheet: ResMut<Sheet>,
    mut roots: Query<&mut Node, With<SheetRoot>>,
    mut rows: Query<(&Row, &mut Node), Without<SheetRoot>>,
) {
    if !showing.is_changed() {
        return;
    }
    if showing.0 {
        sheet.focus = 0;
        sheet.sure = false;
    }
    let listed = Row::all(*way.get());
    for (row, mut node) in &mut rows {
        let want = match listed.contains(row) {
            true => Display::Flex,
            false => Display::None,
        };
        if node.display != want {
            node.display = want;
        }
    }
    let display = match showing.0 {
        true => Display::Flex,
        false => Display::None,
    };
    for mut root in &mut roots {
        if root.display != display {
            root.display = display;
        }
    }
}

/// Only while up, and compared first: the zoom eases every frame it moves.
fn paint(
    showing: Res<Showing>,
    way: Res<State<Way>>,
    sheet: Res<Sheet>,
    zoom: Res<PixelZoom>,
    gore: Res<Gore>,
    lightning: Res<crate::iso::weather::Lightning>,
    cues: Res<WarCues>,
    i18n: Res<I18n>,
    keeping: Option<Res<crate::front::Keeping>>,
    #[cfg(not(target_arch = "wasm32"))] windows: Query<&Window, With<PrimaryWindow>>,
    #[cfg(not(target_arch = "wasm32"))] scale: Res<Scale>,
    mut rows: Query<(&Row, &mut BackgroundColor, &mut BorderColor)>,
    mut segments: Query<(&Segment, &mut BackgroundColor), Without<Row>>,
    mut switches: Query<
        (&Switch, &mut BackgroundColor, &mut Node),
        (Without<Row>, Without<Segment>),
    >,
    mut values: Query<(&Value, &mut Text), Without<LeaveWords>>,
    mut leave_words: Query<&mut Text, With<LeaveWords>>,
) {
    if !showing.0 {
        return;
    }
    let on = |row: Row| match row {
        Row::Gore => gore.0,
        Row::Lightning => lightning.0,
        Row::Outline => cues.outline,
        Row::Card => cues.card_on_hover,
        #[cfg(not(target_arch = "wasm32"))]
        Row::Vsync => windows
            .single()
            .is_ok_and(|window| window.present_mode != PresentMode::AutoNoVsync),
        _ => false,
    };
    let order = Row::all(*way.get());
    for (row, mut fill, mut edge) in &mut rows {
        let focused = order.get(sheet.focus) == Some(row);
        let (want_fill, want_edge) = match focused {
            true => (theme::PLATE_FOCUS, theme::BRASS),
            false => (Color::NONE, Color::NONE),
        };
        fill.set_if_neq(BackgroundColor(want_fill));
        let want_edge = BorderColor::all(want_edge);
        if *edge != want_edge {
            *edge = want_edge;
        }
    }
    for (segment, mut fill) in &mut segments {
        let want = match segment.0 <= zoom.level {
            true => theme::BRASS,
            false => theme::PLATE_EDGE,
        };
        fill.set_if_neq(BackgroundColor(want));
    }
    for (switch, mut fill, mut node) in &mut switches {
        let lit = on(switch.0);
        fill.set_if_neq(BackgroundColor(match lit {
            true => theme::BRASS_DIM,
            false => theme::PLATE_EDGE,
        }));
        let side = match lit {
            true => JustifyContent::FlexEnd,
            false => JustifyContent::FlexStart,
        };
        if node.justify_content != side {
            node.justify_content = side;
        }
    }
    for (value, mut text) in &mut values {
        let said = match value.0 {
            Row::Zoom => zoom.level.to_string(),
            #[cfg(not(target_arch = "wasm32"))]
            Row::Scale => scale.0.map_or_else(
                || i18n.get(options::SCALE_AUTO).to_string(),
                |scale| format!("{scale}x"),
            ),
            row => i18n
                .get(match on(row) {
                    true => options::ON,
                    false => options::OFF,
                })
                .to_string(),
        };
        if text.0 != said {
            text.0 = said;
        }
    }
    let said = i18n.get(match sheet.sure {
        true => leave_sure(*way.get(), keeping.is_some()),
        false => options::LEAVE,
    });
    for mut text in &mut leave_words {
        if text.0 != said {
            text.0 = said.to_string();
        }
    }
}

/// A world somebody else runs keeps itself; one hosted here, only where it
/// was opened in a slot. A browser cannot keep one, and a signed-in player
/// there has the realm, which can.
fn leave_sure(way: Way, keeping: bool) -> &'static str {
    match way {
        Way::Realm | Way::Lobby => options::LEAVE_SURE,
        _ if keeping => options::LEAVE_SURE,
        _ if cfg!(target_arch = "wasm32") => options::LEAVE_UNSAVED_REALM,
        _ => options::LEAVE_UNSAVED,
    }
}

pub(super) fn text(words: impl Into<String>, size: f32, colour: Color) -> impl Bundle {
    (
        Text::new(words.into()),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(colour),
    )
}

pub(super) fn title(words: impl Into<String>, size: f32, colour: Color) -> impl Bundle {
    (
        Text::new(words.into()),
        theme::display(size),
        TextColor(colour),
    )
}

const LABEL_WIDTH: f32 = 150.0;

fn row_node() -> Node {
    Node {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: Val::Px(10.0),
        min_height: Val::Px(38.0),
        padding: UiRect::axes(Val::Px(12.0), Val::Px(6.0)),
        border: UiRect::all(Val::Px(1.0)),
        border_radius: BorderRadius::all(Val::Px(3.0)),
        ..default()
    }
}

fn label(words: &str) -> impl Bundle {
    (
        text(words, 15.0, theme::PARCHMENT),
        Node {
            width: Val::Px(LABEL_WIDTH),
            ..default()
        },
    )
}

fn heading(words: &str) -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(4.0),
            margin: UiRect::new(Val::Px(12.0), Val::Px(12.0), Val::Px(10.0), Val::Px(2.0)),
            ..default()
        },
        children![
            title(words.to_uppercase(), 12.0, theme::BRASS),
            (
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(1.0),
                    ..default()
                },
                BackgroundColor(theme::BRASS_DIM),
            ),
        ],
    )
}

fn small_button(step: i32, words: &str) -> impl Bundle {
    (
        Step(step),
        Pressable,
        super::start::Lit,
        Node {
            width: Val::Px(24.0),
            height: Val::Px(24.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(2.0)),
            ..default()
        },
        BackgroundColor(theme::PLATE_REST),
        BorderColor::all(theme::BRASS_DIM),
        children![text(words, 14.0, theme::PARCHMENT)],
    )
}

fn switch(row: Row) -> impl Bundle {
    (
        Switch(row),
        Pressable,
        Node {
            width: Val::Px(46.0),
            height: Val::Px(22.0),
            padding: UiRect::all(Val::Px(3.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(11.0)),
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(theme::PLATE_EDGE),
        BorderColor::all(theme::BRASS_DIM),
        children![(
            Knob,
            Node {
                width: Val::Px(14.0),
                height: Val::Px(14.0),
                border_radius: BorderRadius::all(Val::Px(7.0)),
                ..default()
            },
            BackgroundColor(theme::PARCHMENT),
        )],
    )
}

pub(super) fn raise(mut commands: Commands, i18n: Res<I18n>) {
    let body = commands
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            padding: UiRect::new(Val::Px(8.0), Val::Px(8.0), Val::Px(4.0), Val::Px(10.0)),
            ..default()
        })
        .id();

    let view = commands.spawn(heading(i18n.get(options::VIEW))).id();
    let track = commands
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(3.0),
            ..default()
        })
        .id();
    for level in MIN_ZOOM..=MAX_ZOOM {
        let segment = commands
            .spawn((
                Segment(level),
                Pressable,
                Node {
                    width: Val::Px(16.0),
                    height: Val::Px(10.0),
                    border_radius: BorderRadius::all(Val::Px(2.0)),
                    ..default()
                },
                BackgroundColor(theme::PLATE_EDGE),
            ))
            .id();
        commands.entity(track).add_child(segment);
    }
    let zoom = commands
        .spawn((
            Row::Zoom,
            Pressable,
            row_node(),
            BackgroundColor(Color::NONE),
        ))
        .id();
    let less = commands.spawn(small_button(-1, "-")).id();
    let more = commands.spawn(small_button(1, "+")).id();
    let shown = commands
        .spawn((Value(Row::Zoom), text("", 15.0, theme::BRASS)))
        .id();
    let name = commands.spawn(label(i18n.get(options::ZOOM))).id();
    commands
        .entity(zoom)
        .add_children(&[name, less, track, more, shown]);
    commands.entity(body).add_children(&[view, zoom]);

    #[cfg(not(target_arch = "wasm32"))]
    {
        let display = commands.spawn(heading(i18n.get(options::DISPLAY))).id();
        let vsync = commands
            .spawn((
                Row::Vsync,
                Pressable,
                row_node(),
                BackgroundColor(Color::NONE),
                children![
                    label(i18n.get(options::VSYNC)),
                    switch(Row::Vsync),
                    (Value(Row::Vsync), text("", 15.0, theme::BRASS)),
                ],
            ))
            .id();
        let scale = commands
            .spawn((
                Row::Scale,
                Pressable,
                row_node(),
                BackgroundColor(Color::NONE),
                children![
                    label(i18n.get(options::SCALE)),
                    (Value(Row::Scale), text("", 15.0, theme::BRASS)),
                ],
            ))
            .id();
        commands.entity(body).add_children(&[display, vsync, scale]);
    }

    let content = commands.spawn(heading(i18n.get(options::CONTENT))).id();
    let gore = commands
        .spawn((
            Row::Gore,
            Pressable,
            row_node(),
            BackgroundColor(Color::NONE),
            children![
                label(i18n.get(options::GORE)),
                switch(Row::Gore),
                (Value(Row::Gore), text("", 15.0, theme::BRASS)),
            ],
        ))
        .id();
    let lightning = commands
        .spawn((
            Row::Lightning,
            Pressable,
            row_node(),
            BackgroundColor(Color::NONE),
            children![
                label(i18n.get(options::LIGHTNING)),
                switch(Row::Lightning),
                (Value(Row::Lightning), text("", 15.0, theme::BRASS)),
            ],
        ))
        .id();
    let keys = commands
        .spawn((
            Row::Keys,
            Pressable,
            Node {
                margin: UiRect::top(Val::Px(14.0)),
                ..row_node()
            },
            BackgroundColor(Color::NONE),
            children![text(i18n.get(options::KEYS), 15.0, theme::PARCHMENT)],
        ))
        .id();
    let leave = commands
        .spawn((
            Row::Leave,
            Pressable,
            Node {
                margin: UiRect::top(Val::Px(14.0)),
                justify_content: JustifyContent::Center,
                ..row_node()
            },
            BackgroundColor(Color::NONE),
            children![(
                LeaveWords,
                text(i18n.get(options::LEAVE), 15.0, theme::PARCHMENT)
            )],
        ))
        .id();
    let back = commands
        .spawn((
            Row::Back,
            Pressable,
            Node {
                margin: UiRect::top(Val::Px(14.0)),
                justify_content: JustifyContent::Center,
                ..row_node()
            },
            BackgroundColor(Color::NONE),
            children![text(i18n.get(options::BACK), 15.0, theme::PARCHMENT)],
        ))
        .id();
    let steer = commands
        .spawn((
            text(i18n.get(options::STEER), 11.0, theme::STEEL),
            Node {
                margin: UiRect::new(Val::Px(12.0), Val::Px(12.0), Val::Px(8.0), Val::Px(0.0)),
                ..default()
            },
        ))
        .id();
    let war = commands.spawn(heading(i18n.get(options::WAR))).id();
    let toggle = |commands: &mut Commands, row: Row, words: &str| {
        commands
            .spawn((
                row,
                Pressable,
                row_node(),
                BackgroundColor(Color::NONE),
                children![
                    label(words),
                    switch(row),
                    (Value(row), text("", 15.0, theme::BRASS)),
                ],
            ))
            .id()
    };
    let outline = toggle(&mut commands, Row::Outline, i18n.get(options::WAR_OUTLINE));
    let card = toggle(&mut commands, Row::Card, i18n.get(options::WAR_CARD));
    commands.entity(body).add_children(&[
        content, gore, lightning, war, outline, card, keys, leave, back, steer,
    ]);

    let panel = commands
        .spawn((
            SheetPanel,
            super::shut::Shuttable,
            Node {
                width: Val::Px(400.0),
                flex_direction: FlexDirection::Column,
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(theme::INK_DEEP),
            BorderColor::all(theme::BRASS_DIM),
            Outline {
                width: Val::Px(1.0),
                offset: Val::Px(3.0),
                color: theme::BRASS_DIM.with_alpha(0.5),
            },
            children![(
                Node {
                    padding: UiRect::new(Val::Px(20.0), Val::Px(20.0), Val::Px(14.0), Val::Px(4.0)),
                    ..default()
                },
                children![(
                    title(i18n.get(options::TITLE), 26.0, theme::BRASS),
                    TextShadow {
                        offset: Vec2::splat(2.0),
                        color: theme::SHADOW,
                    },
                )],
            )],
        ))
        .add_child(body)
        .id();

    commands
        .spawn((
            SheetRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                display: Display::None,
                ..default()
            },
            BackgroundColor(theme::SCRIM.with_alpha(0.85)),
            GlobalZIndex(theme::OPTIONS_LAYER),
            Pickable::default(),
        ))
        .add_child(panel);
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::ui) fn game(way: Way) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .insert_resource(crate::i18n::english())
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<Typing>()
            .init_resource::<Open>()
            .init_resource::<PixelZoom>()
            .insert_resource(Gore(true))
            .insert_resource(crate::iso::weather::Lightning(true))
            .init_resource::<crate::input::Touched>()
            .init_resource::<crate::input::Bindings>()
            .insert_state(way)
            .add_plugins((
                OptionsPlugin,
                super::super::rebind::RebindPlugin,
                super::super::shut::ShutPlugin,
            ));
        // On this thread, where `settings` keeps what a test picks.
        for (_, schedule) in app.world_mut().resource_mut::<Schedules>().iter_mut() {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        }
        app.update();
        app
    }

    fn key(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
        app.update();
    }

    fn showing(app: &App) -> bool {
        app.world().resource::<Showing>().0
    }

    fn sheet_shown(app: &mut App) -> bool {
        let mut sheets = app.world_mut().query_filtered::<&Node, With<SheetRoot>>();
        sheets
            .single(app.world())
            .is_ok_and(|node| node.display != Display::None)
    }

    #[test]
    fn escape_opens_the_options_over_the_world_and_shuts_them_again() {
        let mut app = game(Way::Alone);
        assert!(!sheet_shown(&mut app));

        key(&mut app, KeyCode::Escape);
        assert!(showing(&app));
        assert!(sheet_shown(&mut app));
        assert_eq!(
            *app.world().resource::<State<Way>>().get(),
            Way::Alone,
            "the options changed how the game is played"
        );

        key(&mut app, KeyCode::Escape);
        assert!(!showing(&app));
        assert!(!sheet_shown(&mut app));
    }

    #[test]
    fn escape_is_left_to_an_open_window() {
        let mut app = game(Way::Realm);
        app.world_mut()
            .resource_mut::<Open>()
            .toggle(super::super::Panel::Bag);
        key(&mut app, KeyCode::Escape);
        assert!(!showing(&app));
    }

    #[test]
    fn escape_on_the_menu_opens_nothing() {
        let mut app = game(Way::Choosing);
        key(&mut app, KeyCode::Escape);
        assert!(!showing(&app));
    }

    fn press(app: &mut App, row: Row) {
        let world = app.world_mut();
        let mut rows = world.query::<(Entity, &Row)>();
        let piece = rows
            .iter(world)
            .find(|(_, listed)| **listed == row)
            .map(|(piece, _)| piece)
            .expect("the row is on the sheet");
        world.entity_mut(piece).insert(Pointed::Pressed);
        app.update();
        app.world_mut().entity_mut(piece).insert(Pointed::None);
        app.update();
    }

    #[test]
    fn back_returns_to_the_menu_it_came_from() {
        let mut app = game(Way::Choosing);
        app.world_mut().resource_mut::<Showing>().0 = true;
        app.update();
        assert!(sheet_shown(&mut app));

        press(&mut app, Row::Back);
        assert!(!showing(&app));
        assert!(!sheet_shown(&mut app));
        assert_eq!(*app.world().resource::<State<Way>>().get(), Way::Choosing);
    }

    #[test]
    fn leaving_takes_a_second_press_and_only_over_a_world() {
        assert!(!Row::all(Way::Choosing).contains(&Row::Leave));

        let mut app = game(Way::Alone);
        app.world_mut().resource_mut::<Showing>().0 = true;
        app.update();
        press(&mut app, Row::Leave);
        assert!(app.world().resource::<Sheet>().sure);
        assert!(!app.world().resource::<Sheet>().left);
        press(&mut app, Row::Leave);
        assert!(app.world().resource::<Sheet>().left);
    }

    fn leave_words(app: &mut App) -> String {
        let world = app.world_mut();
        world
            .query_filtered::<&Text, With<LeaveWords>>()
            .single(world)
            .expect("the sheet says how to leave")
            .0
            .clone()
    }

    #[test]
    fn the_second_press_says_whether_the_world_is_kept() {
        for (keeping, key) in [(true, options::LEAVE_SURE), (false, options::LEAVE_UNSAVED)] {
            let mut app = game(Way::Alone);
            if keeping {
                app.insert_resource(crate::front::Keeping);
            }
            app.world_mut().resource_mut::<Showing>().0 = true;
            app.update();
            let words = |key| app.world().resource::<I18n>().get(key).to_string();
            let (asks, sure) = (words(options::LEAVE), words(key));
            assert_eq!(leave_words(&mut app), asks);

            press(&mut app, Row::Leave);
            assert_eq!(leave_words(&mut app), sure, "keeping: {keeping}");
        }
    }

    #[test]
    fn a_world_somebody_else_runs_is_always_saved() {
        for way in [Way::Realm, Way::Lobby] {
            for keeping in [true, false] {
                assert_eq!(leave_sure(way, keeping), options::LEAVE_SURE, "{way:?}");
            }
        }
    }

    #[test]
    fn walking_off_leave_takes_the_first_press_back() {
        let mut app = game(Way::Alone);
        app.world_mut().resource_mut::<Showing>().0 = true;
        app.update();
        press(&mut app, Row::Leave);
        key(&mut app, KeyCode::ArrowDown);
        app.update();
        assert!(!app.world().resource::<Sheet>().sure);
    }

    #[test]
    fn the_corner_x_shuts_the_options() {
        let mut app = game(Way::Alone);
        app.world_mut().resource_mut::<Showing>().0 = true;
        app.update();
        assert!(sheet_shown(&mut app));

        let world = app.world_mut();
        let close = world
            .query_filtered::<Entity, With<super::super::shut::ShutBox>>()
            .single(world)
            .expect("the sheet has its x");
        world.entity_mut(close).insert(Pointed::Pressed);
        app.update();
        assert!(!showing(&app));
        assert!(!sheet_shown(&mut app));
    }

    #[test]
    fn a_key_held_as_the_options_open_is_let_go_and_input_returns_after() {
        let mut app = game(Way::Alone);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        key(&mut app, KeyCode::Escape);
        assert!(showing(&app));
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW),
            "a key walked on under the options"
        );

        key(&mut app, KeyCode::Escape);
        assert!(!showing(&app));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyD);
        app.update();
        assert!(
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyD),
            "input stayed captured after the options shut"
        );
    }

    fn values(app: &mut App) -> Vec<(Row, String)> {
        let mut shown = app.world_mut().query::<(&Value, &Text)>();
        shown
            .iter(app.world())
            .map(|(value, text)| (value.0, text.0.clone()))
            .collect()
    }

    #[test]
    fn the_keyboard_walks_the_rows_and_changes_them_at_once() {
        let mut app = game(Way::Alone);
        key(&mut app, KeyCode::Escape);
        let was = app.world().resource::<PixelZoom>().level;

        key(&mut app, KeyCode::ArrowRight);
        let now = app.world().resource::<PixelZoom>().level;
        assert_eq!(now, (was + 1).min(MAX_ZOOM));
        assert_eq!(
            crate::settings::asked("zoom").as_deref(),
            Some(now.to_string().as_str())
        );
        key(&mut app, KeyCode::KeyA);
        assert_eq!(app.world().resource::<PixelZoom>().level, was);

        let gore = Row::all(Way::Choosing)
            .iter()
            .position(|row| *row == Row::Gore)
            .unwrap();
        for _ in 0..gore {
            key(&mut app, KeyCode::KeyS);
        }
        key(&mut app, KeyCode::Enter);
        assert!(!app.world().resource::<Gore>().0);
        assert_eq!(crate::settings::asked("gore").as_deref(), Some("off"));
        assert!(values(&mut app).contains(&(Row::Gore, "off".to_string())));

        key(&mut app, KeyCode::ArrowDown);
        key(&mut app, KeyCode::Enter);
        assert!(!app.world().resource::<crate::iso::weather::Lightning>().0);
        assert_eq!(crate::settings::asked("lightning").as_deref(), Some("off"));

        key(&mut app, KeyCode::ArrowDown);
        key(&mut app, KeyCode::Enter);
        assert!(!app.world().resource::<WarCues>().outline);
        assert_eq!(
            crate::settings::asked("war_outline").as_deref(),
            Some("off")
        );

        key(&mut app, KeyCode::ArrowDown);
        key(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<WarCues>().card_on_hover);
        assert_eq!(crate::settings::asked("war_card").as_deref(), Some("on"));

        key(&mut app, KeyCode::ArrowDown);
        key(&mut app, KeyCode::ArrowDown);
        key(&mut app, KeyCode::ArrowDown);
        key(&mut app, KeyCode::Space);
        assert!(!showing(&app), "Back did not take the keyboard's Enter");
    }

    #[test]
    fn a_pointer_over_a_row_takes_the_focus_and_a_segment_sets_the_zoom() {
        let mut app = game(Way::Alone);
        key(&mut app, KeyCode::Escape);
        let world = app.world_mut();
        let mut rows = world.query::<(Entity, &Row)>();
        let gore = rows
            .iter(world)
            .find(|(_, row)| **row == Row::Gore)
            .map(|(piece, _)| piece)
            .unwrap();
        world.entity_mut(gore).insert(Pointed::Hovered);
        app.update();
        let at = Row::all(Way::Choosing)
            .iter()
            .position(|row| *row == Row::Gore)
            .unwrap();
        assert_eq!(app.world().resource::<Sheet>().focus, at);

        let world = app.world_mut();
        let mut segments = world.query::<(Entity, &Segment)>();
        let five = segments
            .iter(world)
            .find(|(_, segment)| segment.0 == 5)
            .map(|(piece, _)| piece)
            .unwrap();
        world.entity_mut(five).insert(Pointed::Pressed);
        app.update();
        assert_eq!(app.world().resource::<PixelZoom>().level, 5);
    }

    #[test]
    fn a_press_on_scale_keeps_the_next_step_for_the_next_launch() {
        let mut app = game(Way::Choosing);
        app.world_mut().resource_mut::<Showing>().0 = true;
        app.update();
        for kept in ["1", "1.5", "2", "screen", "1"] {
            press(&mut app, Row::Scale);
            assert_eq!(crate::settings::asked("scale").as_deref(), Some(kept));
        }
        assert!(values(&mut app).contains(&(Row::Scale, "1x".to_string())));
        assert_eq!(next_scale(Some(0.7)), Some(1.0));
        assert_eq!(next_scale(Some(2.5)), None);
    }

    #[test]
    fn a_press_on_scale_rescales_the_window_at_once() {
        let mut app = game(Way::Choosing);
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        app.world_mut().resource_mut::<Showing>().0 = true;
        app.update();
        let mut seen = Vec::new();
        for _ in 0..4 {
            press(&mut app, Row::Scale);
            let window = app.world().get::<Window>(window).unwrap();
            seen.push(window.resolution.scale_factor_override());
        }
        let mut cycle = vec![Some(1.0), Some(1.5), Some(2.0), None];
        let start = cycle.iter().position(|at| *at == seen[0]).unwrap();
        cycle.rotate_left(start);
        assert_eq!(seen, cycle);
    }

    #[test]
    fn the_keys_row_opens_the_keys_over_the_options() {
        let mut app = game(Way::Alone);
        app.world_mut().resource_mut::<Showing>().0 = true;
        app.update();
        press(&mut app, Row::Keys);
        assert!(app.world().resource::<super::super::rebind::Page>().up);
        let mut panels = app.world_mut().query_filtered::<&Node, With<SheetPanel>>();
        assert_eq!(panels.single(app.world()).unwrap().display, Display::None);
        let focus = app.world().resource::<Sheet>().focus;
        key(&mut app, KeyCode::ArrowDown);
        assert_eq!(app.world().resource::<Sheet>().focus, focus);
    }

    #[test]
    fn every_option_is_worded() {
        let i18n = crate::i18n::english();
        for key in [
            options::TITLE,
            options::ZOOM,
            options::GORE,
            options::LIGHTNING,
            options::VSYNC,
            options::SCALE,
            options::SCALE_AUTO,
            options::ON,
            options::OFF,
            options::BACK,
            options::VIEW,
            options::DISPLAY,
            options::CONTENT,
            options::WAR,
            options::WAR_OUTLINE,
            options::WAR_CARD,
            options::KEYS,
            options::STEER,
        ] {
            assert_ne!(i18n.get(key), key);
        }
    }
}
