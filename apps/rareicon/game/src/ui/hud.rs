//! The player's bars in the corner, and a readout that follows whatever is in
//! focus. Icons are pixel drawings built at startup, not font glyphs or emoji.

use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::image::Image;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::fmt::Write as _;

use rareicon_world::status::Condition;

use crate::GameSet;
use crate::actor::blessing::Shielded;
use crate::actor::camera::MainCamera;
use crate::actor::player::Player;
use crate::actor::vitals::{Energy, Health, Mana, Pool, Rage, Resting, Winded};
use crate::input::Bindings;
use crate::scenery::harvest::{Deed, Focus, MOST_DEEDS, Requested};
use crate::ui::eased;
use crate::ui::theme;
use crate::ui::widget::{plated, shadowed};
use bevy::platform::collections::HashMap;
use rareicon_world::sheet::RAGE_CALM;

/// HUD-only scale: the windows are read standing still, the HUD mid-stride.
/// Scaling the whole interface is `UiScale`'s job.
const SCALE: f32 = 1.35;

const MARGIN: f32 = 10.0 * SCALE;

const BAR_WIDTH: f32 = 116.0 * SCALE;

/// Tall enough for the count drawn inside it (see [`row`]).
const BAR_HEIGHT: f32 = 14.0 * SCALE;

const LABEL_TEXT: f32 = theme::SMALL_TEXT * SCALE;

/// Below the interface's smallest size, allowed because it sits in a fourteen-pixel bar.
const BAR_TEXT: f32 = 10.0 * SCALE;

/// Logical pixels.
const ICON: f32 = 11.0 * SCALE;

const STACK_GAP: f32 = 3.0 * SCALE;
const ICON_GAP: f32 = 5.0 * SCALE;

/// One order everywhere, so the HUD can be glanced at rather than read.
const ORDER: [Vital; 4] = [Vital::Health, Vital::Mana, Vital::Energy, Vital::Rage];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Vital {
    Health,
    Mana,
    Energy,
    Rage,
}

impl Vital {
    /// The genre convention, read by colour before anything else. Health is green,
    /// not red: red is kept for the bar that is alarming when full.
    fn colour(self) -> Color {
        match self {
            Vital::Health => Color::srgb(0.32, 0.76, 0.34),
            Vital::Mana => Color::srgb(0.28, 0.44, 0.82),
            Vital::Energy => Color::srgb(0.92, 0.80, 0.24),
            Vital::Rage => Color::srgb(0.82, 0.24, 0.22),
        }
    }

    fn short(self) -> &'static str {
        match self {
            Vital::Health => "HP",
            Vital::Mana => "MP",
            Vital::Energy => "EP",
            Vital::Rage => "RP",
        }
    }
}

/// Read in one place so the two readouts cannot disagree.
#[derive(Clone, Copy, Default)]
pub struct Vitals {
    pub health: Option<Pool>,
    pub mana: Option<Pool>,
    pub energy: Option<Pool>,
    pub rage: Option<Pool>,
}

impl Vitals {
    fn of(self, which: Vital) -> Option<Pool> {
        match which {
            Vital::Health => self.health,
            Vital::Mana => self.mana,
            Vital::Energy => self.energy,
            Vital::Rage => self.rage,
        }
    }
}

type Bars<'w, 's> = Query<'w, 's, (&'static Fill, &'static mut Node), NoneButFills>;
type Rows<'w, 's> = Query<'w, 's, (&'static Row, &'static mut Node), NoneButRows>;

/// These four `Node` queries never share an entity, but the scheduler cannot
/// prove it from markers and panics at startup, so each excludes the others.
type NoneButFills = (
    Without<Row>,
    Without<Offer>,
    Without<TargetHud>,
    Without<TargetAiling>,
);
type NoneButRows = (
    Without<Fill>,
    Without<Offer>,
    Without<TargetHud>,
    Without<TargetAiling>,
);
type NoneButOffers = (
    With<Offer>,
    Without<Fill>,
    Without<Row>,
    Without<TargetHud>,
    Without<TargetAiling>,
);
type NoneButReadouts = (
    With<TargetHud>,
    Without<Fill>,
    Without<Row>,
    Without<Offer>,
    Without<TargetAiling>,
);

type NoneButAiling = (
    With<TargetAiling>,
    Without<Fill>,
    Without<Row>,
    Without<Offer>,
    Without<TargetHud>,
);
type Counts<'w, 's> = Query<'w, 's, (&'static Amount, &'static mut Text), NoneButCounts>;

/// Same disjointness rule as the `Node` queries above.
type NoneButCounts = (
    Without<TargetName>,
    Without<OfferWords>,
    Without<TargetAilingTime>,
);
type Troughs<'w, 's> =
    Query<'w, 's, (&'static Trough, &'static mut BackgroundColor), Without<Fill>>;

#[derive(SystemParam)]
struct Painter<'w, 's> {
    fills: Bars<'w, 's>,
    rows: Rows<'w, 's>,
    amounts: Counts<'w, 's>,
    troughs: Troughs<'w, 's>,
    kids: Query<'w, 's, &'static Children>,
    down: Local<'s, Vec<Entity>>,
    said: Local<'s, String>,
}

#[derive(SystemParam)]
struct Wording<'w, 's> {
    bound: Res<'w, Bindings>,
    icons: Res<'w, Icons>,
    i18n: Res<'w, kbve_i18n::I18n>,
    name: Query<'w, 's, &'static mut Text, Naming>,
    ailing: Query<'w, 's, &'static mut Node, NoneButAiling>,
    ailing_time: Query<'w, 's, &'static mut Text, With<TargetAilingTime>>,
    line: Query<'w, 's, (&'static Offer, &'static mut Node), NoneButOffers>,
    picture: Query<'w, 's, (&'static OfferIcon, &'static mut ImageNode)>,
    words: Query<
        'w,
        's,
        (
            &'static OfferWords,
            &'static mut Text,
            &'static mut TextColor,
        ),
        Saying,
    >,
    said: Local<'s, String>,
    /// What the offer lines were last written for: unchanged, they are left.
    offered: Local<'s, Option<Offered>>,
}

type Offered = (
    [Option<Deed>; MOST_DEEDS],
    Option<(&'static str, u16)>,
    bool,
    Option<crate::scenery::harvest::Lacking>,
);

/// Disjointness filters for the text queries above.
type Naming = (
    With<TargetName>,
    Without<Amount>,
    Without<OfferWords>,
    Without<TargetAilingTime>,
);
type Saying = (
    With<OfferWords>,
    Without<TargetName>,
    Without<Amount>,
    Without<TargetAilingTime>,
);

type Body = (
    Pools<'static>,
    Option<&'static Winded>,
    Option<&'static Resting>,
);

type Pools<'a> = (
    Option<&'a Health>,
    Option<&'a Mana>,
    Option<&'a Energy>,
    Option<&'a Rage>,
);

/// Filtered disjoint from the other `Node` queries; see [`NoneButFills`].
type Readout<'w, 's> = Query<
    'w,
    's,
    (
        &'static Children,
        &'static ComputedNode,
        &'static mut Node,
        &'static mut Visibility,
        &'static mut Appearing,
    ),
    NoneButReadouts,
>;

#[derive(Resource)]
struct Icons {
    health: Handle<Image>,
    mana: Handle<Image>,
    energy: Handle<Image>,
    leaf: Handle<Image>,
    sack: Handle<Image>,
    axe: Handle<Image>,
    pick: Handle<Image>,
    fang: Handle<Image>,
    arch: Handle<Image>,
    speech: Handle<Image>,
    chair: Handle<Image>,
    wheel: Handle<Image>,
    crate_: Handle<Image>,
    letter: Handle<Image>,
    hook: Handle<Image>,
    skull: Handle<Image>,
    flame: Handle<Image>,
    shield: Handle<Image>,
}

impl Icons {
    fn of(&self, which: Vital) -> Handle<Image> {
        match which {
            Vital::Health => self.health.clone(),
            Vital::Mana => self.mana.clone(),
            Vital::Energy => self.energy.clone(),
            Vital::Rage => self.flame.clone(),
        }
    }

    fn for_deed(&self, deed: Deed) -> Handle<Image> {
        match deed {
            Deed::Harvest => self.leaf.clone(),
            Deed::Collect | Deed::TakeUp | Deed::Buy | Deed::Sell => self.sack.clone(),
            Deed::Chop => self.axe.clone(),
            // The pick stands in for a hoe until there is hoe art.
            Deed::Mine | Deed::Till => self.pick.clone(),
            Deed::Enter | Deed::Board | Deed::Alight => self.arch.clone(),
            Deed::Talk | Deed::Hail => self.speech.clone(),
            Deed::Sit => self.chair.clone(),
            Deed::Hitch | Deed::LetGo => self.wheel.clone(),
            Deed::Open => self.crate_.clone(),
            Deed::Read => self.letter.clone(),
            Deed::Fish => self.hook.clone(),
        }
    }
}

#[derive(Component)]
struct PlayerHud;

#[derive(Component)]
struct TargetHud;

/// Kept across frames: the fade builds on last frame's.
#[derive(Component, Debug, Default)]
struct Appearing {
    /// 0..1, before easing.
    shown: f32,
    on: Option<Entity>,
}

/// When each body was last in a fight: its health taken, or its rage worked
/// up, which a blow dealt does as well as one taken. Read off the pools both
/// ends replicate, so a fight reads the same online as alone.
#[derive(Resource, Default)]
pub(crate) struct Fray {
    last: HashMap<Entity, f32>,
    pools: HashMap<Entity, (u32, u32)>,
}

