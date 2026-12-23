//! The line format of the program `cdcs`, with the stand-in as the model.

use cdcs::lines::answer;
use cdcs::standin::StandIn;
use serde_json::{Value, json};

/// The answers to `input`, and whether every line was answered.
fn run(input: &str) -> (Vec<Value>, bool) {
    let mut out = Vec::new();
    let all = answer(
        &StandIn { max_tokens: 40 },
        "rev-1",
        input.as_bytes(),
        &mut out,
    )
    .unwrap();
    let lines = std::str::from_utf8(&out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    (lines, all)
}

#[test]
fn a_question_is_answered_with_its_options_in_order() {
    let (out, all) = run(concat!(
        r#"{"id": {"n": 7}, "state": "An unpaid invoice.", "question": "Who reads this?", "#,
        r#""options": [{"name": "shipping", "explanation": "parcels"}, "#,
        r#"{"name": "billing", "explanation": "invoice and payment"}]}"#,
        "\n\n",
        r#"{"state": "Broken.", "question": "Is this a complaint?"}"#,
    ));
    assert!(all);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0]["line"], 1);
    assert_eq!(out[0]["id"], json!({"n": 7}));
    assert_eq!(out[0]["model"], "stand-in");
    assert_eq!(out[0]["revision"], "rev-1");
    let names: Vec<&Value> = out[0]["probabilities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["option"])
        .collect();
    assert_eq!(names, ["shipping", "billing"]);
    // The blank line is counted but not answered; no id was given.
    assert_eq!(out[1]["line"], 3);
    assert!(out[1].get("id").is_none());
    assert_eq!(out[1]["probabilities"][0]["option"], "yes");
}

#[test]
fn an_id_that_is_null_is_given_back() {
    let (out, _) = run(r#"{"id": null, "state": "a", "question": "b?"}"#);
    assert_eq!(out[0].get("id"), Some(&Value::Null));
}

#[test]
fn a_line_that_cannot_be_answered_says_why_and_the_next_is_read() {
    let long = "word ".repeat(100);
    let input = [
        r#"{"id": "typo", "state": "a", "question": "b?", "option": []}"#.to_string(),
        "not json".to_string(),
        r#"{"state": "a", "question": "b?", "options": [{"name": "x", "explanation": "y"}]}"#
            .to_string(),
        r#"{"state": " ", "question": "b?"}"#.to_string(),
        format!(r#"{{"state": "{long}", "question": "b?"}}"#),
        r#"{"state": "a", "question": "b?"}"#.to_string(),
    ]
    .join("\n");
    let (out, all) = run(&input);
    assert!(!all);
    let kinds: Vec<&str> = out[..5]
        .iter()
        .map(|l| l["error"]["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "bad-line",
            "bad-line",
            "invalid-question",
            "empty-state",
            "state-too-long"
        ]
    );
    assert_eq!(out[0]["id"], "typo");
    assert!(out[5].get("error").is_none());
}
