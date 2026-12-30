//! Key constants for a build script, so a key English lacks fails to compile
//! rather than showing itself on screen.
//!
//! ```rust,ignore
//! // build.rs
//! kbve_i18n::keys::generate(&["../../../schemas/i18n/locales/en/game.rareicon.json"], "i18n_keys.rs").unwrap();
//! // src/i18n.rs
//! include!(concat!(env!("OUT_DIR"), "/i18n_keys.rs"));
//! // keys::help::RUN == "help.run"
//! ```

use std::collections::BTreeMap;
use std::path::Path;

use crate::{Catalog, Fault, Plural};

#[derive(Default)]
struct Group {
    groups: BTreeMap<String, Group>,
    leaves: BTreeMap<String, String>,
}

/// A `pub mod keys` mirroring `english`'s groups, one `&str` constant per key.
/// A plural family gets one constant, for its own name and none for its
/// forms, so a call site cannot choose a form by hand.
pub fn module(english: &Catalog) -> Result<String, Fault> {
    if let Some(fault) = english.check_plurals().into_iter().next() {
        return Err(fault);
    }
    let mut root = Group::default();
    for key in english.keys() {
        let key = Plural::split(key).map_or(key, |(family, _)| family);
        let mut segments: Vec<&str> = key.split('.').collect();
        for segment in &segments {
            if !named(segment) {
                return Err(Fault::Name(key.to_string()));
            }
        }
        let leaf = segments.pop().unwrap_or_default();
        let mut group = &mut root;
        for segment in segments {
            group = group.groups.entry(segment.to_string()).or_default();
        }
        group
            .leaves
            .insert(leaf.to_ascii_uppercase(), key.to_string());
    }
    let mut out = String::from("#[allow(dead_code)]\npub mod keys {\n");
    write(&root, 1, &mut out);
    out.push_str("}\n");
    Ok(out)
}

fn named(segment: &str) -> bool {
    segment
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && segment
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn write(group: &Group, depth: usize, out: &mut String) {
    let pad = "    ".repeat(depth);
    for (name, key) in &group.leaves {
        out.push_str(&format!("{pad}pub const {name}: &str = {key:?};\n"));
    }
    for (name, inner) in &group.groups {
        out.push_str(&format!("{pad}pub mod r#{name} {{\n"));
        write(inner, depth + 1, out);
        out.push_str(&format!("{pad}}}\n"));
    }
}

/// For `build.rs`: merges the English namespace files at `paths` and writes
/// their [`module`] to `file` under `OUT_DIR`.
pub fn generate(paths: &[impl AsRef<Path>], file: &str) -> Result<(), Fault> {
    let mut english = Catalog::default();
    for path in paths {
        let path = path.as_ref();
        println!("cargo:rerun-if-changed={}", path.display());
        let source = std::fs::read_to_string(path)
            .map_err(|e| Fault::Io(format!("{}: {e}", path.display())))?;
        english.merge(Catalog::from_json(&source)?)?;
    }
    let out = std::env::var("OUT_DIR").map_err(|_| Fault::Io("OUT_DIR is not set".into()))?;
    let target = Path::new(&out).join(file);
    std::fs::write(&target, module(&english)?)
        .map_err(|e| Fault::Io(format!("{}: {e}", target.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_become_modules() {
        let en = Catalog::from_json(r#"{"help": {"run": "run", "panel": {"type": "x"}}}"#).unwrap();
        let out = module(&en).unwrap();
        assert!(out.contains("pub mod r#help {"));
        assert!(out.contains("pub const RUN: &str = \"help.run\";"));
        assert!(out.contains("pub mod r#panel {"));
        assert!(out.contains("pub const TYPE: &str = \"help.panel.type\";"));
    }

    #[test]
    fn a_plural_family_is_one_constant() {
        let en = Catalog::from_json(
            r#"{"bag": {"matches_one": "One match", "matches_other": "{{count}} matches"}}"#,
        )
        .unwrap();
        let out = module(&en).unwrap();
        assert_eq!(out.matches("pub const").count(), 1, "{out}");
        assert!(out.contains("pub const MATCHES: &str = \"bag.matches\";"));
    }

    #[test]
    fn a_family_without_other_is_refused() {
        let en = Catalog::from_json(r#"{"bag": {"matches_one": "One match"}}"#).unwrap();
        assert_eq!(module(&en), Err(Fault::NoOther("bag.matches".into())));
    }

    #[test]
    fn a_key_that_cannot_be_named_is_refused() {
        let en = Catalog::from_json(r#"{"help": {"Run-fast": "run"}}"#).unwrap();
        assert_eq!(module(&en), Err(Fault::Name("help.Run-fast".into())));
    }
}
