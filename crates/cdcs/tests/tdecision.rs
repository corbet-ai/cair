//! The letter-scoring way with a model that is a few lines of arithmetic.

use cdcs::conformance::{Bars, Case, check};
use cdcs::letter::{Format, LetterModel};
use cdcs::tdecision::{LETTERS, PromptEncoder, content, letter_ids, prompt};
use cdcs::{Choice, Decider, Error, Question};
use chws::{Session, Tensor, TensorInfo};
use std::sync::{Arc, Mutex};

/// A letter alone is 100 + its place; a marker run is one id; else one id per
/// word.
struct Words;

impl PromptEncoder for Words {
    fn encode(&self, text: &str, markers: bool) -> Vec<i64> {
        if let Some(i) = LETTERS.iter().position(|l| *l == text) {
            return vec![100 + i as i64];
        }
        if markers {
            return vec![1];
        }
        text.split_whitespace().map(|_| 2).collect()
    }
}

type Seen = Arc<Mutex<Vec<Vec<i64>>>>;

/// The log-probability of letter number k is -k, whatever the prompt.
struct FirstIsBest(Seen);

impl Session for FirstIsBest {
    fn inputs(&self) -> Vec<TensorInfo> {
        vec![]
    }
    fn outputs(&self) -> Vec<TensorInfo> {
        vec![]
    }
    fn run(&self, inputs: &[(&str, &Tensor)], _: &[&str]) -> Result<Vec<(String, Tensor)>, String> {
        let get = |n: &str| inputs.iter().find(|(x, _)| *x == n).unwrap().1;
        self.0
            .lock()
            .unwrap()
            .push(get("input_ids").as_i64().unwrap().to_vec());
        let lp: Vec<f32> = get("answer_ids")
            .as_i64()
            .unwrap()
            .iter()
            .map(|id| -((id - 100) as f32))
            .collect();
        let t = Tensor::f32(vec![1, lp.len()], lp).unwrap();
        Ok(vec![("answer_logprobs".into(), t)])
    }
}

fn model(max_tokens: usize) -> (LetterModel, Seen) {
    let seen = Seen::default();
    let m = LetterModel {
        format: Format::TDecision,
        session: Box::new(FirstIsBest(seen.clone())),
        encoder: Box::new(Words),
        letters: letter_ids(&Words).unwrap(),
        max_tokens,
        model: "first".into(),
        backend: "test".into(),
        device: "cpu".into(),
    };
    (m, seen)
}

#[test]
fn the_prompt_is_the_adapter_s() {
    let q = Question::one_of(
        "Which team?",
        vec![
            Choice::new("billing", "invoices and payments"),
            Choice::new("other", "anything else"),
        ],
    );
    assert_eq!(
        content("Say \"hi\"\nthen ü", &q),
        "Decide using the state below. Return only the label of the best option.\nState:\n\"Say \\\"hi\\\"\\nthen ü\"\nQuestion:\nWhich team?\nOptions:\nA: invoices and payments\nB: anything else"
    );
    let yes_no = Question::YesNo {
        text: "Done?".into(),
        words: Some(["ja".into(), "nein".into()]),
    };
    assert!(content("x", &yes_no).ends_with("Options:\nA: False\nB: True"));
}

#[test]
fn yes_is_the_letter_of_true_and_the_model_sees_the_whole_prompt() {
    let (m, seen) = model(1000);
    let q = Question::yes_no("Done?");
    let d = m.decide("A state.", &q).unwrap();
    // A (False) has log-probability 0, B (True) -1.
    let yes = (-1f64).exp() / (1.0 + (-1f64).exp());
    assert!((d.probability("yes").unwrap() - yes).abs() < 1e-7, "{d:?}");
    // The letters' own probabilities, turned round like the compared ones.
    let own: Vec<f64> = d
        .probabilities
        .iter()
        .map(|p| p.model_probability.unwrap())
        .collect();
    assert!((own[0] - (-1f64).exp()).abs() < 1e-7, "{d:?}");
    assert!((own[1] - 1.0).abs() < 1e-7, "{d:?}");
    assert_eq!(seen.lock().unwrap()[0], prompt(&Words, "A state.", &q));
}

#[test]
fn too_long_or_too_many_never_reaches_the_model() {
    let (m, seen) = model(50);
    let e = m
        .decide(&"word ".repeat(60), &Question::yes_no("Done?"))
        .unwrap_err();
    assert!(matches!(e, Error::StateTooLong { limit: 50, .. }), "{e}");
    assert!(seen.lock().unwrap().is_empty());
    let many = (0..27)
        .map(|i| Choice::new(format!("n{i}"), format!("x{i}")))
        .collect();
    let (m2, seen2) = model(1000);
    let e = m2
        .decide("A state.", &Question::one_of("Which?", many))
        .unwrap_err();
    assert!(matches!(e, Error::InvalidQuestion(_)), "{e}");
    assert!(e.to_string().contains("26"), "{e}");
    assert!(seen2.lock().unwrap().is_empty());
}

#[test]
fn an_order_dependent_model_fails_the_default_limit_and_passes_a_stated_one() {
    let cases = [
        Case {
            state: "A state.".into(),
            question: Question::yes_no("Done?"),
        },
        Case {
            state: "Another state.".into(),
            question: Question::one_of(
                "Which?",
                vec![
                    Choice::new("a", "one"),
                    Choice::new("b", "two words"),
                    Choice::new("c", "three more words"),
                ],
            ),
        },
    ];
    let m = model(200).0;
    let e = check(&m, &cases, Bars::default()).unwrap_err();
    assert!(e.contains("order of the options"), "{e}");
    check(&m, &cases, Bars { order_shift: 1.0 }).unwrap();
}
