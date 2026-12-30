use std::fmt::Display;

/// `{{name}}` in `template` replaced by the value `args` gives `name`. A slot
/// with no value is left as written, so the gap shows rather than vanishing.
pub fn fill(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find("{{") {
        let Some(close) = rest[open + 2..].find("}}") else {
            break;
        };
        let name = rest[open + 2..open + 2 + close].trim();
        out.push_str(&rest[..open]);
        match args.iter().find(|(slot, _)| *slot == name) {
            Some((_, value)) => out.push_str(&value.to_string()),
            None => out.push_str(&rest[open..open + 4 + close]),
        }
        rest = &rest[open + 4 + close..];
    }
    out.push_str(rest);
    out
}

pub(crate) fn slots(template: &str) -> impl Iterator<Item = &str> {
    let mut rest = template;
    std::iter::from_fn(move || {
        let open = rest.find("{{")?;
        let close = rest[open + 2..].find("}}")?;
        let name = rest[open + 2..open + 2 + close].trim();
        rest = &rest[open + 4 + close..];
        Some(name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_are_filled_by_name_in_any_order() {
        assert_eq!(
            fill("{{b}} then {{ a }}", &[("a", &1), ("b", &"two")]),
            "two then 1"
        );
    }

    #[test]
    fn an_unfilled_slot_stays_visible() {
        assert_eq!(fill("Hi {{name}}", &[]), "Hi {{name}}");
        assert_eq!(fill("open {{ end", &[]), "open {{ end");
    }

    #[test]
    fn slots_are_listed() {
        assert_eq!(slots("{{a}} and {{b}}").collect::<Vec<_>>(), ["a", "b"]);
    }
}
