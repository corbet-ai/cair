//! Decisions with a T-Decision model: the state, the question and the options,
//! each behind a letter, are one prompt, and the answer is the probability the
//! model gives each letter as its next token. No text is generated.
//!
//! The prompt is the one of the model's own adapter (`src/tdecision_adapter.py`
//! beside the model files) with its chat template for one user message and no
//! thinking: the state as a JSON string; an option of a named set by the line
//! that explains it; yes/no as the options `False` and `True`, in that order.
//! The model's own words for yes and no are used, so
//! [`Question::YesNo`]'s `words` are not.
//!
//! The model runs behind a [`chws::Session`] with the inputs `input_ids` and
//! `answer_ids` and the output `answer_logprobs`.
//!
//! The probability the model gives an option's letter, out of every token it
//! knows, is that option's
//! [`model_probability`](crate::Probability::model_probability). The model
//! reads all options at once, so
//! [`max_tokens`](crate::Decider::max_tokens) bounds the whole prompt.
//!
//! The order of the options is part of the prompt, so it moves the numbers: a
//! conformance check of such a model states a wider limit.

use crate::{Decider, Decision, Error, Question};
use chws::{Session, Tensor};

/// Turns text into the model's token ids.
pub trait PromptEncoder: Send + Sync {
    /// The ids of `text`, never shortened. With `markers`, the text of a chat
    /// marker is that marker; without, it is ordinary text.
    fn encode(&self, text: &str, markers: bool) -> Vec<i64>;
}

/// The option letters: one token each.
pub const LETTERS: [&str; 26] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S",
    "T", "U", "V", "W", "X", "Y", "Z",
];

const TAIL: &str = "<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n";

/// The text of the user message.
pub fn content(state: &str, question: &Question) -> String {
    // Serialising a string cannot fail.
    let state = serde_json::to_string(state).unwrap_or_default();
    let options: Vec<&str> = match question {
        Question::YesNo { .. } => vec!["False", "True"],
        Question::OneOf { .. } => question.meanings(),
    };
    let lines: Vec<String> = LETTERS
        .iter()
        .zip(options)
        .map(|(letter, option)| format!("{letter}: {option}"))
        .collect();
    format!(
        "Decide using the state below. Return only the label of the best option.\nState:\n{state}\nQuestion:\n{}\nOptions:\n{}",
        question.text(),
        lines.join("\n")
    )
    .trim()
    .to_string()
}

/// The token ids of the whole prompt. Only the markers written here are read
/// as markers: a state cannot forge one.
pub fn prompt(encoder: &dyn PromptEncoder, state: &str, question: &Question) -> Vec<i64> {
    let mut ids = encoder.encode("<|im_start|>", true);
    ids.extend(encoder.encode(&format!("user\n{}", content(state, question)), false));
    ids.extend(encoder.encode(TAIL, true));
    ids
}

/// The id of each letter, each checked to be one token.
pub fn letter_ids(encoder: &dyn PromptEncoder) -> Result<Vec<i64>, Error> {
    LETTERS
        .iter()
        .map(|l| match encoder.encode(l, false)[..] {
            [id] => Ok(id),
            ref other => Err(Error::Backend(format!(
                "the letter {l} is not one token: {other:?}"
            ))),
        })
        .collect()
}

/// A decider over a T-Decision model.
pub struct TDecision {
    pub session: Box<dyn Session>,
    pub encoder: Box<dyn PromptEncoder>,
    /// From [`letter_ids`].
    pub letters: Vec<i64>,
    /// The longest prompt accepted.
    pub max_tokens: usize,
    pub model: String,
    pub backend: String,
    pub device: String,
}

impl TDecision {
    /// The log-probability of each of `answers` after the prompt.
    pub fn logprobs(&self, ids: Vec<i64>, answers: &[i64]) -> Result<Vec<f32>, Error> {
        let fail = |e: String| Error::Backend(e);
        let shape = vec![1, ids.len()];
        let ids = Tensor::i64(shape, ids).map_err(|e| fail(e.to_string()))?;
        let wanted =
            Tensor::i64(vec![answers.len()], answers.to_vec()).map_err(|e| fail(e.to_string()))?;
        let out = self
            .session
            .run(
                &[("input_ids", &ids), ("answer_ids", &wanted)],
                &["answer_logprobs"],
            )
            .map_err(fail)?;
        let values = out
            .iter()
            .find(|(n, _)| n == "answer_logprobs")
            .and_then(|(_, t)| t.as_f32())
            .ok_or_else(|| fail("the model gave no answer_logprobs".into()))?;
        if values.len() != answers.len() {
            return Err(fail(format!(
                "{} scores for {} answers",
                values.len(),
                answers.len()
            )));
        }
        Ok(values.to_vec())
    }
}

impl Decider for TDecision {
    fn max_tokens(&self) -> usize {
        self.max_tokens
    }

    fn decide(&self, state: &str, question: &Question) -> Result<Decision, Error> {
        question.validate()?;
        if state.trim().is_empty() {
            return Err(Error::EmptyState);
        }
        let n = question.names().len();
        if n > self.letters.len() {
            return Err(Error::InvalidQuestion(format!(
                "{n} options; this model takes {}",
                self.letters.len()
            )));
        }
        let ids = prompt(self.encoder.as_ref(), state, question);
        if ids.len() > self.max_tokens {
            return Err(Error::StateTooLong {
                tokens: ids.len(),
                limit: self.max_tokens,
            });
        }
        let scores = self.logprobs(ids, &self.letters[..n])?;
        let top = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let mut weights: Vec<f64> = scores.iter().map(|&s| f64::from(s - top).exp()).collect();
        // Out of the whole vocabulary; rounding must not take it above 1.
        let mut own: Vec<f64> = scores
            .iter()
            .map(|&s| f64::from(s).exp().min(1.0))
            .collect();
        // Yes/no is asked as False, True and answered as yes, no.
        if matches!(question, Question::YesNo { .. }) {
            weights.reverse();
            own.reverse();
        }
        Decision::from_weights(
            question,
            &weights,
            Some(&own),
            &self.model,
            &self.backend,
            &self.device,
        )
    }
}
