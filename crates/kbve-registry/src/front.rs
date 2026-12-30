//! Reading the frontmatter out of an MDX content row.
//!
//! The tables under `docs/` are MDX: a YAML fence, then prose and JSX. The
//! fence is the source of truth and the prose below it is for a reader, so
//! this stops at the closing fence and never looks past it -- a colon in a
//! sentence is not a key.
//!
//! # Not a YAML parser
//!
//! It reads the subset the tables are actually written in: scalars, one
//! level of nested mapping, lists of scalars, lists of mappings, and block
//! scalars (`|` and `>`), and through [`Front::nested`] blocks nested past
//! that. Anchors, multi-document files and flow sequences are not read,
//! because nothing in the tables uses them. Pulling in a YAML crate to cover
//! a grammar the content never reaches for would buy a dependency and a class
//! of accepted-but-wrong rows: a row this cannot read is a row that fails
//! loudly here rather than one that decodes into a shape no consumer expects.
//!
//! Keys are flattened. A nested mapping joins with a dot -- `spell.mana_cost`
//! -- and a list numbers from nought: `outputs.0.item_ref`, and on down,
//! `sprites.0.clips.2.facings.1.row`. Numbered rather than collapsed, so a
//! second entry is reachable and does not stand on the first.
//!
//! [`set`] writes one value back by replacing only the bytes it was read
//! from, so a row an editor touches keeps every comment, quote and blank
//! line a human gave it.

use std::collections::BTreeMap;
use std::ops::Range;

/// One row's frontmatter, flattened.
#[derive(Debug, Default, Clone)]
pub struct Front(BTreeMap<String, String>);

impl Front {
    /// Reads the fence at the top of an MDX file.
    ///
    /// A file with no fence parses to nothing rather than failing: the
    /// caller knows which files it asked for and says so better than this
    /// can.
    pub fn parse(text: &str) -> Front {
        let mut held = BTreeMap::new();
        let Some(front) = fence(text) else {
            return Front(held);
        };

        let lines: Vec<&str> = front.lines().collect();
        let mut at = 0;
        // The mapping a key belongs to, and which item of its list, when
        // there is one open.
        let mut parent: Option<String> = None;
        let mut item: Option<usize> = None;
        let mut next = 0usize;

        while at < lines.len() {
            let line = lines[at];
            at += 1;
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            let indent = line.len() - line.trim_start().len();

            if let Some(rest) = line.trim_start().strip_prefix("- ") {
                let Some(open) = parent.clone() else {
                    continue;
                };
                let rest = rest.trim();
                let here = next;
                item = Some(here);
                next += 1;

                // A mapping written on the one line, which is how the item
                // tables write what using a thing does.
                if let Some(inner) = rest.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
                    for pair in inner.split(',') {
                        if let Some((key, value)) = pair.split_once(':') {
                            held.insert(format!("{open}.{here}.{}", key.trim()), unquote(value));
                        }
                    }
                    item = None;
                    continue;
                }
                match rest.split_once(':') {
                    Some((key, value)) if !value.trim().is_empty() => {
                        held.insert(format!("{open}.{here}.{}", key.trim()), unquote(value));
                    }
                    _ => {
                        held.insert(format!("{open}.{here}"), unquote(rest));
                        item = None;
                    }
                }
                continue;
            }

            let Some((key, value)) = line.trim().split_once(':') else {
                continue;
            };
            let key = key.trim().to_string();
            let value = value.trim();

            // A block scalar: everything indented past this line, folded or
            // kept. The tables write every description this way, so getting
            // it wrong means every row carries a one-character description.
            if let Some(folded) = block(value) {
                let mut body: Vec<&str> = Vec::new();
                while at < lines.len() {
                    let below = lines[at];
                    let deeper =
                        below.trim().is_empty() || below.len() - below.trim_start().len() > indent;
                    if !deeper {
                        break;
                    }
                    body.push(below.trim());
                    at += 1;
                }
                let text = match folded {
                    true => body.join(" ").trim().to_string(),
                    false => body.join("\n").trim().to_string(),
                };
                // A block scalar at the margin is a key of the row, not of
                // whatever block was open above it.
                if indent == 0 {
                    parent = None;
                    item = None;
                    next = 0;
                }
                held.insert(full(&parent, item, &key), text);
                continue;
            }

            let value = unquote(value);
            if indent == 0 {
                // A key with nothing after it opens a block; one with a
                // value closes whatever was open.
                parent = value.is_empty().then(|| key.clone());
                item = None;
                next = 0;
                if !value.is_empty() {
                    held.insert(key, value);
                }
                continue;
            }
            if value.is_empty() {
                continue;
            }
            held.insert(full(&parent, item, &key), value);
        }
        Front(held)
    }

    /// Reads the fence as deep as it nests, where [`Front::parse`] reads one
    /// level and folds anything deeper into it.
    ///
    /// Two readings rather than one fixed, because every registry is baked
    /// through the flat one, quirks and all: it files a list nested in a list
    /// item into its parent's items. Reading that right changes rows nobody
    /// asked to change, so it is its own change. What nests on purpose -- a
    /// creature's sprites -- is read here.
    pub fn nested(text: &str) -> Front {
        Front(walk(text).values)
    }

    /// Where each value of the [`Front::nested`] reading sits in `text`: the
    /// bytes [`set`] replaces. A block scalar has none, since what it reads
    /// is folded out of many lines rather than written in one place.
    pub fn spans(text: &str) -> BTreeMap<String, Range<usize>> {
        walk(text)
            .places
            .into_iter()
            .filter(|(_, place)| !place.block)
            .map(|(key, place)| (key, place.value))
            .collect()
    }

    /// One field, as it was written.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    /// One field as a whole number.
    pub fn int(&self, key: &str) -> Option<i64> {
        self.get(key)?.parse().ok()
    }

    /// One field as a number that may have a fraction.
    pub fn float(&self, key: &str) -> Option<f64> {
        self.get(key)?.parse().ok()
    }

    /// One field as a flag. Anything that is not `true` or `false` is not
    /// a flag and answers `None`.
    pub fn flag(&self, key: &str) -> Option<bool> {
        match self.get(key)? {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }

    /// Every key, in order, for anything walking a row it does not know
    /// the shape of.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    /// The row with `from` and every path under it filed under `to`, for a
    /// key the row cannot spell as its field does (Astro takes `layout`).
    pub fn renamed(&self, from: &str, to: &str) -> Front {
        let under = format!("{from}.");
        Front(
            self.0
                .iter()
                .map(|(key, value)| {
                    let key = match key.strip_prefix(&under) {
                        Some(rest) => format!("{to}.{rest}"),
                        None if key == from => to.to_string(),
                        None => key.clone(),
                    };
                    (key, value.clone())
                })
                .collect(),
        )
    }
}

