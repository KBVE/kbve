//! `backup run` against a kubectl that fails the way a cluster out of reach does.
#![cfg(unix)]

use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// `fail-release` stands for a gate that is down, `lost` for a network cut mid-copy,
/// `cuts` for how many LFS batches in a row stop inside their first object, `quiet` for a
/// stream that loses its end while tar exits 0: all of it, or all but one object if not empty,
/// `hangs` for a kubectl that runs on after 1 MB of an endless file. A cut closes stdout a
/// moment before the exit.
const KUBECTL: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$*" >> "$here/calls"
case "$*" in
*"version --client"*) echo '{"clientVersion":{"gitVersion":"v1"}}' ;;
*"config view"*) printf 'e30.eyJleHAiOjk5OTk5OTk5OTl9.c2ln' ;;
"get pod backup-reader-0 -n gitsrv "*) echo '{"metadata":{"labels":{"app":"backup-reader"}},"status":{"phase":"Running"},"spec":{"containers":[{"name":"reader","image":"x"}]}}' ;;
"get pod backup-reader-beta-0 -n games "*) echo '{"metadata":{"labels":{"app":"backup-reader-beta"}},"status":{"phase":"Running"},"spec":{"containers":[{"name":"reader","image":"x"}]}}' ;;
*"tar --version"*) echo 'tar (GNU tar) 1' ;;
*" hold")
    echo hold >> "$here/said" ;;
*" release")
    echo release >> "$here/said"
    if [ -e "$here/fail-release" ]; then echo 'connection refused' >&2; exit 1; fi ;;
*"tar -cf - --numeric-owner"*)
    if [ -e "$here/lost" ]; then
        head -c 1536 "$here/world.tar"
        exec >&-
        sleep 0.3
        echo 'error: connection reset by peer' >&2
        exit 1
    fi
    if [ -e "$here/hangs" ]; then
        cat "$here/hangs"
        head -c 1000000 /dev/urandom
        exec sleep 60
    fi
    cat "$here/world.tar" ;;
*"find /data/lfs -type f"*) cd "$here/source" && find data/lfs -type f | sed 's#^#/#' ;;
*"-- tar -cf - -C / data/lfs/"*)
    shift 12
    cuts=$(cat "$here/cuts" 2>/dev/null || echo 0)
    cd "$here/source" || exit 1
    if [ -e "$here/quiet" ]; then
        if [ -s "$here/quiet" ]; then tar -cf - "$1"; fi
        exit 0
    fi
    if [ "$cuts" -gt 0 ]; then
        echo $((cuts - 1)) > "$here/cuts"
        tar -cf - "$@" | head -c 513
        exec >&-
        sleep 0.3
        echo 'error: connection reset by peer' >&2
        exit 1
    fi
    tar -cf - "$@" ;;
*) echo "forbidden: $*" >&2; exit 1 ;;
esac
"#;

struct Host {
    row: &'static str,
    dir: tempfile::TempDir,
}

impl Host {
    fn new(row: &'static str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let at = |n: &str| dir.path().join(n);
        fs::write(at("kubectl"), KUBECTL).unwrap();
        fs::set_permissions(at("kubectl"), fs::Permissions::from_mode(0o755)).unwrap();
        let mut world = tar::Builder::new(fs::File::create(at("world.tar")).unwrap());
        let mut head = tar::Header::new_gnu();
        head.set_size(4);
        head.set_mode(0o644);
        world
            .append_data(&mut head, "data/world/level.dat", &b"seed"[..])
            .unwrap();
        world.finish().unwrap();

        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("targets.json");
        let mut rows: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(sample).unwrap()).unwrap();
        let rows = rows["targets"].as_array_mut().unwrap();
        rows.retain(|t| t["name"] == row);
        rows[0]["destinations"][0]["host"]["path"] = dir.path().join("copies").to_str().into();
        let text = serde_json::json!({ "targets": rows }).to_string();
        fs::write(at("targets.json"), text).unwrap();
        Self { row, dir }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// One hourly run: whether it passed, and what it printed.
    fn hourly(&self) -> (bool, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_backup"))
            .args(["run", "--host", "host-a", "--targets"])
            .arg(self.at("targets.json"))
            .env("KUBECTL", self.at("kubectl"))
            .env("KUBECONFIG", "/dev/null")
            .current_dir(self.dir.path())
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    }

    fn said(&self) -> String {
        fs::read_to_string(self.at("said"))
            .unwrap()
            .replace('\n', " ")
    }

    fn archives(&self) -> usize {
        let copies = fs::read_dir(self.at("copies").join(self.row)).unwrap();
        copies
            .filter(|c| {
                let copy = c.as_ref().unwrap().path();
                ["archive.tar.zst", "archive.tar"]
                    .iter()
                    .any(|a| copy.join(a).exists())
            })
            .count()
    }

