//! What every back end must do. A back end runs [`check`] in its own tests
//! with questions in the language and of the size it is meant for.

use crate::{Choice, Decider, Decision, Error, Question};

/// One state and one question to ask about it.
#[derive(Clone, Debug)]
pub struct Case {
    pub state: String,
    pub question: Question,
}

/// The limits of the check.
#[derive(Clone, Copy, Debug)]
pub struct Bars {
    /// The most an option's probability may move when the options are asked in
    /// another order.
    pub order_shift: f64,
}

impl Default for Bars {
    fn default() -> Bars {
        Bars { order_shift: 1e-4 }
    }
}

/// What was measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    pub cases: usize,
    pub largest_order_shift: f64,
}

/// Above this a declared limit cannot be probed.
const LARGEST_LIMIT: usize = 1 << 20;

fn ask(d: &dyn Decider, state: &str, q: &Question) -> Result<Decision, String> {
    d.decide(state, q)
        .map_err(|e| format!("{:?}: {e}", q.text()))
}

fn shape(q: &Question, a: &Decision) -> Result<(), String> {
    let names: Vec<&str> = a.probabilities.iter().map(|p| p.option.as_str()).collect();
    if names != q.names() {
        return Err(format!(
            "{:?}: answered {names:?} for the options {:?}",
            q.text(),
            q.names()
        ));
    }
    if a.probabilities
        .iter()
        .any(|p| !(0.0..=1.0).contains(&p.probability))
    {
        return Err(format!("{:?}: a probability outside 0..1: {a:?}", q.text()));
    }
    if a.probabilities
        .iter()
        .filter_map(|p| p.model_probability)
        .any(|p| !(0.0..=1.0).contains(&p))
    {
        return Err(format!(
            "{:?}: a model probability outside 0..1: {a:?}",
            q.text()
        ));
    }
    let sum: f64 = a.probabilities.iter().map(|p| p.probability).sum();
    if (sum - 1.0).abs() > 1e-6 {
        return Err(format!(
            "{:?}: the probabilities sum to {sum}, not 1",
            q.text()
        ));
    }
    if [&a.model, &a.backend, &a.device]
        .iter()
        .any(|s| s.is_empty())
    {
        return Err("the answer does not say which model, back end and device gave it".into());
    }
    Ok(())
}

/// The other orders the options are asked in: reversed, and turned by one.
fn reordered(options: &[Choice]) -> [Vec<Choice>; 2] {
    let mut reversed = options.to_vec();
    reversed.reverse();
    let mut turned = options.to_vec();
    turned.rotate_left(1);
    [reversed, turned]
}

fn too_long(d: &dyn Decider, state: &str, q: &Question, what: &str) -> Result<(), String> {
    match d.decide(state, q) {
        Err(Error::StateTooLong { .. }) => Ok(()),
        Err(e) => Err(format!("{what}: want StateTooLong, got: {e}")),
        Ok(a) => Err(format!(
            "{what}: answered instead of refusing, so something was cut: {:?}",
            a.probabilities
        )),
    }
}

/// Run every check. `cases` need a yes/no question and a question with three
/// options or more, or the order of options would not be tested.
pub fn check(d: &dyn Decider, cases: &[Case], bars: Bars) -> Result<Report, String> {
    if !cases
        .iter()
        .any(|c| matches!(c.question, Question::YesNo { .. }))
        || !cases
            .iter()
            .any(|c| matches!(&c.question, Question::OneOf { options, .. } if options.len() >= 3))
    {
        return Err("the cases need a yes/no question and one with three options or more".into());
    }

    let mut largest = 0.0f64;
    for c in cases {
        let first = ask(d, &c.state, &c.question)?;
        shape(&c.question, &first)?;
        let Question::OneOf { text, options } = &c.question else {
            continue;
        };
        for order in reordered(options) {
            let q = Question::one_of(text.clone(), order);
            let again = ask(d, &c.state, &q)?;
            shape(&q, &again)?;
            for p in &again.probabilities {
                let was = first
                    .probability(&p.option)
                    .ok_or_else(|| format!("{text:?}: option {:?} vanished", p.option))?;
                largest = largest.max((was - p.probability).abs());
            }
        }
    }
    if largest > bars.order_shift {
        return Err(format!(
            "the order of the options moves a probability by {largest}, allowed {}",
            bars.order_shift
        ));
    }

    let limit = d.max_tokens();
    if limit == 0 || limit > LARGEST_LIMIT {
        return Err(format!(
            "max_tokens is {limit}; it must be 1..={LARGEST_LIMIT}"
        ));
    }
    // Every word is at least one token, so this cannot fit.
    let long = "cat dog ".repeat(limit + 1);
    let one = &cases[0].question;
    too_long(d, &long, one, "a state longer than the model takes")?;
    let wordy = Question::one_of(
        "Which animal?",
        vec![
            Choice::new("short", "a cat"),
            Choice::new("long", long.trim()),
        ],
    );
    too_long(
        d,
        "A cat.",
        &wordy,
        "an explanation longer than the model takes",
    )?;

    for (q, why) in [
        (
            Question::one_of("Which?", vec![Choice::new("a", "a")]),
            "one option",
        ),
        (
            Question::one_of("Which?", vec![Choice::new("a", "x"), Choice::new("a", "y")]),
            "two options of one name",
        ),
        (
            Question::one_of("Which?", vec![Choice::new("a", " "), Choice::new("b", "y")]),
            "an option without explanation",
        ),
        (
            Question::one_of("Which?", vec![Choice::new("a", "x"), Choice::new("b", "x")]),
            "two options of one explanation",
        ),
        (
            Question::one_of(
                "Which?",
                vec![Choice::new("a", "x"), Choice::new("b", " x ")],
            ),
            "two explanations that differ only in outer blanks",
        ),
        (Question::yes_no(" "), "a question without text"),
    ] {
        match d.decide("A cat.", &q) {
            Err(Error::InvalidQuestion(_)) => {}
            other => return Err(format!("{why}: want InvalidQuestion, got {other:?}")),
        }
    }
    match d.decide(" \n", one) {
        Err(Error::EmptyState) => {}
        other => return Err(format!("an empty state: want EmptyState, got {other:?}")),
    }

    Ok(Report {
        cases: cases.len(),
        largest_order_shift: largest,
    })
}
