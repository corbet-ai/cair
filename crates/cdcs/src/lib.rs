//! cdcs: local decision models.
//!
//! A state (text) and a typed question go in: yes or no, or one of N named
//! options, each with a line that explains it. One probability per option
//! comes out, with the model, the back end and the device that answered.
//! The kind of work is [`KIND`].
//!
//! A back end implements [`Decider`] and passes [`conformance::check`].
//! [`standin::StandIn`] is a back end without a model, for tests.
//!
//! A state that does not fit the model is [`Error::StateTooLong`]. No back end
//! may cut it and answer about the rest.

pub mod conformance;
#[cfg(feature = "gguf")]
pub mod gguf;
pub mod h2o;
pub mod letter;
pub mod lines;
pub mod nemotron;
pub mod nli;
#[cfg(feature = "onnx")]
pub mod onnx;
pub mod standin;
pub mod tdecision;

use serde::{Deserialize, Serialize};
use std::fmt;

/// The id of this kind of work in a kind vocabulary.
pub const KIND: &str = "closed-set-decision";

/// One named option and the line that explains it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub name: String,
    pub explanation: String,
}

impl Choice {
    pub fn new(name: impl Into<String>, explanation: impl Into<String>) -> Choice {
        Choice {
            name: name.into(),
            explanation: explanation.into(),
        }
    }
}

/// A typed question about a state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Question {
    /// Answered `yes` or `no`.
    YesNo {
        text: String,
        /// How "yes" and "no" are said in the language of the question, when a
        /// back end shows the words to its model. The answer is keyed `yes`
        /// and `no` either way.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        words: Option<[String; 2]>,
    },
    /// Answered with one of the named options.
    OneOf { text: String, options: Vec<Choice> },
}

impl Question {
    pub fn yes_no(text: impl Into<String>) -> Question {
        Question::YesNo {
            text: text.into(),
            words: None,
        }
    }

    pub fn one_of(text: impl Into<String>, options: Vec<Choice>) -> Question {
        Question::OneOf {
            text: text.into(),
            options,
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Question::YesNo { text, .. } | Question::OneOf { text, .. } => text,
        }
    }

    /// The names the answer is keyed by, in the order of the question.
    pub fn names(&self) -> Vec<&str> {
        match self {
            Question::YesNo { .. } => vec!["yes", "no"],
            Question::OneOf { options, .. } => options.iter().map(|o| o.name.as_str()).collect(),
        }
    }

    /// Per option, the words that say what choosing it means: the explanation,
    /// or for yes/no the word itself.
    pub fn meanings(&self) -> Vec<&str> {
        match self {
            Question::YesNo { words: None, .. } => vec!["yes", "no"],
            Question::YesNo {
                words: Some([y, n]),
                ..
            } => vec![y, n],
            Question::OneOf { options, .. } => {
                options.iter().map(|o| o.explanation.as_str()).collect()
            }
        }
    }

    /// Refuse a question no back end can answer.
    pub fn validate(&self) -> Result<(), Error> {
        let bad = |why: &str| Err(Error::InvalidQuestion(why.to_string()));
        if self.text().trim().is_empty() {
            return bad("the question has no text");
        }
        match self {
            Question::YesNo { words: Some(w), .. } if w.iter().any(|w| w.trim().is_empty()) => {
                bad("a word for yes or no is empty")
            }
            Question::YesNo {
                words: Some([y, n]),
                ..
            } if y.trim() == n.trim() => bad("yes and no are the same word"),
            Question::YesNo { .. } => Ok(()),
            Question::OneOf { options, .. } => {
                if options.len() < 2 {
                    return bad("fewer than two options");
                }
                for (i, o) in options.iter().enumerate() {
                    if o.name.trim().is_empty() {
                        return bad("an option has no name");
                    }
                    if o.explanation.trim().is_empty() {
                        return bad("an option has no explanation");
                    }
                    if o.explanation.contains(['\n', '\r']) {
                        return bad("an explanation is more than one line");
                    }
                    if options[..i].iter().any(|p| p.name == o.name) {
                        return bad("two options have the same name");
                    }
                    // They would tie, and the order would decide the best.
                    if options[..i]
                        .iter()
                        .any(|p| p.explanation.trim() == o.explanation.trim())
                    {
                        return bad("two options have the same explanation");
                    }
                }
                Ok(())
            }
        }
    }
}

