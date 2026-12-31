//! Debug readout of the ground underfoot and the worst recent frame. `F3` hides it.

use bevy::prelude::*;
use bevy::text::FontSize;

use crate::GameSet;
use crate::actor::player::Player;
use crate::actor::vitals::Health;
use crate::input::Touched;
use crate::iso::GroundBuilding;
use crate::world::chunk::{ChunkCoord, TILE_SIZE, world_to_tile};
use crate::world::terrain::{Footing, footing_at, is_dry, is_sunlit, water_depth, water_shore};

const TOGGLE: KeyCode = KeyCode::F3;

const INK: Color = Color::srgb(0.84, 0.86, 0.82);
const BACKING: Color = Color::srgba(0.09, 0.10, 0.12, 0.78);
const SIZE: f32 = 13.0;

/// Two seconds at sixty: long enough to catch a chunk-boundary hitch, short
/// enough to clear once it stops. The worst frame matters, not the average.
const WINDOW: usize = 120;

#[derive(Resource)]
struct Frames {
    seen: [f32; WINDOW],
    next: usize,
}

impl Default for Frames {
    fn default() -> Self {
        Self {
            seen: [0.0; WINDOW],
            next: 0,
        }
    }
}

impl Frames {
    fn note(&mut self, seconds: f32) {
        self.seen[self.next] = seconds * 1000.0;
        self.next = (self.next + 1) % WINDOW;
    }

    fn worst(&self) -> f32 {
        self.seen.iter().copied().fold(0.0, f32::max)
    }
}

#[derive(Component)]
struct Readout;

pub struct ReadoutPlugin;

impl Plugin for ReadoutPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Frames>()
            .add_systems(Startup, spawn)
            .add_systems(
                Update,
                (toggle, report, make_way_for_war).in_set(GameSet::Present),
            );
    }
}

/// Logical pixels from the top a war's readout stands, under its banners,
/// tally and four reports.
const UNDER_THE_TALLY: f32 = 128.0;

/// In War Sim the bottom left is the command card: the readout goes to the
/// top middle, under the tally, and back to the corner after.
fn make_way_for_war(
    war: Option<Res<crate::front::WarSim>>,
    mut moved: Local<bool>,
    mut readout: Query<(&mut Node, &mut UiTransform), With<Readout>>,
) {
    if war.is_some() == *moved {
        return;
    }
    *moved = war.is_some();
    for (mut node, mut shift) in &mut readout {
        if *moved {
            node.top = Val::Px(UNDER_THE_TALLY);
            node.bottom = Val::Auto;
            node.left = Val::Percent(50.0);
            *shift = UiTransform::from_translation(Val2::percent(-50.0, 0.0));
        } else {
            node.top = Val::Auto;
            node.bottom = Val::Px(12.0);
            node.left = Val::Px(12.0);
            *shift = UiTransform::IDENTITY;
        }
    }
}

fn spawn(mut commands: Commands) {
    commands.spawn((
        Readout,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(SIZE),
            ..default()
        },
        TextColor(INK),
        BackgroundColor(BACKING),
        UiTransform::IDENTITY,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(12.0),
            bottom: Val::Px(12.0),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(6.0)),
            ..default()
        },
    ));
}

fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    touched: Option<Res<Touched>>,
    mut readout: Query<&mut Node, With<Readout>>,
) {
    // A phone has no F3 to put it away, and the stick is drawn over it.
    if touched.is_some_and(|touched| touched.is_changed() && touched.0) {
        for mut node in &mut readout {
            node.display = Display::None;
        }
        return;
    }
    if !keys.just_pressed(TOGGLE) {
        return;
    }
    for mut node in &mut readout {
        node.display = match node.display {
            Display::None => Display::Flex,
            _ => Display::None,
        };
    }
}