/// Seconds a fight is still a fight after the last blow: as long as rage
/// holds before it cools, and a little more so the bars do not leave mid-pause.
const FRAY_LINGERS: f32 = RAGE_CALM + 2.0;

impl Fray {
    #[cfg(test)]
    pub(crate) fn saw(&mut self, body: Entity, at: f32) {
        self.last.insert(body, at);
    }

    pub(crate) fn fighting(&self, body: Entity, now: f32) -> bool {
        self.last
            .get(&body)
            .is_some_and(|at| now - at < FRAY_LINGERS)
    }
}

fn watch_the_fray(
    time: Res<Time>,
    mut fray: ResMut<Fray>,
    bodies: Query<(Entity, &Health, Option<&Rage>), Or<(Changed<Health>, Changed<Rage>)>>,
    mut gone: RemovedComponents<Health>,
) {
    let now = time.elapsed_secs();
    for (body, health, rage) in &bodies {
        let pools = (health.now(), rage.map_or(0, |rage| rage.now()));
        if let Some((health_was, rage_was)) = fray.pools.insert(body, pools)
            && (pools.0 < health_was || pools.1 > rage_was)
        {
            fray.last.insert(body, now);
        }
    }
    for body in gone.read() {
        fray.pools.remove(&body);
        fray.last.remove(&body);
    }
}

/// A thing's readout is shown the first time it comes into focus and again
/// whenever it is reached for; in between the ring alone marks it, so passing
/// over the same stone again does not throw a card up every time.
#[derive(Resource, Default)]
struct Introduced {
    seen: HashSet<Entity>,
    lingering: Option<(Entity, f32)>,
}

impl Introduced {
    /// Whether `entity`'s readout is up this frame.
    fn lingers(&mut self, entity: Entity, reached: bool, delta: f32) -> bool {
        if self.seen.insert(entity) || reached {
            self.lingering = Some((entity, LINGER));
        }
        match &mut self.lingering {
            Some((on, left)) if *on == entity && *left > 0.0 => {
                *left -= delta;
                true
            }
            _ => false,
        }
    }
}

#[derive(Component)]
struct TargetName;

#[derive(Component)]
struct Fill(Vital);

#[derive(Component)]
struct Amount(Vital);

/// Lets a row leave the layout entirely: a stone has no pools, not empty ones.
#[derive(Component)]
struct Row(Vital);

/// Numbered because a thing may offer several at once (`harvest::MOST_DEEDS`).
#[derive(Component)]
pub(crate) struct Offer(pub(crate) usize);

#[derive(Component)]
struct OfferIcon(usize);

#[derive(Component)]
struct OfferWords(usize);

/// Marked so an empty bar can still be flashed: a zero-width fill cannot (see [`alarm`]).
#[derive(Component)]
struct Trough(Vital);

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Introduced>()
            .init_resource::<Fray>()
            .add_systems(PreStartup, draw_icons)
            .add_systems(Startup, (raise_player_hud, raise_target_hud, raise_debuffs))
            // After anything that spends a pool this frame. `fade` runs after
            // the painters so its transparency goes over their colours.
            .add_systems(
                Update,
                (
                    watch_the_fray,
                    show_player,
                    show_target,
                    fade,
                    show_debuffs,
                    show_bleeding,
                    show_wanted,
                    show_tracked,
                    show_heading,
                    step_aside_for_war,
                )
                    .chain()
                    .in_set(GameSet::Present),
            );
    }
}

/// A commander's screen is the battle's: the body's own bars, its target, its
/// party and its hotbar are put away while War Sim is up, and back after.
fn step_aside_for_war(
    war: Option<Res<crate::front::WarSim>>,
    mut roots: Query<
        &mut Node,
        Or<(
            With<PlayerHud>,
            With<TargetHud>,
            With<crate::ui::party::PartyBar>,
            With<crate::ui::hotbar::Hotbar>,
        )>,
    >,
) {
    let display = match war {
        Some(_) => Display::None,
        None => Display::Flex,
    };
    for mut node in &mut roots {
        if node.display != display {
            node.display = display;
        }
    }
}

fn draw_icons(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.insert_resource(Icons {
        health: images.add(icon(HEART)),
        mana: images.add(icon(DROP)),
        energy: images.add(icon(BOLT)),
        leaf: images.add(icon(LEAF)),
        sack: images.add(icon(SACK)),
        axe: images.add(icon(AXE)),
        pick: images.add(icon(PICK)),
        fang: images.add(icon(FANG)),
        arch: images.add(icon(ARCH)),
        speech: images.add(icon(SPEECH)),
        chair: images.add(icon(CHAIR)),
        wheel: images.add(icon(WHEEL)),
        crate_: images.add(icon(CRATE)),
        letter: images.add(icon(LETTER)),
        hook: images.add(icon(HOOK)),
        skull: images.add(icon(SKULL)),
        flame: images.add(icon(FLAME)),
        shield: images.add(icon(SHIELD)),
    });
}

/// Pixels per side of an icon drawing.
const GLYPH: usize = 9;

/// `#` is the body, `+` its lit edge, space is empty.
const HEART: [&str; GLYPH] = [
    " ++  ++  ",
    "+####+## ",
    "+########",
    "+########",
    " ########",
    "  ###### ",
    "   ####  ",
    "    ##   ",
    "         ",
];

const DROP: [&str; GLYPH] = [
    "    +    ",
    "    #    ",
    "   +##   ",
    "  +###   ",
    "  ###### ",
    " ####### ",
    " ####### ",
    "  #####  ",
    "   ###   ",
];

const BOLT: [&str; GLYPH] = [
    "     +## ",
    "    +##  ",
    "   +##   ",
    "  ###### ",
    "   ####  ",
    "    ##   ",
    "   ##    ",
    "  ##     ",
    " ##      ",
];

const LEAF: [&str; GLYPH] = [
    "      ++ ",
    "    +####",
    "   ++####",
    "  ++#####",
    " ++###+##",
    "+#####+# ",
    "+####+#  ",
    "##  +#   ",
    "#   #    ",
];

/// Not the leaf (says "growing") nor the skull (means something is wrong with you).
const SACK: [&str; GLYPH] = [
    "  ##  ## ",
    "   ####  ",
    "  +####+ ",
    " +######+",
    "#########",
    "#########",
    "#########",
    "+#######+",
    " +#####+ ",
];

const AXE: [&str; GLYPH] = [
    "  +####  ",
    " +######+",
    " ########",
    "  ###### ",
    "   +##   ",
    "    ##   ",
    "    ##   ",
    "    ##   ",
    "    ##   ",
];

const FANG: [&str; GLYPH] = [
    "+#######+",
    " +#####+ ",
    " #######",
    "  #####  ",
    "  #####  ",
    "   ###   ",
    "   ###   ",
    "    #    ",
    "         ",
];

const ARCH: [&str; GLYPH] = [
    "  +++++  ",
    " +#####+ ",
    "+##   ##+",
    "##     ##",
    "##     ##",
    "##     ##",
    "##     ##",
    "##     ##",
    "##     ##",
];

const SPEECH: [&str; GLYPH] = [
    " +#####+ ",
    "+#######+",
    "##     ##",
    "## # # ##",
    "##     ##",
    "+#######+",
    " +##+++  ",
    " +#+     ",
    " #+      ",
];

const WHEEL: [&str; GLYPH] = [
    "  #####  ",
    " ## # ## ",
    "# # # # #",
    "#  ###  #",
    "#########",
    "#  ###  #",
    "# # # # #",
    " ## # ## ",
    "  #####  ",
];

const CRATE: [&str; GLYPH] = [
    "         ",
    " ####### ",
    "#+++++++#",
    "#########",
    "#+  #  +#",
    "#  +#+  #",
    "#+  #  +#",
    "#########",
    " ####### ",
];

const LETTER: [&str; GLYPH] = [
    "         ",
    "+#######+",
    "##+   +##",
    "# #+ +# #",
    "#  +#+  #",
    "#       #",
    "#       #",
    "+#######+",
    "         ",
];

const CHAIR: [&str; GLYPH] = [
    " ##      ",
    " ##      ",
    " ##      ",
    " ##      ",
    " #######+",
    " ########",
    " ##    ##",
    " ##    ##",
    " ##    ##",
];

const HOOK: [&str; GLYPH] = [
    "    #    ",
    "    #    ",
    "    #    ",
    "    #    ",
    "    #    ",
    " #  #    ",
    " +# #    ",
    "  +##    ",
    "   +     ",
];

const PICK: [&str; GLYPH] = [
    "+##   ##+",
    " +#####+ ",
    "   ###   ",
    "   +#    ",
    "    #    ",
    "    #    ",
    "    #    ",
    "    #    ",
    "    #    ",
];

/// Drawn rather than cut from the spell sheet: a 64px effect shrunk to nine
/// pixels is a smudge.
const SHIELD: [&str; GLYPH] = [
    "#########",
    "#########",
    "## ### ##",
    "##     ##",
    "## ### ##",
    " ####### ",
    "  #####  ",
    "   ###   ",
    "    #    ",
];

const SKULL: [&str; GLYPH] = [
    "  #####  ",
    " ####### ",
    "##  #  ##",
    "## # # ##",
    "##  #  ##",
    " ####### ",
    "  #####  ",
    " # # # # ",
    "  #   #  ",
];

const FLAME: [&str; GLYPH] = [
    "    #    ",
    "   ###   ",
    "  ##+##  ",
    " ##+++## ",
    " ##+++## ",
    "###+++###",
    "###+++###",
    " ####### ",
    "  #####  ",
];