    /// The copy failed, left no archive, and the next hour makes a good one. Returns what the
    /// failed run printed.
    fn fails_then_recovers(&self, fault: &str) -> String {
        fs::write(self.at(fault), "").unwrap();
        let (passed, failed) = self.hourly();
        assert!(!passed, "{failed}");
        assert!(
            failed.contains("game-beta-world BACKUP_OUTCOME_FAILED"),
            "{failed}"
        );
        assert_eq!(self.archives(), 0);
        assert_eq!(self.said(), "hold release ", "a release is always tried");

        fs::remove_file(self.at(fault)).unwrap();
        // A copy's directory is named to the second.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let (passed, out) = self.hourly();
        assert!(passed, "{out}");
        assert_eq!(self.said(), "hold release hold release ");
        assert_eq!(self.archives(), 1);
        assert!(self.hourly().1.contains("nothing to do"));
        failed
    }
}

#[test]
fn a_release_that_fails_fails_the_copy_and_the_next_hour_tries_again() {
    Host::new("game-beta-world").fails_then_recovers("fail-release");
}

#[test]
fn a_network_lost_mid_copy_fails_the_copy_and_the_next_hour_tries_again() {
    let out = Host::new("game-beta-world").fails_then_recovers("lost");
    assert!(
        out.contains("exit status: 1: error: connection reset by peer"),
        "{out}"
    );
}

#[test]
fn a_write_that_fails_here_stops_kubectl_and_does_not_blame_tar() {
    let host = Host::new("game-beta-world");
    let mut head = tar::Header::new_gnu();
    head.set_path("data/world/level.dat").unwrap();
    head.set_size(1 << 30);
    head.set_mode(0o644);
    head.set_cksum();
    fs::write(host.at("hangs"), head.as_bytes()).unwrap();
    let started = std::time::Instant::now();
    // A file size limit fails the write as a full disk does.
    let out = Command::new("sh")
        .args(["-c", "trap '' XFSZ; ulimit -f 200; exec \"$@\"", "sh"])
        .arg(env!("CARGO_BIN_EXE_backup"))
        .args(["run", "--host", "host-a", "--targets"])
        .arg(host.at("targets.json"))
        .env("KUBECTL", host.at("kubectl"))
        .env("KUBECONFIG", "/dev/null")
        .current_dir(host.dir.path())
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&out.stdout);
    assert!(started.elapsed().as_secs() < 45, "{out}");
    assert!(
        out.contains("backup-reader-beta-0: stopped by backup"),
        "{out}"
    );
    assert!(out.contains("File too large"), "{out}");
    assert_eq!(host.said(), "hold release ");
    assert_eq!(host.archives(), 0);
}

/// The LFS row over a source of `bodies`, in a checkout whose HEAD points at each.
fn lfs(bodies: &[&str]) -> Host {
    let host = Host::new("gitsrv-lfs");
    let mut rows: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(host.at("targets.json")).unwrap()).unwrap();
    rows["targets"][0]["verification"]["expect"] = serde_json::json!([]);
    fs::write(host.at("targets.json"), rows.to_string()).unwrap();
    git(&host, &["init", "-q"]);
    for b in bodies {
        upload(&host, b);
        point_at(&host, b);
    }
    host
}

