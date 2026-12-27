//! The entailment way with a model that is a few lines of arithmetic: what the
//! model is given, and that its numbers are the answer.

use cdcs::conformance::{Bars, Case, check};
use cdcs::nli::{Head, Nli, PairEncoder, hypothesis};
use cdcs::{Choice, Decider, Error, Question};
use chws::{Session, Tensor, TensorInfo};
use std::sync::{Arc, Mutex};

/// One id per word: its length. 2 ends a text.
struct Words;

impl PairEncoder for Words {
    fn encode(&self, premise: &str, hypothesis: &str) -> Result<Vec<i64>, String> {
        let ids = |s: &str| {
            s.split_whitespace()
                .map(|w| 10 + w.len() as i64)
                .collect::<Vec<_>>()
        };
        Ok([ids(premise), vec![2], ids(hypothesis), vec![2]].concat())
    }
    fn pad_id(&self) -> i64 {
        0
    }
}

type Seen = Arc<Mutex<Vec<(Vec<i64>, Vec<i64>)>>>;

/// Entailment logit: the sum of the row's ids / 10; the other logit 0.
struct Sum {
    seen: Seen,
    columns: usize,
}

impl Session for Sum {
    fn inputs(&self) -> Vec<TensorInfo> {
        vec![]
    }
    fn outputs(&self) -> Vec<TensorInfo> {
        vec![]
    }
    fn run(&self, inputs: &[(&str, &Tensor)], _: &[&str]) -> Result<Vec<(String, Tensor)>, String> {
        let get = |n: &str| inputs.iter().find(|(x, _)| *x == n).unwrap().1;
        let (ids, mask) = (get("input_ids"), get("attention_mask"));
        let (rows, len) = (ids.shape[0], ids.shape[1]);
        let mut out = Vec::new();
        for r in 0..rows {
            let a = ids.as_i64().unwrap()[r * len..(r + 1) * len].to_vec();
            let m = mask.as_i64().unwrap()[r * len..(r + 1) * len].to_vec();
            out.push(a.iter().zip(&m).map(|(a, m)| a * m).sum::<i64>() as f32 / 10.0);
            out.resize(out.len() + self.columns - 1, 0.0);
            self.seen.lock().unwrap().push((a, m));
        }
        let t = Tensor::f32(vec![rows, self.columns], out).unwrap();
        Ok(vec![("logits".into(), t)])
    }
}

fn nli(max_tokens: usize, columns: usize) -> (Nli, Seen) {
    let seen = Seen::default();
    let nli = Nli {
        session: Box::new(Sum {
            seen: seen.clone(),
            columns,
        }),
        encoder: Box::new(Words),
        head: Head {
            entailment: 0,
            labels: 2,
        },
        max_tokens,
        model: "sum".into(),
        backend: "test".into(),
        device: "cpu".into(),
    };
    (nli, seen)
}

#[test]
fn the_model_gets_one_pair_per_option_and_its_logits_are_the_answer() {
    let (nli, seen) = nli(100, 2);
    let q = Question::one_of(
        "Which?",
        vec![Choice::new("a", "x"), Choice::new("b", "longer words here")],
    );
    let d = nli.decide("A state.", &q).unwrap();
    let want = |m: &str| Words.encode("A state.", &hypothesis("Which?", m)).unwrap();
    let (short, long) = (want("x"), want("longer words here"));
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1].0, long);
    assert_eq!(seen[0].0[..short.len()], short[..]);
    assert!(seen[0].0[short.len()..].iter().all(|&i| i == 0));
    assert_eq!(seen[0].1.iter().sum::<i64>(), short.len() as i64);

    let p = |ids: &[i64]| {
        let l = f64::from(ids.iter().sum::<i64>() as f32 / 10.0);
        l.exp() / (l.exp() + 1.0)
    };
    let a = p(&short) / (p(&short) + p(&long));
    assert!((d.probability("a").unwrap() - a).abs() < 1e-9, "{d:?}");
    // What the model itself gave is kept beside the compared number.
    for (got, ids) in d.probabilities.iter().zip([&short, &long]) {
        assert!(
            (got.model_probability.unwrap() - p(ids)).abs() < 1e-9,
            "{d:?}"
        );
    }
}

#[test]
fn a_pair_that_does_not_fit_never_reaches_the_model() {
    let (nli, seen) = nli(12, 2);
    let e = nli
        .decide(&"word ".repeat(13), &Question::yes_no("Done?"))
        .unwrap_err();
    assert!(matches!(e, Error::StateTooLong { limit: 12, .. }), "{e}");
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn logits_of_another_shape_are_an_error() {
    let (nli, _) = nli(100, 3);
    let e = nli
        .decide("A state.", &Question::yes_no("Done?"))
        .unwrap_err();
    assert!(e.to_string().contains("shape"), "{e}");
}

struct FixedLogits(Vec<f32>);

impl Session for FixedLogits {
    fn inputs(&self) -> Vec<TensorInfo> {
        vec![]
    }
    fn outputs(&self) -> Vec<TensorInfo> {
        vec![]
    }
    fn run(&self, inputs: &[(&str, &Tensor)], _: &[&str]) -> Result<Vec<(String, Tensor)>, String> {
        let rows = inputs
            .iter()
            .find(|(n, _)| *n == "input_ids")
            .unwrap()
            .1
            .shape[0];
        let t = Tensor::f32(vec![rows, 2], self.0.clone()).unwrap();
        Ok(vec![("logits".into(), t)])
    }
}

#[test]
fn non_finite_logits_are_an_error() {
    for batch in [
        vec![f32::NEG_INFINITY, 0.0, 0.0, 0.0],
        vec![f32::INFINITY, 0.0, 0.0, 0.0],
        vec![f32::NAN, 0.0, 0.0, 0.0],
    ] {
        let nli = Nli {
            session: Box::new(FixedLogits(batch.clone())),
            encoder: Box::new(Words),
            head: Head {
                entailment: 1,
                labels: 2,
            },
            max_tokens: 100,
            model: "fixed".into(),
            backend: "test".into(),
            device: "cpu".into(),
        };
        let e = nli.logits(&[vec![10], vec![11]]).unwrap_err();
        assert!(
            matches!(e, Error::Backend(ref msg) if msg.contains("finite")),
            "{batch:?}: {e}"
        );
        let e = nli
            .decide("A state.", &Question::yes_no("Done?"))
            .unwrap_err();
        assert!(
            matches!(e, Error::Backend(ref msg) if msg.contains("finite")),
            "{batch:?}: {e}"
        );
    }
}

#[test]
fn it_passes_the_conformance_check() {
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
    check(&nli(64, 2).0, &cases, Bars::default()).unwrap();
}