/// Where a key lands, given whatever block and list item are open.
fn full(parent: &Option<String>, item: Option<usize>, key: &str) -> String {
    match (parent, item) {
        (Some(parent), Some(at)) => format!("{parent}.{at}.{key}"),
        (Some(parent), None) => format!("{parent}.{key}"),
        (None, _) => key.to_string(),
    }
}

fn fence(text: &str) -> Option<&str> {
    text.strip_prefix("---\n")
        .and_then(|rest| rest.split("\n---").next())
}

/// What one value was read from.
struct Place {
    value: Range<usize>,
    quote: Option<char>,
    block: bool,
}

/// A key written on a line of its own, and the end of the last line it
/// owns, so a sibling can be written after it.
struct Entry {
    column: usize,
    end: usize,
}

/// The nested reading, and where in the text each part of it was read.
#[derive(Default)]
struct Held {
    base: usize,
    values: BTreeMap<String, String>,
    places: BTreeMap<String, Place>,
    entries: BTreeMap<String, Entry>,
}

impl Held {
    fn at(&self, said: &str) -> usize {
        said.as_ptr() as usize - self.base
    }

    fn put(&mut self, path: String, value: &str) {
        let read = bare(value);
        let start = self.at(read);
        self.places.insert(
            path.clone(),
            Place {
                value: start..start + read.len(),
                quote: value
                    .trim()
                    .chars()
                    .next()
                    .filter(|c| matches!(c, '\'' | '"')),
                block: false,
            },
        );
        self.values.insert(path, read.to_string());
    }

    fn enter(&mut self, path: String, column: usize, owned: &[&str]) {
        if let Some(last) = owned.iter().rev().find(|line| !line.trim().is_empty()) {
            let end = self.at(last) + last.len();
            self.entries.insert(path, Entry { column, end });
        }
    }
}

