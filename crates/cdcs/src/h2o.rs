//! h2o-lightning models: the prompt of the `systemone` template of the model
//! file, filled as `llama-server` of llama.cpp b13368 fills it.
//!
//! The state and the question go in as they are, without the space around
//! them; an option is its letter and the line that explains it; yes/no is the
//! options `A` for yes and `B` for no with the model's own words, so
//! [`Question::YesNo`]'s `words` are not used.

use crate::Question;
use crate::letter::{LETTERS, PromptEncoder};

const SYSTEM: &str = "You are a calibration engine: given a state, a question and lettered options, reply with exactly one option letter (no prose, words, punctuation, or explanation).";

/// The spellings of the model's special tokens that are not `<|...|>` ones.
const TAGS: [&str; 6] = [
    "<think>",
    "</think>",
    "<tool_call>",
    "</tool_call>",
    "<tool_response>",
    "</tool_response>",
];

/// The names between `<|` and `|>` of the other special tokens.
const NAMES: [&str; 26] = [
    "endoftext",
    "im_start",
    "im_end",
    "object_ref_start",
    "object_ref_end",
    "box_start",
    "box_end",
    "quad_start",
    "quad_end",
    "vision_start",
    "vision_end",
    "vision_pad",
    "image_pad",
    "video_pad",
    "fim_prefix",
    "fim_middle",
    "fim_suffix",
    "fim_pad",
    "repo_name",
    "file_sep",
    "audio_start",
    "audio_end",
    "audio_pad",
    "tts_pad",
    "tts_text_bos",
    "tts_text_eod",
];

/// Text from outside with the model's special tokens written so that they
/// stay text.
fn quoted(text: &str) -> String {
    let spellings = TAGS
        .iter()
        .map(|t| t.to_string())
        .chain(NAMES.iter().map(|n| format!("<|{n}|>")))
        .chain(
            [
                "<tts_pad>",
                "<tts_text_bos>",
                "<tts_text_eod>",
                "<tts_text_bos_single>",
            ]
            .map(String::from),
        );
    spellings.fold(text.to_string(), |text, s| {
        let plain = s.replace('<', "\\u003c").replace('>', "\\u003e");
        text.replace(&s, &plain)
    })
}

/// The text of the user message.
pub fn content(state: &str, question: &Question) -> String {
    let options: Vec<String> = match question {
        Question::YesNo { .. } => vec!["the statement holds".into(), "it does not".into()],
        Question::OneOf { .. } => question.meanings().iter().map(|m| quoted(m)).collect(),
    };
    let mut lines: String = LETTERS
        .iter()
        .zip(options)
        .map(|(letter, option)| format!("\n{letter}. {option}"))
        .collect();
    lines.truncate(lines.trim_end().len());
    // The space that ends the last option goes, as the reference strips it.
    format!(
        "{}\n\n{}\n{lines}\n\nAnswer with exactly one letter:",
        quoted(state).trim_end(),
        quoted(question.text()).trim(),
    )
    .trim()
    .to_string()
}

/// The token ids of the whole prompt. Only the markers written here are read
/// as markers.
pub fn prompt(encoder: &dyn PromptEncoder, state: &str, question: &Question) -> Vec<i64> {
    let mut ids = encoder.encode("<|im_start|>", true);
    ids.extend(encoder.encode(&format!("system\n{SYSTEM}"), false));
    ids.extend(encoder.encode("<|im_end|>", true));
    ids.extend(encoder.encode("\n", false));
    ids.extend(encoder.encode("<|im_start|>", true));
    ids.extend(encoder.encode(&format!("user\n{}", content(state, question)), false));
    ids.extend(encoder.encode(
        "<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n",
        true,
    ));
    ids
}
