//! `docs/dialoguedb` as a `DialogueRegistry`: who says what, and what the
//! player can say back.
//!
//! One graph per file, in ref order. A graph is read whole and then held to
//! itself by [`check`]: a `next_node_id` that names no node is a conversation
//! that stops dead in the middle, and nothing downstream can tell that from
//! one written to end there.
//!
//! The `i18n:` block a row carries is its translations, baked beside this
//! by [`crate::translations`] so the graph stays English.

use kbve_proto::kbve::dialogue::v1::{
    DialogueChoice, DialogueCondition, DialogueEffect, DialogueEffectKind, DialogueEntry,
    DialogueGraph, DialogueNode, DialogueNodeKind, DialogueRegistry,
};

use crate::front::Front;
use crate::professiondb::list;
use crate::spelldb::{coded, ulid};
use crate::{Fault, meta, reflect, rows};

/// What a condition is read from. Anything else under one is refused rather
/// than dropped: a condition that loses a field gates less than it was
/// written to, and the choice it guards turns up where it should not.
const CONDITION: [&str; 5] = [
    "required_flags",
    "blocked_flags",
    "min_visits",
    "max_visits",
    "expression",
];

/// Reads every graph in `docs/dialoguedb` into a registry.
pub fn read(table: &std::path::Path) -> Result<DialogueRegistry, Fault> {
    let mut graphs = Vec::new();
    for (name, text) in rows(table)? {
        let row = Front::nested(&text);
        if row.flag("drafted") == Some(true) {
            continue;
        }
        let graph = read_row(&name, &row)?;
        let graph = reflect::row("kbve.dialogue.v1.DialogueGraph", graph, &name, &text)?;
        check(&graph)?;
        graphs.push(graph);
    }
    graphs.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    Ok(DialogueRegistry {
        meta: Some(meta("docs/dialoguedb")),
        graphs,
    })
}

/// One row as a graph.
pub fn read_row(name: &str, row: &Front) -> Result<DialogueGraph, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }

    let mut entries = Vec::new();
    for at in 0.. {
        let key = format!("entries.{at}");
        let Some(node_id) = row.get(&format!("{key}.node_id")) else {
            break;
        };
        entries.push(DialogueEntry {
            node_id: node_id.to_string(),
            condition: condition(name, row, &format!("{key}.condition"))?,
            priority: int(name, row, &format!("{key}.priority"))?,
            comment: row.get(&format!("{key}.comment")).map(str::to_string),
            ..Default::default()
        });
    }

    let mut nodes = Vec::new();
    for at in 0.. {
        let key = format!("nodes.{at}");
        let Some(id) = row.get(&format!("{key}.id")) else {
            break;
        };
        nodes.push(node(name, row, &key, id)?);
    }

    Ok(DialogueGraph {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        entries,
        nodes,
        default_speaker_ref: row
            .get("default_speaker_ref")
            .map(|said| ulid(name, said))
            .transpose()?,
        tags: list(row, "tags"),
        credits: row.get("credits").map(str::to_string),
        drafted: row.flag("drafted"),
        ..Default::default()
    })
}

fn node(name: &str, row: &Front, key: &str, id: &str) -> Result<DialogueNode, Fault> {
    let field = |f: &str| format!("{key}.{f}");
    let kind = row
        .get(&field("kind"))
        .ok_or_else(|| Fault::Missing(name.to_string(), field("kind")))?;

    let mut choices = Vec::new();
    for at in 0.. {
        let key = field(&format!("choices.{at}"));
        let Some(id) = row.get(&format!("{key}.id")) else {
            break;
        };
        let label = row
            .get(&format!("{key}.label"))
            .ok_or_else(|| Fault::Missing(name.to_string(), format!("{key}.label")))?;
        choices.push(DialogueChoice {
            id: id.to_string(),
            label: label.to_string(),
            description: row.get(&format!("{key}.description")).map(str::to_string),
            condition: condition(name, row, &format!("{key}.condition"))?,
            show_when_unavailable: row.flag(&format!("{key}.show_when_unavailable")),
            effects: effects(name, row, &format!("{key}.effects"))?,
            next_node_id: row.get(&format!("{key}.next_node_id")).map(str::to_string),
            once: row.flag(&format!("{key}.once")),
            order: int(name, row, &format!("{key}.order"))?,
        });
    }

    Ok(DialogueNode {
        id: id.to_string(),
        kind: coded!(
            DialogueNodeKind,
            "DIALOGUE_NODE_KIND",
            name,
            field("kind"),
            kind
        )?,
        speaker_ref: row
            .get(&field("speaker_ref"))
            .map(|said| ulid(name, said))
            .transpose()?,
        speaker_override: row.get(&field("speaker_override")).map(str::to_string),
        texts: list(row, &field("texts")),
        condition: condition(name, row, &field("condition"))?,
        choices,
        next_node_id: row.get(&field("next_node_id")).map(str::to_string),
        on_enter: effects(name, row, &field("on_enter"))?,
        on_exit: effects(name, row, &field("on_exit"))?,
        priority: int(name, row, &field("priority"))?,
        once: row.flag(&field("once")),
        tags: list(row, &field("tags")),
        ..Default::default()
    })
}