/// Every reading [`Front::nested`] makes comes through here, so a span can
/// never point somewhere the reader did not read.
fn walk(text: &str) -> Held {
    let mut held = Held {
        base: text.as_ptr() as usize,
        ..Held::default()
    };
    if let Some(front) = fence(text) {
        let lines: Vec<&str> = front.lines().collect();
        mapping(&lines, &mut 0, 0, "", &mut held);
    }
    held
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The next line that says something, without taking it.
fn peek<'a>(lines: &[&'a str], at: usize) -> Option<(usize, &'a str)> {
    lines
        .iter()
        .enumerate()
        .skip(at)
        .find(|(_, line)| {
            let line = line.trim();
            !line.is_empty() && !line.starts_with('#')
        })
        .map(|(at, line)| (at, *line))
}

fn item(line: &str) -> Option<&str> {
    let line = line.trim_start();
    line.strip_prefix("- ").or((line == "-").then_some(""))
}

/// A key is a bare word. A list item with a colon in a quoted sentence is a
/// sentence, not a mapping.
fn is_key(said: &str) -> bool {
    !said.is_empty()
        && said
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn join(prefix: &str, key: &str) -> String {
    match prefix.is_empty() {
        true => key.to_string(),
        false => format!("{prefix}.{key}"),
    }
}

/// Keys at `depth` or deeper, until a line comes out past it. Deeper than
/// `depth` is read as `depth`, as it always has been.
fn mapping(lines: &[&str], at: &mut usize, depth: usize, prefix: &str, held: &mut Held) {
    while let Some((here, line)) = peek(lines, *at) {
        if indent(line) < depth {
            return;
        }
        if item(line).is_some() {
            // A list item where a key belongs ends this block, except at the
            // top, where it belongs to nothing and is passed over.
            if depth > 0 {
                return;
            }
            *at = here + 1;
            continue;
        }
        *at = here + 1;
        let Some((key, value)) = line.trim().split_once(':') else {
            continue;
        };
        let path = join(prefix, key.trim());
        pair(lines, at, indent(line), &path, value.trim(), held);
        held.enter(path, indent(line), &lines[here..*at]);
    }
}

/// One `key: value` written at `column`, and whatever block it opens.
fn pair(lines: &[&str], at: &mut usize, column: usize, path: &str, value: &str, held: &mut Held) {
    // A block scalar: everything indented past the key, folded or kept. The
    // tables write every description this way, so getting it wrong means
    // every row carries a one-character description.
    if let Some(folded) = block(value) {
        let text = folds(lines, at, column, folded);
        let start = held.at(value);
        held.places.insert(
            path.to_string(),
            Place {
                value: start..start + value.len(),
                quote: None,
                block: true,
            },
        );
        held.values.insert(path.to_string(), text);
        return;
    }
    if !value.is_empty() {
        held.put(path.to_string(), value);
        return;
    }
    let Some((_, next)) = peek(lines, *at) else {
        return;
    };
    match item(next) {
        Some(_) if indent(next) >= column => list(lines, at, indent(next), path, held),
        None if indent(next) > column => mapping(lines, at, indent(next), path, held),
        _ => {}
    }
}

/// The items of one list, all written at `depth`.
fn list(lines: &[&str], at: &mut usize, depth: usize, prefix: &str, held: &mut Held) {
    let mut next = 0usize;
    while let Some((here, line)) = peek(lines, *at) {
        let Some(rest) = item(line).filter(|_| indent(line) == depth) else {
            return;
        };
        *at = here + 1;
        let path = format!("{prefix}.{next}");
        next += 1;
        let said = rest.trim();

        // A mapping written on the one line, which is how the item tables
        // write what using a thing does.
        if let Some(inner) = said.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
            for pair in inner.split(',') {
                if let Some((key, value)) = pair.split_once(':') {
                    held.put(format!("{path}.{}", key.trim()), value);
                }
            }
            continue;
        }
        match said.split_once(':') {
            Some((key, value)) if is_key(key.trim()) => {
                // The item's keys line up with its first, past the dash.
                let column = depth + (line.trim_start().len() - rest.trim_start().len());
                let first = join(&path, key.trim());
                pair(lines, at, column, &first, value.trim(), held);
                held.enter(first, column, &lines[here..*at]);
                mapping(lines, at, column, &path, held);
            }
            _ if block(said).is_some() => {
                let text = folds(lines, at, depth, block(said) == Some(true));
                let start = held.at(said);
                held.places.insert(
                    path.clone(),
                    Place {
                        value: start..start + said.len(),
                        quote: None,
                        block: true,
                    },
                );
                held.values.insert(path, text);
            }
            _ => {
                held.put(path, said);
            }
        }
    }
}

