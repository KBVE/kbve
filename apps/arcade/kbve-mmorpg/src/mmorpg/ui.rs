//! The heads-up display: what you are, what you have selected, and what you
//! can press.
//!
//! egui rather than bevy_ui, because this is the kind of interface that changes
//! every time the design does, and an immediate-mode pass costs nothing to
//! rewrite. It also matches `erust`, which pins the same egui version, so a
//! widget written against `egui::Ui` in either place works in both.
//!
//! Nothing here decides anything. Every value shown is read from the `combat`
//! components; if a bar is wrong, the bug is upstream of this file.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use bevy_inventory::{Inventory, ItemKind};
use bevy_skills::SkillProfile;
use combat::{AbilityBar, ActiveEffects, Casting, Combatant, Dead};

use super::combat::{Faction, Reviving, Target};
use super::inventory::{Loot, SLOTS};
use super::player::Player;
use super::skills::combat_levels;
use super::theme::ACTIVE;

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(EguiPlugin::default()).add_systems(
            EguiPrimaryContextPass,
            // The theme is applied first and every frame. egui holds its style
            // in the context rather than in a resource, and a context can be
            // rebuilt -- a window change, a new primary camera -- so setting it
            // once at startup is a theme that silently reverts later.
            (
                apply_theme,
                draw_frames,
                draw_defeat,
                draw_inventory,
                draw_skills,
                draw_action_bar,
            )
                .chain(),
        );

        // Only this build knows there is a server to be connected to.
        #[cfg(feature = "net")]
        app.add_systems(
            EguiPrimaryContextPass,
            (draw_link, draw_nameplates).after(apply_theme),
        );
    }
}

/// Whether this player is actually in the shared world.
///
/// The game is playable either way -- an unreachable server leaves the
/// single-player world running -- which is exactly why this has to be on
/// screen. Without it the two outcomes are indistinguishable: a player alone in
/// a world they believe is shared has no way to tell a quiet server from a
/// broken connection, and neither has anyone reading a bug report about it.
#[cfg(feature = "net")]
fn draw_link(mut contexts: EguiContexts, session: Res<super::net::Session>) -> Result {
    use super::net::Link;

    let (colour, text) = match &session.link {
        Link::Asking => (ACTIVE.yellow, "connecting".to_owned()),
        Link::Joining => (ACTIVE.yellow, "joining".to_owned()),
        Link::Playing => (
            ACTIVE.green,
            match &session.name {
                Some(name) if session.guest => format!("online as {name} (guest)"),
                Some(name) => format!("online as {name}"),
                None => "online".to_owned(),
            },
        ),
        Link::Offline(reason) => (ACTIVE.red, format!("offline — {reason}")),
    };

    egui::Window::new("link")
        .title_bar(false)
        .resizable(false)
        .anchor(egui::Align2::RIGHT_TOP, [-16.0, 16.0])
        .show(contexts.ctx_mut()?, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 4.0, colour);
                ui.label(egui::RichText::new(text).color(ACTIVE.subtext0).size(12.0));
            });
        });
    Ok(())
}

/// How far above a character's origin its name floats, and how far away a name
/// stops being drawn at all.
///
/// The origin is the middle of the capsule, so this clears the head rather than
/// the feet. The cull is there because a name is legible long after the body
/// under it has become four pixels, and forty of them stacked on the horizon is
/// not a crowd, it is a wall of text.
#[cfg(feature = "net")]
const NAMEPLATE_RISE: f32 = 1.35;
#[cfg(feature = "net")]
const NAMEPLATE_RANGE: f32 = 60.0;