fn report(
    player: Query<(&Transform, Option<&Health>), With<Player>>,
    mut readout: Query<(&mut Text, &Node), With<Readout>>,
    mut frames: ResMut<Frames>,
    forge: Res<GroundBuilding>,
    levels: Res<crate::world::levels::Levels>,
    trails: Res<crate::world::route::Trails>,
    time: Res<Time>,
    // Sampling the fields is not free, and the ground only changes across a grid line.
    mut ground: Local<Option<(Spot, String)>>,
) {
    // Noted even while hidden, so turning it on does not restart the window.
    frames.note(time.delta_secs());
    let Ok((mut text, node)) = readout.single_mut() else {
        return;
    };
    if node.display == Display::None {
        return;
    }
    let Ok((transform, health)) = player.single() else {
        return;
    };

    let at = transform.translation.truncate();
    let spot = spot(at);
    let mut said = match ground.as_ref() {
        Some((was, said)) if *was == spot => said.clone(),
        _ => {
            let said = describe(spot);
            *ground = Some((spot, said.clone()));
            said
        }
    };
    if let Some(health) = health {
        said.push_str(&format!("\nhealth {}/{}", health.now(), health.most()));
    }
    said.push_str(&format!(
        "\nworst {:.1}ms   forging {}   levels {}   routing {}",
        frames.worst(),
        forge.in_flight(),
        levels.ready(),
        trails.working()
    ));
    // Only on change: rewriting the same string re-lays-out and re-rasterises it.
    if text.0 != said {
        text.0 = said;
    }
}

/// All of a position that [`describe`] reads.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Spot {
    tile: IVec2,
    corner: IVec2,
}

/// The ground is read at the nearest grid corner, not the tile's own: fields are
/// sampled at corners, so the nearest one is what is actually under the foot.
fn spot(at: Vec2) -> Spot {
    Spot {
        tile: world_to_tile(at),
        corner: (at / TILE_SIZE as f32).round().as_ivec2(),
    }
}

fn describe(Spot { tile, corner }: Spot) -> String {
    let chunk = ChunkCoord::from_tile(tile).0;

    let footing = footing_at(corner);
    let mut country = Vec::new();
    if is_dry(corner) {
        country.push("dry");
    }
    country.push(if is_sunlit(corner) { "sun" } else { "shade" });

    let mut said = format!(
        "{}\ntile {},{}   chunk {},{}\n{}",
        footing.name(),
        tile.x,
        tile.y,
        chunk.x,
        chunk.y,
        country.join(" - "),
    );
    // Dry land reads nought for both; omit the line rather than print zeros.
    let depth = water_depth(corner);
    let shore = water_shore(corner);
    if footing == Footing::Water || shore > 0.0 {
        said.push_str(&format!("\ndepth {depth:.2}   shore {shore:.2}"));
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_puts_the_readout_away() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Touched>()
            .add_systems(Update, toggle);
        let readout = app.world_mut().spawn((Readout, Node::default())).id();
        let shown = |app: &App| app.world().get::<Node>(readout).unwrap().display;

        app.update();
        assert_ne!(shown(&app), Display::None);

        app.world_mut().resource_mut::<Touched>().0 = true;
        app.update();
        assert_eq!(shown(&app), Display::None);
    }

    #[test]
    fn it_names_the_tile_the_feet_are_on() {
        assert!(describe(spot(Vec2::new(8.0, 8.0))).contains("tile 0,0"));
        assert!(describe(spot(Vec2::new(-1.0, -1.0))).contains("tile -1,-1"));
    }

    #[test]
    fn it_finds_every_kind_of_ground_somewhere() {
        let mut seen = std::collections::BTreeSet::new();
        for y in (-400..400).step_by(3) {
            for x in (-400..400).step_by(3) {
                seen.insert(footing_at(IVec2::new(x, y)).name());
            }
        }
        for name in [
            "water",
            "wet sand",
            "hollow",
            "sand",
            "trail",
            "bare earth",
            "dry grass",
            "grass",
        ] {
            assert!(seen.contains(name), "no {name} anywhere: {seen:?}");
        }
    }

    #[test]
    fn it_says_how_deep_the_water_is_only_where_there_is_water() {
        let mut wet = None;
        let mut dry = None;
        for y in -400..400 {
            for x in -400..400 {
                let at = IVec2::new(x, y).as_vec2() * TILE_SIZE as f32;
                let said = describe(spot(at));
                if said.starts_with("water") {
                    wet = Some(said);
                } else if said.starts_with("grass") && water_shore(IVec2::new(x, y)) == 0.0 {
                    dry = Some(said);
                }
                if wet.is_some() && dry.is_some() {
                    break;
                }
            }
        }
        assert!(wet.expect("no water anywhere").contains("depth"));
        assert!(!dry.expect("no grass anywhere").contains("depth"));
    }
}
