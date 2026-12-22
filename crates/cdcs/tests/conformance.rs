use cdcs::conformance::{Bars, Case, check};
use cdcs::standin::StandIn;
use cdcs::{Choice, Decider, Decision, Error, Question};

fn cases() -> Vec<Case> {
    vec![
        Case {
            state: "The parcel arrived broken.".into(),
            question: Question::yes_no("Is this a complaint?"),
        },
        Case {
            state: "Invoice 12 is still unpaid, please pay the amount.".into(),
            question: Question::one_of(
                "Which team should read this?",
                vec![
                    Choice::new("billing", "invoices, payments and the amount owed"),
                    Choice::new("shipping", "parcels and delivery"),
                    Choice::new("other", "anything else"),
                ],
            ),
        },
    ]
}

#[test]
fn the_stand_in_passes() {
    let report = check(&StandIn::default(), &cases(), Bars::default()).unwrap();
    assert_eq!(report.cases, 2);
    assert_eq!(report.largest_order_shift, 0.0);
    let d = StandIn::default()
        .decide(&cases()[1].state, &cases()[1].question)
        .unwrap();
    assert_eq!(d.best().unwrap().option, "billing");
}

/// A back end that is wrong in one way.
struct Broken(fn(&StandIn, &str, &Question) -> Result<Decision, Error>);

impl Decider for Broken {
    fn max_tokens(&self) -> usize {
        StandIn::default().max_tokens
    }
    fn decide(&self, state: &str, question: &Question) -> Result<Decision, Error> {
        (self.0)(&StandIn::default(), state, question)
    }
}

fn refused(b: fn(&StandIn, &str, &Question) -> Result<Decision, Error>, word: &str) {
    let e = check(&Broken(b), &cases(), Bars::default()).unwrap_err();
    assert!(e.contains(word), "{e}");
}

#[test]
fn a_back_end_that_cuts_a_long_state_is_noticed() {
    refused(
        |s, state, q| {
            let cut: Vec<&str> = state.split_whitespace().take(100).collect();
            s.decide(&cut.join(" "), q)
        },
        "something was cut",
    );
}

#[test]
fn a_back_end_that_favours_the_first_option_is_noticed() {
    refused(
        |s, state, q| {
            let mut d = s.decide(state, q)?;
            if matches!(q, Question::OneOf { .. }) {
                let weights: Vec<f64> = d
                    .probabilities
                    .iter()
                    .enumerate()
                    .map(|(i, p)| p.probability + if i == 0 { 0.2 } else { 0.0 })
                    .collect();
                d = Decision::from_weights(q, &weights, "m", "b", "cpu")?;
            }
            Ok(d)
        },
        "order of the options",
    );
}

#[test]
fn probabilities_that_do_not_sum_to_one_are_noticed() {
    refused(
        |s, state, q| {
            let mut d = s.decide(state, q)?;
            d.probabilities[0].probability *= 0.5;
            Ok(d)
        },
        "sum to",
    );
}

#[test]
fn cases_that_cannot_test_the_order_are_refused() {
    let e = check(&StandIn::default(), &cases()[..1], Bars::default()).unwrap_err();
    assert!(e.contains("three options"), "{e}");
}

#[test]
fn a_question_is_data() {
    let q: Question = serde_json::from_str(r#"{"type":"yes-no","text":"Done?"}"#).unwrap();
    assert_eq!(q, Question::yes_no("Done?"));
    assert!(serde_json::from_str::<Question>(r#"{"type":"yes-no","text":"a","x":1}"#).is_err());
    assert!(Decision::from_weights(&q, &[0.0, 0.0], "m", "b", "cpu").is_err());
    assert!(Decision::from_weights(&q, &[1.0, f64::NAN], "m", "b", "cpu").is_err());
}
