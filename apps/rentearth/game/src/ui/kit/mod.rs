//! The game's screen kit: one palette and the pieces a screen is laid out
//! of, so the bag, the drone's case and whatever comes after look alike.
//! Every piece is placed by its own pixels under a screen's root.
//!
//! A screen is laid out for a window 1280 by 720 and drawn larger or smaller
//! as the window is ([`fit`]): its own numbers, and where the pointer is on
//! it ([`pointer`]), stay in that window's pixels. Its windows are dragged by
//! their title and stay where they are put ([`Windows`]), from run to run.
//! `RENTEARTH_UI_SCALE=<k>` sets the size, and `RENTEARTH_UI_STATE=<path>`
//! where the windows' places are kept.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::picking::hover::Hovered;
use bevy::prelude::*;

mod frame;
mod list;
mod motion;
mod reveal;
mod said;

pub use frame::{Framed, frame, frame_at, sliced, sliced_at};
pub use list::{List, list_bar};
pub use motion::{Ease, Held, Leaving, Look, Looks, Tint, hold_still, still};
pub use reveal::{How, Reveal};
pub use said::Said;

pub struct KitPlugin;

impl Plugin for KitPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Windows::load())
            .add_plugins((frame::plugin, motion::plugin, reveal::plugin, said::plugin))
            .add_systems(Startup, load_display);
    }
}

/// Kept so the display face stays loaded; `moon run rentearth:fonts` puts it there.
#[derive(Resource)]
struct DisplayFace(#[allow(dead_code)] Handle<Font>);

fn load_display(mut commands: Commands, assets: Option<Res<AssetServer>>) {
    if let Some(assets) = assets {
        commands.insert_resource(DisplayFace(assets.load("fonts/Rajdhani-SemiBold.ttf")));
    }
}

/// The window a screen is laid out for.
const DRAWN_FOR: Vec2 = Vec2::new(1280.0, 720.0);
/// How small and how large a screen is drawn.
const SCALES: (f32, f32) = (0.75, 2.5);

/// How much larger than laid out the screens are drawn, as an f32's bits.
static SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000);

pub fn scale() -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed))
}

/// The scale a window of this size takes; the screens are drawn at it from
/// here on.
pub fn fit(window: &Window) -> f32 {
    static SET: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    let set = SET.get_or_init(|| crate::base::dev::get("RENTEARTH_UI_SCALE")?.parse().ok());
    let k = set
        .unwrap_or_else(|| scale_for(Vec2::new(window.width(), window.height())))
        .clamp(SCALES.0, SCALES.1);
    SCALE.store(k.to_bits(), Ordering::Relaxed);
    k
}

fn scale_for(window: Vec2) -> f32 {
    let room = window / DRAWN_FOR;
    room.x.min(room.y).clamp(SCALES.0, SCALES.1)
}

/// A window's size as the screens are laid out in it.
pub fn room(window: &Window) -> Vec2 {
    Vec2::new(window.width(), window.height()) / scale()
}

/// A point of the window as the screens are laid out.
pub fn laid(at: Vec2) -> Vec2 {
    at / scale()
}

/// Where the pointer is on the screens, or where `RENTEARTH_HOVER=x,y` puts it.
pub fn pointer(window: &Window) -> Option<Vec2> {
    if let Some(at) = crate::base::dev::get("RENTEARTH_HOVER") {
        let (x, y) = at.split_once(',')?;
        return Some(Vec2::new(x.trim().parse().ok()?, y.trim().parse().ok()?));
    }
    window.cursor_position().map(laid)
}

/// A length as it is drawn.
pub fn px(length: f32) -> Val {
    Val::Px(length * scale())
}

/// A node moved to `left`, `top` (and sized `wide`, `high` if given), to
/// whole pixels, and only when that moves it: a touched node is laid out again.
pub fn moved(node: &mut Mut<Node>, left: f32, top: f32, size: Option<Vec2>) {
    let at = |n: f32| Val::Px(n.round());
    let (left, top) = (at(left), at(top));
    let (width, height) = size.map_or((node.width, node.height), |s| (at(s.x), at(s.y)));
    if node.left != left || node.top != top || node.width != width || node.height != height {
        let node = &mut **node;
        (node.left, node.top, node.width, node.height) = (left, top, width, height);
    }
}

pub fn size(font: f32) -> FontSize {
    FontSize::Px(font * scale())
}

