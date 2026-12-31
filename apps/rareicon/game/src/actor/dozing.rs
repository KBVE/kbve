//! The sleep bubble: one z, then two, then three, then nothing, over and over.
//!
//! A thought bubble, not a speech bubble -- a cloud with two puffs trailing
//! off it, rather than a box with a tail. Nothing asleep is saying anything.
//!
//! Nothing here knows what is asleep. A body gets [`Dozing`] and the bubble
//! follows it; the body loses it and the bubble goes. The turtle is the first
//! to ask, and the next creature to sleep asks the same way.

use crate::iso::Sprite;
use bevy::prelude::*;

use crate::GameSet;

/// Four frames in a strip: one z, two, three, and an empty one that is the
/// pause between breaths.
///
/// Taller than it is wide because the trail hangs below the cloud. The cloud
/// is sized by what the z's need -- two clear pixels off every edge and two
/// between each z and the next, below which three z's read as one scribble.
pub(crate) const SHEET: &str = "effects/zzz.png";
const FRAME: UVec2 = UVec2::new(28, 32);
const COLUMNS: u32 = 4;
const FRAMES: usize = COLUMNS as usize;

/// Slow enough to read as breathing rather than as a spinner. One per z, plus
/// a fourth beat of nothing, so a whole breath is four of these.
const BREATH_SECONDS: f32 = 0.5;

/// The z's shown, out of [`FRAMES`]; the last beat is the empty one.
const ZEDS: usize = FRAMES - 1;

/// A whole breath: three z's and the pause after them.
const BREATH: f32 = BREATH_SECONDS * FRAMES as f32;

/// How long the bubble takes to arrive and to leave: a straight cut reads as
/// a flicker rather than breathing.
const FADE_SECONDS: f32 = 0.22;

/// How far right of the sleeper the cloud's middle sits, which is what puts
/// the trail over the sleeper rather than the cloud.
const ASIDE: f32 = 12.0;

/// How far the trail's last puff hangs below the middle of the frame.
///
/// Measured off the art: the frame's centre is its origin, and the lowest
/// puff bottoms out fourteen pixels under it. The bubble is hung off this so
/// the trail ends just over the sleeper however tall the sleeper is.
const TRAIL_DROP: f32 = 14.0;

/// Air between the top of the sleeper and the trail's last puff, so the trail
/// rises off it rather than resting on it.
const CLEARANCE: f32 = 2.0;

/// On `ailment`'s overlay layer, which sits inside the 0.001 `flora` leaves
/// between rows.
const BUBBLE_Z: f32 = 0.0005;

/// On anything that should be shown asleep, carrying how far above its origin
/// the bubble hangs. Nothing here puts it on or takes it off.
///
/// The height comes with it rather than being a constant here, because a
/// tucked turtle and a roosting bird are not the same distance up and a
/// constant measured off the first of them would put the second one's bubble
/// inside its head.
#[derive(Component, Debug, Clone, Copy)]
pub struct Dozing {
    /// World units above the body's origin.
    pub over: f32,
}

impl Dozing {
    /// Hung clear of a sleeper that stands `top` tall, `top` being the same
    /// height a creature offers as its [`Quarry`](crate::actor::fauna::Quarry).
    pub fn over(top: f32) -> Self {
        Self {
            over: top + TRAIL_DROP + CLEARANCE,
        }
    }
}

#[derive(Component, Debug)]
struct Bubble {
    /// Seconds into the breath, wrapping at [`BREATH`].
    life: f32,
    /// Counts up once the sleeper has woken, so the bubble fades out instead
    /// of blinking away mid-z.
    leaving: Option<f32>,
}

impl Bubble {
    /// Which of the four cells is showing.
    fn step(&self) -> usize {
        ((self.life / BREATH_SECONDS) as usize).min(FRAMES - 1)
    }

    /// Eased in at the first z and out after the last, and held full in
    /// between, so only the ends of a breath move.
    fn fade(&self) -> f32 {
        if let Some(gone) = self.leaving {
            return eased(1.0 - gone / FADE_SECONDS);
        }
        let shown = BREATH_SECONDS * ZEDS as f32;
        if self.life >= shown {
            return 0.0;
        }
        let arriving = eased(self.life / FADE_SECONDS);
        let leaving = eased((shown - self.life) / FADE_SECONDS);
        arriving.min(leaving)
    }
}

