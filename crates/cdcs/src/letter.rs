//! Decisions with a model that answers with the letter of an option: the
//! state, the question and the options are one prompt, and the answer is the
//! probability the model gives each letter as its next token. No text is
//! generated.
//!
//! Each model has its own prompt ([`Format`]): [`crate::tdecision`],
//! [`crate::h2o`], [`crate::nemotron`].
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

/// How a model wants to be asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// [`crate::tdecision`].
    TDecision,
    /// [`crate::h2o`].
    H2oLightning,
    /// [`crate::nemotron`].
    Nemotron,
}

impl Format {
    /// The token ids of the whole prompt.
    pub fn prompt(self, encoder: &dyn PromptEncoder, state: &str, question: &Question) -> Vec<i64> {
        match self {
            Format::TDecision => crate::tdecision::prompt(encoder, state, question),
            Format::H2oLightning => crate::h2o::prompt(encoder, state, question),
            Format::Nemotron => crate::nemotron::prompt(encoder, state, question),
        }
    }

    /// Whether the letters of a yes/no question stand for no and then yes; the
    /// answer is always yes and then no.
    pub fn no_comes_first(self) -> bool {
        match self {
            Format::TDecision | Format::Nemotron => true,
            Format::H2oLightning => false,
        }
    }

    /// What the log-probabilities of the letters are divided by before the
    /// options are compared, as the model's file says.
    pub fn temperature(self, question: &Question) -> f64 {
        match (self, question) {
            (Format::TDecision | Format::Nemotron, _) => 1.0,
            (Format::H2oLightning, Question::YesNo { .. }) => f64::from(0.97_f32),
            (Format::H2oLightning, Question::OneOf { options, .. }) => {
                f64::from(match options.len() {
                    0..=2 => 0.76_f32,
                    3..=5 => 0.91,
                    _ => 1.05,
                })
            }
        }
    }
}

/// The most a log-probability may be above 0 by rounding.
const ROUNDING: f32 = 1e-4;

/// A decider over a letter model.
pub struct LetterModel {
    pub format: Format,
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

impl LetterModel {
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
        if values.iter().any(|v| !v.is_finite()) {
            return Err(fail("the answer_logprobs are not finite".into()));
        }
        Ok(values.to_vec())
    }
}

impl Decider for LetterModel {
    fn max_tokens(&self) -> usize {
        self.max_tokens
    }

    fn decide(&self, state: &str, question: &Question) -> Result<Decision, Error> {
        question.validate()?;
        // Nemotron's prompt drops two characters; what is left must still be
        // a question and a state.
        let mut read = state.to_string();
        if self.format == Format::Nemotron {
            crate::nemotron::shown(question).validate()?;
            read = crate::nemotron::clean(state);
        }
        if read.trim().is_empty() {
            return Err(Error::EmptyState);
        }
        let n = question.names().len();
        if n > self.letters.len() {
            return Err(Error::InvalidQuestion(format!(
                "{n} options; this model takes {}",
                self.letters.len()
            )));
        }
        let ids = self.format.prompt(self.encoder.as_ref(), state, question);
        if ids.len() > self.max_tokens {
            return Err(Error::StateTooLong {
                tokens: ids.len(),
                limit: self.max_tokens,
            });
        }
        let scores = self.logprobs(ids, &self.letters[..n])?;
        let top = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let temperature = self.format.temperature(question);
        let mut weights: Vec<f64> = scores
            .iter()
            .map(|&s| (f64::from(s - top) / temperature).exp())
            .collect();
        // Out of the whole vocabulary; rounding must not take it above 1. A
        // score further above 0 is no log-probability and stays, to be refused.
        let mut own: Vec<f64> = scores
            .iter()
            .map(|&s| {
                let p = f64::from(s).exp();
                if s <= ROUNDING { p.min(1.0) } else { p }
            })
            .collect();
        if matches!(question, Question::YesNo { .. }) && self.format.no_comes_first() {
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