/// A screen's panel, and a plate floating over the world.
pub const PANEL: Color = Color::srgba(0.02, 0.03, 0.045, 0.95);
pub const PLATE: Color = Color::srgba(0.02, 0.03, 0.045, 0.8);
pub const EDGE: Color = Color::srgb(0.24, 0.31, 0.37);
pub const CELL_BG: Color = Color::srgba(0.055, 0.075, 0.095, 0.95);
pub const CELL_EDGE: Color = Color::srgba(0.15, 0.19, 0.23, 1.0);
pub const INK: Color = Color::srgb(0.92, 0.95, 0.97);
pub const FAINT: Color = Color::srgb(0.6, 0.67, 0.73);
pub const WARN: Color = Color::srgb(1.0, 0.38, 0.33);
/// What a screen reads live: the HUD's lines and marks.
pub const LIVE: Color = Color::srgb(0.66, 0.9, 1.0);
pub const FAINT_LIVE: Color = Color::srgba(0.66, 0.9, 1.0, 0.45);
/// Under words and lines over the world, so a bright sky does not take them.
pub const SHADE: Color = Color::srgba(0.0, 0.015, 0.03, 0.8);
/// What is lit, and what a screen picks out.
pub const ACCENT: Color = Color::srgb(1.0, 0.55, 0.15);
pub const GLOW: Color = Color::srgba(1.0, 0.55, 0.15, 0.35);

/// A panel's padding, the room its title takes, and its x's size.
pub const PAD: f32 = 18.0;
pub const TITLE: f32 = 36.0;
/// The room a row of tabs takes under a title.
pub const TABS: f32 = 34.0;
const CLOSE: f32 = 24.0;

pub fn block(x: f32, y: f32, w: f32, h: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(x),
        top: px(y),
        width: px(w),
        height: px(h),
        ..default()
    }
}

/// The kit's own face, then those the story loads for scripts it has no
/// letter of, found by their family.
pub fn faces() -> FontSource {
    FontSource::List(vec![
        FontSource::default(),
        FontSource::Family("Noto Sans Devanagari".into()),
        FontSource::Family("Noto Sans JP".into()),
    ])
}

/// Titles' and buttons' face, falling through to the kit's own.
pub fn display() -> FontSource {
    let FontSource::List(mut faces) = faces() else {
        unreachable!("the kit's faces are a list")
    };
    faces.insert(0, FontSource::Family("Rajdhani".into()));
    FontSource::List(faces)
}

/// Words in the display face.
pub fn heading(words: &str, size: f32, colour: Color) -> (Text, TextFont, TextColor) {
    let (text, mut font, colour) = text(words, size, colour);
    font.font = display();
    (text, font, colour)
}

pub fn text(words: &str, size: f32, colour: Color) -> (Text, TextFont, TextColor) {
    (
        Text::new(words),
        TextFont {
            font: faces(),
            font_size: self::size(size),
            ..default()
        },
        TextColor(colour),
    )
}