/// Smoothstep, clamped. Linear reads as a lamp on a dimmer; this reads as
/// something drifting off.
fn eased(at: f32) -> f32 {
    let at = at.clamp(0.0, 1.0);
    at * at * (3.0 - 2.0 * at)
}

#[derive(Resource)]
struct BubbleArt {
    sheet: Handle<Image>,
    grid: Handle<TextureAtlasLayout>,
}

pub struct DozingPlugin;

impl Plugin for DozingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load_art).add_systems(
            Update,
            (hang, breathe)
                .chain()
                .in_set(GameSet::Present)
                .run_if(resource_exists::<BubbleArt>),
        );
    }
}

fn load_art(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut grids: ResMut<Assets<TextureAtlasLayout>>,
) {
    commands.insert_resource(BubbleArt {
        sheet: assets.load(SHEET),
        grid: grids.add(TextureAtlasLayout::from_grid(FRAME, COLUMNS, 1, None, None)),
    });
}

/// A child rather than a sibling, so the bubble is carried by whatever moves
/// the body, and a sleeper that goes with its chunk takes its bubble with it
/// without anything here noticing.
fn hang(
    mut commands: Commands,
    art: Res<BubbleArt>,
    dozing: Query<(Entity, &Dozing), Without<Snoring>>,
    woken: Query<(Entity, Option<&Children>), (With<Snoring>, Without<Dozing>)>,
    mut bubbles: Query<&mut Bubble>,
) {
    for (body, dozing) in &dozing {
        let bubble = commands
            .spawn((
                Bubble {
                    life: 0.0,
                    leaving: None,
                },
                Sprite {
                    image: art.sheet.clone(),
                    texture_atlas: Some(TextureAtlas {
                        layout: art.grid.clone(),
                        index: 0,
                    }),
                    ..default()
                },
                Transform::from_xyz(ASIDE, dozing.over, BUBBLE_Z),
                Visibility::Inherited,
            ))
            .id();
        commands.entity(body).add_child(bubble).insert(Snoring);
    }

    for (body, children) in &woken {
        commands.entity(body).remove::<Snoring>();
        for child in children.into_iter().flatten() {
            // Told to go rather than despawned: `breathe` fades it and takes
            // it away at the end, so waking up is not a bubble vanishing
            // mid-z. A body that goes with its chunk still takes its bubble
            // with it, because the bubble is its child.
            if let Ok(mut bubble) = bubbles.get_mut(*child)
                && bubble.leaving.is_none()
            {
                bubble.leaving = Some(0.0);
            }
        }
    }
}

/// So [`hang`] can tell a body that has just fallen asleep from one that is
/// already snoring, without asking the children.
#[derive(Component, Debug, Default)]
struct Snoring;

