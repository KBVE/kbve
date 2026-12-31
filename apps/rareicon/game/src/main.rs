//! rareicon — a 2D MMORPG client on Bevy.
//!
//! Only bevy's `2d` feature group is enabled, so 3D types do not resolve. Depth
//! is a sort key on `Transform::translation.z`, not a 3D camera.

mod actor;
#[cfg(any(target_arch = "wasm32", test))]
mod beat;
mod credits;
mod dev;
#[cfg(test)]
mod docs;
mod facts;
mod flyover;
mod front;
mod hitch;
mod i18n;
mod input;
mod iso;
mod itemdefs;
#[cfg(not(target_arch = "wasm32"))]
mod link;
mod mail;
mod museum;
mod net;
#[cfg(target_arch = "wasm32")]
mod offscreen;
#[cfg(target_arch = "wasm32")]
mod page;
// Gated on `pack`, not `web`: gating on `web` alone shipped a WebGL2 module
// with no art. A `#[cfg]` rather than a stub because it embeds a 6 MB file.
#[cfg(feature = "pack")]
mod pack;
mod rehearse;
mod relics;
mod report;
#[cfg(all(feature = "host", not(target_arch = "wasm32")))]
mod saves;
mod scenery;
mod settings;
mod threads;
mod touch;
mod transport;
mod ui;
mod world;

use bevy::prelude::*;

/// Chained in this order in `Update`. The camera must follow after movement or
/// it lags a frame and the scene judders.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum GameSet {
    /// Reads keys and pointer, and steers: velocities, intents, swings begun.
    Input,
    /// Moves bodies by what `Input` decided.
    Movement,
    /// Follows the player to where `Movement` left them.
    Camera,
    /// Changes the rules keep: blows, pools, spells, harvests, drops, the clock.
    Simulate,
    /// Only reads what `Simulate` settled, to draw it: sprites, shadows, UI.
    Present,
    /// Loads and unloads the world around where the player ended up.
    Streaming,
}

/// Every system's allocations counted beside its time, for the hitch log.
#[cfg(feature = "clock")]
#[global_allocator]
static HEAP: bevy_span_clock::Counting = bevy_span_clock::Counting;

