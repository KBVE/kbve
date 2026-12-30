//! `${path}` substitution. Deliberately not a language: a step that needs
//! logic is a script in one of the runtimes.

use serde_json::Value;

fn spans(s: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(start) = s[at..].find("${") {
        let start = at + start;
        let Some(len) = s[start..].find('}') else {
            break;
        };
        out.push((start, start + len + 1));
        at = start + len + 1;
    }
    out
}

fn path_of(s: &str, (a, b): (usize, usize)) -> &str {
    s[a + 2..b - 1].trim()
}

pub fn refs(v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    walk(v, &mut |s| {
        for span in spans(s) {
            out.push(path_of(s, span).to_string());
        }
    });
    out
}

fn walk(v: &Value, f: &mut impl FnMut(&str)) {
    match v {
        Value::String(s) => f(s),
        Value::Array(a) => a.iter().for_each(|x| walk(x, f)),
        Value::Object(m) => m.values().for_each(|x| walk(x, f)),
        _ => {}
    }
}

pub fn lookup<'a>(ctx: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(ctx, |v, seg| match v {
        Value::Object(m) => m.get(seg),
        Value::Array(a) => seg.parse::<usize>().ok().and_then(|i| a.get(i)),
        _ => None,
    })
}

/// A string that is one whole `${...}` takes the referenced value with its
/// type; one with text around it gets each reference spliced in as text.
pub fn substitute(v: &Value, ctx: &Value) -> Result<Value, String> {
    Ok(match v {
        Value::String(s) => {
            let found = spans(s);
            if found.is_empty() {
                return Ok(v.clone());
            }
            if found.len() == 1 && found[0] == (0, s.len()) {
                let p = path_of(s, found[0]);
                return lookup(ctx, p)
                    .cloned()
                    .ok_or_else(|| format!("${{{p}}} has no value"));
            }
            let mut out = String::with_capacity(s.len());
            let mut at = 0;
            for span in found {
                out.push_str(&s[at..span.0]);
                let p = path_of(s, span);
                match lookup(ctx, p).ok_or_else(|| format!("${{{p}}} has no value"))? {
                    Value::String(t) => out.push_str(t),
                    other => out.push_str(&other.to_string()),
                }
                at = span.1;
            }
            out.push_str(&s[at..]);
            Value::String(out)
        }
        Value::Array(a) => Value::Array(
            a.iter()
                .map(|x| substitute(x, ctx))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, x)| Ok((k.clone(), substitute(x, ctx)?)))
                .collect::<Result<_, String>>()?,
        ),
        _ => v.clone(),
    })
}

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty() && s != "false" && s != "0",
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ctx() -> Value {
        json!({
            "input": { "author": "Keats", "n": 2 },
            "steps": { "poem": { "output": { "lines": ["a", "b"], "title": "Ode" } } }
        })
    }

    #[test]
    fn a_whole_reference_keeps_its_type() {
        assert_eq!(
            substitute(&json!("${steps.poem.output.lines}"), &ctx()).unwrap(),
            json!(["a", "b"])
        );
        assert_eq!(
            substitute(&json!("${ input.n }"), &ctx()).unwrap(),
            json!(2)
        );
    }

    #[test]
    fn references_inside_text_are_spliced() {
        assert_eq!(
            substitute(
                &json!({ "t": "${steps.poem.output.title} by ${input.author} x${input.n}" }),
                &ctx()
            )
            .unwrap(),
            json!({ "t": "Ode by Keats x2" })
        );
        assert_eq!(
            substitute(&json!("${steps.poem.output.lines.1}"), &ctx()).unwrap(),
            json!("b")
        );
    }

    #[test]
    fn a_missing_value_is_an_error_not_an_empty_string() {
        assert!(substitute(&json!("${input.nope}"), &ctx()).is_err());
    }

    #[test]
    fn lists_every_reference() {
        assert_eq!(
            refs(&json!({ "a": ["${input.x}", "q ${steps.s.output} r"] })),
            vec!["input.x", "steps.s.output"]
        );
    }

    #[test]
    fn truthiness() {
        for v in [
            json!(null),
            json!(false),
            json!(0),
            json!(""),
            json!("false"),
            json!([]),
            json!({}),
        ] {
            assert!(!truthy(&v), "{v}");
        }
        for v in [
            json!(true),
            json!(1),
            json!("x"),
            json!([0]),
            json!({ "a": 0 }),
        ] {
            assert!(truthy(&v), "{v}");
        }
    }
}
