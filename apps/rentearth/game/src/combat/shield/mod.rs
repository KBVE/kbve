//! Energy shields: a pool that takes a blow before health does and comes
//! back when it is left alone, drawn as a shell of light round whatever
//! carries it (`shield.wesl`). A [`Shield`] on anything with a place in the
//! world is all it takes: a drone, and a ship in time.

use bevy::asset::uuid_handle;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use crate::actors::vitals::Pool;

/// Seconds unstruck before it starts to come back, and seconds from empty
/// to full once it does.
const QUIET: f32 = 4.0;
const REFILLS: f32 = 5.0;
/// Seconds a blow goes on showing on it: the shader's.
const RINGS: f32 = 2.5;
/// Blows that show on it at once: the shader's.
const HITS: usize = 4;
/// Its light's colour and brightness, and the cells round it, by the dozen.
const TINT: LinearRgba = LinearRgba::rgb(0.15, 0.6, 1.0);
const BRIGHT: f32 = 1.8;
const CELLS: f32 = 2.0;
/// When what has not happened did, by the shader's clock.
const LONG_AGO: f32 = -1e4;
/// Steps its strength is drawn in, so a refill is not a write a frame.
const STEPS: f32 = 32.0;

const SHADER: Handle<Shader> = uuid_handle!("2c9d7f40-6b1e-4a53-8e72-d05f3b6a91c8");

pub struct ShieldPlugin;

impl Plugin for ShieldPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<ShieldMaterial>::default())
            .add_systems(Startup, compile)
            .add_systems(
                Update,
                (mend, shell, glow)
                    .chain()
                    .run_if(crate::base::state::world_runs),
            );
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Shield {
    pub pool: Pool,
    /// Metres from its carrier's middle to its shell.
    pub radius: f32,
    /// Seconds since it was last struck.
    quiet: f32,
    /// Where from, off its middle, and how many times in all.
    from: Vec3,
    blows: u32,
}

impl Shield {
    pub fn new(most: f32, radius: f32) -> Self {
        Self {
            pool: Pool {
                now: most,
                most,
                regen: most / REFILLS,
            },
            radius,
            quiet: QUIET,
            from: Vec3::Y,
            blows: 0,
        }
    }

    /// Takes a blow that came from `from` (off its middle, in the world's
    /// frame); what it could not take is handed back.
    pub fn take(&mut self, amount: f32, from: Vec3) -> f32 {
        if self.pool.now <= 0.0 {
            return amount;
        }
        let through = (amount - self.pool.now).max(0.0);
        self.pool.spend(amount);
        self.quiet = 0.0;
        self.from = from.normalize_or(Vec3::Y);
        self.blows += 1;
        through
    }

    /// Its most changed, as an upgrade does: what it holds keeps its share.
    pub fn resize(&mut self, most: f32) {
        let share = self.pool.share();
        self.pool.most = most;
        self.pool.now = most * share;
        self.pool.regen = most / REFILLS;
    }

    /// Emptied, as its carrier going down does.
    pub fn fail(&mut self) {
        self.pool.now = 0.0;
        self.quiet = 0.0;
    }
}

#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct ShieldMaterial {
    /// Its colour, and when it last gave out.
    #[uniform(0)]
    tint: Vec4,
    /// Where each blow struck, off its middle, and when.
    #[uniform(1)]
    hits: [Vec4; HITS],
    /// Strength, radius, the lattice's cells by the dozen, brightness.
    #[uniform(2)]
    state: Vec4,
}

impl Material for ShieldMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    /// Both faces: its far side shows through its near.
    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("shield.wesl"),
            "rentearth/shield/shield.wesl".to_owned(),
        ),
    );
}

/// A shield's shell, and what of the shield it was last drawn as.
#[derive(Component)]
struct Shell {
    mesh: Entity,
    material: Handle<ShieldMaterial>,
    strength: f32,
    blows: u32,
    radius: f32,
    /// Which of the hits drawn the next blow takes.
    next: usize,
}

fn mend(time: Res<Time>, mut shields: Query<&mut Shield>) {
    let dt = time.delta_secs();
    for mut shield in &mut shields {
        if shield.quiet < QUIET {
            shield.quiet += dt;
        } else if shield.pool.now < shield.pool.most {
            shield.pool.rest(dt);
        }
    }
}