/// Whether a value opens a block scalar, and if so whether it folds (`>`)
/// rather than keeps (`|`) its lines. A chomping indicator changes only the
/// trailing newline, which every reading here trims anyway.
fn block(value: &str) -> Option<bool> {
    match value {
        "|" | "|-" | "|+" => Some(false),
        ">" | ">-" | ">+" => Some(true),
        _ => None,
    }
}

/// The body of a block scalar: every line indented past `column`.
fn folds(lines: &[&str], at: &mut usize, column: usize, folded: bool) -> String {
    let mut body: Vec<&str> = Vec::new();
    while *at < lines.len() {
        let below = lines[*at];
        if !below.trim().is_empty() && indent(below) <= column {
            break;
        }
        body.push(below.trim());
        *at += 1;
    }
    match folded {
        true => body.join(" ").trim().to_string(),
        false => body.join("\n").trim().to_string(),
    }
}

/// One value as written, without the quotes it may have been written in.
fn unquote(value: &str) -> String {
    match value.trim().starts_with('\'') {
        true => bare(value).replace("''", "'"),
        false => bare(value).to_string(),
    }
}

fn bare(value: &str) -> &str {
    value.trim().trim_matches(['\'', '"'])
}

/// Why [`set`] would not write a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// The key reads as a block scalar, folded from lines no one value
    /// could be put back into.
    Block(String),
    /// The value carries a trailing `# comment` that its reader keeps as
    /// part of it, so no value written before the comment reads back.
    Commented(String),
    /// Nowhere in the row a key like this one could go: no sibling to
    /// write it beside, or a key that opens a block.
    Unplaced(String),
    /// The key, and a value that would not read back as itself there.
    Unwritable(String, String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Block(key) => write!(f, "{key} is a block of text, edited by hand"),
            Refused::Commented(key) => write!(f, "{key} has a comment its reader keeps"),
            Refused::Unplaced(key) => write!(f, "{key} has nowhere in the row to go"),
            Refused::Unwritable(key, value) => {
                write!(f, "{key} would not read back as '{value}'")
            }
        }
    }
}

impl std::error::Error for Refused {}

/// The row with one key's value replaced, and nothing else in it moved.
///
/// An absent key is written after its last sibling at their indentation.
/// Every write is read back before it is answered: the key must read as
/// `value` and every other key, in both readings, as it did. A row that
/// does not is refused rather than handed back half right.
pub fn set(text: &str, key: &str, value: &str) -> Result<String, Refused> {
    let held = walk(text);
    if held.values.get(key).is_some_and(|was| was == value) {
        return Ok(text.to_string());
    }
    let unwritable = || Refused::Unwritable(key.to_string(), value.to_string());
    let unplaced = || Refused::Unplaced(key.to_string());
    let edited = match held.places.get(key) {
        Some(place) if place.block => return Err(Refused::Block(key.to_string())),
        Some(place) => {
            let was = &text[place.value.clone()];
            if was.contains(" #") || was.contains("\t#") {
                return Err(Refused::Commented(key.to_string()));
            }
            let said = match place.quote {
                Some(quote) => inside(value, quote).map(str::to_string),
                None => written(value),
            }
            .ok_or_else(unwritable)?;
            format!(
                "{}{said}{}",
                &text[..place.value.start],
                &text[place.value.end..]
            )
        }
        None if held.entries.contains_key(key) => return Err(unplaced()),
        None => {
            let (parent, leaf) = key.rsplit_once('.').unwrap_or(("", key));
            if !is_key(leaf) || leaf.chars().all(|c| c.is_ascii_digit()) {
                return Err(unplaced());
            }
            let last = held
                .entries
                .iter()
                .filter(|(path, _)| path.rsplit_once('.').map_or("", |(above, _)| above) == parent)
                .map(|(_, entry)| entry)
                .max_by_key(|entry| entry.end)
                .ok_or_else(unplaced)?;
            let after = last.end + text[last.end..].find('\n').ok_or_else(unplaced)? + 1;
            let said = written(value).ok_or_else(unwritable)?;
            format!(
                "{}{}{leaf}: {said}\n{}",
                &text[..after],
                " ".repeat(last.column),
                &text[after..]
            )
        }
    };
    match reads_back(text, &edited, key, value) {
        true => Ok(edited),
        false => Err(unwritable()),
    }
}

