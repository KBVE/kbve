//! What the renderer records each frame, off unless `RAREICON_PASSES` is set:
//! the CPU time of every pass bevy times, and what each phase hands its pass
//! to draw. A sampling profile says encoding costs; this says how many of
//! what. Metal has no timestamp queries bevy will write, so GPU time is the
//! Metal System Trace's to tell.

use bevy::core_pipeline::core_2d::{AlphaMask2d, Opaque2d, Transparent2d};
use bevy::core_pipeline::core_3d::{AlphaMask3d, Opaque3d, Transparent3d};
use bevy::diagnostic::DiagnosticsStore;
use bevy::pbr::{Shadow, Transmissive3d};
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::render_phase::{
    BinnedPhaseItem, SortedPhaseItem, ViewBinnedRenderPhases, ViewSortedRenderPhases,
};
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::ui_render::TransparentUi;

pub struct PassesPlugin;

impl Plugin for PassesPlugin {
    fn build(&self, app: &mut App) {
        if super::asked("passes").is_none() {
            return;
        }
        app.add_plugins(RenderDiagnosticsPlugin)
            .add_systems(Last, spans);
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(
                Render,
                (
                    binned::<Opaque3d>,
                    binned::<AlphaMask3d>,
                    binned::<Shadow>,
                    binned::<Opaque2d>,
                    binned::<AlphaMask2d>,
                    sorted::<Transmissive3d>,
                    sorted::<Transparent3d>,
                    sorted::<Transparent2d>,
                    sorted::<TransparentUi>,
                )
                    .in_set(RenderSystems::PrepareBindGroups),
            );
        }
    }
}

const EVERY: u32 = 300;

fn short<T>() -> &'static str {
    let name = std::any::type_name::<T>();
    name.rsplit("::").next().unwrap_or(name)
}

/// Per view: batch sets (one multi-draw each), batchable bins, unbatchable
/// meshes (one draw each) and items drawn by something other than a mesh.
fn binned<P: BinnedPhaseItem>(
    phases: Option<Res<ViewBinnedRenderPhases<P>>>,
    mut frame: Local<u32>,
) {
    *frame += 1;
    let Some(phases) = phases else { return };
    if !frame.is_multiple_of(EVERY) {
        return;
    }
    for phase in phases.0.values() {
        let sets = phase.multidrawable_meshes.len();
        let bins = phase.batchable_meshes.len();
        let batchable: usize = phase
            .batchable_meshes
            .values()
            .map(|bin| bin.entities().len())
            .sum();
        let lone: usize = phase
            .unbatchable_meshes
            .values()
            .map(|bin| bin.entities.len())
            .sum();
        let other = phase.non_mesh_items.len();
        if sets + bins + lone + other == 0 {
            continue;
        }
        info!(
            "phase {}: {sets} multidraw sets, {bins} bins of {batchable}, {lone} unbatched, {other} other",
            short::<P>()
        );
    }
}

/// Per view: items, and the draws they batch into. A batch's first item has
/// its range stretched over the rest, which the pass then steps past.
fn sorted<P: SortedPhaseItem>(
    phases: Option<Res<ViewSortedRenderPhases<P>>>,
    mut frame: Local<u32>,
) {
    *frame += 1;
    let Some(phases) = phases else { return };
    if !frame.is_multiple_of(EVERY) {
        return;
    }
    for phase in phases.0.values() {
        if phase.items.is_empty() {
            continue;
        }
        let items: Vec<_> = phase.items.values().collect();
        let (mut draws, mut at) = (0, 0);
        while let Some(item) = items.get(at) {
            draws += 1;
            at += (item.batch_range().len()).max(1);
        }
        info!(
            "phase {}: {} items in {draws} draws",
            short::<P>(),
            phase.items.len()
        );
    }
}

fn spans(store: Res<DiagnosticsStore>, time: Res<Time<Real>>, mut last: Local<f32>) {
    let now = time.elapsed_secs();
    if now - *last < 5.0 {
        return;
    }
    *last = now;
    let mut rows: Vec<_> = store
        .iter()
        .filter(|d| d.path().as_str().starts_with("render/"))
        .filter_map(|d| Some((d.path().as_str().to_owned(), d.average()?)))
        .collect();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1));
    let total: f64 = rows
        .iter()
        .filter(|(path, _)| path.ends_with("elapsed_cpu"))
        .map(|(_, ms)| ms)
        .sum();
    info!("passes: {} spans, {total:.2}ms cpu", rows.len());
    for (path, value) in rows {
        info!("  {value:7.3} {path}");
    }
}