fn main() -> AppExit {
    // Before the `App`: every pool worker runs this same `main`, and would
    // otherwise open its own window and GPU.
    if threads::parked_as_worker() {
        return AppExit::Success;
    }
    #[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
    if net::steam::relaunched() {
        return AppExit::Success;
    }
    // `App::run` never returns on the web, so the pool must start first.
    threads::start();

    let mut app = App::new();

    // Before the plugins, not after: see `pack::install`.
    #[cfg(feature = "pack")]
    pack::install(&mut app);
    #[cfg(feature = "dev")]
    dev::rows::install(&mut app);

    // In a browser the game runs only in the worker the page started for it,
    // handed the canvas: see `offscreen`.
    #[cfg(target_arch = "wasm32")]
    {
        let Some(canvas) = offscreen::handed() else {
            web_sys::console::error_1(
                &"rareicon: no canvas was handed over; the game starts in the worker \
                  play.astro starts for it"
                    .into(),
            );
            return AppExit::Success;
        };
        app.add_plugins(
            DefaultPlugins
                .build()
                .disable::<bevy::winit::WinitPlugin>()
                // Gamepads are read through the page's `navigator`.
                .disable::<bevy::gilrs::GilrsPlugin>()
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "rareicon".into(),
                        // The canvas's backing size, which the page set to its
                        // CSS size before handing it over. One backbuffer pixel
                        // per CSS pixel: the page's `pixelated` rule upscales,
                        // so a HiDPI screen shades 4-9x fewer pixels for pixel
                        // art.
                        resolution: bevy::window::WindowResolution::new(
                            canvas.width(),
                            canvas.height(),
                        )
                        .with_scale_factor_override(1.0),
                        ..default()
                    }),
                    // Nothing can close a canvas, and with no winit nothing
                    // would notice if it did.
                    exit_condition: bevy::window::ExitCondition::DontExit,
                    close_when_requested: false,
                    ..default()
                })
                .set(ImagePlugin::default_nearest())
                .set(render())
                .set(bevy::log::LogPlugin {
                    // A tab has no environment for `RUST_LOG` to be in, and the
                    // transports worth reading are all below `info`.
                    filter: dev::asked("log")
                        .unwrap_or_else(|| bevy::log::LogPlugin::default().filter),
                    #[cfg(feature = "clock")]
                    custom_layer: bevy_span_clock::span_clock,
                    ..default()
                }),
        )
        .add_plugins(offscreen::OffscreenPlugin);
    }

    #[cfg(not(target_arch = "wasm32"))]
    let windowless = dev::asked("no_window").is_some();
    #[cfg(not(target_arch = "wasm32"))]
    app.add_plugins({
        let plugins = DefaultPlugins.build();
        // Nothing reaches the screen or takes focus from whoever is at the
        // machine, so a run can be measured while they play. A window with no
        // surface draws nothing, and every frame still runs.
        let plugins = if windowless {
            plugins
                .disable::<bevy::winit::WinitPlugin>()
                .disable::<bevy::gilrs::GilrsPlugin>()
        } else {
            plugins
        };
        plugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "rareicon".into(),
                    // `RAREICON_SCALE=1` shades one backbuffer pixel per
                    // window point, as a browser's canvas does: on a Retina
                    // screen the native canvas is otherwise four times the
                    // pixels any player's is.
                    // `RAREICON_WINDOW=2560x1440` opens it that size, for a
                    // picture of the interface on a large screen.
                    resolution: {
                        let (w, h) = dev::asked("window")
                            .and_then(|size| {
                                let (w, h) = size.split_once('x')?;
                                Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
                            })
                            .unwrap_or((1280, 720));
                        match settings::scale() {
                            Some(scale) => bevy::window::WindowResolution::new(w, h)
                                .with_scale_factor_override(scale),
                            None => (w, h).into(),
                        }
                    },
                    // `RAREICON_VSYNC=off` measures what a frame costs rather
                    // than how often the display takes one: a ProMotion panel
                    // falls back to 60Hz once frames miss 120Hz, and every
                    // frame then reads 16.7ms whatever it spent.
                    present_mode: match settings::asked("vsync").as_deref() {
                        Some("off") => bevy::window::PresentMode::AutoNoVsync,
                        _ => bevy::window::PresentMode::AutoVsync,
                    },
                    // A picture taken unattended takes no focus from whoever
                    // is at the machine; see `dev::menu`.
                    focused: dev::asked("frame_shot").is_none(),
                    ..default()
                }),
                ..default()
            })
            .set(ImagePlugin::default_nearest())
            .set(render())
            .set(bevy::log::LogPlugin {
                filter: dev::asked("log").unwrap_or_else(|| bevy::log::LogPlugin::default().filter),
                #[cfg(feature = "clock")]
                custom_layer: bevy_span_clock::span_clock,
                ..default()
            })
    });
    #[cfg(not(target_arch = "wasm32"))]
    if windowless {
        app.add_plugins(bevy::app::ScheduleRunnerPlugin::run_loop(
            std::time::Duration::ZERO,
        ));
    }

    play(&mut app);
    app.run()
}