/// Words in the display face over the world, shaded under, in pixels as
/// given: for plates drawn on the visor, which does its own scaling.
pub fn over(words: &str, size: f32, colour: Color) -> impl Bundle + use<> {
    (
        Text::new(words),
        TextFont {
            font: display(),
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(colour),
        TextShadow {
            offset: Vec2::splat(1.0),
            color: SHADE,
        },
    )
}

/// A dark that fades out along `angle` from `from` of its length to its end.
pub fn scrim(colour: Color, angle: f32, from: f32) -> BackgroundGradient {
    let clear = colour.with_alpha(0.0);
    BackgroundGradient::from(LinearGradient::new(
        angle,
        vec![
            ColorStop::new(colour, Val::Percent(from * 100.0)),
            ColorStop::new(clear, Val::Percent(100.0)),
        ],
    ))
}

/// A dark that fades out to both sides of its middle.
pub fn band(colour: Color) -> BackgroundGradient {
    let clear = colour.with_alpha(0.0);
    BackgroundGradient::from(LinearGradient::new(
        LinearGradient::TO_RIGHT,
        vec![
            ColorStop::new(clear, Val::Percent(0.0)),
            ColorStop::new(colour, Val::Percent(30.0)),
            ColorStop::new(colour, Val::Percent(70.0)),
            ColorStop::new(clear, Val::Percent(100.0)),
        ],
    ))
}

/// A key as it is capped, and what it does beside it, `k` times its size.
pub fn key(commands: &mut Commands, root: Entity, (cap, does): (Said, Said), k: f32) -> Entity {
    let px = |n: f32| Val::Px(n * k);
    let row = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(6.0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    let face = commands
        .spawn((
            Node {
                padding: UiRect::axes(px(5.0), px(0.0)),
                min_width: px(20.0),
                justify_content: JustifyContent::Center,
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(px(3.0)),
                ..default()
            },
            BackgroundColor(SHADE),
            BorderColor::all(FAINT.with_alpha(0.6)),
            Pickable::IGNORE,
            ChildOf(row),
        ))
        .id();
    for (said, colour, on) in [(cap, INK, face), (does, FAINT, row)] {
        commands.spawn((
            over("", 13.0 * k, colour),
            said,
            Pickable::IGNORE,
            ChildOf(on),
        ));
    }
    row
}

/// A plain box, edged or not.
pub fn put(
    commands: &mut Commands,
    root: Entity,
    bundle: (Node, BackgroundColor),
    edge: Option<BorderColor>,
) -> Entity {
    let mut e = commands.spawn((bundle.0, bundle.1, ChildOf(root)));
    if let Some(border) = edge {
        e.insert(border);
    }
    e.id()
}

/// Words on one line, `wide` across.
pub fn line(commands: &mut Commands, root: Entity, at: Vec2, wide: f32, words: (&str, f32, Color)) {
    commands.spawn((
        block(at.x, at.y, wide, words.1 + 4.0),
        text(words.0, words.1, words.2),
        ChildOf(root),
    ));
}

/// Words wrapped within `rect`, and cut off past its foot.
pub fn words(commands: &mut Commands, root: Entity, rect: Rect, words: (&str, f32, Color)) {
    let mut node = block(rect.min.x, rect.min.y, rect.width(), rect.height());
    node.overflow = Overflow::clip();
    commands.spawn((node, text(words.0, words.1, words.2), ChildOf(root)));
}

/// A screen's panel: its frame, its title underlined, and the x that shuts it.
pub fn panel(commands: &mut Commands, root: Entity, rect: Rect, title: &str) {
    let node = block(rect.min.x, rect.min.y, rect.width(), rect.height());
    let body = commands.spawn((node, ChildOf(root))).id();
    frame(commands, body, Framed::new(PANEL, EDGE));
    let at = rect.min + Vec2::new(PAD, PAD - 6.0);
    let wide = rect.width() - PAD * 2.0 - CLOSE;
    commands.spawn((
        block(at.x, at.y, wide, 28.0),
        heading(title, 24.0, INK),
        ChildOf(root),
    ));
    let under = at + Vec2::new(0.0, 28.0);
    put(
        commands,
        root,
        (block(under.x, under.y, 56.0, 2.0), BackgroundColor(ACCENT)),
        None,
    );
    let x = close(rect);
    button(commands, root, x, "x", FAINT);
}

/// Where a panel's x is: its top right.
pub fn close(panel: Rect) -> Rect {
    let corner = Vec2::new(panel.max.x - PAD - CLOSE + 6.0, panel.min.y + PAD - 6.0);
    Rect::from_corners(corner, corner + Vec2::splat(CLOSE))
}

/// The `nth` of a panel's `of` tabs, in a row under its title.
pub fn tab(panel: Rect, nth: usize, of: usize) -> Rect {
    let wide = (panel.width() - PAD * 2.0) / of.max(1) as f32;
    let corner = panel.min + Vec2::new(PAD + wide * nth as f32, PAD + TITLE - 4.0);
    Rect::from_corners(corner, corner + Vec2::new(wide - 4.0, TABS - 8.0))
}

/// A panel's tabs, the one shown lit.
pub fn tabs(commands: &mut Commands, root: Entity, panel: Rect, names: &[&str], shown: usize) {
    for (nth, name) in names.iter().enumerate() {
        let rect = tab(panel, nth, names.len());
        let (fill, edge, ink) = match nth == shown {
            true => (CELL_BG, ACCENT, INK),
            false => (Color::NONE, CELL_EDGE, FAINT),
        };
        let mut node = block(rect.min.x, rect.min.y, rect.width(), rect.height());
        node.justify_content = JustifyContent::Center;
        node.align_items = AlignItems::Center;
        let face = commands.spawn((node, ChildOf(root))).id();
        frame(commands, face, Framed::new(fill, edge));
        commands.spawn((heading(name, 14.0, ink), ChildOf(face)));
    }
}

/// The part of a panel it is dragged by: its title's bar, short of its x.
pub fn bar(panel: Rect) -> Rect {
    Rect::new(
        panel.min.x,
        panel.min.y,
        close(panel).min.x - 4.0,
        panel.min.y + PAD + TITLE - 8.0,
    )
}

/// Where each window was last put, by its name, and the one being dragged
/// with where on it it is held. Kept in a file, if it has one.
#[derive(Resource, Default)]
pub struct Windows {
    at: HashMap<String, Vec2>,
    held: Option<(String, Vec2)>,
    file: Option<PathBuf>,
}

impl Windows {
    /// Read from where they are kept: `RENTEARTH_UI_STATE`, or the user's
    /// own configuration.
    pub fn load() -> Self {
        let file = crate::base::dev::get("RENTEARTH_UI_STATE")
            .map(PathBuf::from)
            .or_else(|| Some(dirs::config_dir()?.join("rentearth/windows.json")));
        Self::kept(file)
    }

    fn kept(file: Option<PathBuf>) -> Self {
        let at = file
            .as_ref()
            .and_then(|file| crate::base::kept::open_json::<HashMap<String, [f32; 2]>>(file).held())
            .unwrap_or_default();
        Self {
            at: at.into_iter().map(|(name, at)| (name, at.into())).collect(),
            held: None,
            file,
        }
    }

    fn save(&self) {
        let Some(file) = &self.file else {
            return;
        };
        let at: std::collections::BTreeMap<&str, [f32; 2]> = self
            .at
            .iter()
            .map(|(name, at)| (name.as_str(), at.to_array()))
            .collect();
        if let Err(error) = crate::base::kept::write(file, &at) {
            warn!("ui: {} not written: {error}", file.display());
        }
    }

    /// Where a window `size` across stands in `room`: where it was put, or
    /// `home`, and wholly in the room either way.
    pub fn place(&self, name: &str, home: Vec2, size: Vec2, room: Vec2) -> Vec2 {
        let at = self.at.get(name).copied().unwrap_or(home);
        at.min(room - size).max(Vec2::ZERO)
    }

    /// Whether it was ever put anywhere.
    pub fn moved(&self, name: &str) -> bool {
        self.at.contains_key(name)
    }

    /// Taken hold of at `pointer`, its corner being at `corner`.
    pub fn grab(&mut self, name: &str, pointer: Vec2, corner: Vec2) {
        self.held = Some((name.to_owned(), pointer - corner));
    }

    pub fn dragging(&self) -> bool {
        self.held.is_some()
    }

    /// The held window goes where the pointer does.
    pub fn drag(&mut self, pointer: Vec2) {
        if let Some((name, hold)) = &self.held {
            self.at.insert(name.clone(), pointer - *hold);
        }
    }

    /// Let go: it stays there, and that is kept.
    pub fn drop_held(&mut self) {
        if self.held.take().is_some() {
            self.save();
        }
    }

    /// The first of `panels` whose title is under `pointer` taken hold of;
    /// whether one was.
    pub fn take<'a>(
        &mut self,
        panels: impl IntoIterator<Item = (&'a str, Rect)>,
        pointer: Vec2,
    ) -> bool {
        let under = panels
            .into_iter()
            .find(|(_, panel)| bar(*panel).contains(pointer));
        if let Some((name, panel)) = under {
            self.grab(name, pointer, panel.min);
        }
        under.is_some()
    }

    /// The held window goes with the pointer while `holding`, and is let go
    /// once not; whether one was held.
    pub fn follow(&mut self, pointer: Option<Vec2>, holding: bool) -> bool {
        if !self.dragging() {
            return false;
        }
        match (holding, pointer) {
            (true, Some(at)) => self.drag(at),
            (true, None) => {}
            (false, _) => self.drop_held(),
        }
        true
    }
}

/// A button, its words in its middle, its edge lit while the pointer is on it.
pub fn button(commands: &mut Commands, root: Entity, rect: Rect, words: &str, colour: Color) {
    let mut node = block(rect.min.x, rect.min.y, rect.width(), rect.height());
    node.justify_content = JustifyContent::Center;
    node.align_items = AlignItems::Center;
    let face = commands
        .spawn((
            node,
            Ease::shown(),
            Looks::still(Look::default()),
            Hovered::default(),
            ChildOf(root),
        ))
        .id();
    frame(
        commands,
        face,
        Framed::new(CELL_BG, EDGE).lit(CELL_BG, ACCENT, GLOW),
    );
    commands.spawn((
        heading(words, 15.0, colour),
        Pickable::IGNORE,
        ChildOf(face),
    ));
}

/// An empty cell `size` across, for an item to lie in.
pub fn socket(commands: &mut Commands, root: Entity, at: Vec2, size: f32) {
    let mut node = block(at.x + 1.0, at.y + 1.0, size - 2.0, size - 2.0);
    node.border = UiRect::all(px(1.0));
    put(
        commands,
        root,
        (node, BackgroundColor(CELL_BG)),
        Some(BorderColor::all(CELL_EDGE)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_moved_within_its_pixel_is_not_written() {
        let mut world = World::new();
        let node = world.spawn(Node::default()).id();
        let to = |world: &mut World, left: f32, top: f32| {
            world.increment_change_tick();
            moved(&mut world.get_mut::<Node>(node).unwrap(), left, top, None);
            world.entity(node).get_ref::<Node>().unwrap().last_changed()
        };
        let first = to(&mut world, 10.2, 20.0);
        assert_eq!(to(&mut world, 9.8, 20.4), first);
        assert_ne!(to(&mut world, 11.0, 20.0), first);
        assert_eq!(world.get::<Node>(node).unwrap().left, Val::Px(11.0));
    }

    #[test]
    fn a_button_lights_its_edge_under_the_pointer() {
        let mut world = World::new();
        let root = world.spawn(Node::default()).id();
        let rect = Rect::new(0.0, 0.0, 120.0, 32.0);
        let mut queue = bevy::ecs::world::CommandQueue::default();
        button(
            &mut Commands::new(&mut queue, &world),
            root,
            rect,
            "Take",
            INK,
        );
        queue.apply(&mut world);
        let mut faces = world.query_filtered::<Entity, (With<Hovered>, With<Ease>)>();
        let face = faces.single(&world).unwrap();
        let mut tints = world.query::<&Tint>();
        let edge = tints
            .iter(&world)
            .find(|tint| tint.by == face && tint.rest == EDGE);
        assert_eq!(edge.map(|tint| tint.lit), Some(ACCENT));
    }

    #[test]
    fn a_screen_is_drawn_to_its_window() {
        assert_eq!(scale_for(DRAWN_FOR), 1.0);
        assert_eq!(scale_for(Vec2::new(1920.0, 1080.0)), 1.5);
        assert_eq!(
            scale_for(Vec2::new(2560.0, 1080.0)),
            1.5,
            "by its shorter side"
        );
        assert_eq!(scale_for(Vec2::new(640.0, 360.0)), SCALES.0);
    }

    #[test]
    fn a_window_dragged_stays_where_it_is_put_and_is_there_next_time() {
        let file = std::env::temp_dir().join(format!("rentearth-ui-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let (home, size, room) = (Vec2::new(700.0, 60.0), Vec2::new(500.0, 600.0), DRAWN_FOR);
        let mut windows = Windows::kept(Some(file.clone()));
        assert_eq!(windows.place("bag", home, size, room), home);

        windows.grab("bag", Vec2::new(720.0, 70.0), home);
        windows.drag(Vec2::new(320.0, 90.0));
        windows.drop_held();
        assert_eq!(
            windows.place("bag", home, size, room),
            Vec2::new(300.0, 80.0)
        );

        let again = Windows::kept(Some(file.clone()));
        assert_eq!(again.place("bag", home, size, room), Vec2::new(300.0, 80.0));
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_window_put_off_the_screen_is_brought_back_onto_it() {
        let mut windows = Windows::default();
        windows.grab("bag", Vec2::ZERO, Vec2::ZERO);
        windows.drag(Vec2::new(5000.0, -400.0));
        let at = windows.place("bag", Vec2::ZERO, Vec2::new(500.0, 600.0), DRAWN_FOR);
        assert_eq!(at, Vec2::new(780.0, 0.0));
    }

    #[test]
    fn a_window_is_taken_by_its_title_and_follows_until_let_go() {
        let mut windows = Windows::default();
        let bag = Rect::new(100.0, 100.0, 600.0, 700.0);
        let case = Rect::new(700.0, 100.0, 1000.0, 500.0);
        let panels = [("bag", bag), ("case", case)];
        assert!(
            !windows.take(panels, Vec2::new(300.0, 400.0)),
            "not by its body"
        );
        assert!(!windows.take(panels, close(bag).center()), "nor by its x");
        assert!(!windows.follow(Some(Vec2::ZERO), true));

        assert!(windows.take(panels, Vec2::new(720.0, 110.0)));
        assert!(windows.follow(Some(Vec2::new(420.0, 210.0)), true));
        assert!(windows.follow(None, true));
        assert!(windows.follow(None, false));
        assert!(!windows.dragging());
        let at = windows.place("case", case.min, case.size(), DRAWN_FOR);
        assert_eq!(at, Vec2::new(400.0, 200.0));
        assert_eq!(
            windows.place("bag", bag.min, bag.size(), DRAWN_FOR),
            bag.min
        );
    }
}
