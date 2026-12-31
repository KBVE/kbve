use std::path::Path;

const LOCALES: &str = "../../../schemas/i18n/locales";
const NAMESPACE: &str = "game.rentearth.json";

fn main() {
    kbve_i18n::keys::generate(&[format!("{LOCALES}/en/{NAMESPACE}")], "i18n_keys.rs")
        .unwrap_or_else(|fault| panic!("schemas/i18n: {fault}"));
    embed_locales();
}

// Whichever locales have a catalog for this game, so a translation lands by
// adding its file and nothing here has to learn its name.
fn embed_locales() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(LOCALES);
    println!("cargo:rerun-if-changed={}", root.display());
    let mut found = Vec::new();
    for entry in std::fs::read_dir(&root).unwrap_or_else(|e| panic!("{}: {e}", root.display())) {
        let dir = entry.expect("schemas/i18n/locales is readable").path();
        if !dir.is_dir() {
            continue;
        }
        // A directory's own mtime moves when a catalog is added to it.
        println!("cargo:rerun-if-changed={}", dir.display());
        let file = dir.join(NAMESPACE);
        if file.is_file() {
            println!("cargo:rerun-if-changed={}", file.display());
            let code = dir.file_name().unwrap().to_string_lossy().into_owned();
            let path = file.canonicalize().expect("a catalog that exists resolves");
            found.push((code, path));
        }
    }
    found.sort();
    let mut out = String::from("pub const LOCALES: &[(&str, &str)] = &[\n");
    for (code, path) in found {
        out.push_str(&format!(
            "    ({code:?}, include_str!({:?})),\n",
            path.display().to_string()
        ));
    }
    out.push_str("];\n");
    let target =
        Path::new(&std::env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("i18n_locales.rs");
    std::fs::write(&target, out).unwrap_or_else(|e| panic!("{}: {e}", target.display()));
}