/// A value put between the quotes it already has. The reader does not
/// unescape, so a value holds its quote only as YAML escapes it there, and
/// is read back with the escape, as the rows' own are.
fn inside(value: &str, quote: char) -> Option<&str> {
    let escaped = match quote {
        '\'' => !value.replace("''", "").contains('\''),
        _ => {
            let mut after_slash = false;
            let mut fine = true;
            for c in value.chars() {
                fine &= c != '"' || after_slash;
                after_slash = c == '\\' && !after_slash;
            }
            fine && !after_slash
        }
    };
    let kept = escaped && value == bare(value) && !value.contains('\n');
    kept.then_some(value)
}

/// A value where none was quoted: bare when YAML reads it as the same
/// string, in single quotes when it would not, as the rows write colours.
/// A flow sequence is held as the text it was written in, so it goes back
/// bare: quoted, it would be one string to every other reader of the row.
fn written(value: &str) -> Option<String> {
    let flow = value.starts_with('[') && value.ends_with(']') && !value.contains('\n');
    if flow || plain(value) {
        return Some(value.to_string());
    }
    inside(value, '\'').map(|value| format!("'{value}'"))
}

fn plain(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let indicator = "[]{}#&*!|>'\"%@`,".contains(first)
        || ("-?:".contains(first) && chars.next().is_none_or(char::is_whitespace));
    !indicator
        && value.trim() == value
        && !value.ends_with(':')
        && !value.contains(": ")
        && !value.contains(" #")
        && !value.contains(['\n', '\t'])
}