/// The probability of one option.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Probability {
    pub option: String,
    /// The option compared with the other options of the question: the
    /// probabilities of a decision sum to 1. A model that finds no option
    /// likely still gets a largest one here.
    pub probability: f64,
    /// What the model itself gave this option, before the options were
    /// compared (each back end says what that is). Small values for every
    /// option mean the model supports none of them. `None` where a back end
    /// has no such number. Not calibrated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_probability: Option<f64>,
}

/// The answer to one question.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    /// One entry per option, in the order of the question; they sum to 1.
    pub probabilities: Vec<Probability>,
    pub model: String,
    pub backend: String,
    pub device: String,
}

impl Decision {
    /// Weights per option (finite, not negative, not all zero) as a decision.
    /// `model_probabilities`, where the back end has them, are what the model
    /// itself gave each option, each 0 to 1.
    pub fn from_weights(
        question: &Question,
        weights: &[f64],
        model_probabilities: Option<&[f64]>,
        model: &str,
        backend: &str,
        device: &str,
    ) -> Result<Decision, Error> {
        let names = question.names();
        let sum: f64 = weights.iter().sum();
        if weights.len() != names.len()
            || weights.iter().any(|w| !w.is_finite() || *w < 0.0)
            || !sum.is_finite()
            || sum <= 0.0
        {
            return Err(Error::Backend(format!(
                "{} weights for {} options, or a weight that is no probability: {weights:?}",
                weights.len(),
                names.len()
            )));
        }
        if let Some(own) = model_probabilities
            && (own.len() != names.len() || own.iter().any(|p| !(0.0..=1.0).contains(p)))
        {
            return Err(Error::Backend(format!(
                "{} model probabilities for {} options, or one outside 0..1: {own:?}",
                own.len(),
                names.len()
            )));
        }
        Ok(Decision {
            probabilities: names
                .iter()
                .zip(weights)
                .enumerate()
                .map(|(i, (n, w))| Probability {
                    option: n.to_string(),
                    probability: w / sum,
                    model_probability: model_probabilities.map(|p| p[i]),
                })
                .collect(),
            model: model.to_string(),
            backend: backend.to_string(),
            device: device.to_string(),
        })
    }

    pub fn probability(&self, option: &str) -> Option<f64> {
        self.probabilities
            .iter()
            .find(|p| p.option == option)
            .map(|p| p.probability)
    }

    /// The most probable option; the first of equals.
    pub fn best(&self) -> Option<&Probability> {
        self.probabilities
            .iter()
            .reduce(|a, b| if b.probability > a.probability { b } else { a })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The question cannot be asked (see [`Question::validate`]).
    InvalidQuestion(String),
    /// The state is empty.
    EmptyState,
    /// What the model reads at once for this question (see
    /// [`Decider::max_tokens`]) does not fit it. Nothing was cut and nothing
    /// was answered.
    StateTooLong { tokens: usize, limit: usize },
    /// The back end failed.
    Backend(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidQuestion(why) => write!(f, "invalid question: {why}"),
            Error::EmptyState => write!(f, "the state is empty"),
            Error::StateTooLong { tokens, limit } => write!(
                f,
                "state too long: {tokens} tokens for what the model reads at once for this question, it takes {limit}"
            ),
            Error::Backend(why) => write!(f, "back end: {why}"),
        }
    }
}

impl std::error::Error for Error {}

/// A back end that answers typed questions. It can be shared by threads.
pub trait Decider: Send + Sync {
    /// The most tokens the model reads at once for a question. What that holds
    /// (the state and the question with one option, or with all of them) is the
    /// back end's to say.
    fn max_tokens(&self) -> usize;

    /// Answer `question` about `state`, or say why not. Refuse an invalid
    /// question, an empty state and a state that does not fit.
    fn decide(&self, state: &str, question: &Question) -> Result<Decision, Error>;
}