/// Name every other player in the world, above their head.
///
/// Painted rather than laid out: these follow bodies that move every frame, and
/// an egui window per player would be a window whose position is the only thing
/// it ever has to say. The layer is `Background` so the HUD's own windows are
/// drawn over the top of a name rather than under it.
///
/// Guests are named in the muted colour and signed-in players in the bright
/// one. That distinction used to be the capsule's tint, and it goes here now
/// that a remote player is wearing a body instead: which of the two people in
/// front of you owns their name is worth seeing at a glance, and the alternative
/// -- tinting the rig -- would mean cloning a material per player to say it.
///
/// No depth test: egui paints over the scene, so a name is visible through the
/// hill its owner is standing behind. The range cull is what keeps that from
/// being a map-wide x-ray.
///
/// Puppets only, which is every replicated player except you. Your own
/// replicated entity carries a name too, and it does not stand where you do --
/// it is the server's copy of you, and the body you steer is local -- so naming
/// it would hang your name over a spot you are walking away from.
#[cfg(feature = "net")]
fn draw_nameplates(
    mut contexts: EguiContexts,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    others: Query<
        (
            &GlobalTransform,
            &mmorpg_net::PlayerName,
            &mmorpg_net::Guest,
        ),
        With<super::character::Puppet>,
    >,
) -> Result {
    let Ok((camera, view)) = cameras.single() else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?;
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("nameplates"),
    ));
    let eye = view.translation();

    for (at, name, guest) in &others {
        let head = at.translation() + Vec3::Y * NAMEPLATE_RISE;
        if eye.distance(head) > NAMEPLATE_RANGE {
            continue;
        }
        // An `Err` here is a point behind the camera, which is the common case
        // for everyone standing behind you.
        let Ok(screen) = camera.world_to_viewport(view, head) else {
            continue;
        };
        let colour = if guest.0 {
            ACTIVE.subtext0
        } else {
            ACTIVE.lavender
        };
        // `world_to_viewport` measures from `logical_viewport_rect`, which is
        // the same logical-pixel space egui lays out in, so the point goes
        // straight across. Scaling it by the window's pixel ratio -- which
        // looked right on a 1x display and put every name at half its offset on
        // a retina one -- is the bug this comment exists to prevent.
        painter.text(
            egui::pos2(screen.x, screen.y),
            egui::Align2::CENTER_BOTTOM,
            &name.0,
            egui::FontId::proportional(13.0),
            colour,
        );
    }
    Ok(())
}

const HEALTH_COLOUR: egui::Color32 = ACTIVE.red;
const RESOURCE_COLOUR: egui::Color32 = ACTIVE.blue;
const CAST_COLOUR: egui::Color32 = ACTIVE.yellow;

fn apply_theme(mut contexts: EguiContexts) -> Result {
    ACTIVE.apply(contexts.ctx_mut()?);
    Ok(())
}

/// A labelled bar.
///
/// egui's own `ProgressBar` cannot show a value and a fraction that disagree --
/// "142 / 220" beside a bar that is 64% full -- and in a game the number is
/// what a player reads to decide whether one more hit will do it.
fn bar(ui: &mut egui::Ui, fraction: f32, text: &str, colour: egui::Color32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 18.0), egui::Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, 2.0, ACTIVE.crust);

    let mut filled = rect;
    filled.set_width(rect.width() * fraction.clamp(0.0, 1.0));
    painter.rect_filled(filled, 2.0, colour);

    painter.rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0, ACTIVE.surface1),
        egui::StrokeKind::Inside,
    );

    // On the bar's own colour rather than white: the fill is a light pastel, and
    // white text on Catppuccin red is close to unreadable.
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(12.0),
        ACTIVE.crust,
    );
}