/// White, so the node's tint colours it; the lit edge is drawn at lower alpha.
fn icon(drawing: [&str; GLYPH]) -> Image {
    let mut data = Vec::with_capacity(GLYPH * GLYPH * 4);
    for row in drawing {
        let mut painted = 0;
        for mark in row.chars() {
            data.extend_from_slice(match mark {
                '#' => &[255, 255, 255, 255],
                '+' => &[255, 255, 255, 150],
                _ => &[0, 0, 0, 0],
            });
            painted += 1;
        }
        // Short lines are padded so trailing blanks can be left off the drawings.
        for _ in painted..GLYPH {
            data.extend_from_slice(&[0, 0, 0, 0]);
        }
    }

    Image::new(
        Extent3d {
            width: GLYPH as u32,
            height: GLYPH as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn row(which: Vital, icons: &Icons, wide: f32) -> impl Bundle {
    (
        Row(which),
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(ICON_GAP),
            ..default()
        },
        children![
            (
                ImageNode {
                    image: icons.of(which),
                    color: which.colour(),
                    ..default()
                },
                Node {
                    width: Val::Px(ICON),
                    height: Val::Px(ICON),
                    ..default()
                },
            ),
            plated(which.short(), LABEL_TEXT, theme::INK),
            // The fill is a percentage of the trough, so target and player
            // bars can differ in width with no second set of numbers.
            (
                Node {
                    width: Val::Px(wide),
                    height: Val::Px(BAR_HEIGHT),
                    border: UiRect::all(Val::Px(theme::EDGE)),
                    border_radius: BorderRadius::all(Val::Px(2.0)),
                    // Count centred in the bar rather than hanging off a ragged right edge.
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    overflow: Overflow::clip(),
                    ..default()
                },
                Trough(which),
                BackgroundColor(theme::CELL_EMPTY),
                BorderColor::all(theme::CELL_EDGE),
                children![
                    // Absolute and pinned left, so it shrinks from the right
                    // without moving the count.
                    (
                        Fill(which),
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(0.0),
                            top: Val::Px(0.0),
                            bottom: Val::Px(0.0),
                            width: Val::Percent(100.0),
                            border_radius: BorderRadius::all(Val::Px(1.0)),
                            ..default()
                        },
                        BackgroundColor(which.colour()),
                    ),
                    (Amount(which), shadowed("", BAR_TEXT, theme::INK)),
                ],
            ),
        ],
    )
}

fn raise_player_hud(mut commands: Commands, icons: Res<Icons>) {
    commands.spawn((
        PlayerHud,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(MARGIN),
            top: Val::Px(MARGIN),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(STACK_GAP),
            ..default()
        },
        children![
            row(ORDER[0], &icons, BAR_WIDTH),
            row(ORDER[1], &icons, BAR_WIDTH),
            row(ORDER[2], &icons, BAR_WIDTH),
            row(ORDER[3], &icons, BAR_WIDTH),
        ],
    ));
}

/// Pixels. `ui::party` starts below this, so adding to [`ORDER`] pushes it down.
pub fn player_hud_bottom() -> f32 {
    let rows = ORDER.len() as f32;
    MARGIN + rows * BAR_HEIGHT + (rows - 1.0) * STACK_GAP
}

/// Narrower than the player's so it does not compete with them.
const TARGET_WIDTH: f32 = 74.0 * SCALE;

/// Built once and rewritten, so it does not flicker as focus moves.
fn offer(slot: usize, icons: &Icons) -> impl Bundle {
    (
        Offer(slot),
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(ICON_GAP),
            display: Display::None,
            ..default()
        },
        children![
            (
                OfferIcon(slot),
                ImageNode {
                    image: icons.for_deed(Deed::Harvest),
                    ..default()
                },
                Node {
                    width: Val::Px(ICON),
                    height: Val::Px(ICON),
                    ..default()
                },
            ),
            (OfferWords(slot), plated("", LABEL_TEXT, theme::INK)),
        ],
    )
}

/// Out of reach is greyed rather than hidden, so a player can see from afar
/// what a thing is for.
const WITHIN_REACH: Color = theme::INK;
const OUT_OF_REACH: Color = Color::srgb(0.62, 0.64, 0.58);
/// Red, not grey: this is answered by finding a tool, not by walking.
const NEEDS_A_TOOL: Color = Color::srgb(0.86, 0.34, 0.30);

#[derive(Component)]
struct Debuffs;

#[derive(Component)]
struct Ailing;

#[derive(Component)]
struct AilingTime;

#[derive(Component)]
struct Bleed;

#[derive(Component)]
struct BleedTime;

#[derive(Component)]
struct Blessing;

#[derive(Component)]
struct BlessingTime;

#[derive(Component)]
struct WantedChip;

#[derive(Component)]
struct WantedText;

#[derive(Component)]
struct Tracker;

#[derive(Component)]
struct TrackerText;

#[derive(Component)]
struct Heading;

#[derive(Component)]
struct HeadingText;

/// The venom's own green, matching `ailment::VENOMOUS` on the body.
const VENOM: Color = Color::srgb(0.58, 1.0, 0.55);

/// What a wound sheds, lifted to read on the plate.
const BLOOD: Color = Color::srgb(0.95, 0.36, 0.33);

/// Matches `blessing::HALLOWED` on the body.
const BLESSING: Color = Color::srgb(1.0, 0.92, 0.66);

/// Top right, apart from the vitals: temporary, often absent, looked for only
/// when something is wrong.
fn raise_debuffs(mut commands: Commands, icons: Res<Icons>) {
    commands.spawn((
        Debuffs,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(MARGIN),
            top: Val::Px(MARGIN),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::End,
            row_gap: Val::Px(STACK_GAP),
            ..default()
        },
        children![
            (
                Ailing,
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(ICON_GAP),
                    padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(theme::RADIUS)),
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(theme::PLATE),
                children![
                    (
                        ImageNode {
                            image: icons.skull.clone(),
                            color: VENOM,
                            ..default()
                        },
                        Node {
                            width: Val::Px(ICON),
                            height: Val::Px(ICON),
                            ..default()
                        },
                    ),
                    (AilingTime, shadowed("", LABEL_TEXT, VENOM)),
                ],
            ),
            (
                Bleed,
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(ICON_GAP),
                    padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(theme::RADIUS)),
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(theme::PLATE),
                children![
                    (
                        ImageNode {
                            image: icons.fang.clone(),
                            color: BLOOD,
                            ..default()
                        },
                        Node {
                            width: Val::Px(ICON),
                            height: Val::Px(ICON),
                            ..default()
                        },
                    ),
                    (BleedTime, shadowed("", LABEL_TEXT, BLOOD)),
                ],
            ),
            // Blessings kept apart from ailments so the corner can be glanced at.
            (
                Blessing,
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(ICON_GAP),
                    padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(theme::RADIUS)),
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(theme::PLATE),
                children![
                    (
                        ImageNode {
                            image: icons.shield.clone(),
                            color: BLESSING,
                            ..default()
                        },
                        Node {
                            width: Val::Px(ICON),
                            height: Val::Px(ICON),
                            ..default()
                        },
                    ),
                    (BlessingTime, shadowed("", LABEL_TEXT, BLESSING)),
                ],
            ),
            (
                WantedChip,
                Node {
                    padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(theme::RADIUS)),
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(theme::PLATE),
                children![(WantedText, shadowed("", LABEL_TEXT, BLOOD))],
            ),
            (
                Tracker,
                Node {
                    display: Display::None,
                    ..default()
                },
                children![(TrackerText, plated("", LABEL_TEXT, theme::INK))],
            ),
            (
                Heading,
                Node {
                    display: Display::None,
                    ..default()
                },
                children![(HeadingText, plated("", LABEL_TEXT, theme::PICKED))],
            ),
        ],
    ));
}

/// Counts down, rounded up so it never shows zero while still doing damage.
fn show_debuffs(
    clock: Res<crate::world::clock::Clock>,
    player: Query<
        (
            Option<&rareicon_world::status::Afflicted>,
            Option<&Shielded>,
        ),
        With<Player>,
    >,
    mut chip: Query<&mut Node, (With<Ailing>, Without<Blessing>)>,
    mut left: Query<&mut Text, (With<AilingTime>, Without<BlessingTime>)>,
    mut blessed: Query<&mut Node, (With<Blessing>, Without<Ailing>)>,
    mut holding: Query<&mut Text, (With<BlessingTime>, Without<AilingTime>)>,
) {
    let Ok((afflicted, shielded)) = player.single() else {
        return;
    };

    // A written `Node` relayouts the UI tree, and most frames nobody is ailing.
    if let Ok(mut chip) = blessed.single_mut() {
        match shielded {
            None => shown(&mut chip, false),
            Some(shield) => {
                shown(&mut chip, true);
                if let Ok(mut text) = holding.single_mut() {
                    let said = format!("{}s", shield.left_seconds().ceil() as u32);
                    if text.0 != said {
                        text.0 = said;
                    }
                }
            }
        }
    }

    let Ok(mut chip) = chip.single_mut() else {
        return;
    };
    let Some(poisoned) = afflicted.filter(|on| on.has(Condition::Venom, clock.0)) else {
        shown(&mut chip, false);
        return;
    };
    shown(&mut chip, true);

    if let Ok(mut text) = left.single_mut() {
        let said = format!(
            "{}s",
            poisoned.left_seconds(Condition::Venom, clock.0).ceil() as u32
        );
        if text.0 != said {
            text.0 = said;
        }
    }
}

