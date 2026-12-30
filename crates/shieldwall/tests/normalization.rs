use serde::Deserialize;
use shieldwall::{NORMALIZATION, normalize};

#[derive(Deserialize)]
struct Vector {
    note: String,
    text: String,
    folded: String,
    words: String,
    joined: String,
}

#[test]
fn every_vector_of_version_one_holds() {
    assert_eq!(NORMALIZATION, 1);
    let vectors: Vec<Vector> = serde_json::from_str(include_str!("normalization_v1.json")).unwrap();
    let mut wrong = Vec::new();
    for v in &vectors {
        let n = normalize(&v.text);
        let got = (n.folded.as_str(), n.words.as_str(), n.joined.as_str());
        if got != (v.folded.as_str(), v.words.as_str(), v.joined.as_str()) {
            wrong.push(format!("{}: got {got:?}", v.note));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn each_word_points_back_at_the_original_bytes() {
    let text = "ok ＢＡＤ f\u{200b}u-c";
    let n = normalize(text);
    let spans: Vec<&str> = n.tokens.iter().map(|t| &text[t.source.clone()]).collect();
    assert_eq!(spans, ["ok", "ＢＡＤ", "f\u{200b}u", "c"]);
    assert_eq!(n.token_text(1), "bad");
}