fn git(host: &Host, args: &[&str]) {
    let ok = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(host.dir.path())
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

fn oid(body: &str) -> String {
    hex::encode(Sha256::digest(body))
}

fn in_source(host: &Host, body: &str) -> PathBuf {
    let o = oid(body);
    host.at("source/data/lfs")
        .join(&o[..2])
        .join(&o[2..4])
        .join(&o[4..])
}

fn in_copy(host: &Host, body: &str) -> PathBuf {
    let o = oid(body);
    host.at("copies/gitsrv-lfs/objects")
        .join(&o[..2])
        .join(&o[2..4])
        .join(&o)
}

fn upload(host: &Host, body: &str) {
    let to = in_source(host, body);
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::write(to, body).unwrap();
}

fn point_at(host: &Host, body: &str) {
    let name = format!("{}.bin", &oid(body)[..8]);
    let pointer = format!(
        "version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize {}\n",
        oid(body),
        body.len()
    );
    fs::write(host.at(&name), pointer).unwrap();
    git(host, &["add", &name]);
    git(host, &["commit", "-q", "-m", "x", "--", &name]);
}

impl Host {
    /// Another run of the row, due or not.
    fn again(&self) -> (bool, String) {
        // A copy's directory is named to the second.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let out = Command::new(env!("CARGO_BIN_EXE_backup"))
            .args(["run", "--host", "host-a", "--target", self.row, "--targets"])
            .arg(self.at("targets.json"))
            .env("KUBECTL", self.at("kubectl"))
            .env("KUBECONFIG", "/dev/null")
            .current_dir(self.dir.path())
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    }
}

#[test]
fn the_lfs_store_is_copied_once_through_its_reader_alone() {
    let host = lfs(&["one", "two"]);
    fs::create_dir_all(host.at("source/data/lfs/tmp")).unwrap();
    fs::write(host.at("source/data/lfs/tmp/upload"), "half").unwrap();
    let (passed, out) = host.hourly();
    assert!(passed, "{out}");
    assert!(out.contains("2 objects held, 2 added"), "{out}");
    assert_eq!(fs::read_to_string(in_copy(&host, "one")).unwrap(), "one");
    assert!(host.hourly().1.contains("nothing to do"));

    upload(&host, "three");
    let (passed, out) = host.again();
    assert!(passed, "{out}");
    assert!(out.contains("3 objects held, 1 added"), "{out}");
    let calls = fs::read_to_string(host.at("calls")).unwrap();
    let reached = calls
        .lines()
        .filter(|c| c.starts_with("get ") || c.starts_with("exec "));
    for c in reached {
        assert!(
            c == "get pod backup-reader-0 -n gitsrv -o json"
                || c.starts_with("exec -n gitsrv backup-reader-0 -c reader -- "),
            "{c}"
        );
    }
}

#[test]
fn an_object_deleted_from_the_store_stays_in_the_copy_and_is_told_of() {
    let host = lfs(&["one", "two"]);
    assert!(host.hourly().0);
    fs::remove_file(in_source(&host, "two")).unwrap();
    let (passed, out) = host.again();
    assert!(!passed, "{out}");
    assert!(
        out.contains("1 needed by main and gone from the source"),
        "{out}"
    );
    assert_eq!(fs::read_to_string(in_copy(&host, "two")).unwrap(), "two");

    fs::remove_dir_all(host.at("source/data/lfs")).unwrap();
    fs::create_dir_all(host.at("source/data/lfs")).unwrap();
    let (passed, out) = host.again();
    assert!(!passed && out.contains("holds no objects"), "{out}");
    assert!(in_copy(&host, "one").exists() && in_copy(&host, "two").exists());
}

#[test]
fn an_object_main_needs_that_was_never_uploaded_is_told_of() {
    let host = lfs(&["one"]);
    point_at(&host, "never");
    let (passed, out) = host.hourly();
    assert!(!passed, "{out}");
    assert!(out.contains("1 needed by main and not held"), "{out}");
}

#[test]
fn a_damaged_object_is_fetched_again() {
    let host = lfs(&["one", "two"]);
    assert!(host.hourly().0);
    fs::write(in_copy(&host, "one"), "rot").unwrap();
    let (passed, out) = host.again();
    assert!(passed, "{out}");
    assert_eq!(fs::read_to_string(in_copy(&host, "one")).unwrap(), "one");

    fs::write(in_source(&host, "two"), "bad").unwrap();
    fs::write(in_copy(&host, "two"), "rot").unwrap();
    let (passed, out) = host.again();
    assert!(!passed && out.contains("1 damaged in the source"), "{out}");
}

#[test]
fn a_batch_cut_inside_an_object_is_asked_for_again() {
    let host = lfs(&["one", "two"]);
    fs::write(host.at("cuts"), "2").unwrap();
    let (passed, out) = host.hourly();
    assert!(passed, "{out}");
    assert_eq!(out.matches("asking again").count(), 2, "{out}");
    assert!(out.contains("2 objects held, 2 added"), "{out}");
    assert!(!out.contains("damaged"), "{out}");
}

#[test]
fn a_batch_that_never_arrives_fails_the_run_and_says_why() {
    let host = lfs(&["one", "two"]);
    fs::write(host.at("cuts"), "99").unwrap();
    let (passed, out) = host.hourly();
    assert!(!passed, "{out}");
    assert!(out.contains("gitsrv-lfs BACKUP_OUTCOME_FAILED"), "{out}");
    assert!(out.contains("connection reset by peer"), "{out}");
    fs::remove_file(host.at("cuts")).unwrap();
    let (passed, out) = host.again();
    assert!(passed, "{out}");
}

#[test]
fn a_stream_that_loses_its_end_is_never_a_good_copy_though_tar_exits_0() {
    let host = lfs(&["one", "two"]);
    fs::write(host.at("quiet"), "").unwrap();
    let (passed, out) = host.hourly();
    assert!(!passed, "{out}");
    assert!(out.contains("gitsrv-lfs BACKUP_OUTCOME_FAILED"), "{out}");
    assert!(
        out.contains("exit status: 0, 2 objects did not arrive"),
        "{out}"
    );

    fs::write(host.at("quiet"), "all but one").unwrap();
    let (passed, out) = host.again();
    assert!(passed, "{out}");
    assert_eq!(out.matches("asking again").count(), 1, "{out}");
    assert!(out.contains("2 objects held, 2 added"), "{out}");
}
