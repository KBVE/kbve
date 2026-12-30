//! Packs a directory of PNG sheets into one container.
//!
//!   cargo run --release -p spritepack --features pack -- <dir> <out.pak> [--under <prefix>]
//!
//! `--under` is the prefix every packed path is given, so that a pack rooted
//! at `assets/memao` comes out addressed as `memao/...` -- the string the game
//! already builds to find a sheet. Without it the paths are relative to <dir>
//! and the game would have to know where the art happened to live.
//!
//! `--also <ext>` packs files of another kind beside the sheets, a model a
//! creature is drawn live from, indexed at 0x0 since they are not images.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use spritepack::write::Packer;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1).peekable();

    // `check` reads a container back and decodes every sheet in it. Worth a
    // subcommand rather than a flag on the build, because the thing it guards
    // against is a container that was written fine and is read wrong -- an
    // index that disagrees with the bytes it points at cannot be caught by
    // the process that wrote them.
    if args.peek().map(String::as_str) == Some("check") {
        let _ = args.next();
        let pak: PathBuf = args.next().context("usage: spritepack check <pak>")?.into();
        return check(&pak);
    }

    let dir: PathBuf = args
        .next()
        .context("usage: spritepack <dir> <out.pak> [--under <prefix>]")?
        .into();
    let out: PathBuf = args
        .next()
        .context("usage: spritepack <dir> <out.pak> [--under <prefix>]")?
        .into();

    let mut under = String::new();
    let mut exclude: Vec<String> = Vec::new();
    let mut also: Vec<String> = Vec::new();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--under" => under = args.next().context("--under wants a prefix")?,
            // Repeatable, matched against the first path component below.
            // Named rather than inferred: what belongs in a container is
            // "what the game loads", and nothing on disk says which of these
            // directories that is.
            "--exclude" => exclude.push(args.next().context("--exclude wants a directory")?),
            "--also" => also.push(args.next().context("--also wants an extension")?),
            other => bail!("unknown argument: {other}"),
        }
    }

    if !dir.is_dir() {
        bail!("{} is not a directory", dir.display());
    }

    let mut packer = Packer::new();
    let mut skipped = 0usize;
    let mut excluded = 0usize;

    for entry in walkdir::WalkDir::new(&dir).sort_by_file_name() {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        let sheet = extension == "png";
        if !sheet && !also.iter().any(|x| x == extension) {
            skipped += 1;
            continue;
        }
        if let Ok(rel) = path.strip_prefix(&dir)
            && let Some(top) = rel.components().next()
            && exclude.iter().any(|x| x.as_str() == top.as_os_str())
        {
            excluded += 1;
            continue;
        }

        // Dimensions without decoding the image: the PNG header carries them,
        // and a 948-sheet pack is 332 million pixels nobody here needs in
        // memory to write a file out.
        let (w, h) = match sheet {
            true => image::image_dimensions(path)
                .with_context(|| format!("reading dimensions of {}", path.display()))?,
            false => (0, 0),
        };
        let w =
            u16::try_from(w).with_context(|| format!("{} is wider than 65535", path.display()))?;
        let h =
            u16::try_from(h).with_context(|| format!("{} is taller than 65535", path.display()))?;

        let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        packer.add(key(&dir, path, &under)?, bytes, w, h);
    }

    if packer.is_empty() {
        bail!("no .png found under {}", dir.display());
    }

    packer
        .write_file(&out)
        .with_context(|| format!("writing {}", out.display()))?;
    let written = fs::metadata(&out)?.len();

    println!(
        "{} sheets, {:.1} MB of art -> {} ({:.1} MB)",
        packer.len(),
        packer.payload() as f64 / 1e6,
        out.display(),
        written as f64 / 1e6,
    );
    if skipped > 0 {
        println!("  {skipped} non-png file(s) left out");
    }
    if excluded > 0 {
        println!("  {excluded} sheet(s) left out by --exclude");
    }
    Ok(())
}

/// The path a sheet is addressed by: `<under>/<path relative to dir>`, always
/// with forward slashes so a container built on Windows reads the same.
fn key(dir: &Path, path: &Path, under: &str) -> Result<String> {
    let rel = path
        .strip_prefix(dir)
        .with_context(|| format!("{} is not under {}", path.display(), dir.display()))?;
    let rel = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    Ok(if under.is_empty() {
        rel
    } else {
        format!("{}/{}", under.trim_end_matches('/'), rel)
    })
}

/// Reads a container and decodes every sheet, checking each against the size
/// its index claims.
fn check(pak: &Path) -> Result<()> {
    let bytes = fs::read(pak).with_context(|| format!("reading {}", pak.display()))?;
    let pack = spritepack::Pack::read(&bytes)
        .map_err(|e| anyhow::anyhow!("{} is not readable: {e}", pak.display()))?;

    let mut pixels = 0u64;
    for entry in pack.entries() {
        let png = pack
            .get(&entry.path)
            .with_context(|| format!("index names {} but the bytes are not there", entry.path))?;
        if (entry.width, entry.height) == (0, 0) && !entry.path.ends_with(".png") {
            continue;
        }

        // Decoded, not just measured: a container whose offsets are one sheet
        // out still gives a PNG header that parses, and reading the
        // dimensions alone would call that fine.
        let img =
            image::load_from_memory(png).with_context(|| format!("decoding {}", entry.path))?;
        if (img.width(), img.height()) != (entry.width as u32, entry.height as u32) {
            bail!(
                "{}: index says {}x{}, the sheet decodes to {}x{}",
                entry.path,
                entry.width,
                entry.height,
                img.width(),
                img.height()
            );
        }
        pixels += img.width() as u64 * img.height() as u64;
    }

    println!(
        "{}: {} sheets, all decode, {:.0} M pixels ({:.2} GB as RGBA8)",
        pak.display(),
        pack.entries().len(),
        pixels as f64 / 1e6,
        (pixels * 4) as f64 / 1e9,
    );
    Ok(())
}
