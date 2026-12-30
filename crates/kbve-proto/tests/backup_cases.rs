#![cfg(feature = "json")]

use kbve_proto::backup::check;
use serde_json::Value;

#[test]
fn every_case_reads_as_the_fixture_says() {
    let cases: Value = serde_json::from_str(include_str!("fixtures/backup_cases.json")).unwrap();
    let mut wrong = Vec::new();
    for case in cases["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let got = check(case["row"].clone()).err().unwrap_or_default();
        let ok = if case["refused"] == true {
            got.len() == 1 && got[0].starts_with("schema: ")
        } else {
            let want: Vec<String> = serde_json::from_value(case["problems"].clone()).unwrap();
            got == want
        };
        if !ok {
            wrong.push(format!("{name}: {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
