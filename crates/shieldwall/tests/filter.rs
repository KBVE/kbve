use kbve_proto::json;
use kbve_proto::kbve::platform::v1::{
    FirewallMatchKind as Kind, FirewallSnapshot, FirewallSurface as Surface,
    FirewallWordAction as Action, FirewallWordCategory as Category, FirewallWordRule,
};
use shieldwall::Filter;

fn rule(
    id: &str,
    kind: Kind,
    pattern: &str,
    action: Action,
    category: Category,
) -> FirewallWordRule {
    FirewallWordRule {
        id: id.into(),
        pattern: pattern.into(),
        match_kind: kind as i32,
        category: category as i32,
        action: action as i32,
        ..Default::default()
    }
}

fn verdict(f: &Filter, text: &str) -> (Option<Action>, Option<Category>, Option<String>, bool) {
    let o = f.check(Surface::Chat, text);
    (o.action, o.category, o.text, o.flagged)
}

#[test]
fn a_spaced_out_match_masks_each_of_its_letters() {
    let f = Filter::new(&[rule(
        "a",
        Kind::Substring,
        "bad",
        Action::Mask,
        Category::Profanity,
    )])
    .unwrap();
    assert_eq!(
        verdict(&f, "so b a d, ok"),
        (
            Some(Action::Mask),
            Some(Category::Profanity),
            Some("so * * *, ok".into()),
            false
        )
    );
    assert_eq!(verdict(&f, "ＢＡＤ day").2.as_deref(), Some("*** day"));
    assert_eq!(verdict(&f, "fine").0, None);
}

#[test]
fn a_substring_rule_lets_its_exceptions_through_but_not_spaced_letters() {
    let mut r = rule(
        "a",
        Kind::Substring,
        "ass",
        Action::Block,
        Category::Profanity,
    );
    r.exceptions = vec!["Classic".into(), "pass".into()];
    let f = Filter::new(&[r]).unwrap();
    assert_eq!(verdict(&f, "a classic pass").0, None);
    assert_eq!(verdict(&f, "a s s").0, Some(Action::Block));
    assert_eq!(verdict(&f, "cl@ss1c 4ss").0, Some(Action::Block));
}

#[test]
fn a_word_rule_matches_whole_words_only() {
    let f = Filter::new(&[rule(
        "a",
        Kind::Word,
        "Hell",
        Action::Block,
        Category::Profanity,
    )])
    .unwrap();
    assert_eq!(verdict(&f, "hello shell").0, None);
    assert_eq!(verdict(&f, "go to h3ll!").0, Some(Action::Block));
    let two = Filter::new(&[rule(
        "a",
        Kind::Word,
        "bad-word",
        Action::Block,
        Category::Spam,
    )])
    .unwrap();
    assert_eq!(verdict(&two, "a bad word").0, Some(Action::Block));
    assert_eq!(verdict(&two, "a badword").0, None);
}

#[test]
fn a_regex_sees_punctuation_and_masks_what_it_covers() {
    let f = Filter::new(&[
        rule(
            "a",
            Kind::Regex,
            r"discord\.gg|://",
            Action::Block,
            Category::Link,
        ),
        rule("b", Kind::Regex, "#+", Action::Mask, Category::Spam),
    ])
    .unwrap();
    assert_eq!(verdict(&f, "join Discord.GG/x").1, Some(Category::Link));
    assert_eq!(verdict(&f, "see https://x").0, Some(Action::Block));
    assert_eq!(verdict(&f, "a ### b").2.as_deref(), Some("a *** b"));
    let m = Filter::new(&[rule("a", Kind::Regex, "x#+", Action::Mask, Category::Spam)]).unwrap();
    assert_eq!(verdict(&m, "x## ok").2.as_deref(), Some("*** ok"));
    assert_eq!(verdict(&m, "ok").0, None);
}

#[test]
fn a_rule_holds_only_on_its_surfaces() {
    let mut r = rule(
        "a",
        Kind::Substring,
        "bad",
        Action::Block,
        Category::Profanity,
    );
    r.surfaces = vec![Surface::Profile as i32];
    let f = Filter::new(&[r]).unwrap();
    assert_eq!(f.check(Surface::Chat, "bad").action, None);
    assert_eq!(f.check(Surface::Profile, "bad").action, Some(Action::Block));
}

