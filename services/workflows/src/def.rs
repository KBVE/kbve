use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cron::Schedule;
use crate::expr;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Windmill(WindmillStep),
    Edge(EdgeStep),
    Firecracker(FirecrackerStep),
}

impl Action {
    #[cfg(test)]
    pub fn target(&self) -> String {
        match self {
            Action::Windmill(w) => w.path.clone(),
            Action::Edge(e) => e.function.clone(),
            Action::Firecracker(f) => f.rootfs.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WindmillStep {
    pub path: String,
    #[serde(default)]
    pub args: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EdgeStep {
    pub function: String,
    #[serde(default)]
    pub body: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FirecrackerStep {
    pub rootfs: String,
    pub code: String,
    #[serde(default)]
    pub entrypoint: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, Value>,
    #[serde(default)]
    pub packages: Vec<String>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub vcpu_count: Option<u8>,
    #[serde(default)]
    pub mem_size_mib: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Step {
    pub id: String,
    pub after: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    pub timeout_ms: u64,
    pub retries: u32,
    pub action: Action,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InputField {
    #[serde(rename = "type", default = "string_kind")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

fn string_kind() -> String {
    "string".into()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    #[serde(default = "yes")]
    pub manual: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cron: Option<String>,
    #[serde(default)]
    pub webhook: bool,
}

fn yes() -> bool {
    true
}

/// Serialized into each run record, and read back from there on resume.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Definition {
    pub slug: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub trigger: Trigger,
    pub input: BTreeMap<String, InputField>,
    pub steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Frontmatter {
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    workflow: Option<Body>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    #[serde(default)]
    trigger: Option<Trigger>,
    #[serde(default)]
    input: BTreeMap<String, InputField>,
    steps: Vec<RawStep>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStep {
    id: String,
    #[serde(default)]
    after: Option<Vec<String>>,
    #[serde(default)]
    when: Option<String>,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    retries: u32,
    #[serde(default)]
    windmill: Option<WindmillStep>,
    #[serde(default)]
    edge: Option<EdgeStep>,
    #[serde(default)]
    firecracker: Option<FirecrackerStep>,
}

const DEFAULT_TIMEOUT_MS: u64 = 60_000;
const MAX_TIMEOUT_MS: u64 = 15 * 60_000;
const MAX_RETRIES: u32 = 5;
const INPUT_KINDS: [&str; 4] = ["string", "number", "boolean", "json"];

fn slug_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn step_id_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn frontmatter(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("---")?;
    let rest = rest
        .strip_prefix('\n')
        .or_else(|| rest.strip_prefix("\r\n"))?;
    let end = rest.find("\n---")?;
    Some(&rest[..end])
}

/// `Ok(None)` for a page with no `workflow:` block, such as the section index.
pub fn parse(slug: &str, text: &str) -> Result<Option<Definition>, String> {
    let Some(yaml) = frontmatter(text) else {
        return Err("no frontmatter".into());
    };
    let fm: Frontmatter = serde_norway::from_str(yaml).map_err(|e| e.to_string())?;
    let Some(body) = fm.workflow else {
        return Ok(None);
    };
    if !slug_ok(slug) {
        return Err(format!(
            "slug {slug:?} must be lowercase letters, digits and dashes"
        ));
    }
    for (name, field) in &body.input {
        if !step_id_ok(name) {
            return Err(format!(
                "input {name:?} must be lowercase letters, digits and _"
            ));
        }
        if !INPUT_KINDS.contains(&field.kind.as_str()) {
            return Err(format!("input {name:?} has unknown type {:?}", field.kind));
        }
    }

    let mut steps = Vec::with_capacity(body.steps.len());
    let mut seen: HashSet<String> = HashSet::new();
    let mut ancestors: HashMap<String, HashSet<String>> = HashMap::new();
    let mut previous: Option<String> = None;
    for raw in body.steps {
        let id = raw.id;
        if !step_id_ok(&id) {
            return Err(format!(
                "step {id:?} must be lowercase letters, digits and _"
            ));
        }
        if !seen.insert(id.clone()) {
            return Err(format!("step {id:?} is defined twice"));
        }
        let action = match (raw.windmill, raw.edge, raw.firecracker) {
            (Some(w), None, None) => Action::Windmill(w),
            (None, Some(e), None) => Action::Edge(e),
            (None, None, Some(f)) => Action::Firecracker(f),
            _ => {
                return Err(format!(
                    "step {id:?} needs exactly one of windmill, edge or firecracker"
                ));
            }
        };
        let after = raw
            .after
            .unwrap_or_else(|| previous.iter().cloned().collect());
        let mut mine = HashSet::new();
        for dep in &after {
            let Some(up) = ancestors.get(dep) else {
                return Err(format!(
                    "step {id:?} runs after {dep:?}, which is not an earlier step"
                ));
            };
            mine.insert(dep.clone());
            mine.extend(up.iter().cloned());
        }

        // Input reaches a step as data (args, body, env), never as what runs:
        // a reference in code, a path or a rootfs would let whoever starts a
        // run choose the program.
        let fixed: Vec<(&str, Value)> = match &action {
            Action::Windmill(w) => vec![("path", Value::String(w.path.clone()))],
            Action::Edge(e) => vec![("function", Value::String(e.function.clone()))],
            Action::Firecracker(f) => vec![
                ("rootfs", Value::String(f.rootfs.clone())),
                ("code", Value::String(f.code.clone())),
                (
                    "entrypoint",
                    serde_json::to_value(&f.entrypoint).unwrap_or_default(),
                ),
                (
                    "packages",
                    serde_json::to_value(&f.packages).unwrap_or_default(),
                ),
            ],
        };
        if let Some((field, _)) = fixed.iter().find(|(_, v)| !expr::refs(v).is_empty()) {
            return Err(format!(
                "step {id:?}: {field} cannot hold ${{...}}; pass values through args, body or env"
            ));
        }
        let mut refs = expr::refs(&serde_json::to_value(&action).map_err(|e| e.to_string())?);
        if let Some(w) = &raw.when {
            refs.extend(expr::refs(&Value::String(w.clone())));
        }
        for r in refs {
            match r.split('.').collect::<Vec<_>>().as_slice() {
                ["input", name, ..] if body.input.contains_key(*name) => {}
                ["input", name, ..] => {
                    return Err(format!("step {id:?} reads undeclared input {name:?}"));
                }
                ["steps", dep, "output", ..] if mine.contains(*dep) => {}
                ["steps", dep, ..] => {
                    return Err(format!(
                        "step {id:?} reads ${{{r}}}, but {dep:?} is not a step it runs after"
                    ));
                }
                _ => {
                    return Err(format!(
                        "step {id:?}: ${{{r}}} is not input.* or steps.*.output"
                    ));
                }
            }
        }

        let floor = match &action {
            Action::Firecracker(f) => f.timeout_ms.unwrap_or(30_000) + 15_000,
            _ => 0,
        };
        let timeout_ms = raw.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS.max(floor));
        if timeout_ms == 0 || timeout_ms > MAX_TIMEOUT_MS {
            return Err(format!(
                "step {id:?}: timeout_ms must be 1..={MAX_TIMEOUT_MS}"
            ));
        }
        if raw.retries > MAX_RETRIES {
            return Err(format!(
                "step {id:?}: retries must be at most {MAX_RETRIES}"
            ));
        }

        ancestors.insert(id.clone(), mine);
        previous = Some(id.clone());
        steps.push(Step {
            id,
            after,
            when: raw.when,
            timeout_ms,
            retries: raw.retries,
            action,
        });
    }
    if steps.is_empty() {
        return Err("a workflow needs at least one step".into());
    }
    let trigger = body.trigger.unwrap_or(Trigger {
        manual: true,
        ..Trigger::default()
    });
    if let Some(c) = &trigger.cron {
        Schedule::parse(c).map_err(|e| format!("cron {c:?}: {e}"))?;
        for (name, field) in &body.input {
            if field.default.is_none() {
                return Err(format!(
                    "a cron workflow cannot ask for input {name:?} without a default"
                ));
            }
        }
    }

    Ok(Some(Definition {
        slug: slug.to_string(),
        title: fm.title,
        description: fm.description,
        trigger,
        input: body.input,
        steps,
    }))
}

/// Fills defaults and checks types. Form posts send every value as a string,
/// so a number or boolean field also takes its string spelling.
pub fn bind_input(def: &Definition, given: &Value) -> Result<Value, String> {
    let given = match given {
        Value::Null => serde_json::Map::new(),
        Value::Object(m) => m.clone(),
        _ => return Err("input must be an object".into()),
    };
    if let Some(extra) = given.keys().find(|k| !def.input.contains_key(*k)) {
        return Err(format!("unknown input {extra:?}"));
    }
    let mut out = serde_json::Map::new();
    for (name, field) in &def.input {
        let v = match given.get(name) {
            Some(Value::String(s)) if s.is_empty() && field.default.is_some() => {
                field.default.clone().unwrap_or(Value::Null)
            }
            Some(v) => v.clone(),
            None => field
                .default
                .clone()
                .ok_or_else(|| format!("input {name:?} is required"))?,
        };
        let v = match (field.kind.as_str(), v) {
            ("string", Value::String(s)) => Value::String(s),
            ("number", Value::Number(n)) => Value::Number(n),
            ("number", Value::String(s)) => s
                .trim()
                .parse::<f64>()
                .ok()
                .and_then(serde_json::Number::from_f64)
                .map(Value::Number)
                .ok_or_else(|| format!("input {name:?} must be a number"))?,
            ("boolean", Value::Bool(b)) => Value::Bool(b),
            ("boolean", Value::String(s)) if s == "true" || s == "false" => {
                Value::Bool(s == "true")
            }
            ("json", Value::String(s)) => {
                serde_json::from_str(&s).map_err(|e| format!("input {name:?} is not JSON: {e}"))?
            }
            ("json", v) => v,
            (kind, _) => return Err(format!("input {name:?} must be a {kind}")),
        };
        out.insert(name.clone(), v);
    }
    Ok(Value::Object(out))
}

pub fn load_dir(dir: &Path) -> (Vec<Definition>, Vec<String>) {
    let mut defs = Vec::new();
    let mut errors = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        errors.push(format!("{} is not readable", dir.display()));
        return (defs, errors);
    };
    let mut paths: Vec<_> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "mdx" || x == "md"))
        .collect();
    paths.sort();
    for path in paths {
        let slug = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                errors.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        match parse(&slug, &text) {
            Ok(Some(d)) => defs.push(d),
            Ok(None) => {}
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }
    (defs, errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc(body: &str) -> String {
        format!("---\ntitle: T\nworkflow:\n{body}---\n\nbody\n")
    }

    #[test]
    fn steps_default_to_running_one_after_another() {
        let d = parse(
            "a",
            &doc("  steps:\n    - id: one\n      edge: { function: health }\n    - id: two\n      edge: { function: health }\n"),
        )
        .unwrap()
        .unwrap();
        assert_eq!(d.steps[0].after, Vec::<String>::new());
        assert_eq!(d.steps[1].after, vec!["one".to_string()]);
        assert!(d.trigger.manual);
    }

    #[test]
    fn a_page_without_a_workflow_is_skipped() {
        assert_eq!(parse("index", "---\ntitle: Index\n---\n").unwrap(), None);
    }

    #[test]
    fn a_step_may_read_only_what_it_runs_after() {
        let bad = doc(
            "  steps:\n    - id: one\n      edge: { function: health }\n    - id: two\n      after: []\n      edge: { function: x, body: { v: '${steps.one.output}' } }\n",
        );
        assert!(
            parse("a", &bad)
                .unwrap_err()
                .contains("not a step it runs after")
        );
        let good = doc(
            "  steps:\n    - id: one\n      edge: { function: health }\n    - id: two\n      edge: { function: x, body: { v: '${steps.one.output.ok}' } }\n",
        );
        assert!(parse("a", &good).is_ok());
    }

    #[test]
    fn rejects_forward_references_and_double_actions() {
        let fwd = doc(
            "  steps:\n    - id: one\n      after: [two]\n      edge: { function: a }\n    - id: two\n      edge: { function: b }\n",
        );
        assert!(
            parse("a", &fwd)
                .unwrap_err()
                .contains("not an earlier step")
        );
        let two = doc(
            "  steps:\n    - id: one\n      edge: { function: a }\n      windmill: { path: f/web/joke }\n",
        );
        assert!(parse("a", &two).unwrap_err().contains("exactly one"));
    }

    #[test]
    fn input_never_reaches_what_runs() {
        for bad in [
            "firecracker: { rootfs: alpine-python, code: 'print(\"${input.x}\")' }",
            "firecracker: { rootfs: '${input.x}', code: x }",
            "windmill: { path: 'f/web/${input.x}' }",
            "edge: { function: '${input.x}' }",
        ] {
            let d = doc(&format!(
                "  input:\n    x: {{ default: a }}\n  steps:\n    - id: one\n      {bad}\n"
            ));
            assert!(parse("a", &d).unwrap_err().contains("cannot hold"), "{bad}");
        }
    }

    #[test]
    fn undeclared_input_is_an_error() {
        let d = doc(
            "  steps:\n    - id: one\n      windmill: { path: f/web/poem, args: { author: '${input.author}' } }\n",
        );
        assert!(parse("a", &d).unwrap_err().contains("undeclared input"));
    }

    #[test]
    fn a_firecracker_step_waits_longer_than_its_vm() {
        let d = parse(
            "a",
            &doc("  steps:\n    - id: vm\n      firecracker: { rootfs: alpine-python, code: 'print(1)', timeout_ms: 120000 }\n"),
        )
        .unwrap()
        .unwrap();
        assert_eq!(d.steps[0].timeout_ms, 135_000);
    }

    #[test]
    fn binds_defaults_and_string_spellings() {
        let d = parse(
            "a",
            &doc("  input:\n    who: { type: string, default: Keats }\n    n: { type: number }\n    loud: { type: boolean, default: false }\n  steps:\n    - id: one\n      edge: { function: a, body: { n: '${input.n}', w: '${input.who}', l: '${input.loud}' } }\n"),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            bind_input(&d, &json!({ "n": "3", "who": "" })).unwrap(),
            json!({ "who": "Keats", "n": 3.0, "loud": false })
        );
        assert!(bind_input(&d, &json!({})).unwrap_err().contains("required"));
        assert!(
            bind_input(&d, &json!({ "n": 1, "x": 1 }))
                .unwrap_err()
                .contains("unknown")
        );
    }

    #[test]
    fn cron_needs_defaults_for_every_input() {
        let d = doc(
            "  trigger: { cron: '0 9 * * *' }\n  input:\n    who: { type: string }\n  steps:\n    - id: one\n      edge: { function: a, body: { w: '${input.who}' } }\n",
        );
        assert!(parse("a", &d).unwrap_err().contains("without a default"));
    }

    #[test]
    fn every_definition_in_the_repo_parses() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/workflowdb");
        let (defs, errors) = load_dir(&dir);
        assert!(errors.is_empty(), "{errors:#?}");
        assert!(!defs.is_empty());
    }
}