fn breathe(
    time: Res<Time>,
    mut commands: Commands,
    mut bubbles: Query<(Entity, &mut Bubble, &mut Sprite)>,
) {
    let delta = time.delta_secs();
    for (who, mut bubble, mut sprite) in &mut bubbles {
        if let Some(gone) = bubble.leaving.as_mut() {
            *gone += delta;
            if *gone >= FADE_SECONDS {
                commands.entity(who).despawn();
                continue;
            }
        } else {
            bubble.life = (bubble.life + delta) % BREATH;
        }

        let step = bubble.step();
        if let Some(atlas) = sprite.texture_atlas.as_mut()
            && atlas.index != step
        {
            atlas.index = step;
        }
        sprite.color = sprite.color.with_alpha(bubble.fade());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dormitory() -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<TextureAtlasLayout>>();
        let grid = app
            .world_mut()
            .resource_mut::<Assets<TextureAtlasLayout>>()
            .add(TextureAtlasLayout::from_grid(FRAME, COLUMNS, 1, None, None));
        app.insert_resource(BubbleArt {
            sheet: Handle::default(),
            grid,
        })
        .add_systems(Update, (hang, breathe).chain());
        app
    }

    fn bubbles(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<Bubble>>()
            .iter(world)
            .collect()
    }

    fn tick(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    /// The one thing about the bubble that is not the same for every sleeper.
    #[test]
    fn the_bubble_hangs_off_the_sleeper_rather_than_off_a_constant() {
        let low = Dozing::over(17.0);
        let high = Dozing::over(48.0);
        assert!(high.over > low.over, "every sleeper wears it at one height");
        assert_eq!(high.over - low.over, 48.0 - 17.0, "the air is not the same");
        assert!(low.over > 17.0, "the tail rests on the shell");
    }

    /// The thing a straight cut got wrong: at this size the bubble appearing
    /// and vanishing on a frame boundary reads as a flicker.
    #[test]
    fn a_breath_arrives_and_leaves_rather_than_snapping() {
        let breath = |life: f32| Bubble {
            life,
            leaving: None,
        };

        assert_eq!(breath(0.0).fade(), 0.0, "the first z is already full");
        assert!(breath(FADE_SECONDS / 2.0).fade() > 0.0, "nothing arrived");
        assert!(
            (breath(FADE_SECONDS).fade() - 1.0).abs() < 1e-3,
            "it never reaches full"
        );

        // Held through the middle of the breath, so only the ends move.
        let shown = BREATH_SECONDS * ZEDS as f32;
        assert!((breath(shown / 2.0).fade() - 1.0).abs() < 1e-3);

        assert!(
            breath(shown - FADE_SECONDS / 2.0).fade() < 1.0,
            "no fade out"
        );
        assert_eq!(breath(shown).fade(), 0.0, "the pause is not empty");
        assert_eq!(breath(BREATH - 0.01).fade(), 0.0);
    }

    /// Waking mid-z must not take the bubble with it on that frame.
    #[test]
    fn a_bubble_told_to_go_fades_on_its_way_out() {
        let leaving = |gone: f32| Bubble {
            life: BREATH_SECONDS,
            leaving: Some(gone),
        };
        assert!((leaving(0.0).fade() - 1.0).abs() < 1e-3, "it starts faded");
        assert!(leaving(FADE_SECONDS / 2.0).fade() < 1.0);
        assert_eq!(leaving(FADE_SECONDS).fade(), 0.0, "it never finishes");
    }

    #[test]
    fn a_sleeper_gets_one_bubble_and_only_one() {
        let mut app = dormitory();
        let sleeper = app
            .world_mut()
            .spawn((Transform::default(), Dozing::over(17.0)))
            .id();

        tick(&mut app, 0.0);
        assert_eq!(bubbles(&mut app).len(), 1, "nothing hung over it");
        for _ in 0..20 {
            tick(&mut app, 0.1);
        }
        assert_eq!(bubbles(&mut app).len(), 1, "it is snoring in chorus");

        assert_eq!(
            app.world()
                .get::<Children>(sleeper)
                .map(|kids| kids.len())
                .unwrap_or(0),
            1,
            "the bubble is not carried by the sleeper"
        );
    }

    #[test]
    fn waking_up_takes_the_bubble_with_it() {
        let mut app = dormitory();
        let sleeper = app
            .world_mut()
            .spawn((Transform::default(), Dozing::over(17.0)))
            .id();
        tick(&mut app, 0.0);

        app.world_mut().entity_mut(sleeper).remove::<Dozing>();
        tick(&mut app, 0.0);
        assert!(
            !bubbles(&mut app).is_empty(),
            "the bubble blinked out instead of fading"
        );

        tick(&mut app, FADE_SECONDS);
        assert!(bubbles(&mut app).is_empty(), "it woke up still snoring");
        assert!(
            app.world().get::<Snoring>(sleeper).is_none(),
            "it can never fall asleep again"
        );
    }

    #[test]
    fn a_sleeper_that_goes_with_its_chunk_takes_its_bubble() {
        let mut app = dormitory();
        let sleeper = app
            .world_mut()
            .spawn((Transform::default(), Dozing::over(17.0)))
            .id();
        tick(&mut app, 0.0);
        app.world_mut().entity_mut(sleeper).despawn();

        tick(&mut app, 0.0);
        assert!(bubbles(&mut app).is_empty(), "a bubble over nothing");
    }

    #[test]
    fn the_zs_come_one_at_a_time_and_then_go() {
        let mut app = dormitory();
        app.world_mut()
            .spawn((Transform::default(), Dozing::over(17.0)));
        tick(&mut app, 0.0);

        let bubble = bubbles(&mut app)[0];
        let shown = |app: &App| {
            app.world()
                .get::<Sprite>(bubble)
                .unwrap()
                .texture_atlas
                .as_ref()
                .unwrap()
                .index
        };

        let mut seen = vec![shown(&app)];
        for _ in 0..FRAMES {
            tick(&mut app, BREATH_SECONDS);
            seen.push(shown(&app));
        }
        assert_eq!(seen, vec![0, 1, 2, 3, 0], "the breath is not a cycle");
    }
}
