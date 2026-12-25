//! The line format of the program `cdcs`: one question per line in, one answer
//! or error per line out. The package's README says what each field means.

use crate::{Choice, Decider, Error, Probability, Question};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::io::{self, BufRead, Write};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    #[serde(default, deserialize_with = "given")]
    id: Option<Value>,
    state: String,
    question: String,
    options: Option<Vec<Option_>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Option_ {
    name: String,
    explanation: String,
}

/// An `id` that is there, also when it is `null`.
fn given<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

#[derive(Serialize)]
struct Answered<'a> {
    line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<Value>,
    probabilities: Vec<Probability>,
    model: String,
    revision: &'a str,
    backend: String,
    device: String,
}

#[derive(Serialize)]
struct Failed {
    line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<Value>,
    error: Why,
}

#[derive(Serialize)]
struct Why {
    kind: &'static str,
    message: String,
}

fn kind(e: &Error) -> &'static str {
    match e {
        Error::InvalidQuestion(_) => "invalid-question",
        Error::EmptyState => "empty-state",
        Error::StateTooLong { .. } => "state-too-long",
        Error::Backend(_) => "backend",
    }
}

/// The answer to one line as a line, and whether it is an error.
fn one(
    decider: &dyn Decider,
    revision: &str,
    number: usize,
    text: &[u8],
) -> io::Result<(Vec<u8>, bool)> {
    let failed = |id, kind, message| {
        serde_json::to_vec(&Failed {
            line: number,
            id,
            error: Why { kind, message },
        })
        .map(|l| (l, true))
        .map_err(io::Error::from)
    };
    let line: Line = match serde_json::from_slice(text) {
        Ok(line) => line,
        Err(e) => {
            // The id, where the line is an object that has one.
            let id = serde_json::from_slice::<Value>(text)
                .ok()
                .and_then(|v| v.get("id").cloned());
            return failed(id, "bad-line", e.to_string());
        }
    };
    let question = match line.options {
        None => Question::yes_no(line.question),
        Some(options) => Question::one_of(
            line.question,
            options
                .into_iter()
                .map(|o| Choice::new(o.name, o.explanation))
                .collect(),
        ),
    };
    match decider.decide(&line.state, &question) {
        Ok(d) => serde_json::to_vec(&Answered {
            line: number,
            id: line.id,
            probabilities: d.probabilities,
            model: d.model,
            revision,
            backend: d.backend,
            device: d.device,
        })
        .map(|l| (l, false))
        .map_err(io::Error::from),
        Err(e) => failed(line.id, kind(&e), e.to_string()),
    }
}

/// Answer every line of `input`, each as soon as it is read. Blank lines are
/// skipped. `true` if every line was answered.
pub fn answer(
    decider: &dyn Decider,
    revision: &str,
    mut input: impl BufRead,
    mut output: impl Write,
) -> io::Result<bool> {
    let (mut text, mut number, mut all) = (Vec::new(), 0, true);
    loop {
        text.clear();
        if input.read_until(b'\n', &mut text)? == 0 {
            return Ok(all);
        }
        number += 1;
        if text.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let (mut line, failed) = one(decider, revision, number, &text)?;
        all &= !failed;
        line.push(b'\n');
        output.write_all(&line)?;
        output.flush()?;
    }
}
