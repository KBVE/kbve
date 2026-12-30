#![cfg(feature = "json")]

use kbve_proto::backup::problems;
use kbve_proto::json;
use kbve_proto::kbve::platform::v1::{
    BackupDurability, BackupRecord, BackupSourceKind, BackupTarget, BackupTargets,
};
use serde_json::{Value, json};

const FIXTURE: &str = include_str!("fixtures/backup_targets.json");

fn rows() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn fabric() -> Value {
    rows()["targets"][1].clone()
}

#[test]
fn the_fixture_reads_and_holds_every_rule() {
    let all: BackupTargets = json::from_str(FIXTURE).unwrap();
    assert_eq!(all.targets.len(), 2);
    for t in &all.targets {
        assert_eq!(problems(t), Vec::<String>::new(), "{}", t.name);
    }
    let pg = &all.targets[0];
    assert_eq!(pg.source_kind(), BackupSourceKind::Postgres);
    assert_eq!(pg.durability(), BackupDurability::Irreplaceable);
    assert_eq!(
        pg.destinations[0].retention.unwrap().recovery_window_days,
        Some(7)
    );
}

#[test]
fn it_writes_back_what_it_read_with_defaults_kept() {
    let t: BackupTarget = json::from_value(fabric()).unwrap();
    let out = json::to_value(&t).unwrap();
    assert_eq!(out["durability"], "BACKUP_DURABILITY_IRREPLACEABLE");
    assert_eq!(out["schedule"]["continuous"], false);
    assert_eq!(out["pod_exec"]["container"], "mc-server");
    assert_eq!(json::from_value::<BackupTarget>(out).unwrap(), t);
}

#[test]
fn sixty_four_bit_integers_are_written_as_numbers() {
    let r = BackupRecord {
        bytes: 1_081_293_752,
        ..Default::default()
    };
    assert_eq!(json::to_value(&r).unwrap()["bytes"], 1_081_293_752u64);
}

#[test]
fn an_unknown_key_or_enum_name_is_refused() {
    let mut row = fabric();
    row["retension"] = json!({});
    assert!(json::from_value::<BackupTarget>(row).is_err());
    let mut row = fabric();
    row["durability"] = json!("IRREPLACEABLE");
    assert!(json::from_value::<BackupTarget>(row).is_err());
}
