//! kbve-proto's Rust message code: protoc-gen-prost run in-process over a buf
//! image, its options read from a file. buf's remote plugin refuses options
//! past 8192 bytes, and buf here cannot exec a local plugin.
//!
//! Usage: kbve-protoc-gen-prost <image.binpb> <options file> <out dir>

use std::{env, fs, path::Path};

use anyhow::{Context, Result, bail};
use prost::Message;
use prost_types::{FileDescriptorSet, compiler::CodeGeneratorRequest};

/// One option per line; blank lines and `#` comments are skipped.
fn options(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect::<Vec<_>>()
        .join(",")
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [image, opts, out] = args.as_slice() else {
        bail!("usage: kbve-protoc-gen-prost <image.binpb> <options file> <out dir>");
    };
    let set = FileDescriptorSet::decode(&*fs::read(image).context("reading the image")?)
        .context("decoding the image")?;
    let request = CodeGeneratorRequest {
        file_to_generate: set
            .file
            .iter()
            .map(|f| f.name().to_string())
            .filter(|n| !n.starts_with("google/protobuf/"))
            .collect(),
        parameter: Some(options(
            &fs::read_to_string(opts).context("reading the options")?,
        )),
        proto_file: set.file,
        ..Default::default()
    };
    let response = match protoc_gen_prost::execute(&request.encode_to_vec()) {
        Ok(files) => files,
        Err(e) => bail!("protoc-gen-prost: {e}"),
    };
    for file in response {
        let path = Path::new(out).join(file.name());
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(&path, file.content()).with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_skip_comments_and_blanks() {
        assert_eq!(
            options("# a\n  x=1\n\n  # b\ny=#[serde(skip)]\n"),
            "x=1,y=#[serde(skip)]"
        );
    }
}
