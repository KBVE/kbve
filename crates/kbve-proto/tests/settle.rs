//! settle.sh replaces generated code that other crates may be compiling.

use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

const CRATE: &str = env!("CARGO_MANIFEST_DIR");

struct Trees {
    from: PathBuf,
    to: PathBuf,
}

impl Trees {
    fn new(name: &str) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("settle-{name}"));
        let _ = fs::remove_dir_all(&root);
        Self {
            from: root.join(".gen"),
            to: root.join("gen"),
        }
    }

    fn settle(&self) -> bool {
        Command::new("sh")
            .arg(Path::new(CRATE).join("settle.sh"))
            .args([&self.from, &self.to])
            .status()
            .unwrap()
            .success()
    }
}

fn write(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn a_compile_meanwhile_reads_every_file_whole() {
    const FILES: [&str; 3] = ["mod.rs", "kbve/a/v1/a.rs", "kbve/b/v1/b.rs"];
    let trees = Trees::new("meanwhile");
    let versions = ["old\n".repeat(20_000), "new\n".repeat(20_000)];
    let render = |text: &str| FILES.iter().for_each(|f| write(&trees.from, f, text));
    render(&versions[0]);
    assert!(trees.settle());

    let done = AtomicBool::new(false);
    thread::scope(|scope| {
        let reader = scope.spawn(|| {
            let mut bad = Vec::new();
            while !done.load(Ordering::Relaxed) {
                for file in FILES {
                    match fs::read_to_string(trees.to.join(file)) {
                        Ok(text) if versions.contains(&text) => {}
                        Ok(text) => bad.push(format!("{file}: {} bytes", text.len())),
                        Err(e) => bad.push(format!("{file}: {e}")),
                    }
                }
            }
            bad
        });
        let settled = (0..30).all(|turn| {
            render(&versions[(turn + 1) % 2]);
            trees.settle()
        });
        done.store(true, Ordering::Relaxed);
        assert!(settled);
        assert_eq!(reader.join().unwrap(), Vec::<String>::new());
    });
}

#[test]
fn a_deleted_proto_loses_its_code_and_an_unchanged_one_is_not_touched() {
    let trees = Trees::new("deleted");
    for root in [&trees.from, &trees.to] {
        write(root, "mod.rs", "a");
        write(root, "kbve/a/v1/a.rs", "same");
    }
    write(&trees.to, "kbve/gone/v1/gone.rs", "stale");
    write(&trees.to, "kbve/a/v1/a.rs.new", "left by a killed run");
    write(&trees.from, "kbve/added/v1/added.rs", "new");
    let kept = trees.to.join("kbve/a/v1/a.rs");
    let before = fs::metadata(&kept).unwrap();

    assert!(trees.settle());

    let after = fs::metadata(&kept).unwrap();
    assert_eq!(
        (before.ino(), before.modified().unwrap()),
        (after.ino(), after.modified().unwrap())
    );
    assert!(!trees.to.join("kbve/gone").exists());
    assert!(!trees.to.join("kbve/a/v1/a.rs.new").exists());
    assert_eq!(
        fs::read_to_string(trees.to.join("kbve/added/v1/added.rs")).unwrap(),
        "new"
    );
}

#[test]
fn an_empty_render_changes_nothing() {
    let trees = Trees::new("empty");
    fs::create_dir_all(&trees.from).unwrap();
    write(&trees.to, "mod.rs", "live");
    assert!(!trees.settle());
    assert_eq!(fs::read_to_string(trees.to.join("mod.rs")).unwrap(), "live");
}

#[test]
fn nothing_but_settle_writes_the_live_directory() {
    let read = |file: &str| fs::read_to_string(Path::new(CRATE).join(file)).unwrap();
    assert!(!read("buf.gen.yaml").contains("src/gen"));
    assert!(!read("render.sh").contains("kbve-proto/src/gen"));
    // moon empties a task's outputs before it restores them from its cache.
    assert!(!read("moon.yml").contains("- 'src/gen"));
}