/// The player's own frame, and the target's beside it.
fn draw_frames(
    mut contexts: EguiContexts,
    player: Query<(&Combatant, &Target, Option<&Casting>), With<Player>>,
    others: Query<(&Combatant, &ActiveEffects, Option<&Faction>, Has<Dead>)>,
) -> Result {
    let Ok((combatant, target, casting)) = player.single() else {
        return Ok(());
    };

    egui::Window::new("player")
        .title_bar(false)
        .resizable(false)
        .anchor(egui::Align2::LEFT_TOP, [16.0, 16.0])
        .show(contexts.ctx_mut()?, |ui| {
            ui.set_width(220.0);
            ui.label(egui::RichText::new("You").strong().color(ACTIVE.lavender));

            let health = &combatant.health;
            bar(
                ui,
                health.fraction(),
                &format!("{} / {}", health.current().max(0), health.max()),
                HEALTH_COLOUR,
                220.0,
            );

            let resource = &combatant.resource;
            let fraction = resource.current() as f32 / resource.max().max(1) as f32;
            bar(
                ui,
                fraction,
                &format!("{} / {}", resource.current(), resource.max()),
                RESOURCE_COLOUR,
                220.0,
            );

            // Only while casting. A cast bar that is always present, and empty
            // most of the time, teaches a player to stop looking at it.
            if let Some(casting) = casting {
                ui.add_space(4.0);
                bar(
                    ui,
                    casting.cast.progress(),
                    &format!("Casting slot {}", casting.slot + 1),
                    CAST_COLOUR,
                    220.0,
                );
            }
        });

    let Some((combatant, effects, faction, dead)) =
        target.0.and_then(|entity| others.get(entity).ok())
    else {
        return Ok(());
    };

    egui::Window::new("target")
        .title_bar(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 16.0])
        .show(contexts.ctx_mut()?, |ui| {
            ui.set_width(220.0);

            let name = match faction {
                Some(Faction::Hostile) => "Hostile",
                Some(Faction::Friendly) => "Friendly",
                None => "Target",
            };
            let accent = match faction {
                Some(Faction::Hostile) => ACTIVE.red,
                Some(Faction::Friendly) => ACTIVE.green,
                None => ACTIVE.subtext0,
            };
            ui.label(egui::RichText::new(name).strong().color(accent));

            let health = &combatant.health;
            bar(
                ui,
                if dead { 0.0 } else { health.fraction() },
                &if dead {
                    "Dead".to_string()
                } else {
                    format!("{} / {}", health.current().max(0), health.max())
                },
                HEALTH_COLOUR,
                220.0,
            );

            // Effects, so a poison that is doing the work is visible as the
            // reason the health bar keeps moving with nobody attacking.
            if !effects.0.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for effect in &effects.0 {
                        ui.label(
                            egui::RichText::new(format!("{:?} x{}", effect.kind, effect.stacks))
                                .small()
                                .color(if effect.kind.is_harmful() {
                                    ACTIVE.maroon
                                } else {
                                    ACTIVE.green
                                }),
                        );
                    }
                });
            }
        });

    Ok(())
}

/// The four slots along the bottom, with what is stopping each of them.
/// The bag, as `bevy_inventory` currently holds it.
///
/// Slots rather than a flat list, because a stack that split across two of them
/// is the state a player needs to see; a summed total would hide it.
/// Says so when you are dead, and for how much longer.
///
/// Without this the respawn reads as a teleport: the screen carries on, the
/// camera keeps following a body that has stopped answering the keyboard, and
/// six seconds later you are standing somewhere else. The count is the part
/// that makes it a rule rather than a glitch -- it tells the player the world
/// is going to fix this, and when.
fn draw_defeat(mut contexts: EguiContexts, player: Query<&Reviving, With<Player>>) -> Result {
    let Ok(reviving) = player.single() else {
        return Ok(());
    };

    egui::Area::new(egui::Id::new("defeat"))
        .anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0])
        .show(contexts.ctx_mut()?, |ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new("You died")
                        .size(34.0)
                        .strong()
                        .color(HEALTH_COLOUR),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "back on your feet in {:.0}",
                        reviving.0.max(0.0).ceil()
                    ))
                    .size(16.0)
                    .color(ACTIVE.lavender),
                );
            });
        });

    Ok(())
}