#[test]
fn the_strongest_action_decides_and_its_first_rule_by_id_names_it() {
    let f = Filter::new(&[
        rule(
            "c",
            Kind::Substring,
            "bad",
            Action::Mask,
            Category::Profanity,
        ),
        rule("b", Kind::Substring, "bad", Action::Block, Category::Slur),
        rule("a", Kind::Word, "bad", Action::Block, Category::Spam),
        rule("d", Kind::Word, "meh", Action::Flag, Category::Spam),
    ])
    .unwrap();
    assert_eq!(
        verdict(&f, "bad"),
        (Some(Action::Block), Some(Category::Spam), None, false)
    );
    assert!(verdict(&f, "meh bad").3);

    let g = Filter::new(&[
        rule(
            "a",
            Kind::Substring,
            "bad",
            Action::Mask,
            Category::Profanity,
        ),
        rule("b", Kind::Word, "meh", Action::Flag, Category::Spam),
    ])
    .unwrap();
    assert_eq!(
        verdict(&g, "meh bad"),
        (
            Some(Action::Mask),
            Some(Category::Profanity),
            Some("meh ***".into()),
            true
        )
    );
    assert_eq!(verdict(&g, "meh").0, Some(Action::Flag));
}

#[test]
fn a_bad_rule_refuses_the_whole_list() {
    let ok = rule("ok", Kind::Word, "fine", Action::Block, Category::Spam);
    let bad = [
        rule("x", Kind::Regex, "(?i)bad", Action::Block, Category::Spam),
        rule("x", Kind::Regex, "#*", Action::Block, Category::Spam),
        rule("x", Kind::Regex, "", Action::Block, Category::Spam),
        rule(
            "x",
            Kind::Regex,
            "[a[:alpha:]]",
            Action::Block,
            Category::Spam,
        ),
        rule("x", Kind::Regex, "[[a]]", Action::Block, Category::Spam),
        rule(
            "x",
            Kind::Regex,
            "[a-z&&[^x]]",
            Action::Block,
            Category::Spam,
        ),
        rule("x", Kind::Regex, "[a--b]", Action::Block, Category::Spam),
        rule("x", Kind::Regex, "[]a]", Action::Block, Category::Spam),
        rule("x", Kind::Regex, r"\Abad", Action::Block, Category::Spam),
        rule("x", Kind::Regex, r"\x{41}", Action::Block, Category::Spam),
        rule("x", Kind::Regex, r"\pL", Action::Block, Category::Spam),
        rule("x", Kind::Regex, r"\d{6,}", Action::Block, Category::Spam),
        rule("x", Kind::Regex, r"\bbad", Action::Block, Category::Spam),
        rule("x", Kind::Regex, "[A-Z]+", Action::Block, Category::Spam),
        rule("x", Kind::Regex, "x@y", Action::Block, Category::Spam),
        rule("x", Kind::Regex, "bad1", Action::Block, Category::Spam),
        rule("x", Kind::Regex, r"\$x", Action::Block, Category::Spam),
        rule("x", Kind::Regex, "a{,3}", Action::Block, Category::Spam),
        {
            let mut r = rule("x", Kind::Word, "bad", Action::Block, Category::Spam);
            r.exceptions = vec!["bass guitar".into()];
            r
        },
        rule(
            "x",
            Kind::Regex,
            "(?P<n>bad)",
            Action::Block,
            Category::Spam,
        ),
        rule(
            "x",
            Kind::Regex,
            "[[:alpha:]]",
            Action::Block,
            Category::Spam,
        ),
        rule("x", Kind::Regex, "bad(?=x)", Action::Block, Category::Spam),
        rule("x", Kind::Regex, r"(a)\1", Action::Block, Category::Spam),
        rule("x", Kind::Substring, "!!!", Action::Block, Category::Spam),
        rule("x", Kind::Word, "bad", Action::Unspecified, Category::Spam),
        rule("x", Kind::Unspecified, "bad", Action::Block, Category::Spam),
        {
            let mut r = rule("x", Kind::Word, "bad", Action::Block, Category::Spam);
            r.surfaces = vec![Surface::Global as i32];
            r
        },
    ];
    for b in bad {
        let p = b.pattern.clone();
        assert!(Filter::new(&[ok.clone(), b]).is_err(), "{p} was taken");
    }
    for good in [
        "(?:a|b)(?<Name>c)",
        "[0-9]{2,}",
        "a{2}x",
        r"[a-z]+\.gg/",
        r"t\.me/|://",
        "^go$",
    ] {
        assert!(
            Filter::new(&[rule("x", Kind::Regex, good, Action::Block, Category::Spam)]).is_ok(),
            "{good} was refused"
        );
    }
}

