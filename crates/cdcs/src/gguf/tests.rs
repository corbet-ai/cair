use super::*;
use crate::Decider;
use crate::conformance::{Bars, Case, check};
use crate::tdecision::prompt;

#[test]
fn an_empty_store_is_an_error_before_anything_is_loaded() {
    let dir = std::env::temp_dir().join(format!("cdcs-gguf-none-{}", std::process::id()));
    let e = open(&T_DECISION_0_8B, &Store::at(&dir), &Options::default());
    assert!(matches!(e, Err(Error::Backend(_))));
}

/// The token ids `llama-server` gives for the adapter's prompt of [`CANARY`].
const CANARY_IDS: [i64; 63] = [
    248045, 846, 198, 4741, 562, 1608, 279, 1528, 3559, 13, 3301, 1132, 279, 2306, 314, 279, 1786,
    2904, 13, 198, 1349, 25, 198, 9726, 28350, 11136, 10548, 321, 353, 1318, 821, 3117, 1142, 1149,
    198, 14162, 25, 198, 3742, 411, 264, 11833, 30, 198, 3670, 25, 198, 32, 25, 3439, 198, 33, 25,
    2912, 248046, 198, 248045, 74455, 198, 248068, 271, 248069, 271,
];

/// Needs the model in the store named by `CDCS_MODELS`.
#[test]
#[ignore = "needs a 1.3 GB model; set CDCS_MODELS"]
fn the_model_passes_the_conformance_test() {
    let dir = std::env::var_os("CDCS_MODELS").expect("CDCS_MODELS");
    let store = Store::at(dir);
    let file = store
        .locate(&T_DECISION_0_8B.pack)
        .unwrap()
        .join(T_DECISION_0_8B.file);
    let vocab = Vocab(Mutex::new(GgufVocab::open(&file).unwrap()));
    let ids = prompt(&vocab, CANARY[0], &Question::yes_no(CANARY[1]));
    assert_eq!(ids, CANARY_IDS);

    let (decider, _) = open(&T_DECISION_0_8B, &store, &Options::default()).unwrap();
    let yes_no = Case {
        state: CANARY[0].into(),
        question: Question::yes_no(CANARY[1]),
    };
    assert_eq!(
        decider
            .decide(&yes_no.state, &yes_no.question)
            .unwrap()
            .best()
            .unwrap()
            .option,
        "yes"
    );
    let choice = Case {
        state: "Der Drucker im zweiten Stock druckt seit heute Morgen nur leere Seiten.".into(),
        question: Question::one_of(
            "Which team takes this?",
            vec![
                crate::Choice::new("billing", "invoices, payments and refunds"),
                crate::Choice::new("it", "computers, printers and accounts"),
                crate::Choice::new("facilities", "the building, its rooms and furniture"),
            ],
        ),
    };
    // The order of the options is part of the prompt. The limit is measured on
    // these two cases; it is no promise for others.
    let report = check(
        &decider,
        &[yes_no, choice],
        Bars {
            order_shift: ORDER_BAR,
        },
    )
    .unwrap();
    println!("largest order shift {}", report.largest_order_shift);

    // The declared limit is one the model answers at, not only refuses above.
    let q = Question::yes_no("Is this a complaint?");
    let mut state = "The parcel arrived broken. ".to_string();
    while prompt(&vocab, &state, &q).len() + 12 <= decider.max_tokens() {
        state.push_str("It was late. ");
    }
    decider.decide(&state, &q).unwrap();
}

const ORDER_BAR: f64 = 0.05;