/// The edit moved `key` to `value` and nothing else, in either reading.
fn reads_back(was: &str, now: &str, key: &str, value: &str) -> bool {
    let (read, reread) = (walk(was).values, walk(now).values);
    let others = |held: &BTreeMap<String, String>| {
        held.iter()
            .filter(|(at, _)| *at != key)
            .map(|(at, said)| (at.clone(), said.clone()))
            .collect::<Vec<_>>()
    };
    if reread.get(key).map(String::as_str) != Some(value) || others(&read) != others(&reread) {
        return false;
    }
    // The flat reading files some keys elsewhere, so it is asked only that
    // at most one key moved, and to the value written. A line it already
    // misreads (a quoted `'a: b'` list item it takes for a key) is one no
    // table reads flat, so it is not asked there.
    let (before, after) = (Front::parse(was).0, Front::parse(now).0);
    if read
        .get(key)
        .is_some_and(|said| before.get(key) != Some(said))
    {
        return true;
    }
    let moved: std::collections::BTreeSet<&String> = before
        .keys()
        .chain(after.keys())
        .filter(|at| before.get(*at) != after.get(*at))
        .collect();
    moved.len() <= 1
        && moved
            .iter()
            .all(|at| after.get(*at).map(String::as_str) == Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_doubled_in_quotes_is_one() {
        let row = Front::parse("---\nname: 'Spacer''s Hash'\nshort: \"it''s\"\n---\n");
        assert_eq!(row.get("name"), Some("Spacer's Hash"));
        assert_eq!(row.get("short"), Some("it''s"));
    }

    #[test]
    fn it_reads_the_shape_the_tables_are_written_in() {
        let row = Front::parse(
            "---\nref: 'thing'\nlevel: 2\ndescription: |\n    One line.\n    And another.\n\
             summary: >\n    Folded onto\n    a single line.\nstats:\n  hp: 5\n  \
             move_speed: 0.45\nworks:\n  - id: first\n    pay: 3\n  - id: second\n    pay: 9\n\
             uses:\n  - { kind: 'apply', stacks: 1 }\nlist:\n  - one\n  - two\ndrafted: true\n\
             ---\nbody: not a key\n",
        );
        assert_eq!(row.get("ref"), Some("thing"));
        assert_eq!(row.int("level"), Some(2));
        assert_eq!(row.get("description"), Some("One line.\nAnd another."));
        assert_eq!(row.get("summary"), Some("Folded onto a single line."));
        assert_eq!(row.int("stats.hp"), Some(5));
        assert_eq!(row.float("stats.move_speed"), Some(0.45));
        assert_eq!(row.flag("drafted"), Some(true));
        assert_eq!(row.get("body"), None, "it read past the fence");

        // A list is numbered, so the second entry is reachable and does not
        // stand on the first.
        assert_eq!(row.get("works.0.id"), Some("first"));
        assert_eq!(row.int("works.1.pay"), Some(9));
        assert_eq!(row.get("works.pay"), None, "an item leaked into its block");
        assert_eq!(row.get("uses.0.kind"), Some("apply"));
        assert_eq!(row.get("list.1"), Some("two"));
    }

    /// Every row opens a `sidebar:` block before its prose, so a description
    /// filed under it was every description the registry carried.
    #[test]
    fn a_folded_line_in_a_list_is_one_entry_and_the_next_is_the_next() {
        let row = Front::nested(
            "---\nflavor_text:\n  - trigger: attack\n    messages:\n      - >-\n        Strikes\n        hard.\n      - 'Again.'\n---\n",
        );
        assert_eq!(row.get("flavor_text.0.messages.0"), Some("Strikes hard."));
        assert_eq!(row.get("flavor_text.0.messages.1"), Some("Again."));
        assert_eq!(row.get("messages.0"), None);
    }

    #[test]
    fn a_block_scalar_at_the_margin_is_not_filed_under_the_block_above() {
        let row = Front::parse(
            "---\nsidebar:\n  label: 'Barkeep'\ndescription: |\n    Pours drinks.\nref: 'barkeep'\n---\n",
        );
        assert_eq!(row.get("description"), Some("Pours drinks."));
        assert_eq!(row.get("sidebar.description"), None);
        assert_eq!(row.get("sidebar.label"), Some("Barkeep"));
        assert_eq!(row.get("ref"), Some("barkeep"));
    }

    #[test]
    fn a_block_scalar_does_not_swallow_the_keys_after_it() {
        // The failure this guards is quiet: a description that ate the rest
        // of the fence leaves a row with one field and no name.
        let row = Front::parse("---\ndescription: |\n    Prose.\nname: 'Thing'\nkey: 4\n---\n");
        assert_eq!(row.get("description"), Some("Prose."));
        assert_eq!(row.get("name"), Some("Thing"));
        assert_eq!(row.int("key"), Some(4));
    }

    #[test]
    fn a_file_with_no_fence_is_empty_rather_than_wrong() {
        assert_eq!(Front::parse("# Just prose\n").keys().count(), 0);
    }

    #[test]
    fn a_nested_reading_goes_as_deep_as_the_indent() {
        let row = Front::nested(
            "---\nsidebar:\n  hidden: true\ndescription: >\n  Folded.\nsprites:\n  - folder: a\n    \
             facings:\n      - facing: east\n        row: 1\n    clips:\n      - motion: idle\n        \
             note: 'a: b'\n      - motion: walk\n  - folder: b\nlist:\n- 'one: two'\n---\n",
        );
        assert_eq!(row.get("description"), Some("Folded."));
        assert_eq!(row.get("sprites.0.folder"), Some("a"));
        assert_eq!(row.int("sprites.0.facings.0.row"), Some(1));
        assert_eq!(row.get("sprites.0.clips.0.note"), Some("a: b"));
        assert_eq!(row.get("sprites.0.clips.1.motion"), Some("walk"));
        assert_eq!(row.get("sprites.1.folder"), Some("b"));
        assert_eq!(
            row.get("list.0"),
            Some("one: two"),
            "a sentence was read as a key"
        );
    }

    const ROW: &str = "---\nref: 'jay'\n# The art.\nsprites:\n  - folder: jay\n    \
                       clips:\n      - motion: fly\n        hold_secs: 0.08\n      \
                       # Held once.\n      - motion: hurt\n        hold_secs: 0.09\n    \
                       ground_row: 25\nuses:\n  - { kind: 'apply', stacks: 1 }\n\
                       blurb: |\n  Some: prose.\nnote: false  # kept\n---\n\nkey: not one\n";

    #[test]
    fn a_value_is_written_where_it_was_read_and_nowhere_else() {
        assert_eq!(
            set(ROW, "sprites.0.clips.1.hold_secs", "0.1").unwrap(),
            ROW.replace("hold_secs: 0.09", "hold_secs: 0.1")
        );
        assert_eq!(
            set(ROW, "ref", "crow").unwrap(),
            ROW.replace("'jay'", "'crow'")
        );
        assert_eq!(
            set(ROW, "uses.0.stacks", "2").unwrap(),
            ROW.replace("stacks: 1", "stacks: 2")
        );
        assert_eq!(
            set(ROW, "sprites.0.folder", "#123456").unwrap(),
            ROW.replace("folder: jay", "folder: '#123456'"),
            "a colour bare would be a comment to YAML"
        );
    }

    #[test]
    fn an_absent_key_goes_after_its_last_sibling() {
        assert_eq!(
            set(ROW, "sprites.0.offset_x", "-2").unwrap(),
            ROW.replace("ground_row: 25\n", "ground_row: 25\n    offset_x: -2\n")
        );
        assert_eq!(
            set(ROW, "sprites.0.clips.0.lands", "1").unwrap(),
            ROW.replace("0.08\n", "0.08\n        lands: 1\n")
        );
        assert_eq!(
            set(ROW, "drafted", "true").unwrap(),
            ROW.replace("# kept\n", "# kept\ndrafted: true\n")
        );
    }

    #[test]
    fn what_it_cannot_place_it_refuses() {
        assert_eq!(
            set(ROW, "blurb", "Other."),
            Err(Refused::Block("blurb".into()))
        );
        assert_eq!(
            set(ROW, "note", "true"),
            Err(Refused::Commented("note".into()))
        );
        assert_eq!(
            set(ROW, "sprites", "x"),
            Err(Refused::Unplaced("sprites".into()))
        );
        assert_eq!(
            set(ROW, "sprites.1", "x"),
            Err(Refused::Unplaced("sprites.1".into()))
        );
        assert_eq!(
            set(ROW, "uses.0.what", "x"),
            Err(Refused::Unplaced("uses.0.what".into()))
        );
        assert!(matches!(
            set(ROW, "ref", "it's"),
            Err(Refused::Unwritable(..))
        ));
        assert!(matches!(
            set(ROW, "uses.0.kind", "a, b"),
            Err(Refused::Unwritable(..))
        ));
        assert!(matches!(set(ROW, "ref", ""), Err(Refused::Unwritable(..))));
    }

    /// Every row under `docs/*db`, by path, or none in a checkout without them.
    fn every_row() -> Vec<(std::path::PathBuf, String)> {
        let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
        let Ok(tables) = std::fs::read_dir(&docs) else {
            return Vec::new();
        };
        let mut open: Vec<_> = tables
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && path.to_string_lossy().ends_with("db"))
            .collect();
        let mut found = Vec::new();
        while let Some(dir) = open.pop() {
            for path in std::fs::read_dir(dir).unwrap().filter_map(Result::ok) {
                let path = path.path();
                if path.is_dir() {
                    open.push(path);
                } else if path.extension().is_some_and(|kind| kind == "mdx") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    found.push((path, text));
                }
            }
        }
        found
    }

    #[test]
    fn every_value_in_the_tables_is_read_from_its_span() {
        for (path, text) in every_row() {
            let read = Front::nested(&text);
            let spans = Front::spans(&text);
            for key in read.keys() {
                let said = read.get(key).unwrap();
                assert_eq!(
                    set(&text, key, said).as_deref(),
                    Ok(text.as_str()),
                    "{}: {key}",
                    path.display()
                );
                let Some(span) = spans.get(key) else {
                    assert!(
                        matches!(set(&text, key, "x"), Err(Refused::Block(_))),
                        "{}: {key} has no span and is not a block",
                        path.display()
                    );
                    continue;
                };
                assert_eq!(&text[span.clone()], said, "{}: {key}", path.display());
            }
        }
    }

    /// A value of the same kind as `said`, and not it.
    fn other(said: &str) -> String {
        if let Ok(whole) = said.parse::<i64>() {
            return (whole + 1).to_string();
        }
        if let Ok(real) = said.parse::<f64>() {
            return (real + 0.25).to_string();
        }
        match said {
            "true" => "false".to_string(),
            "false" => "true".to_string(),
            "#123456" => "#654321".to_string(),
            _ if said.starts_with('#') => "#123456".to_string(),
            "['x']" => "[]".to_string(),
            _ if said.starts_with('[') => "['x']".to_string(),
            _ => format!("x{said}"),
        }
    }

    /// The fields the editor writes first, set on every row that has them and
    /// read back through the table's own reader: the edited field is the new
    /// value and the rest of the row decodes as it did.
    #[test]
    fn an_edited_row_is_what_its_table_reads() {
        let paint = |hex: &str| {
            let said = Front::parse(&format!("---\nc: '{hex}'\n---\n"));
            crate::mapdb::colour("c", &said, "c").unwrap()
        };
        let mut seen = [0usize; 5];
        for (path, text) in every_row() {
            let name = path.file_stem().unwrap().to_str().unwrap();
            let table = path
                .parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap();
            let edit = |key: &str, value: &str| set(&text, key, value).unwrap();
            match table {
                "npcdb" => {
                    let Ok(sprites) = crate::npcdb::sprites(name, &Front::nested(&text)) else {
                        continue;
                    };
                    for (n, sprite) in sprites.iter().enumerate() {
                        for (m, clip) in sprite.clips.iter().enumerate() {
                            let hold = clip.hold_secs + 0.01;
                            let edited = edit(
                                &format!("sprites.{n}.clips.{m}.hold_secs"),
                                &hold.to_string(),
                            );
                            let mut want = sprites.clone();
                            want[n].clips[m].hold_secs = hold;
                            let read = crate::npcdb::sprites(name, &Front::nested(&edited));
                            assert_eq!(read.unwrap(), want, "{name}");
                            seen[0] += 1;
                        }
                        if sprite.origin_column.is_none() {
                            let edited = edit(&format!("sprites.{n}.origin_column"), "1");
                            let mut want = sprites.clone();
                            want[n].origin_column = Some(1);
                            let read = crate::npcdb::sprites(name, &Front::nested(&edited));
                            assert_eq!(read.unwrap(), want, "{name}");
                            seen[1] += 1;
                        }
                    }
                }
                "habitatdb" => {
                    let Ok(habitat) = crate::habitatdb::read_row(name, &Front::nested(&text))
                    else {
                        continue;
                    };
                    let edited = edit("lawn.dry", "#123456");
                    let mut want = habitat.clone();
                    want.lawn.as_mut().unwrap().dry = Some(paint("#123456"));
                    let read = crate::habitatdb::read_row(name, &Front::nested(&edited));
                    assert_eq!(read.unwrap(), want, "{name}");
                    seen[2] += 1;
                }
                "factions" => {
                    let faction = crate::mapdb::faction(name, &Front::nested(&text)).unwrap();
                    let edited = edit("heraldry.primary", "#123456");
                    let mut want = faction.clone();
                    want.banner.as_mut().unwrap().primary = Some(paint("#123456"));
                    let read = crate::mapdb::faction(name, &Front::nested(&edited));
                    assert_eq!(read.unwrap(), want, "{name}");
                    seen[3] += 1;
                }
                "itemdb" => {
                    let Ok(item) = crate::itemdb::read_row(name, &Front::parse(&text)) else {
                        continue;
                    };
                    let img = "/assets/items/edited.png";
                    let edited = edit("img", img);
                    let mut want = item.clone();
                    want.img = Some(img.to_string());
                    let read = crate::itemdb::read_row(name, &Front::parse(&edited));
                    assert_eq!(read.unwrap(), want, "{name}");
                    seen[4] += 1;
                }
                _ => {}
            }
        }
        if !every_row().is_empty() {
            assert!(
                seen.iter().all(|&n| n > 0),
                "a table went unedited: {seen:?}"
            );
        }
    }

    /// Every key of one row moved to another value, and the refusals that
    /// were not owed.
    fn moved_alone(path: &std::path::Path, text: &str) -> Vec<String> {
        let mut refused = Vec::new();
        let read = Front::nested(text);
        for key in read.keys() {
            let value = other(read.get(key).unwrap());
            match set(text, key, &value) {
                Ok(edited) => {
                    assert_eq!(Front::nested(&edited).get(key), Some(value.as_str()));
                    let prose = &text[4 + text[4..].find("\n---").unwrap()..];
                    assert!(
                        edited.ends_with(prose),
                        "{}: {key} moved the prose",
                        path.display()
                    );
                }
                Err(Refused::Block(_) | Refused::Commented(_)) => {}
                // `"...\""` reads as `...\`: the reader drops a closing
                // escaped quote, and nothing ending in a lone slash can
                // be written between quotes.
                Err(Refused::Unwritable(..))
                    if walk(text).places[key]
                        .quote
                        .is_some_and(|quote| inside(read.get(key).unwrap(), quote).is_none()) => {}
                Err(why) => refused.push(format!("{}: {why}", path.display())),
            }
        }
        refused
    }

    #[test]
    fn every_value_in_the_tables_can_be_moved_alone() {
        // Every key of 900 rows, each edit read back four ways: spread over
        // the cores so the suite does not wait on it.
        let rows = every_row();
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        let refused: Vec<String> = std::thread::scope(|scope| {
            rows.chunks(rows.len().div_ceil(threads).max(1))
                .map(|chunk| {
                    scope.spawn(move || {
                        chunk
                            .iter()
                            .flat_map(|(path, text)| moved_alone(path, text))
                            .collect::<Vec<_>>()
                    })
                })
                .collect::<Vec<_>>()
                .into_iter()
                .flat_map(|done| done.join().unwrap())
                .collect()
        });
        assert!(refused.is_empty(), "{refused:#?}");
    }
}
