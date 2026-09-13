//! What the main thread actually pays, measured rather than guessed.
//!
//! Ignored by default: it asserts nothing and its numbers depend on what else
//! the machine is doing. Run it deliberately.
//!
//! ```text
//! cargo test --release -p kbve-mmorpg what_the_main_thread_pays -- --ignored --nocapture
//! ```
//!
//! `FlowField` is the control. It touches none of the terrain sampling, so if
//! its number moves between two runs the machine moved, not the code -- which
//! is the only way to compare a before against an after honestly.
//!
//! This exists because the obvious optimisation was the wrong one. The flow
//! field looked like the expensive thing, being the pathfinding; it is 0.13ms
//! and recomputed about five times a second. Building one terrain chunk was
//! 37ms. Anyone about to move a system off the main thread should run this
//! first and move the one that is actually costing something.
use bevy::prelude::*;
use std::time::Instant;

fn ms<F: FnMut()>(runs: u32, mut f: F) -> f64 {
    f();
    let t = Instant::now();
    for _ in 0..runs {
        f();
    }
    t.elapsed().as_secs_f64() * 1000.0 / runs as f64
}

#[test]
#[ignore = "a measurement, not an assertion; run with --ignored --nocapture"]
fn what_the_main_thread_pays() {
    use super::nav::build_grid;
    use super::terrain::{chunk_mesh, water_mesh};
    use bevy_pathfinder::flow_field::FlowField;

    fn coord(i: u32) -> IVec2 {
        IVec2::new((i % 13) as i32 - 6, ((i / 13) % 13) as i32 - 6)
    }

    println!("\n--- per call, ms ---");
    let mut n = 0u32;
    println!(
        "chunk_mesh  lod0   {:>8.3}",
        ms(50, || {
            n += 1;
            let _ = chunk_mesh(coord(n), 0);
        })
    );
    let mut n = 0u32;
    println!(
        "chunk_mesh  lod1   {:>8.3}",
        ms(50, || {
            n += 1;
            let _ = chunk_mesh(coord(n), 1);
        })
    );
    let mut n = 0u32;
    println!(
        "chunk_mesh  lod2   {:>8.3}",
        ms(50, || {
            n += 1;
            let _ = chunk_mesh(coord(n), 2);
        })
    );
    let mut n = 0u32;
    println!(
        "water_mesh  lod0   {:>8.3}",
        ms(50, || {
            n += 1;
            let _ = water_mesh(coord(n), 0);
        })
    );
    let mut n = 0u32;
    println!(
        "chunk_heights      {:>8.3}",
        ms(50, || {
            n += 1;
            let _ = mmorpg_world::chunk_heights(coord(n));
        })
    );

    let mut n = 0u32;
    println!(
        "height_at          {:>8.4}",
        ms(20000, || {
            n += 1;
            let _ = mmorpg_world::height_at(n as f32 * 0.7, n as f32 * 1.3);
        })
    );
    let mut n = 0u32;
    println!(
        "natural_height     {:>8.4}",
        ms(20000, || {
            n += 1;
            let _ = mmorpg_world::natural_height(n as f32 * 0.7, n as f32 * 1.3);
        })
    );
    let mut n = 0u32;
    println!(
        "river_at           {:>8.4}",
        ms(20000, || {
            n += 1;
            let _ = mmorpg_world::river::river_at(n as f32 * 0.7, n as f32 * 1.3);
        })
    );
    let mut n = 0u32;
    println!(
        "drainage           {:>8.4}",
        ms(20000, || {
            n += 1;
            let _ = mmorpg_world::river::drainage(IVec2::new(n as i32 % 7, n as i32 / 7 % 7));
        })
    );
    let mut n = 0u32;
    println!(
        "downstream         {:>8.4}",
        ms(20000, || {
            n += 1;
            let _ = mmorpg_world::river::downstream(IVec2::new(n as i32 % 7, n as i32 / 7 % 7));
        })
    );

    use avian3d::prelude::Collider;
    let mut n = 0u32;
    println!(
        "collider           {:>8.3}",
        ms(50, || {
            n += 1;
            let _ = Collider::heightfield(
                mmorpg_world::chunk_heights(coord(n)),
                Vec3::new(super::terrain::CHUNK_SIZE, 1.0, super::terrain::CHUNK_SIZE),
            );
        })
    );

    println!(
        "build_grid 96x96   {:>8.3}",
        ms(5, || {
            let _ = build_grid(-48, -48, 96, 96);
        })
    );

    let grid = build_grid(-48, -48, 96, 96);
    println!(
        "FlowField 96x96    {:>8.3}",
        ms(200, || {
            let _ = FlowField::compute(&grid, &[(0, 0)]);
        })
    );
    println!("--- 16.6ms is one frame at 60fps ---\n");
}