fn draw_skills(mut contexts: EguiContexts, profile: Query<&SkillProfile, With<Player>>) -> Result {
    let Ok(profile) = profile.single() else {
        return Ok(());
    };

    egui::Window::new("skills")
        .title_bar(false)
        .resizable(false)
        .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -16.0])
        .show(contexts.ctx_mut()?, |ui| {
            ui.set_width(160.0);
            ui.label(
                egui::RichText::new("Skills")
                    .strong()
                    .color(ACTIVE.lavender),
            );

            for (name, level) in combat_levels(profile) {
                ui.horizontal(|ui| {
                    ui.label(name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(format!("{level}")).color(ACTIVE.green));
                    });
                });
            }
        });

    Ok(())
}

fn draw_inventory(mut contexts: EguiContexts, inventory: Res<Inventory<Loot>>) -> Result {
    egui::Window::new("inventory")
        .title_bar(false)
        .resizable(false)
        .anchor(egui::Align2::RIGHT_TOP, [-16.0, 16.0])
        .show(contexts.ctx_mut()?, |ui| {
            ui.set_width(160.0);
            ui.label(
                egui::RichText::new(format!("Bag  {}/{}", inventory.items.len(), SLOTS))
                    .strong()
                    .color(ACTIVE.lavender),
            );

            if inventory.items.is_empty() {
                ui.label(egui::RichText::new("empty").color(ACTIVE.overlay1));
                return;
            }

            for stack in &inventory.items {
                ui.horizontal(|ui| {
                    ui.label(stack.kind.display_name());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("{}", stack.quantity)).color(ACTIVE.yellow),
                        );
                    });
                });
            }
        });

    Ok(())
}

fn draw_action_bar(
    mut contexts: EguiContexts,
    player: Query<(&AbilityBar, &Combatant), With<Player>>,
) -> Result {
    let Ok((bar_state, combatant)) = player.single() else {
        return Ok(());
    };

    egui::Window::new("actions")
        .title_bar(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -20.0])
        .show(contexts.ctx_mut()?, |ui| {
            ui.horizontal(|ui| {
                for (index, slot) in bar_state.slots.iter().enumerate() {
                    let cooling = !slot.cooldown.is_ready();
                    let affordable = combatant.resource.can_afford(slot.ability.cost);

                    // The reason a slot is unusable is worth more than the fact
                    // of it: out of mana and on cooldown want different actions
                    // from the player.
                    let colour = if cooling {
                        ACTIVE.surface0
                    } else if !affordable {
                        ACTIVE.surface1
                    } else {
                        ACTIVE.surface2
                    };

                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(56.0, 56.0), egui::Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(rect, 4.0, colour);

                    // A ready slot is outlined; an unusable one is not. Colour
                    // alone would leave the bar unreadable to a colour-blind
                    // player, and the outline reads at a glance either way.
                    let edge = if cooling || !affordable {
                        ACTIVE.overlay0
                    } else {
                        ACTIVE.lavender
                    };
                    painter.rect_stroke(
                        rect,
                        4.0,
                        egui::Stroke::new(if cooling || !affordable { 1.0 } else { 2.0 }, edge),
                        egui::StrokeKind::Inside,
                    );

                    painter.text(
                        rect.left_top() + egui::vec2(6.0, 4.0),
                        egui::Align2::LEFT_TOP,
                        format!("{}", index + 1),
                        egui::FontId::proportional(14.0),
                        ACTIVE.text,
                    );

                    let label = if cooling {
                        format!("{:.1}s", slot.cooldown.remaining().0 as f32 / 1000.0)
                    } else if slot.ability.cost > 0 {
                        format!("{} mp", slot.ability.cost)
                    } else {
                        String::new()
                    };

                    painter.text(
                        rect.center_bottom() - egui::vec2(0.0, 6.0),
                        egui::Align2::CENTER_BOTTOM,
                        label,
                        egui::FontId::proportional(12.0),
                        if cooling {
                            ACTIVE.peach
                        } else {
                            ACTIVE.subtext0
                        },
                    );
                }
            });

            ui.label(
                egui::RichText::new("Tab select  ·  Esc clear  ·  1-4 abilities")
                    .small()
                    .weak(),
            );
        });

    Ok(())
}