/// wgpu checks every indirect draw's arguments in a compute pass of its own
/// before the draw, which bevy turns off in a release build -- except where
/// DX12 may be the backend, and its backends are all of them, DX12 among
/// them, on a Mac and in a browser too. The arguments are bevy's own, written
/// by its own preprocessing; the pass was 0.4ms a frame and its bookkeeping
/// as much again. DX12 needs it, so Windows keeps it.
fn render() -> bevy::render::RenderPlugin {
    use bevy::render::settings::{InstanceFlags, WgpuSettings};

    let mut wgpu = WgpuSettings::default();
    if cfg!(not(target_os = "windows")) {
        wgpu.instance_flags
            .remove(InstanceFlags::VALIDATION_INDIRECT_CALL);
        wgpu.instance_flags = wgpu.instance_flags.with_env();
    }
    bevy::render::RenderPlugin {
        render_creation: wgpu.into(),
        ..default()
    }
}

/// Everything but the window and renderer, so a test can build the same schedule.
fn play(app: &mut App) {
    app.configure_sets(
        Update,
        (
            GameSet::Input,
            GameSet::Movement,
            GameSet::Camera,
            GameSet::Simulate,
            GameSet::Present,
            GameSet::Streaming,
        )
            .chain()
            .run_if(world::ground_ready),
    )
    .add_plugins((
        (
            front::FrontPlugin,
            flyover::FlyoverPlugin,
            world::WorldPlugin,
        ),
        // The pond and what it does to whatever is standing in it, grouped
        // because a tuple of plugins only goes to sixteen.
        (
            world::clouds::CloudsPlugin,
            world::water::WaterPlugin,
            world::reflect::ReflectPlugin,
            world::ripple::RipplePlugin,
            world::wade::WadePlugin,
        ),
        (
            actor::player::PlayerPlugin,
            actor::party::PartyPlugin,
            actor::duty::DutyPlugin,
            actor::memao::MemaoPlugin,
            actor::drink::DrinkPlugin,
            actor::seat::SeatPlugin,
            actor::airdrop::AirdropPlugin,
            actor::attire::AttirePlugin,
            actor::adventurer::AdventurerPlugin,
        ),
        actor::camera::CameraPlugin,
        scenery::footprints::FootprintsPlugin,
        scenery::flora::FloraPlugin,
        scenery::stone::StonePlugin,
        scenery::tree::TreePlugin,
        actor::solid::SolidPlugin,
        scenery::portal::PortalPlugin,
        ui::readout::ReadoutPlugin,
        scenery::harvest::HarvestPlugin,
        ui::inventory::InventoryPlugin,
        (ui::UiPlugin, ui::party::PartyBarPlugin),
    ))
    // Split across tuples: Bevy implements `Plugins` for tuples up to fifteen.
    .add_plugins((
        scenery::chop::ChopPlugin,
        actor::shadow::ShadowPlugin,
        world::daylight::DaylightPlugin,
        actor::fauna::FaunaPlugin,
        actor::fauna::bird::BirdPlugin,
        actor::fauna::worm::WormPlugin,
        actor::vitals::VitalsPlugin,
        actor::downed::DownedPlugin,
        (
            actor::ailment::AilmentPlugin,
            actor::dozing::DozingPlugin,
            actor::blood::BloodPlugin,
        ),
        actor::combat::CombatPlugin,
        input::InputPlugin,
        (
            scenery::mine::MinePlugin,
            scenery::fishing::FishingPlugin,
            scenery::regrow::RegrowPlugin,
            transport::airship::AirshipPlugin,
            transport::boat::BoatPlugin,
            scenery::built::BuiltPlugin,
            scenery::cart::CartPlugin,
            (
                scenery::cells::CellsPlugin,
                scenery::stall::StallPlugin,
                scenery::laid::LaidPlugin,
                scenery::lying::LyingPlugin,
            ),
        ),
        ui::hud::HudPlugin,
        ui::floater::FloaterPlugin,
        (ui::slain::SlainPlugin, ui::breaking::BreakingPlugin),
    ))
    .add_plugins(actor::fauna::dragon::DragonPlugin)
    .add_plugins(scenery::dust::DustPlugin)
    .add_plugins((
        actor::fauna::slime::SlimePlugin,
        actor::fauna::turtle::TurtlePlugin,
        actor::blessing::BlessingPlugin,
        actor::spell::SpellPlugin,
        (
            actor::bolt::BoltPlugin,
            actor::shard::ShardPlugin,
            actor::frost::FrostPlugin,
        ),
        actor::minion::MinionPlugin,
        actor::summoning::SummoningPlugin,
        ui::hotbar::HotbarPlugin,
        scenery::spoils::SpoilsPlugin,
        scenery::pocket::PocketPlugin,
        scenery::canopy::CanopyPlugin,
        (
            scenery::wind::WindPlugin,
            scenery::cloth::ClothPlugin,
            scenery::flag::FlagPlugin,
        ),
        dev::shot::ShotPlugin,
        // Empty without the `net` feature; every plugin above runs either way.
        net::NetPlugin,
        hitch::HitchPlugin,
    ))
    .add_plugins((
        (
            ui::almanac::AlmanacPlugin,
            ui::map::MapPlugin,
            ui::pins::PinPlugin,
        ),
        ui::dice::DicePlugin,
        ui::thievery::ThieveryPlugin,
        (ui::craft::CraftPlugin, mail::MailPlugin),
        scenery::drift::DriftPlugin,
        // Inert unless `RAREICON_CLOCK` is set, or the page asks with `?clock=`.
        dev::spend::SpendPlugin,
        // Inert unless the page asks with `?frames=1`, or `RAREICON_MAP_SHOT` /
        // `RAREICON_PANEL_SHOT` name a picture.
        (
            dev::frames::FramesPlugin,
            dev::chart::ChartPlugin,
            dev::panel::PanelShotPlugin,
            dev::menu::MenuDrivePlugin,
        ),
        // Inert unless `RAREICON_LAB_OVERLAY` names a cliff lab render.
        (dev::lab::LabPlugin, museum::MuseumPlugin),
        // Inert unless `RAREICON_PIPELINES` is set, and empty without `dev`.
        (dev::pipelines::PipelinesPlugin, dev::reload::ReloadPlugin),
        // Inert unless `RAREICON_PASSES` is set.
        dev::passes::PassesPlugin,
        // Inert unless `RAREICON_SOAK` names how long to play for,
        // `RAREICON_RIDE_LOG` where to write, or `RAREICON_LIFT_PROBE` is set.
        (
            dev::soak::SoakPlugin,
            dev::ride::RidePlugin,
            dev::lift::LiftProbePlugin,
        ),
        touch::TouchPlugin,
        rehearse::RehearsePlugin,
        // Inert unless the page names where to send it, which it does online.
        report::ReportPlugin,
        iso::IsoPlugin,
    ));
    // Inert unless `RAREICON_PLAYTHROUGH` is set.
    #[cfg(all(feature = "host", not(target_arch = "wasm32")))]
    app.add_plugins(dev::playthrough::PlaythroughPlugin);
    #[cfg(feature = "dev")]
    app.add_plugins(dev::rows::RowsPlugin);
}

#[cfg(test)]
mod tests {
    use bevy::ecs::schedule::ScheduleLabel;

    use super::*;

    /// A cycle between two plugins' edges is a panic at startup, not a compile
    /// error, and no other test builds every plugin into one schedule.
    #[test]
    fn every_plugin_fits_one_schedule() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            bevy::image::ImagePlugin::default_nearest(),
            bevy::input::InputPlugin,
            bevy::mesh::MeshPlugin,
            bevy::state::app::StatesPlugin,
        ));
        app.init_asset::<bevy::shader::Shader>();
        play(&mut app);
        app.finish();
        app.cleanup();

        for label in [Update.intern(), FixedUpdate.intern(), PostUpdate.intern()] {
            let built = app
                .world_mut()
                .try_schedule_scope(label, |world, schedule| schedule.initialize(world));
            if let Ok(Err(error)) = built {
                panic!("{label:?}: {error}");
            }
        }
    }
}
