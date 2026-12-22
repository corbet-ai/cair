use super::*;
use chws::TensorInfo;

/// A word-level tokenizer whose file says to cut at four tokens.
const CUTTING: &str = r#"{
  "version": "1.0",
  "truncation": {"direction": "Right", "max_length": 4, "strategy": "LongestFirst", "stride": 0},
  "padding": null,
  "added_tokens": [],
  "normalizer": null,
  "pre_tokenizer": {"type": "Whitespace"},
  "post_processor": null,
  "decoder": null,
  "model": {"type": "WordLevel", "vocab": {"<pad>": 0, "<unk>": 1, "a": 2}, "unk_token": "<unk>"}
}"#;

#[test]
fn a_tokenizer_file_that_cuts_does_not_cut() {
    let path = std::env::temp_dir().join(format!("cdcs-tokenizer-{}.json", std::process::id()));
    std::fs::write(&path, CUTTING).unwrap();
    // The file really cuts, so the test is about the switching off.
    let as_shipped = tokenizers::Tokenizer::from_file(&path).unwrap();
    assert_eq!(
        as_shipped
            .encode(("a a a a a", "a a a"), true)
            .unwrap()
            .get_ids()
            .len(),
        4
    );
    let ids = HfEncoder::from_file(&path)
        .unwrap()
        .encode("a a a a a", "a a a")
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(ids.len(), 8);
}

/// Answers every row with these logits.
struct Says([f32; 2]);

impl Session for Says {
    fn inputs(&self) -> Vec<TensorInfo> {
        vec![]
    }
    fn outputs(&self) -> Vec<TensorInfo> {
        vec![]
    }
    fn run(&self, _: &[(&str, &Tensor)], _: &[&str]) -> Result<Vec<(String, Tensor)>, String> {
        let t = Tensor::f32(vec![1, 2], self.0.to_vec()).unwrap();
        Ok(vec![("logits".into(), t)])
    }
}

#[test]
fn a_model_with_other_numbers_fails_the_canary() {
    for model in [&HORIZON_SMALL_FP32, &HORIZON_SMALL_Q8] {
        let rows: Vec<Vec<i64>> = model.canary.ids.iter().map(|r| r.to_vec()).collect();
        let mut cases = canary_cases(model.canary, &rows).unwrap();
        cases.truncate(1);
        let tolerance = Tolerance {
            min_cosine: 0.99,
            max_abs: Some(model.canary.max_abs),
        };
        let [e, n] = model.canary.logits[0];
        assert!(check_session(&Says([e, n]), &cases, tolerance).is_ok());
        // The two labels swapped, and one value off by more than the bar.
        assert!(check_session(&Says([n, e]), &cases, tolerance).is_err());
        let off = Says([e + 2.0 * model.canary.max_abs, n]);
        assert!(check_session(&off, &cases, tolerance).is_err());
    }
}

#[test]
fn a_store_without_the_model_is_an_error_and_fetches_nothing() {
    let dir = std::env::temp_dir().join(format!("cdcs-empty-{}", std::process::id()));
    let e = open(&HORIZON_SMALL_FP32, &Store::at(&dir), &Options::default())
        .err()
        .unwrap();
    assert!(matches!(e, Error::Backend(_)), "{e}");
    assert!(!dir.exists());
}

/// With the real models: `CDCS_MODELS=<store> cargo test -p cdcs --features
/// onnx -- --ignored`. The store must hold the packs already.
#[test]
#[ignore = "needs the model files (CDCS_MODELS)"]
fn the_real_models_pass_the_conformance_check() {
    use crate::Choice;
    use crate::Question;
    use crate::conformance::{Bars, Case, check};
    let store = Store::at(std::env::var_os("CDCS_MODELS").expect("CDCS_MODELS"));
    let cases = [
        Case {
            state: "Die Rechnung 12 ist noch offen, bitte überweisen Sie den Betrag.".into(),
            question: Question::one_of(
                "Which team should read this?",
                vec![
                    Choice::new("billing", "invoices, payments and amounts owed"),
                    Choice::new("shipping", "parcels and delivery"),
                    Choice::new("jobs", "applications for a position"),
                    Choice::new("other", "anything else"),
                ],
            ),
        },
        Case {
            state: "The parcel arrived broken and I want my money back.".into(),
            question: Question::yes_no("Is this a complaint?"),
        },
    ];
    for model in [&HORIZON_SMALL_FP32, &HORIZON_SMALL_Q8] {
        let (nli, _) = open(model, &store, &Options::default()).unwrap();
        let report =
            check(&nli, &cases, Bars::default()).unwrap_or_else(|e| panic!("{}: {e}", model.id));
        println!("{}: {report:?}", model.id);
    }
}