/// The bleed the server is ticking on the player, as [`show_debuffs`] counts
/// the venom.
fn show_bleeding(
    clock: Res<crate::world::clock::Clock>,
    player: Query<Option<&rareicon_world::status::Afflicted>, With<Player>>,
    mut chip: Query<&mut Node, With<Bleed>>,
    mut left: Query<&mut Text, With<BleedTime>>,
) {
    let (Ok(bleeding), Ok(mut chip)) = (player.single(), chip.single_mut()) else {
        return;
    };
    let Some(bleeding) = bleeding.filter(|on| on.has(Condition::Bleed, clock.0)) else {
        shown(&mut chip, false);
        return;
    };
    shown(&mut chip, true);
    if let Ok(mut text) = left.single_mut() {
        let said = format!(
            "{}s",
            bleeding.left_seconds(Condition::Bleed, clock.0).ceil() as u32
        );
        if text.0 != said {
            text.0 = said;
        }
    }
}

/// Which town has the player named, and how long the name has to run.
fn show_wanted(
    i18n: Res<kbve_i18n::I18n>,
    me: Option<Res<crate::net::Me>>,
    marks: Query<&rareicon_world::thievery::Wanted>,
    mut chip: Query<&mut Node, With<WantedChip>>,
    mut text: Query<&mut Text, With<WantedText>>,
) {
    let Ok(mut chip) = chip.single_mut() else {
        return;
    };
    let me = me.map(|me| me.0.player_id);
    let Some(wanted) = marks.iter().find(|mark| Some(mark.player) == me) else {
        shown(&mut chip, false);
        return;
    };
    shown(&mut chip, true);
    if let Ok(mut text) = text.single_mut() {
        let said = wanted_words(wanted, &i18n);
        if text.0 != said {
            text.0 = said;
        }
    }
}

/// The quest being followed: its title, then what its step still wants.
fn show_tracked(
    me: Option<Res<crate::net::Me>>,
    journals: Query<Ref<rareicon_world::quests::Journal>>,
    mut tracker: Query<&mut Node, With<Tracker>>,
    mut text: Query<&mut Text, With<TrackerText>>,
) {
    let me = me.map(|me| me.0.player_id);
    let journal = journals.iter().find(|journal| Some(journal.player) == me);
    let (Some(journal), Ok(mut node)) = (journal, tracker.single_mut()) else {
        return;
    };
    if !journal.is_changed() {
        return;
    }
    let said = tracked_words(&journal);
    shown(&mut node, said.is_some());
    if let (Some(said), Ok(mut text)) = (said, text.single_mut())
        && text.0 != said
    {
        text.0 = said;
    }
}

/// Which way the waypoint lies and how far, until it is reached.
fn show_heading(
    i18n: Res<kbve_i18n::I18n>,
    waypoint: Option<Res<crate::ui::pins::Waypoint>>,
    player: Query<&Transform, With<Player>>,
    mut chip: Query<&mut Node, With<Heading>>,
    mut text: Query<&mut Text, With<HeadingText>>,
) {
    let (Ok(body), Ok(mut chip)) = (player.single(), chip.single_mut()) else {
        return;
    };
    let Some(way) = waypoint.and_then(|waypoint| waypoint.0) else {
        shown(&mut chip, false);
        return;
    };
    shown(&mut chip, true);
    let here = body.translation.truncate() / crate::world::chunk::TILE_SIZE as f32;
    if let Ok(mut text) = text.single_mut() {
        let said = heading_words(here, way, &i18n);
        if text.0 != said {
            text.0 = said;
        }
    }
}

/// Close enough to call the waypoint reached, in tiles.
const REACHED: f32 = 3.0;

fn heading_words(here: Vec2, way: Vec2, i18n: &kbve_i18n::I18n) -> String {
    use crate::i18n::keys::map;
    let paces = here.distance(way);
    if paces <= REACHED {
        return i18n.get(map::HERE).to_string();
    }
    let named = [
        map::way::N,
        map::way::NE,
        map::way::E,
        map::way::SE,
        map::way::S,
        map::way::SW,
        map::way::W,
        map::way::NW,
    ][crate::ui::pins::eighth(here, way)];
    i18n.count(
        map::WAYPOINT,
        paces.round() as u64,
        &[("way", &i18n.get(named))],
    )
}

fn tracked_words(journal: &rareicon_world::quests::Journal) -> Option<String> {
    let open = journal.tracked()?;
    let quest = rareicon_world::quests::quest(&open.quest)?;
    let (title, wanted) = rareicon_world::quests::told(open, quest)?;
    let mut said = title;
    for (what, have, need) in wanted {
        let _ = write!(said, "\n{what}  {have}/{need}");
    }
    Some(said)
}

fn wanted_words(wanted: &rareicon_world::thievery::Wanted, i18n: &kbve_i18n::I18n) -> String {
    i18n.fmt(
        crate::i18n::keys::thievery::WANTED,
        &[
            ("town", &rareicon_world::charters::named(wanted.town)),
            ("minutes", &wanted.minutes),
        ],
    )
}

fn shown(node: &mut Mut<Node>, on: bool) {
    let display = match on {
        true => Display::Flex,
        false => Display::None,
    };
    if node.display != display {
        node.display = display;
    }
}

/// The player's poison chip, repeated on the target's readout. Poison only:
/// nothing but the player can be blessed yet.
#[derive(Component)]
struct TargetAiling;

#[derive(Component)]
struct TargetAilingTime;

fn raise_target_hud(mut commands: Commands, icons: Res<Icons>) {
    commands.spawn((
        TargetHud,
        Appearing::default(),
        Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: Val::Px(STACK_GAP),
            padding: UiRect::all(Val::Px(theme::GAP)),
            border_radius: BorderRadius::all(Val::Px(theme::RADIUS)),
            ..default()
        },
        BackgroundColor(theme::PANEL),
        Visibility::Hidden,
        children![
            (TargetName, shadowed("", LABEL_TEXT, theme::INK)),
            // Above the offers, since it should inform the decision.
            (
                TargetAiling,
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(ICON_GAP),
                    padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(theme::RADIUS)),
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(theme::PLATE),
                children![
                    (
                        ImageNode {
                            image: icons.skull.clone(),
                            color: VENOM,
                            ..default()
                        },
                        Node {
                            width: Val::Px(ICON),
                            height: Val::Px(ICON),
                            ..default()
                        },
                    ),
                    (TargetAilingTime, shadowed("", LABEL_TEXT, VENOM)),
                ],
            ),
            offer(0, &icons),
            offer(1, &icons),
            offer(2, &icons),
            row(ORDER[0], &icons, TARGET_WIDTH),
            row(ORDER[1], &icons, TARGET_WIDTH),
            row(ORDER[2], &icons, TARGET_WIDTH),
            row(ORDER[3], &icons, TARGET_WIDTH),
        ],
    ));
}

/// Flashes a second, and how far towards the bar's colour. Short of full so a
/// flashing empty bar never looks full.
const FLASH_RATE: f32 = 3.0;
const FLASH_DEPTH: f32 = 0.6;

/// Not a warning: with no sitting animation yet, this glow is the only sign
/// resting is doing anything.
const REST_RATE: f32 = 0.5;
const REST_DEPTH: f32 = 0.22;

/// A pure function of the clock so it can be tested. Winded beats resting.
fn mood(winded: bool, resting: bool, at: f32) -> Option<(Vital, f32)> {
    let (rate, depth) = match (winded, resting) {
        (true, _) => (FLASH_RATE, FLASH_DEPTH),
        (false, true) => (REST_RATE, REST_DEPTH),
        (false, false) => return None,
    };
    let wave = (at * rate * std::f32::consts::TAU).sin() * 0.5 + 0.5;
    Some((Vital::Energy, wave * depth))
}

fn show_player(
    time: Res<Time>,
    player: Query<Body, With<Player>>,
    hud: Query<&Children, With<PlayerHud>>,
    mut paint: Painter,
) {
    let (Ok((player, winded, resting)), Ok(children)) = (player.single(), hud.single()) else {
        return;
    };
    paint_rows(
        read(player),
        mood(winded.is_some(), resting.is_some(), time.elapsed_secs()),
        children,
        &mut paint,
    );
}