fn shell(
    mut commands: Commands,
    mut ball: Local<Option<Handle<Mesh>>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ShieldMaterial>>,
    shields: Query<(Entity, &Shield), Without<Shell>>,
) {
    for (entity, shield) in &shields {
        let ball = ball
            .get_or_insert_with(|| {
                meshes.add(Sphere::new(1.0).mesh().ico(5).expect("an icosphere"))
            })
            .clone();
        let material = materials.add(ShieldMaterial {
            tint: TINT.to_vec4().with_w(LONG_AGO),
            hits: [Vec4::Y.with_w(LONG_AGO); HITS],
            state: Vec4::new(-1.0, shield.radius, CELLS, BRIGHT),
        });
        let mesh = commands
            .spawn((
                Mesh3d(ball),
                MeshMaterial3d(material.clone()),
                Transform::from_scale(Vec3::splat(shield.radius)),
                NotShadowCaster,
                NotShadowReceiver,
                ChildOf(entity),
            ))
            .id();
        commands.entity(entity).insert(Shell {
            mesh,
            material,
            strength: -1.0,
            blows: shield.blows,
            radius: shield.radius,
            next: 0,
        });
    }
}

/// The shell drawn as the shield stands, written only when that changes.
fn glow(
    time: Res<Time>,
    mut materials: ResMut<Assets<ShieldMaterial>>,
    mut shields: Query<(&Shield, &mut Shell)>,
    mut places: Query<(&mut Transform, &mut Visibility)>,
) {
    for (shield, mut shell) in &mut shields {
        let strength = (shield.pool.share() * STEPS).ceil() / STEPS;
        let struck = shield.blows != shell.blows;
        // Spent and done ringing, it is not drawn at all.
        let seen = match strength > 0.0 || shield.quiet < RINGS {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        };
        if let Ok((_, mut shown)) = places.get_mut(shell.mesh) {
            shown.set_if_neq(seen);
        }
        let grown = shield.radius != shell.radius;
        if grown {
            shell.radius = shield.radius;
            if let Ok((mut place, _)) = places.get_mut(shell.mesh) {
                place.scale = Vec3::splat(shield.radius);
            }
        }
        if strength == shell.strength && !struck && !grown {
            continue;
        }
        let spent = strength <= 0.0 && shell.strength > 0.0;
        shell.strength = strength;
        shell.blows = shield.blows;
        let Some(mut material) = materials.get_mut(&shell.material) else {
            continue;
        };
        material.state.x = strength;
        material.state.y = shield.radius;
        let now = time.elapsed_secs_wrapped();
        if spent {
            material.tint.w = now;
        }
        if struck {
            material.hits[shell.next] = shield.from.extend(now);
            shell.next = (shell.next + 1) % HITS;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_takes_a_blow_before_health_does_and_hands_back_what_it_cannot() {
        let mut shield = Shield::new(20.0, 1.0);
        assert_eq!(shield.take(8.0, Vec3::X), 0.0);
        assert_eq!(shield.pool.now, 12.0);
        assert_eq!(shield.take(30.0, Vec3::X), 18.0);
        assert_eq!(shield.pool.now, 0.0);
        assert_eq!(shield.take(5.0, Vec3::X), 5.0, "down, it takes nothing");
    }

    #[test]
    fn left_alone_it_comes_back_and_struck_it_waits_again() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(100),
            ))
            .add_systems(Update, mend);
        let mut shield = Shield::new(20.0, 1.0);
        shield.take(20.0, Vec3::X);
        let carrier = app.world_mut().spawn(shield).id();
        let held = |app: &App| app.world().get::<Shield>(carrier).unwrap().pool.now;
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(held(&app), 0.0, "not while it is still ringing");
        for _ in 0..80 {
            app.update();
        }
        assert_eq!(held(&app), 20.0);
    }

    #[test]
    fn resized_it_keeps_its_share() {
        let mut shield = Shield::new(20.0, 1.0);
        shield.take(10.0, Vec3::X);
        shield.resize(60.0);
        assert_eq!(shield.pool.now, 30.0);
    }
}
