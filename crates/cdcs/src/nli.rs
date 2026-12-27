//! Decisions with a model that has an entailment head (natural language
//! inference): one pair per option, the state as premise and "The answer to
//! the question 'Q' is 'O'." as hypothesis, where O is the line that explains
//! the option (for yes/no the word). An option weighs the probability the
//! model gives to entailment; the weights are then made to sum to 1, so they
//! compare the options with each other and are not calibrated probabilities.
//! The entailment itself is each option's
//! [`model_probability`](crate::Probability::model_probability). The model
//! reads one pair at a time, so
//! [`max_tokens`](crate::Decider::max_tokens) bounds the state and the
//! question with one option.
//!
//! The model runs behind a [`chws::Session`] with the inputs `input_ids` and
//! `attention_mask` and the output `logits` `[pairs, labels]`.

use crate::{Decider, Decision, Error, Question};
use chws::{Session, Tensor};

/// Turns a pair of texts into the model's token ids.
pub trait PairEncoder: Send + Sync {
    /// The ids of the whole pair with the model's special tokens. An
    /// implementation never shortens a text.
    fn encode(&self, premise: &str, hypothesis: &str) -> Result<Vec<i64>, String>;
    /// The id that fills the shorter rows of a batch.
    fn pad_id(&self) -> i64;
}

/// Where entailment sits among the model's labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    pub entailment: usize,
    pub labels: usize,
}

/// The hypothesis of one option.
pub fn hypothesis(question: &str, meaning: &str) -> String {
    format!("The answer to the question '{question}' is '{meaning}'.")
}

/// A decider over an entailment model.
pub struct Nli {
    pub session: Box<dyn Session>,
    pub encoder: Box<dyn PairEncoder>,
    pub head: Head,
    /// The longest pair the model was made for.
    pub max_tokens: usize,
    pub model: String,
    pub backend: String,
    pub device: String,
}

impl Nli {
    /// The logits of each row, `[rows][labels]`.
    pub fn logits(&self, rows: &[Vec<i64>]) -> Result<Vec<Vec<f32>>, Error> {
        let fail = |e: String| Error::Backend(e);
        let len = rows.iter().map(Vec::len).max().unwrap_or(0);
        let (mut ids, mut mask) = (Vec::new(), Vec::new());
        for r in rows {
            ids.extend_from_slice(r);
            ids.resize(ids.len() + len - r.len(), self.encoder.pad_id());
            mask.extend(std::iter::repeat_n(1i64, r.len()));
            mask.resize(mask.len() + len - r.len(), 0);
        }
        let shape = vec![rows.len(), len];
        let ids = Tensor::i64(shape.clone(), ids).map_err(|e| fail(e.to_string()))?;
        let mask = Tensor::i64(shape, mask).map_err(|e| fail(e.to_string()))?;
        let out = self
            .session
            .run(
                &[("input_ids", &ids), ("attention_mask", &mask)],
                &["logits"],
            )
            .map_err(fail)?;
        let logits = out
            .iter()
            .find(|(n, _)| n == "logits")
            .map(|(_, t)| t)
            .ok_or_else(|| fail("the model gave no logits".into()))?;
        let values = logits
            .as_f32()
            .ok_or_else(|| fail("the logits are not f32".into()))?;
        if logits.shape != [rows.len(), self.head.labels]
            || values.len() != rows.len() * self.head.labels
        {
            return Err(fail(format!(
                "logits of shape {:?}, want [{}, {}]",
                logits.shape,
                rows.len(),
                self.head.labels
            )));
        }
        if values.iter().any(|v| !v.is_finite()) {
            return Err(fail("the logits are not finite".into()));
        }
        Ok(values
            .chunks(self.head.labels)
            .map(<[f32]>::to_vec)
            .collect())
    }
}

/// The share of entailment in the softmax over the labels.
fn entailment(logits: &[f32], at: usize) -> f64 {
    let e = f64::from(logits[at]);
    1.0 / logits
        .iter()
        .map(|&l| (f64::from(l) - e).exp())
        .sum::<f64>()
}

impl Decider for Nli {
    fn max_tokens(&self) -> usize {
        self.max_tokens
    }

    fn decide(&self, state: &str, question: &Question) -> Result<Decision, Error> {
        question.validate()?;
        if state.trim().is_empty() {
            return Err(Error::EmptyState);
        }
        if self.head.entailment >= self.head.labels {
            return Err(Error::Backend("the head has no entailment label".into()));
        }
        let mut rows = Vec::new();
        for meaning in question.meanings() {
            let row = self
                .encoder
                .encode(state, &hypothesis(question.text(), meaning))
                .map_err(Error::Backend)?;
            if row.len() > self.max_tokens {
                return Err(Error::StateTooLong {
                    tokens: row.len(),
                    limit: self.max_tokens,
                });
            }
            rows.push(row);
        }
        let weights: Vec<f64> = self
            .logits(&rows)?
            .iter()
            .map(|l| entailment(l, self.head.entailment))
            .collect();
        Decision::from_weights(
            question,
            &weights,
            Some(&weights),
            &self.model,
            &self.backend,
            &self.device,
        )
    }
}
