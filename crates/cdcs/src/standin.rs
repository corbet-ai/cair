//! A back end without a model, for tests of what stands on [`Decider`].
//!
//! It counts words: an option weighs one more than the number of words it
//! shares with the state. One word is one token. The answers mean nothing.

use crate::{Decider, Decision, Error, Question};
use std::collections::HashSet;

/// The stand-in; `max_tokens` is its pretended model limit on the state and the
/// question with one option. It has no model probabilities.
#[derive(Clone, Copy, Debug)]
pub struct StandIn {
    pub max_tokens: usize,
}

impl Default for StandIn {
    fn default() -> StandIn {
        StandIn { max_tokens: 512 }
    }
}

fn words(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

impl Decider for StandIn {
    fn max_tokens(&self) -> usize {
        self.max_tokens
    }

    fn decide(&self, state: &str, question: &Question) -> Result<Decision, Error> {
        question.validate()?;
        if state.trim().is_empty() {
            return Err(Error::EmptyState);
        }
        let base = words(state).count() + words(question.text()).count();
        let seen: HashSet<String> = words(state).collect();
        let mut weights = Vec::new();
        for (name, meaning) in question.names().into_iter().zip(question.meanings()) {
            let option = format!("{name} {meaning}");
            let tokens = base + words(&option).count();
            if tokens > self.max_tokens {
                return Err(Error::StateTooLong {
                    tokens,
                    limit: self.max_tokens,
                });
            }
            let shared = words(&option).filter(|w| seen.contains(w)).count();
            weights.push(1.0 + shared as f64);
        }
        Decision::from_weights(question, &weights, None, "stand-in", "stand-in", "cpu")
    }
}