fn show_target(
    time: Res<Time>,
    focus: Res<Focus>,
    mut asked: MessageReader<Requested>,
    mut introduced: ResMut<Introduced>,
    scale: Res<UiScale>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    bodies: Query<Pools>,
    fray: Res<Fray>,
    player: Query<Entity, With<Player>>,
    clock: Res<crate::world::clock::Clock>,
    ailing: Query<&rareicon_world::status::Afflicted>,
    mut readout: Readout,
    mut paint: Painter,
    mut wording: Wording,
    touched: Option<Res<crate::input::Touched>>,
) {
    let Ok((children, measured, mut at, mut showing, mut appearing)) = readout.single_mut() else {
        return;
    };
    let delta = time.delta_secs();

    let reached = asked.read().any(|asked| {
        focus
            .0
            .is_some_and(|found| found.entity == asked.found.entity)
    });
    // Anything in focus, alive or not; rows it has nothing for leave the layout.
    // A living body in a fight keeps its readout, its health being what the
    // fight is read by; out of one it is any other thing, and shows no bar.
    let now = time.elapsed_secs();
    let in_a_fight =
        |body: Entity| fray.fighting(body, now) || player.iter().any(|me| fray.fighting(me, now));
    let pointed_at = focus
        .0
        .filter(|found| {
            let alive = bodies
                .get(found.entity)
                .is_ok_and(|pools| pools.0.is_some());
            (alive && in_a_fight(found.entity))
                || (found.pointed && found.what.read_by_pointing())
                || introduced.lingers(found.entity, reached, delta)
        })
        .map(|found| {
            let mut vitals = read_or_nothing(bodies.get(found.entity).ok());
            if !in_a_fight(found.entity) {
                vitals.health = None;
            }
            (found, vitals)
        });

    let (Some((found, vitals)), Ok((camera, camera_at))) = (pointed_at, camera.single()) else {
        // Fade out in place, leaving contents as they were so it does not
        // flicker on the way out.
        appearing.shown = (appearing.shown - delta / FADE_OUT).max(0.0);
        appearing.on = None;
        showing.set_if_neq(match appearing.shown > 0.0 {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
        return;
    };

    let _ = camera_at;
    let Some(on_screen) = crate::iso::to_window_on_grid(found.foot, found.what.top() + HEAD_ROOM)
    else {
        // Behind the camera for a frame while it moves. Still in focus, so
        // hide rather than fade.
        showing.set_if_neq(Visibility::Hidden);
        return;
    };

    showing.set_if_neq(Visibility::Inherited);
    appearing.shown = (appearing.shown + delta / FADE_IN).min(1.0);

    // The size the layout actually produced, not one guessed from the parts.
    // In the interface's units, like the `Val::Px` it ends up written to: the
    // camera reports logical pixels, which `UiScale` has already multiplied.
    let size = measured.size() * measured.inverse_scale_factor();
    let screen = camera.logical_viewport_size().unwrap_or(size) / scale.0;
    let mut placed = place(on_screen / scale.0, size, screen);
    if touched.is_some_and(|touched| touched.0) {
        placed = crate::touch::clear_of_pads(placed, size, screen);
    }

    appearing.on = Some(found.entity);
    // Fixed to the body, which moves on whole art pixels, and on whole screen
    // pixels itself: a readout chased toward it slid against the sprite, and
    // one rounded in the interface's units landed between screen pixels.
    let per = scale.0 * camera.target_scaling_factor().unwrap_or(1.0);
    let snapped = (placed * per).round() / per;
    let (left, top) = (Val::Px(snapped.x), Val::Px(snapped.y));
    // A written `Node` relayouts the UI tree, so a resting plate is left alone.
    if at.left != left || at.top != top {
        at.left = left;
        at.top = top;
    }

    if let Ok(mut text) = wording.name.single_mut() {
        match found.what {
            crate::scenery::harvest::What::Piece(piece) if !piece.sells.is_empty() => {
                let named = with_wares(piece.name, piece.sells);
                if text.0 != named {
                    text.0 = named;
                }
            }
            what if text.0 != what.name(&wording.i18n) => {
                text.0 = what.name(&wording.i18n).to_string();
            }
            _ => {}
        }
    }
    show_offer(
        found.what.deeds(),
        found.what.yields(),
        found.in_reach,
        found.lacking,
        &mut wording,
    );
    let left = ailing
        .get(found.entity)
        .ok()
        .filter(|on| on.has(Condition::Venom, clock.0))
        .map(|on| on.left_seconds(Condition::Venom, clock.0));
    show_ailment(left, &mut wording);

    // No pulse on a target: the flash is only for the player's own body.
    paint_rows(vitals, None, children, &mut paint);
}

/// Removed from the layout rather than hidden, so the readout is only as tall
/// as it needs to be.
fn show_ailment(left: Option<f32>, wording: &mut Wording) {
    let Ok(mut chip) = wording.ailing.single_mut() else {
        return;
    };
    let Some(left) = left else {
        shown(&mut chip, false);
        return;
    };
    shown(&mut chip, true);

    if let Ok(mut text) = wording.ailing_time.single_mut() {
        wording.said.clear();
        let _ = write!(wording.said, "{}s", left.ceil() as u32);
        if text.0 != *wording.said {
            text.0.clone_from(&wording.said);
        }
    }
}

/// Out of reach greys the offer rather than dropping it; nothing to offer takes
/// the line out of the layout.
/// A counter's name with what is sold over it, each at its row's price, so
/// a stall is read before it is opened.
fn with_wares(name: &str, sells: &[rareicon_world::items::ItemKey]) -> String {
    let wares: Vec<String> = sells
        .iter()
        .map(|ware| {
            format!(
                "{} {}",
                rareicon_world::items::get(*ware).name,
                rareicon_world::money::said(u64::from(rareicon_world::items::price(*ware)))
            )
        })
        .collect();
    format!("{name}\n{}", wares.join(", "))
}

fn show_offer(
    deeds: [Option<Deed>; MOST_DEEDS],
    gives: Option<(&'static str, u16)>,
    in_reach: bool,
    lacking: Option<crate::scenery::harvest::Lacking>,
    wording: &mut Wording,
) {
    let now = Some((deeds, gives, in_reach, lacking));
    if *wording.offered == now
        && !wording.bound.is_changed()
        && !wording.icons.is_changed()
        && !wording.i18n.is_changed()
    {
        return;
    }
    *wording.offered = now;
    let tint = match (lacking.is_some(), in_reach) {
        (true, _) => NEEDS_A_TOOL,
        (false, true) => WITHIN_REACH,
        (false, false) => OUT_OF_REACH,
    };

    for (slot, mut line) in &mut wording.line {
        shown(&mut line, deeds.get(slot.0).copied().flatten().is_some());
    }
    for (slot, mut picture) in &mut wording.picture {
        if let Some(deed) = deeds.get(slot.0).copied().flatten() {
            let image = wording.icons.for_deed(deed);
            if picture.image != image || picture.color != tint {
                picture.image = image;
                picture.color = tint;
            }
        }
    }
    for (slot, mut text, mut colour) in &mut wording.words {
        let Some(deed) = deeds.get(slot.0).copied().flatten() else {
            continue;
        };
        // Key first, from the binding so a rebound game shows the real key.
        let key = wording.bound.label(deed.action());
        let verb = wording.i18n.get(deed.word());
        let said = &mut *wording.said;
        said.clear();
        // A missing tool outranks the reward and the hold.
        let _ = match (lacking, deed.held()) {
            (Some(wanted), _) => {
                write!(said, "{verb} — {}", wanted.said(&wording.i18n))
            }
            (None, true) => write!(
                said,
                "{}",
                wording.i18n.fmt(
                    crate::i18n::keys::hotbar::HELD,
                    &[("key", &key), ("verb", &verb)],
                )
            ),
            (None, false) => write!(said, "{key}  {verb}"),
        };
        // The reward shares the line so cost and gain read in one glance.
        if lacking.is_none()
            && deed.held()
            && let Some((what, many)) = gives
        {
            let _ = write!(said, "  +{many} {what}");
        }
        if text.0 != *said {
            text.0.clone_from(said);
        }
        colour.set_if_neq(TextColor(tint));
    }
}

fn read_or_nothing(body: Option<Pools>) -> Vitals {
    body.map(read).unwrap_or_default()
}

/// Seconds. Out is slower than in: appearing should keep up with the cursor.
const FADE_IN: f32 = 0.10;
const FADE_OUT: f32 = 0.16;

/// Seconds a thing's readout stays up once shown, before only its ring is left.
const LINGER: f32 = 2.5;

/// Pixels. A readout flush to the edge reads as half off screen.
const EDGE_GAP: f32 = 6.0;
const SIDE_GAP: f32 = 10.0;

/// Centred above the thing when there is room. Near the top edge it moves
/// beside the thing instead of clamping, since a clamped readout sits over what
/// it describes. Pure so the edge cases can be tested without a window.
fn place(anchor: Vec2, size: Vec2, screen: Vec2) -> Vec2 {
    // Viewport coordinates run down the screen, so "above" is a smaller y.
    let above = Vec2::new(anchor.x - size.x / 2.0, anchor.y - size.y);

    let at = if above.y >= EDGE_GAP {
        above
    } else {
        // Beside it, to the right unless that runs off screen.
        let beside = anchor.y - size.y / 2.0;
        let right = anchor.x + SIDE_GAP;
        let left = anchor.x - SIDE_GAP - size.x;
        let fits_right = right + size.x + EDGE_GAP <= screen.x;
        Vec2::new(
            if fits_right || left < EDGE_GAP {
                right
            } else {
                left
            },
            beside,
        )
    };

    // The `max` covers a readout wider than the window: pin to the near edge.
    Vec2::new(
        at.x.clamp(EDGE_GAP, (screen.x - size.x - EDGE_GAP).max(EDGE_GAP)),
        at.y.clamp(EDGE_GAP, (screen.y - size.y - EDGE_GAP).max(EDGE_GAP)),
    )
}

/// World units. Clears the `harvest::show_focus` caret four pixels above the head.
const HEAD_ROOM: f32 = 14.0;

fn read(body: Pools) -> Vitals {
    Vitals {
        health: body.0.map(|pool| **pool),
        mana: body.1.map(|pool| **pool),
        energy: body.2.map(|pool| **pool),
        rage: body.3.map(|pool| **pool),
    }
}

/// Recorded once, because the fade multiplies every frame and needs an
/// unfaded figure. Painters only ever change colour, never alpha.
#[derive(Component, Debug)]
struct FullStrength {
    background: Option<f32>,
    text: Option<f32>,
    image: Option<f32>,
    /// A shadow has its own colour; left unfaded, the text looks like it never fades.
    shadow: Option<f32>,
    border: Option<f32>,
}

type Painted = (
    Option<&'static mut BackgroundColor>,
    Option<&'static mut TextColor>,
    Option<&'static mut ImageNode>,
    Option<&'static mut TextShadow>,
    Option<&'static mut BorderColor>,
    Option<&'static FullStrength>,
);

/// Bevy UI has no inherited opacity, so this walks the readout setting alpha
/// on every part, after the painters.
fn fade(
    mut commands: Commands,
    readout: Query<(Entity, &Appearing, &Visibility), With<TargetHud>>,
    kids: Query<&Children>,
    mut parts: Query<Painted>,
    mut faded: Local<Option<f32>>,
    mut down: Local<Vec<Entity>>,
) {
    let Ok((root, appearing, showing)) = readout.single() else {
        return;
    };
    let strength = eased(appearing.shown);
    // Hidden readouts are not painted, so a second walk at nothing would only mark every part changed.
    if strength == 0.0 && *faded == Some(0.0) && *showing == Visibility::Hidden {
        return;
    }
    // A part added at rest is drawn at its own full strength already.
    if strength == 1.0 && *faded == Some(1.0) {
        return;
    }
    *faded = Some(strength);

    fade_tree(&mut commands, root, strength, &kids, &mut parts, &mut down);
}

/// Sets every part under `root` to `strength` of its own full alpha. A part
/// already there is left alone, so a resting fade marks nothing changed.
fn fade_tree(
    commands: &mut Commands,
    root: Entity,
    strength: f32,
    kids: &Query<&Children>,
    parts: &mut Query<Painted>,
    down: &mut Vec<Entity>,
) {
    // The root too: it carries the panel background.
    down.clear();
    down.push(root);
    while let Some(at) = down.pop() {
        if let Ok(children) = kids.get(at) {
            down.extend(children.iter());
        }
        let Ok((mut background, mut text, mut image, mut shadow, mut border, full)) =
            parts.get_mut(at)
        else {
            continue;
        };

        // Record now and fade next frame: the insert lands only when commands
        // apply, and fading now would let it be re-measured from a dimmed colour.
        let Some(full) = full else {
            commands.entity(at).insert(FullStrength {
                background: background.as_ref().map(|colour| colour.0.alpha()),
                text: text.as_ref().map(|colour| colour.0.alpha()),
                image: image.as_ref().map(|node| node.color.alpha()),
                shadow: shadow.as_ref().map(|shadow| shadow.color.alpha()),
                // Every border here uses `BorderColor::all`, so one side speaks for all.
                border: border.as_ref().map(|border| border.top.alpha()),
            });
            continue;
        };

        if let (Some(colour), Some(alpha)) = (background.as_mut(), full.background)
            && colour.0.alpha() != alpha * strength
        {
            colour.0.set_alpha(alpha * strength);
        }
        if let (Some(colour), Some(alpha)) = (text.as_mut(), full.text)
            && colour.0.alpha() != alpha * strength
        {
            colour.0.set_alpha(alpha * strength);
        }
        if let (Some(node), Some(alpha)) = (image.as_mut(), full.image)
            && node.color.alpha() != alpha * strength
        {
            node.color.set_alpha(alpha * strength);
        }
        if let (Some(shadow), Some(alpha)) = (shadow.as_mut(), full.shadow)
            && shadow.color.alpha() != alpha * strength
        {
            shadow.color.set_alpha(alpha * strength);
        }
        if let (Some(border), Some(alpha)) = (border.as_mut(), full.border)
            && border.top.alpha() != alpha * strength
        {
            border.top.set_alpha(alpha * strength);
            border.right.set_alpha(alpha * strength);
            border.bottom.set_alpha(alpha * strength);
            border.left.set_alpha(alpha * strength);
        }
    }
}

/// Walks from the readout's own root because both readouts share markers.
/// Walks to any depth: the fill is a grandchild of the row, and a fixed
/// two-level walk once missed it.
fn paint_rows(vitals: Vitals, alarm: Option<(Vital, f32)>, root: &Children, paint: &mut Painter) {
    paint.down.clear();
    paint.down.extend(root.iter());
    while let Some(at) = paint.down.pop() {
        if let Ok((row, mut node)) = paint.rows.get_mut(at) {
            // Out of the layout, not just invisible, so the readout shrinks.
            let display = match vitals.of(row.0) {
                Some(_) => Display::Flex,
                None => Display::None,
            };
            // A written `Node` relayouts the UI tree; most frames nothing here moved.
            if node.display != display {
                node.display = display;
            }
        }
        if let Ok((fill, mut node)) = paint.fills.get_mut(at) {
            let pool = vitals.of(fill.0);
            let width = Val::Percent(pool.map_or(0.0, |pool| pool.fraction() * 100.0));
            if node.width != width {
                node.width = width;
            }
        }
        if let Ok((amount, mut text)) = paint.amounts.get_mut(at) {
            paint.said.clear();
            // Points, not the pools' tenths (`stats::SCALE`), rounded up
            // so anything left reads as something left.
            if let Some(pool) = vitals.of(amount.0) {
                let _ = write!(
                    paint.said,
                    "{}/{}",
                    pool.now().div_ceil(crate::actor::stats::SCALE),
                    pool.most().div_ceil(crate::actor::stats::SCALE)
                );
            }
            // Only on change: rewriting marks it dirty and re-rasterises it.
            if text.0 != *paint.said {
                text.0.clone_from(&paint.said);
            }
        }
        if let Ok((trough, mut colour)) = paint.troughs.get_mut(at) {
            colour.set_if_neq(BackgroundColor(match alarm {
                Some((which, glow)) if which == trough.0 => {
                    theme::CELL_EMPTY.mix(&which.colour(), glow)
                }
                _ => theme::CELL_EMPTY,
            }));
        }
        if let Ok(children) = paint.kids.get(at) {
            paint.down.extend(children.iter());
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_waypoint_reads_as_paces_and_a_way() {
        let i18n = crate::i18n::english();
        let here = bevy::math::Vec2::ZERO;
        assert_eq!(
            super::heading_words(here, bevy::math::Vec2::new(0.0, 40.0), &i18n),
            "Waypoint, 40 paces north"
        );
        assert_eq!(
            super::heading_words(here, bevy::math::Vec2::new(-1.0, -1.0), &i18n),
            "Waypoint reached"
        );
    }

    #[test]
    fn a_tracked_quest_reads_its_title_and_what_its_step_wants() {
        let mut journal = rareicon_world::quests::Journal::default();
        assert_eq!(super::tracked_words(&journal), None);
        journal.open.push(rareicon_world::quests::Underway {
            quest: "no-such-quest".into(),
            step: 0,
            counts: vec![0],
        });
        assert_eq!(super::tracked_words(&journal), None, "a quest no row has");
    }

    #[test]
    fn a_wanted_player_reads_the_town_and_the_minutes() {
        let wanted = rareicon_world::thievery::Wanted {
            player: 7,
            town: rareicon_world::estate::Town::Region(bevy::math::IVec2::ZERO),
            minutes: 9,
        };
        assert_eq!(
            super::wanted_words(&wanted, &crate::i18n::english()),
            "Wanted in A town · 9m"
        );
    }

    #[test]
    fn a_counter_is_named_with_its_wares_and_prices() {
        let bread = rareicon_world::items::item::BREAD;
        let said = super::with_wares("Market Stall", &[bread]);
        let price = rareicon_world::money::said(u64::from(rareicon_world::items::price(bread)));
        assert_eq!(said, format!("Market Stall\nBread {price}"));
    }

    use super::*;

    #[test]
    fn every_deed_has_a_picture_of_its_own() {
        let drawings = [
            (Deed::Harvest, LEAF),
            (Deed::Collect, SACK),
            (Deed::Chop, AXE),
            (Deed::Mine, PICK),
            (Deed::Enter, ARCH),
            (Deed::Talk, SPEECH),
            (Deed::Sit, CHAIR),
            (Deed::Hitch, WHEEL),
            (Deed::Open, CRATE),
            (Deed::Read, LETTER),
            (Deed::Fish, HOOK),
        ];
        for (deed, drawing) in drawings {
            assert_eq!(drawing.len(), GLYPH, "{deed:?} is not {GLYPH} rows tall");
            for line in drawing {
                assert!(
                    line.chars().count() <= GLYPH,
                    "{deed:?} has a row wider than the icon"
                );
            }
            let drawn = drawing
                .iter()
                .flat_map(|line| line.chars())
                .filter(|ink| !ink.is_whitespace())
                .count();
            assert!(drawn > 8, "{deed:?} is nearly blank");
        }
        for (one, _) in drawings {
            for (two, _) in drawings {
                if one != two {
                    assert_ne!(
                        icon_of(one),
                        icon_of(two),
                        "{one:?} and {two:?} are drawn the same"
                    );
                }
            }
        }
    }

    fn icon_of(deed: Deed) -> [&'static str; GLYPH] {
        match deed {
            Deed::Harvest => LEAF,
            Deed::Collect | Deed::TakeUp | Deed::Buy | Deed::Sell => SACK,
            Deed::Chop => AXE,
            Deed::Mine | Deed::Till => PICK,
            Deed::Enter | Deed::Board | Deed::Alight => ARCH,
            Deed::Talk | Deed::Hail => SPEECH,
            Deed::Sit => CHAIR,
            Deed::Hitch | Deed::LetGo => WHEEL,
            Deed::Open => CRATE,
            Deed::Read => LETTER,
            Deed::Fish => HOOK,
        }
    }

    const SCREEN: Vec2 = Vec2::new(960.0, 540.0);
    const BOX: Vec2 = Vec2::new(120.0, 70.0);

    #[test]
    fn the_fade_starts_and_ends_where_it_should_and_eases_between() {
        assert_eq!(eased(0.0), 0.0, "it starts part way on screen");
        assert_eq!(eased(1.0), 1.0, "it never gets all the way there");
        // Clamped: long frames (alt-tab, stalls) overshoot.
        assert_eq!(eased(-3.0), 0.0);
        assert_eq!(eased(4.0), 1.0);

        let step = |at: f32| eased(at + 0.05) - eased(at);
        assert!(step(0.475) > step(0.0), "it starts at full speed");
        assert!(step(0.475) > step(0.95), "it stops dead");

        let mut last = 0.0;
        for tick in 0..=20 {
            let now = eased(tick as f32 / 20.0);
            assert!(now >= last, "the fade went backwards at {tick}");
            last = now;
        }
    }

    #[test]
    fn a_readout_that_rests_hidden_comes_back_at_the_right_strength() {
        let mut app = App::new();
        app.add_systems(Update, fade);
        let part = app
            .world_mut()
            .spawn(BackgroundColor(theme::PANEL.with_alpha(0.8)))
            .id();
        let root = app
            .world_mut()
            .spawn((TargetHud, Appearing::default(), Visibility::Hidden))
            .add_child(part)
            .id();
        let alpha = |app: &App| {
            app.world()
                .entity(part)
                .get::<BackgroundColor>()
                .unwrap()
                .0
                .alpha()
        };
        let set = |app: &mut App, shown: f32, showing: Visibility| {
            let mut root = app.world_mut().entity_mut(root);
            root.get_mut::<Appearing>().unwrap().shown = shown;
            *root.get_mut::<Visibility>().unwrap() = showing;
            app.update();
        };

        for _ in 0..4 {
            set(&mut app, 0.0, Visibility::Hidden);
        }
        set(&mut app, 0.5, Visibility::Inherited);
        assert!((alpha(&app) - 0.8 * eased(0.5)).abs() < 1e-5);

        for _ in 0..4 {
            set(&mut app, 0.0, Visibility::Hidden);
        }
        assert_eq!(alpha(&app), 0.0, "it went out without fading to nothing");
        set(&mut app, 1.0, Visibility::Inherited);
        assert!(
            (alpha(&app) - 0.8).abs() < 1e-5,
            "a rest while hidden lost the unfaded colour"
        );
    }

    #[test]
    fn a_thing_is_introduced_once_and_again_only_when_reached_for() {
        let mut introduced = Introduced::default();
        let (stone, other) = (
            Entity::from_raw_u32(1).unwrap(),
            Entity::from_raw_u32(2).unwrap(),
        );
        assert!(
            introduced.lingers(stone, false, 0.0),
            "met for the first time"
        );
        assert!(introduced.lingers(stone, false, LINGER - 0.1));
        assert!(introduced.lingers(stone, false, 0.2));
        assert!(
            !introduced.lingers(stone, false, 0.0),
            "it outstayed its welcome"
        );

        assert!(
            introduced.lingers(other, false, LINGER + 1.0),
            "a new thing is shown"
        );
        assert!(
            !introduced.lingers(stone, false, 0.0),
            "passing over it again"
        );
        assert!(
            introduced.lingers(stone, true, 0.0),
            "reached for, it comes back"
        );
    }

    #[test]
    fn out_is_slower_than_in() {
        assert!(FADE_OUT > FADE_IN);
        assert!(FADE_IN < 0.2, "the readout is late by {FADE_IN}s");
    }

    #[test]
    fn a_readout_sits_above_what_it_describes() {
        let anchor = Vec2::new(480.0, 300.0);
        let at = place(anchor, BOX, SCREEN);
        assert_eq!(
            at.x + BOX.x / 2.0,
            anchor.x,
            "it is not centred on the thing"
        );
        assert_eq!(at.y + BOX.y, anchor.y, "it is not sitting on its head");
    }

    #[test]
    fn a_readout_with_no_room_above_moves_beside_instead_of_over() {
        // Near the top edge; clamped, the readout would cover the thing.
        let anchor = Vec2::new(480.0, 20.0);
        let at = place(anchor, BOX, SCREEN);
        assert!(
            at.x > anchor.x || at.x + BOX.x < anchor.x,
            "the readout sat on top of the thing at {at:?}"
        );
        assert!(at.y >= EDGE_GAP);
    }

    #[test]
    fn beside_means_the_side_with_room_for_it() {
        let high = 20.0;
        // Hard against the right edge: it has to go left.
        let right_edge = Vec2::new(SCREEN.x - 4.0, high);
        let at = place(right_edge, BOX, SCREEN);
        assert!(
            at.x + BOX.x < right_edge.x,
            "the readout ran off the right edge at {at:?}"
        );

        // Hard against the left: still right, since left has even less room.
        let left_edge = Vec2::new(4.0, high);
        let at = place(left_edge, BOX, SCREEN);
        assert!(at.x >= EDGE_GAP, "the readout ran off the left edge");
    }

    #[test]
    fn a_readout_never_leaves_the_screen() {
        // Includes a thing already off screen (streamed out, camera mid-move).
        for x in [-200.0, 0.0, 4.0, 480.0, SCREEN.x - 4.0, SCREEN.x, 2000.0] {
            for y in [-200.0, 0.0, 4.0, 270.0, SCREEN.y - 4.0, SCREEN.y, 2000.0] {
                let at = place(Vec2::new(x, y), BOX, SCREEN);
                assert!(
                    at.x >= EDGE_GAP && at.y >= EDGE_GAP,
                    "({x}, {y}) placed the readout at {at:?}, off the near edge"
                );
                assert!(
                    at.x + BOX.x <= SCREEN.x - EDGE_GAP + 1e-3
                        && at.y + BOX.y <= SCREEN.y - EDGE_GAP + 1e-3,
                    "({x}, {y}) placed the readout at {at:?}, off the far edge"
                );
            }
        }
    }

    #[test]
    fn a_readout_wider_than_the_window_pins_to_the_near_edge() {
        // The clamp must not put the far edge left of the near one.
        let tiny = Vec2::new(80.0, 60.0);
        let at = place(Vec2::new(40.0, 30.0), BOX, tiny);
        assert_eq!(at, Vec2::splat(EDGE_GAP));
    }

    #[test]
    fn an_offer_out_of_reach_is_greyed_rather_than_bright() {
        assert_ne!(WITHIN_REACH, OUT_OF_REACH);
    }

    #[test]
    fn a_body_with_no_pools_reads_as_having_none_rather_than_empty_ones() {
        // No health at all, not zero health; `paint_rows` drops rows off this.
        let nothing = read_or_nothing(None);
        assert!(nothing.of(Vital::Health).is_none());
        assert!(nothing.of(Vital::Mana).is_none());
        assert!(nothing.of(Vital::Energy).is_none());
    }

    #[test]
    fn a_bar_is_still_unless_the_body_has_something_to_say() {
        assert!(
            mood(false, false, 0.0).is_none(),
            "a bar pulsed for nothing"
        );
        let (which, _) = mood(true, false, 0.0).expect("an empty pool said nothing");
        assert_eq!(which, Vital::Energy, "the wrong bar is complaining");
        assert!(
            mood(false, true, 0.0).is_some(),
            "sitting down showed nothing at all"
        );
    }

    #[test]
    fn being_empty_shouts_louder_than_resting() {
        let both = (0..60)
            .map(|step| mood(true, true, step as f32 / 60.0).expect("empty").1)
            .fold(f32::MIN, f32::max);
        assert!(both > REST_DEPTH, "resting muffled the empty bar: {both}");
    }

    #[test]
    fn resting_glows_gently_rather_than_flashing() {
        assert!(
            REST_RATE < FLASH_RATE,
            "resting is as urgent as running out"
        );
        assert!(REST_DEPTH < FLASH_DEPTH);
    }

    #[test]
    fn the_flash_pulses_and_never_reaches_a_full_bar() {
        let mut lowest = f32::MAX;
        let mut highest = f32::MIN;
        for step in 0..200 {
            let (_, glow) = mood(true, false, step as f32 / 100.0).expect("still empty");
            lowest = lowest.min(glow);
            highest = highest.max(glow);
        }
        assert!(lowest < 0.05, "the flash never goes dark: {lowest}");
        assert!(highest > FLASH_DEPTH * 0.9, "it never lights up: {highest}");
        assert!(
            highest <= FLASH_DEPTH + 1e-5,
            "it went past the bar's colour"
        );
    }

    #[test]
    fn the_flash_is_fast_enough_to_be_seen_at_the_edge_of_vision() {
        // Two flashes a second at the very least; slower reads as a fade.
        assert!(FLASH_RATE >= 2.0);
    }

    #[test]
    fn every_icon_is_square_and_has_something_drawn_in_it() {
        for (which, drawing) in [
            (Vital::Health, HEART),
            (Vital::Mana, DROP),
            (Vital::Energy, BOLT),
        ] {
            assert_eq!(drawing.len(), GLYPH, "{which:?} is not {GLYPH} rows tall");
            for row in drawing {
                assert!(
                    row.chars().count() <= GLYPH,
                    "{which:?} has a row wider than the icon"
                );
            }
            let drawn = drawing
                .iter()
                .flat_map(|row| row.chars())
                .filter(|mark| *mark != ' ')
                .count();
            assert!(drawn > 12, "{which:?} is nearly blank at {drawn} pixels");
        }
    }

    #[test]
    fn an_icon_comes_out_the_size_it_was_drawn() {
        let built = icon(HEART);
        assert_eq!(built.width(), GLYPH as u32);
        assert_eq!(built.height(), GLYPH as u32);
        let data = built.data.as_ref().expect("an icon has pixels");
        assert_eq!(data.len(), GLYPH * GLYPH * 4);

        let lit: Vec<&[u8]> = data.chunks(4).filter(|pixel| pixel[3] > 0).collect();
        assert!(!lit.is_empty());
        assert!(
            lit.iter().all(|pixel| pixel[..3] == [255, 255, 255]),
            "an icon was drawn in a colour of its own"
        );
    }

    #[test]
    fn the_four_pools_are_told_apart_by_colour_and_by_name() {
        let mut seen = Vec::new();
        for which in ORDER {
            assert!(!seen.contains(&which.short()), "two rows named the same");
            seen.push(which.short());
        }
        assert_eq!(seen, vec!["HP", "MP", "EP", "RP"]);

        let channel = |which: Vital, at: usize| which.colour().to_srgba().to_f32_array()[at];
        let (red, green, blue) = (0, 1, 2);

        assert!(channel(Vital::Health, green) > channel(Vital::Health, red));
        assert!(channel(Vital::Health, green) > channel(Vital::Health, blue));

        assert!(channel(Vital::Mana, blue) > channel(Vital::Mana, red));
        assert!(channel(Vital::Mana, blue) > channel(Vital::Mana, green));

        // Yellow is red and green together and short of blue.
        assert!(channel(Vital::Energy, red) > channel(Vital::Energy, blue));
        assert!(channel(Vital::Energy, green) > channel(Vital::Energy, blue));

        assert!(channel(Vital::Rage, red) > channel(Vital::Rage, green));
        assert!(channel(Vital::Rage, red) > channel(Vital::Rage, blue));

        assert_ne!(Vital::Health.colour(), Vital::Rage.colour());
    }

    #[test]
    fn a_readout_shows_nothing_for_a_pool_that_is_not_there() {
        let empty = Vitals::default();
        for which in ORDER {
            assert!(empty.of(which).is_none());
        }

        let some = Vitals {
            health: Some(Pool::new(10)),
            ..default()
        };
        assert!(some.of(Vital::Health).is_some());
        assert!(some.of(Vital::Mana).is_none());
    }

    #[test]
    fn a_blow_taken_or_dealt_is_a_fight_until_rage_would_cool() {
        let mut app = App::new();
        app.init_resource::<Time>().init_resource::<Fray>();
        app.add_systems(Update, watch_the_fray);
        let hit = app
            .world_mut()
            .spawn((Health::new(10), Rage::empty(10)))
            .id();
        let hitter = app
            .world_mut()
            .spawn((Health::new(10), Rage::empty(10)))
            .id();
        app.update();
        assert!(
            !app.world().resource::<Fray>().fighting(hit, 0.0),
            "first seen whole, nobody is fighting"
        );

        app.world_mut().get_mut::<Health>(hit).unwrap().take(3);
        app.world_mut().get_mut::<Rage>(hitter).unwrap().restore(2);
        app.update();
        let fray = app.world().resource::<Fray>();
        assert!(fray.fighting(hit, 0.0), "health taken is a fight");
        assert!(fray.fighting(hitter, 0.0), "rage worked up is a fight");
        assert!(
            !fray.fighting(hit, FRAY_LINGERS + 0.1),
            "the fight never ended"
        );
    }

    fn corner(health: u32, mana: u32, energy: u32) -> App {
        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_systems(Update, show_player);

        let icons = Icons {
            health: Handle::default(),
            mana: Handle::default(),
            energy: Handle::default(),
            leaf: Handle::default(),
            axe: Handle::default(),
            pick: Handle::default(),
            fang: Handle::default(),
            arch: Handle::default(),
            speech: Handle::default(),
            chair: Handle::default(),
            wheel: Handle::default(),
            crate_: Handle::default(),
            letter: Handle::default(),
            hook: Handle::default(),
            sack: Handle::default(),
            skull: Handle::default(),
            flame: Handle::default(),
            shield: Handle::default(),
        };
        app.world_mut().spawn((
            PlayerHud,
            Node::default(),
            children![
                row(ORDER[0], &icons, BAR_WIDTH),
                row(ORDER[1], &icons, BAR_WIDTH),
                row(ORDER[2], &icons, BAR_WIDTH),
            ],
        ));
        app.world_mut().spawn((
            Player,
            Health::new(health),
            Mana::new(mana),
            Energy::new(energy),
        ));
        app.update();
        app
    }

    fn widths(app: &mut App) -> Vec<(Vital, f32)> {
        app.world_mut()
            .query::<(&Fill, &Node)>()
            .iter(app.world())
            .map(|(fill, node)| {
                let Val::Percent(width) = node.width else {
                    panic!("a bar is not sized in per cent");
                };
                (fill.0, width)
            })
            .collect()
    }

    #[test]
    fn a_bar_is_filled_wherever_it_sits_in_the_row() {
        // Regression: the fill is a grandchild of the row, and a two-level
        // walk updated every count but never a bar.
        let mut app = corner(20, 30, 60);
        let full = widths(&mut app);
        assert_eq!(full.len(), 3, "a readout is missing a bar");
        assert!(
            full.iter().all(|(_, width)| *width == 100.0),
            "a full pool did not fill its bar: {full:?}"
        );

        let mut player = app.world_mut().query_filtered::<Entity, With<Player>>();
        let who = player.single(app.world()).expect("a player");
        app.world_mut().get_mut::<Health>(who).unwrap().take(5);
        app.world_mut().get_mut::<Energy>(who).unwrap().take(30);
        app.update();

        let spent = widths(&mut app);
        let of = |which: Vital| spent.iter().find(|(kind, _)| *kind == which).unwrap().1;
        assert_eq!(of(Vital::Health), 75.0, "the health bar did not move");
        assert_eq!(of(Vital::Energy), 50.0, "the energy bar did not move");
        assert_eq!(of(Vital::Mana), 100.0, "an untouched bar moved");
    }

    #[test]
    fn the_count_is_drawn_inside_its_own_bar() {
        // Pools count in tenths (`stats::SCALE`); the bar reads points.
        let mut app = corner(
            20 * crate::actor::stats::SCALE,
            30 * crate::actor::stats::SCALE,
            60 * crate::actor::stats::SCALE,
        );
        let counts: Vec<(Vital, String)> = app
            .world_mut()
            .query::<(&Amount, &Text)>()
            .iter(app.world())
            .map(|(amount, text)| (amount.0, text.0.clone()))
            .collect();

        let said = |which: Vital| {
            counts
                .iter()
                .find(|(kind, _)| *kind == which)
                .map(|(_, said)| said.clone())
                .unwrap_or_default()
        };
        assert_eq!(said(Vital::Health), "20/20");
        assert_eq!(said(Vital::Mana), "30/30");
        assert_eq!(said(Vital::Energy), "60/60");

        let mut counts = app.world_mut().query_filtered::<&ChildOf, With<Amount>>();
        let mut bars = app.world_mut().query_filtered::<&ChildOf, With<Fill>>();
        let troughs: Vec<Entity> = counts.iter(app.world()).map(|of| of.parent()).collect();
        for of in bars.iter(app.world()) {
            assert!(
                troughs.contains(&of.parent()),
                "a bar and its count are not in the same slot"
            );
        }
    }

    #[test]
    fn every_word_on_the_hud_is_drawn_over_a_shadow() {
        // Nothing behind the HUD but the world, so text carries its own background.
        let mut app = corner(20, 30, 60);
        let words = app
            .world_mut()
            .query::<(&Text, Option<&TextShadow>)>()
            .iter(app.world())
            .filter(|(text, _)| !text.0.is_empty())
            .collect::<Vec<_>>();

        assert!(!words.is_empty(), "the readout has no text in it at all");
        for (text, shadow) in words {
            let shadow = shadow.unwrap_or_else(|| panic!("\"{}\" has no shadow", text.0));
            assert_eq!(shadow.color, theme::SHADOW);
            assert!(
                shadow.offset.x >= 1.0 && shadow.offset.y >= 1.0,
                "\"{}\" has a shadow directly behind it, which hides nothing",
                text.0
            );
        }
    }

    #[test]
    fn the_hud_is_drawn_larger_than_the_windows() {
        assert!(SCALE > 1.0);
        assert!(LABEL_TEXT > theme::SMALL_TEXT);
        // And everything in it grew together, or the bars stop lining up.
        assert!(BAR_HEIGHT > 14.0 && ICON > 11.0 && TARGET_WIDTH > 74.0);
    }

    #[test]
    fn a_bar_is_tall_enough_for_the_number_written_in_it() {
        assert!(
            BAR_HEIGHT > BAR_TEXT,
            "the count does not fit in the bar it is drawn in"
        );
    }

    #[test]
    fn both_readouts_draw_the_same_pools_in_the_same_order() {
        // Kept apart only by walking each from its own root (see `paint_rows`).
        assert_eq!(ORDER.len(), 4);
        assert_eq!(ORDER[0], Vital::Health, "health is not the first bar");
        assert_eq!(
            ORDER[ORDER.len() - 1],
            Vital::Rage,
            "the bar that fills during a fight is not the last one"
        );
    }

    #[test]
    fn the_target_readout_is_smaller_than_the_players_own() {
        assert!(TARGET_WIDTH < BAR_WIDTH);
    }
}
