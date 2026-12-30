//! Builds a character pack from a checkout of the upstream LPC generator.
//!
//! ```text
//! lpc-ingest <source> <out> [--ron] [key-prefix ...]
//! ```
//!
//! `source` is a clone of the generator repository, `out` the pack directory
//! to write. Trailing arguments narrow the run to definitions whose key starts
//! with one of them, which is how a single armour set is rebuilt in a second
//! rather than the catalogue in minutes.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use lpc::ingest::{Options, run};

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let Some(source) = args.next().map(PathBuf::from) else {
        bail!("usage: lpc-ingest <source> <out> [key-prefix ...]");
    };
    let Some(out) = args.next().map(PathBuf::from) else {
        bail!("usage: lpc-ingest <source> <out> [key-prefix ...]");
    };
    let mut only: Vec<String> = args.collect();
    // `--ron` also writes a readable manifest, for looking at what an ingest
    // decided without a debugger.
    let debug_ron = only.iter().any(|a| a == "--ron");
    only.retain(|a| a != "--ron");

    if !source.join("sheet_definitions").is_dir() {
        bail!("{} is not an LPC generator checkout", source.display());
    }
    std::fs::create_dir_all(&out).with_context(|| format!("creating {}", out.display()))?;

    let (pack, report) = run(&source, &out, &Options { only, debug_ron })?;

    println!("assets          {}", report.assets);
    println!("sheets indexed  {}", report.sheets_indexed);
    println!("sheets rgba     {}", report.sheets_rgba);
    println!("palettes        {}", pack.palettes.len());
    println!("animations cut short {}", report.dropped_animations);
    if !report.missing_dirs.is_empty() {
        println!("missing source dirs  {}", report.missing_dirs.len());
    }
    if !report.skipped_assets.is_empty() {
        println!("skipped assets       {}", report.skipped_assets.len());
    }
    println!("\nanimation coverage (assets that can play it):");
    let mut coverage: Vec<_> = report.coverage.iter().collect();
    coverage.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
    for (anim, count) in coverage {
        let share = 100.0 * *count as f32 / report.assets.max(1) as f32;
        println!("  {anim:<16} {count:>5}  {share:>5.1}%");
    }

    if !report.unmatched_ramp.is_empty() {
        println!("\nsheets that claimed a ramp but did not match it:");
        for path in report.unmatched_ramp.iter().take(20) {
            println!("  {path}");
        }
        if report.unmatched_ramp.len() > 20 {
            println!("  ... and {} more", report.unmatched_ramp.len() - 20);
        }
    }
    Ok(())
}
