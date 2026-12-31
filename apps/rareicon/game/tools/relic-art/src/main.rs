//! Paints each relic's catalog glyph down to the game's 16px sprite.
//!
//!     cargo run -p relic-art --release [-- --rejects <dir>]
//!
//! Reads each `docs/itemdb` row with a `relic` block, finds the variant its
//! `icon` names (`<term>/<variant>`) among
//! `apps/rareicon/web/astro/.../icons/<term>.mdx`, and writes
//! `apps/rareicon/game/assets/relics/<item_ref>.png` for `pack_icons.py` to
//! lay into the item atlas. A hand-drawn `tools/relic-art/overrides/<item_ref>.png`
//! is copied in its place untouched. A glyph that fails the gate is not
//! written, and the run exits non-zero naming it; `--rejects` keeps those
//! sprites somewhere to look at.

mod ramp;
mod sprite;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, bail};
use resvg::tiny_skia::Pixmap;
use serde::Deserialize;

#[derive(Deserialize)]
struct Row {
    #[serde(rename = "ref")]
    item: Option<String>,
    icon: Option<String>,
    relic: Option<Relic>,
}

#[derive(Deserialize)]
struct Relic {
    ramp_ref: Option<String>,
}

#[derive(Deserialize)]
struct Term {
    #[serde(default)]
    icons: Vec<Variant>,
}

#[derive(Deserialize)]
struct Variant {
    #[serde(rename = "ref")]
    name: String,
    svg_body: Option<String>,
}

fn front<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    let text = fs::read_to_string(path).with_context(|| path.display().to_string())?;
    let yaml = text
        .strip_prefix("---")
        .and_then(|rest| rest.split_once("\n---"))
        .map(|(yaml, _)| yaml)
        .ok_or_else(|| anyhow!("{}: no front matter", path.display()))?;
    serde_norway::from_str(yaml).with_context(|| path.display().to_string())
}

struct Paths {
    rows: PathBuf,
    icons: PathBuf,
    out: PathBuf,
    overrides: PathBuf,
}

impl Paths {
    fn new() -> Self {
        let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let root = game.join("../../..");
        Self {
            rows: root.join("docs/itemdb"),
            icons: root.join("apps/rareicon/web/astro/src/content/docs/icons"),
            out: game.join("assets/relics"),
            // Hand-drawn art is authored here, so it lives in the tree; the
            // painted sprites under assets/ are a build output and are not.
            overrides: Path::new(env!("CARGO_MANIFEST_DIR")).join("overrides"),
        }
    }
}

enum Made {
    Painted(f32),
    Overridden,
}

fn one(
    paths: &Paths,
    row: &Row,
    relic: &Relic,
    item: &str,
    rejects: Option<&Path>,
) -> Result<Made> {
    let out = paths.out.join(format!("{item}.png"));
    let own = paths.overrides.join(format!("{item}.png"));
    if own.exists() {
        let p = Pixmap::load_png(&own).with_context(|| own.display().to_string())?;
        if (p.width(), p.height()) != (sprite::CELL as u32, sprite::CELL as u32) {
            bail!(
                "override is {}x{}, not {}x{}",
                p.width(),
                p.height(),
                sprite::CELL,
                sprite::CELL
            );
        }
        fs::copy(&own, &out)?;
        return Ok(Made::Overridden);
    }

    let (term, variant) = row
        .icon
        .as_deref()
        .and_then(|icon| icon.split_once('/'))
        .ok_or_else(|| anyhow!("no <term>/<variant> icon"))?;
    let ramp_ref = relic
        .ramp_ref
        .clone()
        .ok_or_else(|| anyhow!("no ramp_ref"))?;
    let ramp = ramp::named(&ramp_ref).ok_or_else(|| anyhow!("no ramp named {ramp_ref}"))?;
    let term_doc: Term = front(&paths.icons.join(format!("{term}.mdx")))?;
    let svg = term_doc
        .icons
        .into_iter()
        .find(|v| v.name == variant)
        .and_then(|v| v.svg_body)
        .ok_or_else(|| anyhow!("{term} has no {variant} variant with an svg_body"))?;

    let mask = sprite::mask(&svg)?;
    let painted = sprite::paint(&mask, ramp)?;
    if let Err(why) = sprite::gate(&mask) {
        // A stale sprite from a passing run would otherwise go on being packed.
        let _ = fs::remove_file(&out);
        if let Some(dir) = rejects {
            fs::create_dir_all(dir)?;
            painted.save_png(dir.join(format!("{item}.png")))?;
        }
        return Err(why);
    }
    painted.save_png(&out)?;
    Ok(Made::Painted(sprite::coverage(&mask)))
}

fn run() -> Result<bool> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rejects = match args.as_slice() {
        [] => None,
        [flag, dir] if flag == "--rejects" => Some(PathBuf::from(dir)),
        _ => bail!("usage: relic-art [--rejects <dir>]"),
    };
    let paths = Paths::new();
    fs::create_dir_all(&paths.out)?;

    let mut names: Vec<PathBuf> = fs::read_dir(&paths.rows)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<_, _>>()?;
    names.sort();
    let mut failed = 0;
    for path in names
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "mdx"))
    {
        let row: Row = front(path)?;
        let (Some(item), Some(relic)) = (row.item.clone(), row.relic.as_ref()) else {
            continue;
        };
        match one(&paths, &row, relic, &item, rejects.as_deref()) {
            Ok(Made::Painted(cover)) => println!("ok    {item}  {:.0}%", cover * 100.0),
            Ok(Made::Overridden) => println!("hand  {item}"),
            Err(why) => {
                failed += 1;
                eprintln!("FAIL  {item}: {why:#}");
            }
        }
    }
    if failed > 0 {
        eprintln!("{failed} relic(s) need a hand-drawn override or another variant");
    }
    Ok(failed == 0)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(why) => {
            eprintln!("relic-art: {why:#}");
            ExitCode::FAILURE
        }
    }
}