fn condition(name: &str, row: &Front, key: &str) -> Result<Option<DialogueCondition>, Fault> {
    let under = format!("{key}.");
    let mut written = false;
    for said in row.keys().filter_map(|k| k.strip_prefix(&under)) {
        let field = said.split('.').next().unwrap_or(said);
        if !CONDITION.contains(&field) {
            return Err(Fault::Malformed(
                name.to_string(),
                format!("{key}.{field}"),
                "is not a condition this reads".into(),
            ));
        }
        written = true;
    }
    if !written {
        return Ok(None);
    }
    Ok(Some(DialogueCondition {
        required_flags: list(row, &format!("{key}.required_flags")),
        blocked_flags: list(row, &format!("{key}.blocked_flags")),
        min_visits: int(name, row, &format!("{key}.min_visits"))?,
        max_visits: int(name, row, &format!("{key}.max_visits"))?,
        expression: row.get(&format!("{key}.expression")).map(str::to_string),
        ..Default::default()
    }))
}

fn effects(name: &str, row: &Front, key: &str) -> Result<Vec<DialogueEffect>, Fault> {
    let mut effects = Vec::new();
    for at in 0.. {
        let key = format!("{key}.{at}");
        let Some(kind) = row.get(&format!("{key}.kind")) else {
            break;
        };
        effects.push(DialogueEffect {
            kind: coded!(
                DialogueEffectKind,
                "DIALOGUE_EFFECT_KIND",
                name,
                format!("{key}.kind"),
                kind
            )?,
            target_ref: row
                .get(&format!("{key}.target_ref"))
                .map(|said| ulid(name, said))
                .transpose()?,
            flag: row.get(&format!("{key}.flag")).map(str::to_string),
            value: int(name, row, &format!("{key}.value"))?,
            slug: row.get(&format!("{key}.slug")).map(str::to_string),
        });
    }
    Ok(effects)
}

fn int(name: &str, row: &Front, key: &str) -> Result<Option<i32>, Fault> {
    let Some(said) = row.get(key) else {
        return Ok(None);
    };
    said.parse().map(Some).map_err(|_| {
        Fault::Malformed(
            name.to_string(),
            key.to_string(),
            format!("is '{said}', not a whole number"),
        )
    })
}

