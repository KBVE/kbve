//! Fields no two rows of a table may share, because a kbve.com endpoint looks
//! its rows up by them. Reads the files the site reads, not the registries.

use std::collections::HashMap;
use std::path::Path;

use crate::Fault;
use crate::front::Front;

/// One table's rule, held to its endpoint, `/api/<table>.json`.
struct Sole {
    table: &'static str,
    /// Whether the site's collection reads the folders under the table too.
    deep: bool,
    fields: &'static [&'static str],
    /// The rows the endpoint leaves out, whose fields are free.
    left_out: fn(&Front) -> bool,
}

/// `itemdb`'s name and all of `questdb` are not thrown over by the site: its
/// index would hold the second row and lose the first.
const SOLE: [Sole; 4] = [
    Sole {
        table: "itemdb",
        deep: true,
        fields: &["id", "key", "ref", "name"],
        left_out: |row| row.int("key") == Some(0),
    },
    Sole {
        table: "mapdb",
        deep: false,
        fields: &["id", "ref", "name"],
        left_out: drafted,
    },
    Sole {
        table: "npcdb",
        deep: true,
        fields: &["id", "ref", "name"],
        left_out: drafted,
    },
    Sole {
        table: "questdb",
        deep: true,
        fields: &["id", "ref"],
        left_out: drafted,
    },
];

fn drafted(row: &Front) -> bool {
    row.flag("drafted") == Some(true)
}

/// Refuses two rows of one table with one value of a field its endpoint needs
/// unique, naming both files.
pub fn check(docs: &Path) -> Result<(), Fault> {
    for rule in &SOLE {
        let mut rows = Vec::new();
        gather(
            &docs.join(rule.table),
            &format!("docs/{}", rule.table),
            rule.deep,
            &mut rows,
        )?;
        rows.retain(|(_, row)| !(rule.left_out)(row));
        for field in rule.fields {
            let mut taken = HashMap::new();
            for (file, row) in &rows {
                let Some(value) = row.get(field) else {
                    continue;
                };
                if let Some(other) = taken.insert(value, file) {
                    return Err(Fault::Twice(
                        other.clone(),
                        file.clone(),
                        field.to_string(),
                        value.to_string(),
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Every row under `table`, by its path from the workspace root, in order.
fn gather(
    table: &Path,
    under: &str,
    deep: bool,
    found: &mut Vec<(String, Front)>,
) -> Result<(), Fault> {
    for (name, text) in crate::rows(table)? {
        found.push((format!("{under}/{name}.mdx"), Front::parse(&text)));
    }
    if !deep {
        return Ok(());
    }
    let unreadable = |why: std::io::Error| Fault::Unreadable(why.to_string());
    let mut folders = Vec::new();
    for entry in std::fs::read_dir(table).map_err(unreadable)? {
        let entry = entry.map_err(unreadable)?;
        if entry.path().is_dir() {
            folders.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    folders.sort();
    for folder in folders {
        gather(
            &table.join(&folder),
            &format!("{under}/{folder}"),
            deep,
            found,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What [`check`] says of these files, each a path under `docs` and its
    /// frontmatter.
    fn said(case: &str, files: &[(&str, &str)]) -> Result<(), String> {
        let docs = std::env::temp_dir().join(format!("sole-{case}-{}", std::process::id()));
        for rule in &SOLE {
            std::fs::create_dir_all(docs.join(rule.table)).unwrap();
        }
        for (file, front) in files {
            let path = docs.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, format!("---\n{front}\n---\n")).unwrap();
        }
        let said = check(&docs).map_err(|why| why.to_string());
        std::fs::remove_dir_all(&docs).unwrap();
        said
    }

    #[test]
    fn no_two_rows_share_what_the_site_looks_them_up_by() {
        let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
        if docs.is_dir() {
            check(&docs).unwrap_or_else(|why| panic!("{why}"));
        }
    }

    #[test]
    fn a_second_villager_is_refused_by_both_its_files() {
        assert_eq!(
            said(
                "villager",
                &[
                    ("npcdb/villager.mdx", "ref: villager\nname: Villager"),
                    (
                        "npcdb/valley-dweller.mdx",
                        "ref: valley-dweller\nname: 'Villager'"
                    ),
                ]
            ),
            Err(
                "docs/npcdb/valley-dweller.mdx and docs/npcdb/villager.mdx have one name, \
                 'Villager': kbve.com looks a row up by it, so each needs its own"
                    .into()
            )
        );
    }

    #[test]
    fn every_field_an_endpoint_looks_up_by_is_held() {
        for rule in &SOLE {
            for field in rule.fields {
                let row = format!("{field}: 7");
                let [a, b] = ["a", "b"].map(|name| format!("{}/{name}.mdx", rule.table));
                let why = said(
                    &format!("{}-{field}", rule.table),
                    &[(a.as_str(), row.as_str()), (b.as_str(), row.as_str())],
                )
                .expect_err(&row);
                assert!(why.contains(&a) && why.contains(&b), "{why}");
            }
        }
    }

    #[test]
    fn a_row_in_a_folder_the_site_reads_is_held() {
        let twice = |table: &str| {
            let [a, b] = ["a", "in/b"].map(|name| format!("{table}/{name}.mdx"));
            said(
                &format!("{table}-folder"),
                &[(a.as_str(), "name: One"), (b.as_str(), "name: One")],
            )
        };
        assert!(twice("npcdb").is_err());
        assert_eq!(twice("mapdb"), Ok(()));
    }

    #[test]
    fn a_name_is_free_in_another_table_and_from_a_row_left_out() {
        assert_eq!(
            said(
                "free",
                &[
                    ("npcdb/smith.mdx", "name: Smith"),
                    ("mapdb/smith.mdx", "name: Smith"),
                    ("npcdb/old-smith.mdx", "name: Smith\ndrafted: true"),
                    ("itemdb/index.mdx", "name: Hammer\nkey: 0"),
                    ("itemdb/hammer.mdx", "name: Hammer\nkey: 4"),
                ]
            ),
            Ok(())
        );
    }
}
