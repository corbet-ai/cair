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
//! [`crate::letter::LetterModel`] with [`crate::letter::Format::TDecision`] asks it.

use crate::Question;
pub use crate::letter::{LETTERS, PromptEncoder, letter_ids};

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