/// A graph held to itself: every node it names is one it has, and no two
/// nodes, or two choices on one node, answer to the same id.
pub fn check(graph: &DialogueGraph) -> Result<(), Fault> {
    let row = &graph.r#ref;
    let fault = |field: String, why: String| Fault::Malformed(row.clone(), field, why);
    let has = |id: &str| graph.nodes.iter().any(|node| node.id == id);

    for (at, node) in graph.nodes.iter().enumerate() {
        if graph.nodes[..at].iter().any(|seen| seen.id == node.id) {
            return Err(fault(
                format!("nodes.{at}.id"),
                format!("{} twice", node.id),
            ));
        }
    }
    if graph.entries.is_empty() {
        return Err(Fault::Missing(row.clone(), "entries".into()));
    }
    for (at, entry) in graph.entries.iter().enumerate() {
        if !has(&entry.node_id) {
            return Err(fault(
                format!("entries.{at}.node_id"),
                format!("names {}, which no node is", entry.node_id),
            ));
        }
    }
    for node in &graph.nodes {
        if let Some(next) = &node.next_node_id
            && !has(next)
        {
            return Err(fault(
                format!("{}.next_node_id", node.id),
                format!("names {next}, which no node is"),
            ));
        }
        for (at, choice) in node.choices.iter().enumerate() {
            if node.choices[..at].iter().any(|seen| seen.id == choice.id) {
                return Err(fault(
                    format!("{}.choices.{at}.id", node.id),
                    format!("{} twice", choice.id),
                ));
            }
            if let Some(next) = &choice.next_node_id
                && !has(next)
            {
                return Err(fault(
                    format!("{}.{}.next_node_id", node.id, choice.id),
                    format!("names {next}, which no node is"),
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ferry(menu: &str) -> Front {
        Front::nested(&format!(
            "---\nref: 'ferry'\nid: '01M2GQ1SW7XQXHNF6G0Z7KJ7MP'\nname: 'Ferry'\n\
             entries:\n- node_id: 'greet'\n  priority: 0\nnodes:\n\
             - id: 'greet'\n  kind: 'line'\n  texts:\n    - 'Over?'\n  \
             condition:\n    expression: '!seen:greet'\n  next_node_id: 'menu'\n\
             - id: 'menu'\n  kind: 'choice'\n  choices:\n{menu}\
             - id: 'bye'\n  kind: 'end'\n  on_enter:\n    - kind: 'set_flag'\n      \
             flag: 'ferried'\n---\n"
        ))
    }

    const PAY: &str = "    - id: 'pay'\n      label: 'Pay.'\n      condition:\n        \
                       blocked_flags:\n          - 'ferried'\n      effects:\n        \
                       - kind: 'start_quest'\n          slug: 'crossing'\n      \
                       next_node_id: 'bye'\n      order: 1\n";

    #[test]
    fn a_graph_reads_its_entries_nodes_choices_and_effects() {
        let graph = read_row("ferry", &ferry(PAY)).unwrap();
        check(&graph).unwrap();
        assert_eq!(graph.entries[0].node_id, "greet");
        assert_eq!(graph.entries[0].priority, Some(0));
        let [greet, menu, bye] = &graph.nodes[..] else {
            panic!("three nodes, read {}", graph.nodes.len());
        };
        assert_eq!(greet.kind, DialogueNodeKind::Line as i32);
        assert_eq!(greet.texts, ["Over?"]);
        assert_eq!(
            greet.condition.as_ref().unwrap().expression.as_deref(),
            Some("!seen:greet")
        );
        let pay = &menu.choices[0];
        assert_eq!(pay.condition.as_ref().unwrap().blocked_flags, ["ferried"]);
        assert_eq!(pay.effects[0].kind, DialogueEffectKind::StartQuest as i32);
        assert_eq!(pay.effects[0].slug.as_deref(), Some("crossing"));
        assert_eq!(pay.order, Some(1));
        assert_eq!(bye.kind, DialogueNodeKind::End as i32);
        assert_eq!(bye.on_enter[0].flag.as_deref(), Some("ferried"));
    }

    #[test]
    fn a_node_carries_its_staging_through_to_the_registry() {
        let text = "---\nref: 'ferry'\nid: '01M2GQ1SW7XQXHNF6G0Z7KJ7MP'\nname: 'Ferry'\n\
                    opening:\n  scene:\n    scene_ref: 'riverbank'\n    tint: 'dusk'\n\
                    entries:\n- node_id: 'greet'\n  presentation:\n    reset_stage: true\n\
                    nodes:\n- id: 'greet'\n  kind: 'line'\n  texts:\n    - 'Over?'\n  \
                    presentation:\n    bubble: 'shout'\n    layout: 'bubble'\n    \
                    stage:\n      - actor_ref: '01KSAVZ0006AWP30FJEBNGEBKV'\n        \
                    slot: 'left'\n        shot: 'bust'\n        expression: 'smile'\n        \
                    enter: 'slide_left'\n        scale: 1.1\n    \
                    audio:\n      music_ref: 'river-theme'\n      sfx_refs:\n        - 'splash'\n    \
                    effects:\n      - 'shake'\n    delay_ms: 300\n---\n";
        let hand = read_row("ferry", &Front::nested(text)).unwrap();
        let graph = reflect::row("kbve.dialogue.v1.DialogueGraph", hand, "ferry", text).unwrap();
        let scene = graph.opening.as_ref().unwrap().scene.as_ref().unwrap();
        assert_eq!(scene.scene_ref.as_deref(), Some("riverbank"));
        assert_eq!(scene.tint.as_deref(), Some("dusk"));
        assert_eq!(
            graph.entries[0].presentation.as_ref().unwrap().reset_stage,
            Some(true)
        );
        let shown = graph.nodes[0].presentation.as_ref().unwrap();
        assert_eq!(
            shown.bubble,
            Some(kbve_proto::kbve::dialogue::v1::DialogueBubble::Shout as i32)
        );
        assert_eq!(
            shown.layout,
            Some(kbve_proto::kbve::dialogue::v1::DialogueLayout::Bubble as i32)
        );
        let cue = &shown.stage[0];
        assert_eq!(
            cue.slot,
            Some(kbve_proto::kbve::dialogue::v1::StageSlot::Left as i32)
        );
        assert_eq!(
            cue.shot,
            Some(kbve_proto::kbve::dialogue::v1::StageShot::Bust as i32)
        );
        assert_eq!(cue.expression.as_deref(), Some("smile"));
        assert_eq!(cue.enter.as_deref(), Some("slide_left"));
        assert_eq!(cue.scale, Some(1.1));
        assert!(cue.actor_ref.is_some());
        let audio = shown.audio.as_ref().unwrap();
        assert_eq!(audio.music_ref.as_deref(), Some("river-theme"));
        assert_eq!(audio.sfx_refs, ["splash"]);
        assert_eq!(shown.effects, ["shake"]);
        assert_eq!(shown.delay_ms, Some(300));
    }

    #[test]
    fn a_choice_leading_nowhere_is_refused() {
        let graph = read_row("ferry", &ferry(&PAY.replace("'bye'", "'by'"))).unwrap();
        assert!(check(&graph).is_err());
    }

    #[test]
    fn a_condition_this_cannot_read_is_refused_not_dropped() {
        let row = ferry(&PAY.replace("blocked_flags", "min_level: 3\n        blocked_flags"));
        assert!(matches!(
            read_row("ferry", &row),
            Err(Fault::Malformed(_, field, _)) if field.ends_with("condition.min_level")
        ));
    }
}