#[test]
fn the_published_fixture_builds_and_filters() {
    let s: FirewallSnapshot = json::from_str(include_str!(
        "../../kbve-proto/tests/fixtures/firewall_snapshot.json"
    ))
    .unwrap();
    let f = Filter::new(&s.words).unwrap();
    assert_eq!(f.len(), s.words.len());
    assert_eq!(
        f.check(Surface::Chat, "b-a-d-w-o-r-d").action,
        Some(Action::Block)
    );
    assert_eq!(f.check(Surface::Chat, "notabadwordatall").action, None);
    assert_eq!(
        f.check(Surface::Forum, "discord.gg/x").category,
        Some(Category::Link)
    );
    assert_eq!(f.check(Surface::Forum, "badword").action, None);
}

#[test]
fn russian_is_read_as_russian_and_a_disguised_latin_word_is_not() {
    let f = Filter::new(&[rule(
        "a",
        Kind::Substring,
        "cock",
        Action::Block,
        Category::Profanity,
    )])
    .unwrap();
    assert_eq!(verdict(&f, "соска").0, None);
    assert_eq!(verdict(&f, "cоck").0, Some(Action::Block));
    assert_eq!(verdict(&f, "СОСК").0, None);
    assert_eq!(verdict(&f, "CОСК").0, Some(Action::Block));
}

#[test]
fn a_mask_stars_one_per_letter_shown() {
    let f = Filter::new(&[rule(
        "a",
        Kind::Word,
        "bad",
        Action::Mask,
        Category::Profanity,
    )])
    .unwrap();
    assert_eq!(verdict(&f, "ba\u{301}d!").2.as_deref(), Some("***!"));
}

#[test]
fn a_snapshot_of_another_normalisation_is_refused() {
    let mut s: FirewallSnapshot = json::from_str(include_str!(
        "../../kbve-proto/tests/fixtures/firewall_snapshot.json"
    ))
    .unwrap();
    assert!(Filter::from_snapshot(&s).is_ok());
    s.normalization = 2;
    assert!(Filter::from_snapshot(&s).is_err());
}

#[test]
fn a_substring_never_spans_two_ordinary_words_nor_reads_a_number() {
    let rules: Vec<_> = ["fuck", "shit", "bitch", "cunt", "nigg", "ass"]
        .iter()
        .enumerate()
        .map(|(i, w)| {
            rule(
                &format!("{i}"),
                Kind::Substring,
                w,
                Action::Block,
                Category::Profanity,
            )
        })
        .collect();
    let f = Filter::new(&rules).unwrap();
    for ok in [
        "push it to main",
        "can you finish it",
        "a bit chilly today",
        "Pac until dawn",
        "zucchini gg",
        "if U cknow",
        "was so good",
        "I scored 455 points",
        "a b c",
    ] {
        assert_eq!(f.check(Surface::Chat, ok).action, None, "{ok}");
    }
    for bad in [
        "sh1t",
        "f u c k",
        "F.U.C.K off",
        "ѕһіt",
        "BITCHES",
        "fuckyou",
        "$hit",
        "a55",
    ] {
        assert_eq!(
            f.check(Surface::Chat, bad).action,
            Some(Action::Block),
            "{bad}"
        );
    }
}
