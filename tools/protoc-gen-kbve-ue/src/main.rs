//! `protoc-gen-kbve-ue <config-dir> <Source-dir> [--check]` writes every
//! registry's types and decoders, or fails where the committed ones differ.

use std::path::Path;

use anyhow::{Context, Result, bail};
use protoc_gen_kbve_ue::{Config, Plan};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (configs, source, check) = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [configs, source] => (configs, source, false),
        [configs, source, "--check"] => (configs, source, true),
        _ => bail!("usage: protoc-gen-kbve-ue <config-dir> <Source-dir> [--check]"),
    };
    let configs = Config::read_dir(Path::new(configs))?;
    let files = Plan::new(kbve_proto::json::pool(), &configs)?.files()?;

    let mut stale = Vec::new();
    for file in &files {
        let path = Path::new(source).join(&file.path);
        if check {
            if std::fs::read_to_string(&path).ok().as_ref() != Some(&file.text) {
                stale.push(path.display().to_string());
            }
            continue;
        }
        let dir = path.parent().context("a generated file has a directory")?;
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        std::fs::write(&path, &file.text).with_context(|| format!("writing {}", path.display()))?;
    }
    if !stale.is_empty() {
        bail!(
            "behind schemas/proto, run protoc-gen-kbve-ue again without --check:\n{}",
            stale.join("\n")
        );
    }
    Ok(())
}
